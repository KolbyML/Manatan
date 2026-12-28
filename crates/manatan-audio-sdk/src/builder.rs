use super::{MAX_CLIP_SIZE, convert_sqlite};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::Deserialize;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

/// A pronunciation and its WebM file. Relative paths resolve under the supplied base directory.
#[derive(Debug, Deserialize)]
pub struct Recording {
    pub expression: String,
    pub reading: Option<String>,
    pub source: String,
    pub speaker: Option<String>,
    pub label: Option<String>,
    pub file: PathBuf,
}

/// Stage one clip at a time in a temporary database. Repeated (source, file)
/// pairs share one payload, allowing several expressions to reference a recording.
pub fn write_pack(base: &Path, recordings: &[Recording], output: &Path) -> Result<usize> {
    super::require_pack_path(output)?;
    let db = tempfile::NamedTempFile::new()?;
    let mut connection = Connection::open(db.path())?;
    connection.execute_batch(
        "PRAGMA journal_mode=OFF;
         CREATE TABLE android(file TEXT, source TEXT, data BLOB, UNIQUE(source,file));
         CREATE TABLE entries(expression TEXT, reading TEXT, source TEXT, speaker TEXT, display TEXT, file TEXT);"
    )?;
    let tx = connection.transaction()?;
    let base = base.canonicalize()?;
    for r in recordings {
        ensure!(
            !r.source.trim().is_empty() && !r.expression.trim().is_empty(),
            "Missing source or expression"
        );
        ensure!(r.file.is_relative(), "Expected a relative clip path");
        let file = r.file.to_str().context("Expected UTF-8 clip path")?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM android WHERE source=? AND file=?)",
            params![r.source, file],
            |row| row.get(0),
        )?;
        if !exists {
            let path = base
                .join(&r.file)
                .canonicalize()
                .with_context(|| format!("Opening {file}"))?;
            ensure!(
                path.starts_with(&base) && path.is_file(),
                "Invalid clip path {file}"
            );
            let mut bytes = Vec::new();
            File::open(path)?
                .take(u64::from(MAX_CLIP_SIZE) + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= MAX_CLIP_SIZE as usize,
                "Clip too large: {file}"
            );
            tx.execute(
                "INSERT INTO android VALUES (?,?,?)",
                params![file, r.source, bytes],
            )?;
        }
        tx.execute(
            "INSERT INTO entries VALUES (?,?,?,?,?,?)",
            params![r.expression, r.reading, r.source, r.speaker, r.label, file],
        )?;
    }
    tx.commit()?;
    drop(connection);
    convert_sqlite(db.path(), output)
}
