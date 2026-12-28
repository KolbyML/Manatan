//! Version two adds two block indexes after the v1 metadata archive. The
//! directory at the end of the pack maps the first key of each block to its
//! location. Each lookup decompresses at most one block per index.
use std::{
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{AudioPack, VERSION_TWO, read_at};

const FOOTER_MAGIC: &[u8; 8] = b"MNAIDX02";
const FOOTER_SIZE: u64 = 16;
const MAX_DIRECTORY: u64 = 2 * 1024 * 1024;
const MAX_BLOCK: usize = 8 * 1024 * 1024;
const TARGET_BLOCK: usize = 96 * 1024;

#[derive(Deserialize, Serialize)]
struct Directory {
    terms: Vec<Block>,
    readings: Vec<Block>,
    sources: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Block(String, u64, u32, u32);

#[derive(Deserialize, Serialize, PartialEq)]
struct Record(
    String,
    Option<String>,
    u32,
    String,
    Option<String>,
    Option<String>,
);

#[derive(Debug, Serialize)]
pub struct PackClip {
    pub id: u32,
    pub source: String,
    pub speaker: Option<String>,
    pub label: Option<String>,
}

impl AudioPack {
    pub(super) fn choice_directory_range(
        file: &File,
        archive_end: u64,
        size: u64,
    ) -> Result<Range<u64>> {
        let footer_at = size
            .checked_sub(FOOTER_SIZE)
            .context("Missing audio pack index footer")?;
        let mut footer = [0; FOOTER_SIZE as usize];
        read_at(file, footer_at, &mut footer)?;
        ensure!(
            footer.starts_with(FOOTER_MAGIC),
            "Invalid audio pack index footer"
        );
        let start = u64::from_le_bytes(footer[8..].try_into()?);
        ensure!(
            archive_end <= start && start < footer_at && footer_at - start <= MAX_DIRECTORY,
            "Invalid audio pack index directory range"
        );
        Ok(start..footer_at)
    }

    fn choice_directory(&self) -> Result<Option<Directory>> {
        let Some(range) = &self.choices else {
            return Ok(None);
        };
        let mut bytes = vec![0; (range.end - range.start) as usize];
        read_at(&self.file, range.start, &mut bytes)?;
        Ok(Some(serde_json::from_slice(&bytes)?))
    }

    /// Sorted source names, or None for v1 packs.
    pub fn indexed_sources(&self) -> Result<Option<Vec<String>>> {
        Ok(self.choice_directory()?.map(|directory| directory.sources))
    }

    /// All matching recordings, or None when the pack has no v2 indexes.
    pub fn indexed_clips(&self, term: &str, reading: &str) -> Result<Option<Vec<PackClip>>> {
        let Some(directory) = self.choice_directory()? else {
            return Ok(None);
        };
        let terms = self.choice_records(&directory.terms, term)?;
        let mut records = if terms.is_empty() && !reading.is_empty() {
            self.choice_records(&directory.readings, reading)?
        } else {
            terms
        };
        if !reading.is_empty()
            && records
                .iter()
                .any(|record| record.1.as_deref() == Some(reading))
        {
            records.retain(|record| record.1.as_deref() == Some(reading));
        }
        Ok(Some(
            records
                .into_iter()
                .map(|record| PackClip {
                    id: record.2,
                    source: record.3,
                    speaker: record.4,
                    label: record.5,
                })
                .collect(),
        ))
    }

    fn decode_block(&self, block: &Block) -> Result<Vec<u8>> {
        let Block(_, offset, encoded, decoded) = *block;
        let directory_start = self
            .choices
            .as_ref()
            .expect("Choice directory exists")
            .start;
        ensure!(
            offset >= self.archive_end
                && offset < directory_start
                && u64::from(encoded) <= directory_start - offset
                && encoded as usize <= MAX_BLOCK
                && decoded as usize <= MAX_BLOCK,
            "Invalid audio pack index block"
        );
        let mut payload = vec![0; encoded as usize];
        read_at(&self.file, offset, &mut payload)?;
        let data = zstd::bulk::decompress(&payload, decoded as usize)?;
        ensure!(
            data.len() == decoded as usize,
            "Invalid audio pack index block size"
        );
        Ok(data)
    }

    fn choice_records(&self, index: &[Block], key: &str) -> Result<Vec<Record>> {
        let position = index.partition_point(|block| block.0.as_str() <= key);
        let Some(position) = position.checked_sub(1) else {
            return Ok(Vec::new());
        };
        let data = self.decode_block(&index[position])?;
        let mut results = Vec::new();
        for line in data
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
        {
            let record: Record = serde_json::from_slice(line)?;
            if record.0 == key {
                ensure!(
                    record.2 < self.clip_count(),
                    "Invalid indexed audio clip ID"
                );
                results.push(record);
            } else if record.0.as_str() > key {
                break;
            }
        }
        Ok(results)
    }
}

/// Copy a v1 pack to a new v2 file. The audio payload and original metadata
/// are copied byte-for-byte, and the input is left available to older apps.
pub fn upgrade_v1(input: &Path, output: &Path) -> Result<u32> {
    super::require_pack_path(output)?;
    ensure!(!output.exists(), "Output already exists");
    let parent = output.parent().filter(|dir| !dir.as_os_str().is_empty());
    let mut temp = tempfile::NamedTempFile::new_in(parent.unwrap_or_else(|| Path::new(".")))?;
    let pack = AudioPack::open(input)?.context("Input is not a Manatan audio pack")?;
    ensure!(
        pack.choices.is_none(),
        "Input is already a version two pack"
    );
    let clips = pack.clip_count();
    let mut source = BufReader::new(File::open(input)?);
    io::copy(&mut source, temp.as_file_mut())?;
    append_index(temp.as_file_mut(), &pack)?;
    drop(pack);
    temp.as_file().sync_all()?;
    temp.persist_noclobber(output)?;
    Ok(clips)
}

pub(super) fn append_index(file: &mut File, pack: &AudioPack) -> Result<()> {
    let connection = metadata_index(pack)?;
    let mut writer = BufWriter::new(file);
    writer.seek(SeekFrom::Start(pack.archive_end))?;
    let terms = write_blocks(&mut writer, &connection, "e.expression", "e.reading")?;
    let readings = write_blocks(&mut writer, &connection, "e.reading", "NULL")?;
    let mut statement = connection.prepare("SELECT DISTINCT source FROM clips ORDER BY source")?;
    let sources = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let directory_at = writer.stream_position()?;
    let directory = serde_json::to_vec(&Directory {
        terms,
        readings,
        sources,
    })?;
    ensure!(
        directory.len() as u64 <= MAX_DIRECTORY,
        "Audio pack index directory is too large"
    );
    writer.write_all(&directory)?;
    writer.write_all(FOOTER_MAGIC)?;
    writer.write_all(&directory_at.to_le_bytes())?;
    writer.seek(SeekFrom::Start(0))?;
    writer.write_all(VERSION_TWO)?;
    writer.flush()?;
    Ok(())
}

fn write_blocks(
    writer: &mut BufWriter<&mut File>,
    connection: &Connection,
    key: &str,
    reading: &str,
) -> Result<Vec<Block>> {
    let mut statement = ordered_records(connection, key, reading)?;
    let mut rows = statement.query([])?;
    let mut first = String::new();
    let mut previous = String::new();
    let mut buffer = Vec::with_capacity(TARGET_BLOCK * 2);
    let mut blocks = Vec::new();
    let mut compressor = zstd::bulk::Compressor::new(3)?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if key != previous && buffer.len() >= TARGET_BLOCK {
            blocks.push(write_block(
                writer,
                &mut compressor,
                std::mem::take(&mut first),
                &buffer,
            )?);
            buffer.clear();
        }
        if buffer.is_empty() {
            first.clone_from(&key);
        }
        previous.clone_from(&key);
        let record = read_record(row)?;
        serde_json::to_writer(&mut buffer, &record)?;
        buffer.push(b'\n');
        ensure!(
            buffer.len() <= MAX_BLOCK,
            "Too many entries for one audio lookup block"
        );
    }
    if !buffer.is_empty() {
        blocks.push(write_block(writer, &mut compressor, first, &buffer)?);
    }
    Ok(blocks)
}

fn write_block(
    writer: &mut BufWriter<&mut File>,
    compressor: &mut zstd::bulk::Compressor<'_>,
    first: String,
    buffer: &[u8],
) -> Result<Block> {
    let offset = writer.stream_position()?;
    let encoded = compressor.compress(buffer)?;
    ensure!(
        encoded.len() <= MAX_BLOCK,
        "Encoded block exceeds size limit"
    );
    writer.write_all(&encoded)?;
    Ok(Block(
        first,
        offset,
        encoded.len() as u32,
        buffer.len() as u32,
    ))
}

const MAX_ARCHIVE_LINE: u64 = 256 * 1024;
#[derive(Deserialize)]
struct ArchivedAudioEntry<'a> {
    _kind: &'a str,
    _row_id: i64,
    term: String,
    reading: Option<String>,
    source: String,
    speaker: Option<String>,
    label: Option<String>,
    file: String,
}

fn metadata_index(pack: &AudioPack) -> Result<Connection> {
    let mut connection = Connection::open("")?;
    connection.execute_batch(
        "PRAGMA journal_mode = OFF;
         CREATE TABLE entries (expression TEXT, reading TEXT, source TEXT, speaker TEXT, display TEXT, file TEXT);
         CREATE TABLE clips (id INTEGER PRIMARY KEY, source TEXT, file TEXT, UNIQUE(source, file));",
    )?;
    let transaction = connection.transaction()?;
    let mut entries = transaction.prepare("INSERT INTO entries VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    let mut clips = transaction.prepare("INSERT INTO clips VALUES (?1, ?2, ?3)")?;
    let mut decoder = BufReader::new(pack.metadata_reader()?);
    let mut line = String::new();
    let mut clip_id = 0;
    loop {
        line.clear();
        let count = decoder
            .by_ref()
            .take(MAX_ARCHIVE_LINE)
            .read_line(&mut line)?;
        if count == 0 {
            break;
        }
        ensure!(line.ends_with('\n'), "Invalid audio pack metadata record");
        if line.starts_with("[\"entry\",") {
            let entry: ArchivedAudioEntry<'_> = serde_json::from_str(&line)?;
            entries.execute(params![
                entry.term,
                entry.reading,
                entry.source,
                entry.speaker,
                entry.label,
                entry.file,
            ])?;
        } else {
            let (kind, _, file, source): (&str, i64, String, String) = serde_json::from_str(&line)?;
            ensure!(kind == "clip", "Invalid audio pack metadata record type");
            clips.execute(params![clip_id, source, file])?;
            clip_id += 1;
        }
    }
    ensure!(
        clip_id == pack.clip_count(),
        "Audio pack metadata does not match its clip directory"
    );
    drop(entries);
    drop(clips);
    transaction.commit()?;
    Ok(connection)
}

fn ordered_records<'a>(
    connection: &'a Connection,
    key: &str,
    reading: &str,
) -> Result<rusqlite::Statement<'a>> {
    connection
        .prepare(&format!(
            "SELECT {key}, {reading}, a.id, e.source, e.speaker, e.display
         FROM entries e JOIN clips a USING (source, file)
         WHERE {key} IS NOT NULL AND {key} <> '' ORDER BY {key}, e.rowid"
        ))
        .map_err(Into::into)
}

fn read_record(row: &rusqlite::Row<'_>) -> Result<Record> {
    Ok(Record(
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

impl AudioPack {
    /// Decode every clip and key, parse the metadata and compare both v2
    /// indexes to the original metadata in a temporary SQLite database.
    pub fn validate(&self) -> Result<()> {
        for id in 0..self.clip_count() {
            let bytes = self.clip(id)?.context("Missing clip")?;
            ensure!(
                bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
                "Invalid WebM header for clip {id}"
            );
        }
        let mut previous = String::new();
        let mut next_key = self.keys.start;
        for pos in (self.index.start..self.index.end).step_by(super::KEY_RECORD_SIZE as usize) {
            let mut record = [0; 12];
            read_at(&self.file, pos, &mut record)?;
            let [offset, size, id] =
                std::array::from_fn(|i| u32::from_le_bytes(record.as_chunks::<4>().0[i]));
            let start = self.keys.start + u64::from(offset);
            ensure!(
                start == next_key
                    && size <= super::MAX_KEY_SIZE
                    && start + u64::from(size) <= self.keys.end,
                "Invalid key bounds"
            );
            let mut bytes = vec![0; size as usize];
            read_at(&self.file, start, &mut bytes)?;
            next_key += u64::from(size);
            let key = String::from_utf8(bytes)?;
            let valid_key = key.starts_with(['e', 'r'])
                || key
                    .strip_prefix('p')
                    .and_then(|pair| pair.split_once(':'))
                    .is_some_and(|(len, tail)| {
                        len.parse::<usize>()
                            .is_ok_and(|n| n < tail.len() && tail.is_char_boundary(n))
                    });
            ensure!(
                valid_key
                    && key > previous
                    && (id == super::MISSING_CLIP || id < self.clip_count()),
                "Invalid default index"
            );
            previous = key;
        }
        ensure!(next_key == self.keys.end, "Unexpected key data");
        let connection = metadata_index(self)?;
        if let Some(directory) = self.choice_directory()? {
            let sources = connection
                .prepare("SELECT DISTINCT source FROM clips ORDER BY source")?
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ensure!(directory.sources == sources, "Source list mismatch");
            let mut offset = self.archive_end;
            for (blocks, key, reading) in [
                (directory.terms, "e.expression", "e.reading"),
                (directory.readings, "e.reading", "NULL"),
            ] {
                let mut statement = ordered_records(&connection, key, reading)?;
                let mut rows = statement.query([])?;
                let mut previous = String::new();
                for block in blocks {
                    ensure!(
                        block.1 == offset && block.0 > previous,
                        "Invalid block order"
                    );
                    let bytes = self.decode_block(&block)?;
                    let mut first = true;
                    for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
                        let record: Record = serde_json::from_slice(line)?;
                        ensure!(!first || record.0 == block.0, "Block key mismatch");
                        ensure!(
                            record == read_record(rows.next()?.context("Extra index entry")?)?,
                            "Index does not match metadata"
                        );
                        previous = record.0;
                        first = false;
                    }
                    ensure!(!first, "Empty block");
                    offset += u64::from(block.2);
                }
                ensure!(rows.next()?.is_none(), "Missing index entries");
            }
            ensure!(
                Some(offset) == self.choices.as_ref().map(|r| r.start),
                "Unexpected block data"
            );
        }
        Ok(())
    }
}
