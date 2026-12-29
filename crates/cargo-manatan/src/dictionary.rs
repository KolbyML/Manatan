//! Checks for dictionary archives in the Yomitan format (version 3).
use anyhow::{Context, Result, ensure};
use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

type Archive = zip::ZipArchive<BufReader<File>>;

fn open(path: &Path) -> Result<Archive> {
    let file = File::open(path)
        .with_context(|| format!("Add your dictionary archive at {}", path.display()))?;
    zip::ZipArchive::new(BufReader::new(file))
        .with_context(|| format!("{} is not a zip archive", path.display()))
}

fn index(archive: &mut Archive) -> Result<Value> {
    let mut raw = Vec::new();
    archive
        .by_name("index.json")
        .context("index.json must be at the top level of the dictionary archive")?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() <= 1024 * 1024, "index.json exceeds 1 MiB");
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    let index: Value = serde_json::from_slice(raw).context("Invalid index.json")?;
    let title = index["title"].as_str().unwrap_or("").trim();
    ensure!(
        !title.is_empty() && title.len() <= 200,
        "index.json needs a title of up to 200 bytes"
    );
    let format = if index["format"].is_null() {
        &index["version"]
    } else {
        &index["format"]
    };
    ensure!(
        *format == 3,
        "Expected a Yomitan dictionary with format 3 in index.json"
    );
    ensure!(
        index["revision"]
            .as_str()
            .is_some_and(|r| !r.trim().is_empty()),
        "index.json needs a revision"
    );
    Ok(index)
}

/// The archive's own details, without reading its entries.
pub fn details(path: &Path) -> Result<Value> {
    index(&mut open(path)?)
}

fn is_bank(name: &str) -> bool {
    ["term", "term_meta", "kanji", "kanji_meta"]
        .iter()
        .any(|kind| {
            name.strip_prefix(kind)
                .and_then(|n| n.strip_prefix("_bank_"))
                .and_then(|n| n.strip_suffix(".json"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// Counts a bank's rows without keeping them in memory.
struct Rows;
impl<'de> Visitor<'de> for Rows {
    type Value = u64;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("an array of entries")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut rows: A) -> Result<u64, A::Error> {
        let mut count = 0;
        while rows.next_element::<IgnoredAny>()?.is_some() {
            count += 1;
        }
        Ok(count)
    }
}

/// Reads every entry file so a damaged archive never becomes a release.
pub fn validate(path: &Path) -> Result<u64> {
    let mut archive = open(path)?;
    index(&mut archive)?;
    let banks: Vec<String> = archive
        .file_names()
        .filter(|name| is_bank(name))
        .map(str::to_owned)
        .collect();
    let mut entries = 0;
    for name in banks {
        let mut json = serde_json::Deserializer::from_reader(BufReader::new(
            archive
                .by_name(&name)
                .with_context(|| format!("Cannot read {name}"))?,
        ));
        entries += json
            .deserialize_seq(Rows)
            .and_then(|count| json.end().map(|()| count))
            .with_context(|| format!("Invalid {name}"))?;
    }
    ensure!(
        entries > 0,
        "The dictionary has no entries. Put term_bank_1.json at the top level of the archive"
    );
    Ok(entries)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    pub fn archive(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, zip::write::FileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    const INDEX: &str = r#"{"title":"Willow","revision":"1","format":3}"#;

    #[test]
    fn accepts_complete_archives_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dictionary.zip");
        archive(
            &path,
            &[
                ("index.json", INDEX),
                ("term_bank_1.json", "[[1],[2]]"),
                ("kanji_meta_bank_12.json", "[[3]]"),
                ("tag_bank_1.json", "[[4]]"),
            ],
        );
        assert_eq!(validate(&path).unwrap(), 3);
        assert_eq!(details(&path).unwrap()["title"], "Willow");

        let old = r#"{"title":"Willow","revision":"1","version":1}"#;
        let untitled = r#"{"title":" ","revision":"1","format":3}"#;
        let undated = r#"{"title":"Willow","format":3}"#;
        for bad in [
            &[("term_bank_1.json", "[[1]]")][..],
            &[("index.json", INDEX)],
            &[("index.json", INDEX), ("term_bank_1.json", "[]")],
            &[("index.json", INDEX), ("term_bank_1.json", "[[1]")],
            &[("index.json", INDEX), ("term_bank_1.json", "[[1]] x")],
            &[("index.json", INDEX), ("term_bank_1.json", r#"{"a":1}"#)],
            &[("index.json", INDEX), ("folder/term_bank_1.json", "[[1]]")],
            &[("index.json", old), ("term_bank_1.json", "[[1]]")],
            &[("index.json", untitled), ("term_bank_1.json", "[[1]]")],
            &[("index.json", undated), ("term_bank_1.json", "[[1]]")],
        ] {
            archive(&path, bad);
            assert!(validate(&path).is_err(), "{bad:?}");
        }
        std::fs::write(&path, "text").unwrap();
        assert!(validate(&path).is_err());
    }
}
