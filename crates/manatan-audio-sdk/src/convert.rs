use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use uuid::Uuid;

use super::{
    AudioPack, CLIP_RECORD_SIZE, HEADER_SIZE, KEY_RECORD_SIZE, MAGIC, MAX_CLIP_SIZE, MAX_KEY_SIZE,
    MISSING_CLIP, pair_key,
};

type ClipIds = HashMap<String, HashMap<String, u32>>;
type RankedClip = (usize, u32);

/// Write a version-two audio pack of existing WebM bytes.
pub fn convert_sqlite(input: &Path, output: &Path) -> Result<usize> {
    convert_with_priority(input, output, &[])
}

/// Prefer sources in the supplied order when selecting a default recording.
pub fn convert_with_priority(input: &Path, output: &Path, priority: &[&str]) -> Result<usize> {
    convert(input, output, true, priority)
}

#[cfg(test)]
pub(crate) fn convert_sqlite_v1(input: &Path, output: &Path) -> Result<usize> {
    convert(input, output, false, &[])
}

fn convert(input: &Path, output: &Path, with_choices: bool, priority: &[&str]) -> Result<usize> {
    super::require_pack_path(output)?;
    ensure!(!output.exists(), "Output already exists");
    let parent = output.parent().filter(|dir| !dir.as_os_str().is_empty());
    let mut temp = tempfile::NamedTempFile::new_in(parent.unwrap_or_else(|| Path::new(".")))?;
    let mut connection = Connection::open_with_flags(input, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let source = connection.transaction()?;
    let mut clips = source.prepare("SELECT rowid, file, source FROM android ORDER BY rowid")?;
    let mut ids = Vec::new();
    let mut by_name = ClipIds::new();
    let mut rows = clips.query([])?;
    while let Some(row) = rows.next()? {
        let file: String = row.get(1)?;
        let group: String = row.get(2)?;
        ensure!(
            file.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("webm")),
            "Packing requires WebM clips. SQLite databases with other codecs still work in Manatan."
        );
        let id = u32::try_from(ids.len())?;
        ensure!(id != MISSING_CLIP, "Too many audio clips");
        ids.push(row.get::<_, i64>(0)?);
        ensure!(
            by_name.entry(group).or_default().insert(file, id).is_none(),
            "Duplicate file and source in audio database"
        );
    }
    drop(rows);
    drop(clips);
    ensure!(!ids.is_empty(), "Audio database has no clips");
    let index = create_index(&source, &by_name, priority)?;
    let mut data =
        source.prepare_cached("SELECT substr(data, 1, ?2) FROM android WHERE rowid = ?1")?;
    let dictionary = train(&mut data, &ids)?;
    let mut compressor = zstd::bulk::Compressor::with_dictionary(3, &dictionary)?;
    compressor.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;

    let uuid = Uuid::new_v4();
    let mut writer = BufWriter::with_capacity(1024 * 1024, temp.as_file_mut());
    writer.seek(SeekFrom::Start(HEADER_SIZE))?;
    writer.write_all(&dictionary)?;
    let dictionary_end = writer.stream_position()?;
    let directory_end = dictionary_end + u64::try_from(ids.len())? * CLIP_RECORD_SIZE;
    writer.seek(SeekFrom::Start(directory_end))?;
    let mut key_offset = 0_u32;
    for (key, clip) in &index {
        let len = u32::try_from(key.len())?;
        ensure!(len <= MAX_KEY_SIZE, "Audio lookup key is too long");
        writer.write_all(&key_offset.to_le_bytes())?;
        writer.write_all(&len.to_le_bytes())?;
        writer.write_all(&clip.to_le_bytes())?;
        key_offset = key_offset
            .checked_add(len)
            .context("Audio lookup keys exceed 4 GiB")?;
    }
    let index_end = directory_end + u64::try_from(index.len())? * KEY_RECORD_SIZE;
    for key in index.keys() {
        writer.write_all(key.as_bytes())?;
    }
    let keys_end = index_end + u64::from(key_offset);
    let mut position = keys_end;
    let mut directory = Vec::with_capacity(ids.len() * CLIP_RECORD_SIZE as usize);
    for id in &ids {
        let raw = load_clip(&mut data, *id)?;
        let encoded = if dictionary.is_empty() {
            Vec::new()
        } else {
            compressor.compress(&raw)?
        };
        let stored = if !encoded.is_empty() && encoded.len() < raw.len() {
            &encoded
        } else {
            &raw
        };
        directory.extend_from_slice(&position.to_le_bytes());
        directory.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        directory.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        writer.write_all(stored)?;
        position += stored.len() as u64;
    }
    let payload_end = position;
    archive_metadata(&mut writer, &source)?;
    let file_end = writer.stream_position()?;

    writer.seek(SeekFrom::Start(0))?;
    writer.write_all(MAGIC)?;
    writer.write_all(uuid.as_bytes())?;
    for end in [
        dictionary_end,
        directory_end,
        index_end,
        keys_end,
        payload_end,
        file_end,
    ] {
        writer.write_all(&end.to_le_bytes())?;
    }
    writer.seek(SeekFrom::Start(dictionary_end))?;
    writer.write_all(&directory)?;
    writer.flush()?;
    drop(writer);

    let pack =
        AudioPack::from_file(temp.reopen()?)?.context("Could not open generated audio pack")?;
    verify_audio(&pack, &mut data, &ids)?;
    for (key, clip) in &index {
        ensure!(
            pack.find_key(key)? == Some(*clip),
            "Audio pack lookup verification failed"
        );
    }
    if with_choices {
        super::choices::append_index(temp.as_file_mut(), &pack)?;
    }
    drop(pack);
    temp.as_file().sync_all()?;
    temp.persist_noclobber(output)?;
    Ok(ids.len())
}

fn train(data: &mut rusqlite::Statement<'_>, ids: &[i64]) -> Result<Vec<u8>> {
    if ids.len() < 64 {
        return Ok(Vec::new());
    }
    let sample_count = ids.len().min(1024);
    let mut samples = Vec::new();
    let mut bytes = 0;
    for index in 0..sample_count {
        let sample = load_clip(data, ids[index * ids.len() / sample_count])?;
        bytes += sample.len();
        samples.push(sample);
        if bytes >= 32 * 1024 * 1024 {
            break;
        }
    }
    if samples.len() < 8 || bytes < 128 * 1024 {
        return Ok(Vec::new());
    }
    zstd::dict::from_samples(&samples, 64 * 1024).context("Could not train the audio dictionary")
}

fn load_clip(data: &mut rusqlite::Statement<'_>, id: i64) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = data.query_row(params![id, MAX_CLIP_SIZE + 1], |row| row.get(0))?;
    ensure!(
        bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) && bytes.len() <= MAX_CLIP_SIZE as usize,
        "Invalid WebM audio blob at row {id}"
    );
    Ok(bytes)
}

fn verify_audio(pack: &AudioPack, data: &mut rusqlite::Statement<'_>, ids: &[i64]) -> Result<()> {
    for (index, id) in ids.iter().enumerate() {
        let original = load_clip(data, *id)?;
        let restored = pack.clip(index as u32)?.context("Pack clip missing")?;
        ensure!(
            restored == original,
            "Audio pack changed bytes in source row {id}"
        );
    }
    Ok(())
}

fn best(index: &mut HashMap<String, RankedClip>, key: String, clip: RankedClip) {
    let selected = index.entry(key).or_insert(clip);
    if clip.0 < selected.0 {
        *selected = clip;
    }
}

fn create_index(
    source: &Connection,
    clips: &ClipIds,
    priority: &[&str],
) -> Result<BTreeMap<String, u32>> {
    let mut readings = HashMap::new();
    let mut terms = HashMap::new();
    let mut pairs = HashMap::new();

    let by_key = |group: &str, file: &str| {
        let id = clips.get(group).and_then(|ids| ids.get(file)).copied();
        (
            priority
                .iter()
                .position(|name| *name == group)
                .unwrap_or(priority.len()),
            id.unwrap_or(MISSING_CLIP),
        )
    };

    // Match the legacy scans' tie order for expression and reading lookup.
    let mut statement = source.prepare(
        "SELECT reading, file, source FROM entries
         WHERE reading IS NOT NULL AND reading <> '' AND file LIKE '%.webm'
         ORDER BY reading, rowid",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let reading: String = row.get(0)?;
        best(
            &mut readings,
            reading,
            by_key(row.get_ref(2)?.as_str()?, row.get_ref(1)?.as_str()?),
        );
    }

    let mut statement = source.prepare(
        "SELECT expression, reading, file, source FROM entries
         WHERE file LIKE '%.webm' ORDER BY expression, reading, source, rowid",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let term: String = row.get(0)?;
        let reading: Option<String> = row.get(1)?;
        let clip = by_key(row.get_ref(3)?.as_str()?, row.get_ref(2)?.as_str()?);
        if let Some(reading) = reading
            && let Some(&first) = readings.get(&reading)
            && first.0 == clip.0
        {
            best(&mut pairs, pair_key(&term, &reading), clip);
        }
        best(&mut terms, format!("e{term}"), clip);
    }

    pairs.retain(|key, clip| {
        // The pair key embeds the byte length of the expression before ':'. A
        // pair override is needed only if the expression changes the winner.
        let (len, tail) = key[1..].split_once(':').expect("pair key has length");
        let len: usize = len.parse().expect("pair key length is numeric");
        readings.get(&tail[len..]) != Some(clip)
    });
    Ok(terms
        .into_iter()
        .chain(
            readings
                .into_iter()
                .map(|(reading, clip)| (format!("r{reading}"), clip)),
        )
        .chain(pairs)
        .map(|(key, (_, clip))| (key, clip))
        .collect())
}

fn archive_metadata(writer: &mut BufWriter<&mut File>, source: &Connection) -> Result<()> {
    // Retain every source row for lossless export, including aliases and
    // metadata that selection does not need during playback.
    let mut archive = zstd::stream::Encoder::new(writer, 3)?;
    let mut entries = source.prepare(
        "SELECT rowid, expression, reading, source, speaker, display, file FROM entries ORDER BY rowid",
    )?;
    let mut rows = entries.query([])?;
    while let Some(row) = rows.next()? {
        serde_json::to_writer(
            &mut archive,
            &(
                "entry",
                row.get::<_, i64>(0)?,
                row.get_ref(1)?.as_str()?,
                row.get::<_, Option<String>>(2)?,
                row.get_ref(3)?.as_str()?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get_ref(6)?.as_str()?,
            ),
        )?;
        archive.write_all(b"\n")?;
    }
    let mut clips = source.prepare("SELECT rowid, file, source FROM android ORDER BY rowid")?;
    let mut rows = clips.query([])?;
    while let Some(row) = rows.next()? {
        serde_json::to_writer(
            &mut archive,
            &(
                "clip",
                row.get::<_, i64>(0)?,
                row.get_ref(1)?.as_str()?,
                row.get_ref(2)?.as_str()?,
            ),
        )?;
        archive.write_all(b"\n")?;
    }
    archive.finish()?;
    Ok(())
}
