//! Read and write single-file pronunciation packs. All integers are little-endian.
//!
//! The versioned header contains the pack UUID and six absolute section ends:
//! Zstd dictionary, clip directory, lookup index, UTF-8 keys,
//! clip payloads, and the Zstd-compressed JSONL source metadata. The clip
//! directory is addressed by dense clip ID. Index records are sorted by UTF-8
//! key and point into the key section. Individual clips are raw or independent
//! Zstd frames depending on whether compression reduced their size.
//!
//! Version two retains the v1 sections and appends compressed lookup blocks
//! for individual recordings, with an offset directory in a fixed footer.

mod builder;
mod choices;
mod convert;
use std::{
    cmp::Ordering,
    fs::File,
    io::{self, Read},
    ops::Range,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
pub use builder::{Recording, write_pack};
pub use choices::{PackClip, upgrade_v1};
pub use convert::{convert_sqlite, convert_with_priority};
use uuid::Uuid;

const MAGIC: &[u8; 8] = b"MNAUDIO\x01";
const VERSION_TWO: &[u8; 8] = b"MNAUDIO\x02";
const HEADER_SIZE: u64 = 72;
const CLIP_RECORD_SIZE: u64 = 16;
const KEY_RECORD_SIZE: u64 = 12;
const MAX_CLIP_SIZE: u32 = 8 * 1024 * 1024;
const MAX_KEY_SIZE: u32 = 64 * 1024;
const MAX_CACHED_INDEX_SIZE: u64 = 64 * 1024 * 1024;
const MAX_DICTIONARY_SIZE: u64 = 128 * 1024;
const MISSING_CLIP: u32 = u32::MAX;

/// A read-only view of a v1 or v2 pronunciation pack.
pub struct AudioPack {
    file: File,
    id: Uuid,
    version: u8,
    cache: std::sync::OnceLock<Vec<u8>>,
    dictionary: Range<u64>,
    clips: Range<u64>,
    index: Range<u64>,
    keys: Range<u64>,
    payload: Range<u64>,
    archive_end: u64,
    choices: Option<Range<u64>>,
}

fn require_pack_path(path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("manatanaudio")),
        "Expected a .manatanaudio filename"
    );
    Ok(())
}

impl AudioPack {
    /// Open a `.manatanaudio` file without loading its audio. Returns None for unrelated content.
    pub fn open(path: &Path) -> Result<Option<Self>> {
        require_pack_path(path)?;
        Self::from_file(File::open(path)?)
    }

    /// Open an owned, seekable file, including a duplicated document descriptor.
    /// Reads start at the beginning regardless of the current cursor position.
    pub fn from_file(file: File) -> Result<Option<Self>> {
        let mut header: [u8; HEADER_SIZE as usize] = [0; HEADER_SIZE as usize];
        match read_at(&file, 0, &mut header[..8]) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(err) => return Err(err.into()),
        }
        if !header.starts_with(b"MNAUDIO") {
            return Ok(None);
        }
        let v2 = header.starts_with(VERSION_TWO);
        ensure!(
            header.starts_with(MAGIC) || v2,
            "Unsupported audio pack version {}",
            header[7],
        );
        read_at(&file, 8, &mut header[8..])?;
        let mut id = [0; 16];
        id.copy_from_slice(&header[8..24]);
        let ends = header[24..].as_chunks::<8>().0;
        let ends: [u64; 6] = std::array::from_fn(|index| u64::from_le_bytes(ends[index]));
        let [dictionary, clips, index, keys, payload, end] = ends;
        let metadata = file.metadata()?;
        ensure!(
            dictionary >= HEADER_SIZE
                && ends.is_sorted()
                && end <= metadata.len()
                && (v2 || end == metadata.len())
                && dictionary - HEADER_SIZE <= MAX_DICTIONARY_SIZE
                && (clips - dictionary).is_multiple_of(CLIP_RECORD_SIZE)
                && (clips - dictionary) / CLIP_RECORD_SIZE < u64::from(MISSING_CLIP)
                && (index - clips).is_multiple_of(KEY_RECORD_SIZE)
                && keys - index <= u64::from(u32::MAX),
            "Invalid or truncated audio pack header"
        );
        let choices = v2
            .then(|| Self::choice_directory_range(&file, end, metadata.len()))
            .transpose()?;
        Ok(Some(Self {
            file,
            id: Uuid::from_bytes(id),
            version: header[7],
            cache: Default::default(),
            dictionary: HEADER_SIZE..dictionary,
            clips: dictionary..clips,
            index: clips..index,
            keys: index..keys,
            payload: keys..payload,
            archive_end: end,
            choices,
        }))
    }

    /// Pack UUID, preserved by a v1 upgrade.
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// On-disk format version (1 or 2).
    pub fn version(&self) -> u8 {
        self.version
    }

    /// Stream the decoded JSONL archive in original row order.
    pub fn metadata_reader(&self) -> Result<impl Read> {
        let mut decoder = zstd::stream::read::Decoder::new(Section {
            file: self.file.try_clone()?,
            range: self.payload.end..self.archive_end,
        })?;
        decoder.window_log_max(27)?;
        Ok(decoder)
    }

    /// Number of clips. IDs start at zero.
    pub fn clip_count(&self) -> u32 {
        ((self.clips.end - self.clips.start) / CLIP_RECORD_SIZE) as u32
    }

    /// Find the default clip ID, preferring the reading and any pair override.
    pub fn lookup(&self, term: &str, reading: &str) -> Result<Option<u32>> {
        if !reading.is_empty()
            && let Some(clip) = self.find_key(&format!("r{reading}"))?
        {
            let clip = self.find_key(&pair_key(term, reading))?.unwrap_or(clip);
            return Ok((clip != MISSING_CLIP).then_some(clip));
        }
        Ok(self
            .find_key(&format!("e{term}"))?
            .filter(|clip| *clip != MISSING_CLIP))
    }

    fn find_key(&self, key: &str) -> Result<Option<u32>> {
        let index = &self.index;
        let cached = self.cached_index()?;
        let mut low = 0;
        let mut high = (index.end - index.start) / KEY_RECORD_SIZE;
        let mut key_bytes = Vec::new();
        while low < high {
            let mid = low + (high - low) / 2;
            let position = mid * KEY_RECORD_SIZE;
            let mut record = [0; KEY_RECORD_SIZE as usize];
            if let Some(bytes) = &cached {
                record.copy_from_slice(
                    &bytes[position as usize..(position + KEY_RECORD_SIZE) as usize],
                );
            } else {
                read_at(&self.file, index.start + position, &mut record)?;
            }
            let fields = record.as_chunks::<4>().0;
            let offset = u32::from_le_bytes(fields[0]);
            let size = u32::from_le_bytes(fields[1]);
            let clip = u32::from_le_bytes(fields[2]);
            let start = self.keys.start + u64::from(offset);
            ensure!(
                (clip == MISSING_CLIP || clip < self.clip_count())
                    && size <= MAX_KEY_SIZE
                    && start + u64::from(size) <= self.keys.end,
                "Invalid audio pack key range"
            );
            let candidate = if let Some(bytes) = &cached {
                let start = (start - index.start) as usize;
                &bytes[start..start + size as usize]
            } else {
                key_bytes.resize(size as usize, 0);
                read_at(&self.file, start, &mut key_bytes)?;
                &key_bytes
            };
            match candidate.cmp(key.as_bytes()) {
                Ordering::Less => low = mid + 1,
                Ordering::Greater => high = mid,
                Ordering::Equal => return Ok(Some(clip)),
            }
        }
        Ok(None)
    }

    fn cached_index(&self) -> Result<Option<&[u8]>> {
        let size = self.keys.end - self.index.start;
        if size > MAX_CACHED_INDEX_SIZE {
            return Ok(None);
        }
        if self.cache.get().is_none() {
            let mut bytes = vec![0; size as usize];
            read_at(&self.file, self.index.start, &mut bytes)?;
            let _ = self.cache.set(bytes);
        }
        Ok(self.cache.get().map(Vec::as_slice))
    }

    /// Return original WebM bytes, or None for an out-of-range ID.
    pub fn clip(&self, id: u32) -> Result<Option<Vec<u8>>> {
        let position = self.clips.start + u64::from(id) * CLIP_RECORD_SIZE;
        if position + CLIP_RECORD_SIZE > self.clips.end {
            return Ok(None);
        }
        let mut record = [0; CLIP_RECORD_SIZE as usize];
        read_at(&self.file, position, &mut record)?;
        let offset = u64::from_le_bytes(record.as_chunks::<8>().0[0]);
        let lengths = record[8..].as_chunks::<4>().0;
        let stored = u32::from_le_bytes(lengths[0]);
        let raw = u32::from_le_bytes(lengths[1]);
        ensure!(
            offset >= self.payload.start
                && offset <= self.payload.end
                && u64::from(stored) <= self.payload.end - offset
                && stored > 0
                && stored <= raw
                && raw <= MAX_CLIP_SIZE,
            "Invalid audio pack clip range"
        );
        let mut data = vec![0; stored as usize];
        read_at(&self.file, offset, &mut data)?;
        if stored < raw {
            let mut dictionary = vec![0; (self.dictionary.end - self.dictionary.start) as usize];
            read_at(&self.file, self.dictionary.start, &mut dictionary)?;
            if dictionary.is_empty() {
                bail!("Compressed audio pack clip has no dictionary");
            }
            data = zstd::bulk::Decompressor::with_dictionary(&dictionary)?
                .decompress(&data, raw as usize)
                .context("Failed to decompress audio pack clip")?;
            ensure!(data.len() == raw as usize, "Invalid audio pack clip length");
        }
        Ok(Some(data))
    }
}

fn pair_key(term: &str, reading: &str) -> String {
    format!("p{}:{term}{reading}", term.len())
}

fn read_at(file: &File, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(bytes, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < bytes.len() {
            let n = file.seek_read(&mut bytes[done..], offset + done as u64)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            done += n;
        }
        Ok(())
    }
    #[cfg(not(any(unix, windows)))]
    {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = file;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(bytes)
    }
}

struct Section {
    file: File,
    range: Range<u64>,
}

impl Read for Section {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = (self.range.end - self.range.start).min(buf.len() as u64) as usize;
        if n > 0 {
            read_at(&self.file, self.range.start, &mut buf[..n])?;
            self.range.start += n as u64;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests;
