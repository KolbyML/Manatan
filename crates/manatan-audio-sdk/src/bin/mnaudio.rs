use anyhow::{Context, Result, bail};
use manatan_audio_sdk::{AudioPack, Recording, convert_sqlite, upgrade_v1, write_pack};
use std::{env, fs, io::Write, path::Path};

fn open(path: &str) -> Result<AudioPack> {
    AudioPack::open(Path::new(path))?.context("Expected a Manatan audio pack")
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        ["build", manifest, out] => {
            let path = Path::new(manifest).canonicalize()?;
            let entries: Vec<Recording> = serde_json::from_reader(fs::File::open(&path)?)?;
            let count = write_pack(
                path.parent().context("Missing manifest directory")?,
                &entries,
                Path::new(out),
            )?;
            println!("Packed {count} clips");
        }
        ["convert", db, out] => println!(
            "Packed {} clips",
            convert_sqlite(Path::new(db), Path::new(out))?
        ),
        ["upgrade", input, out] => println!(
            "Upgraded {} clips",
            upgrade_v1(Path::new(input), Path::new(out))?
        ),
        ["inspect", input] | ["validate", input] => {
            let pack = open(input)?;
            if args[0] == "validate" {
                pack.validate()?;
                println!("Validation passed");
            }
            println!(
                "{} v{} ({} clips) {:?}",
                pack.id(),
                pack.version(),
                pack.clip_count(),
                pack.indexed_sources()?
            );
        }
        ["lookup", input, term, rest @ ..] if rest.len() <= 1 => {
            let pack = open(input)?;
            let reading = rest.first().copied().unwrap_or("");
            println!(
                "{}",
                serde_json::json!({"default":pack.lookup(term,reading)?,"recordings":pack.indexed_clips(term,reading)?})
            );
        }
        ["extract", input, id, out] => {
            let bytes = open(input)?.clip(id.parse()?)?.context("Unknown clip")?;
            fs::File::create_new(out)?.write_all(&bytes)?;
        }
        _ => bail!(
            "Usage: mnaudio build MANIFEST.json OUT | convert DB OUT | upgrade V1 OUT | inspect PACK | validate PACK | lookup PACK TERM [READING] | extract PACK ID OUT.webm"
        ),
    }
    Ok(())
}
