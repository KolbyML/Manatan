use anyhow::{Result, ensure};
use flate2::{Compression, write::GzEncoder};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

pub const FILE: &str = "store.mns";
const LIMIT: usize = 1024 * 1024;

// Match the limits of the device reader before creating a release or draft.
fn validate(value: &serde_json::Value, depth: usize, left: &mut usize) -> Result<()> {
    use serde_json::Value;
    ensure!(depth <= 32 && *left > 0, "Store metadata is too complex");
    *left -= 1;
    match value {
        Value::Number(n) => ensure!(
            n.as_i64().is_some_and(|i| i >= 0),
            "Store numbers must be non-negative signed 64-bit integers"
        ),
        Value::Object(map) => {
            for child in map.values() {
                ensure!(*left > 0, "Store metadata is too complex");
                *left -= 1;
                validate(child, depth + 1, left)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                validate(child, depth + 1, left)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn publish(out: &Path, release: &serde_json::Value) -> Result<PathBuf> {
    validate(release, 0, &mut 50_000)?;
    let bytes = rmp_serde::to_vec_named(release)?;
    ensure!(bytes.len() <= LIMIT, "Store metadata exceeds 1 MiB");
    let mut encoder = GzEncoder::new(b"MNS1".to_vec(), Compression::fast());
    encoder.write_all(&bytes)?;
    let frame = encoder.finish()?;
    ensure!(frame.len() <= LIMIT, "Compressed store exceeds 1 MiB");
    let file = out.join(FILE);
    super::write(&file, &frame)?;
    Ok(file)
}

pub fn read(file: &Path) -> Result<serde_json::Value> {
    use anyhow::Context;
    use std::io::Read;
    ensure!(
        file.metadata()?.len() <= LIMIT as u64,
        "Store exceeds limit"
    );
    let bytes = std::fs::read(file)?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(
        bytes
            .strip_prefix(b"MNS1")
            .context("Unsupported store format")?,
    )
    .take(LIMIT as u64 + 1)
    .read_to_end(&mut raw)?;
    ensure!(raw.len() <= LIMIT, "Inflated store exceeds limit");
    let data = rmp_serde::from_slice(&raw)?;
    validate(&data, 0, &mut 50_000)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::Read;

    #[test]
    fn preserves_large_audio_sizes_and_optional_fields() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data = json!({"schema":1,"kind":"audio","size":5u64<<30,"future":[true,null,"日本語"]});
        let file = publish(dir.path(), &data)?;
        let bytes = std::fs::read(file)?;
        assert_eq!(&bytes[..4], b"MNS1");
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(&bytes[4..]).read_to_end(&mut raw)?;
        assert_eq!(rmp_serde::from_slice::<Value>(&raw)?, data);
        Ok(())
    }
    #[test]
    fn rejects_metadata_the_app_cannot_read() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for bad in [
            json!(-1),
            json!(0.5),
            json!(u64::MAX),
            json!("x".repeat(LIMIT)),
            json!(vec![0; 50000]),
        ] {
            assert!(publish(dir.path(), &bad).is_err());
        }
        assert!(!dir.path().join(FILE).exists());
        Ok(())
    }
}
