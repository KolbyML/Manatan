use super::{Kind, signing_key, valid_name};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn create(
    name: &str,
    kind: Kind,
    publisher: Option<String>,
    author: Option<String>,
) -> Result<()> {
    ensure!(
        valid_name(name),
        "Use 2–64 lowercase letters, digits or hyphens starting with a letter"
    );
    let root = Path::new(name);
    ensure!(
        !root.try_exists()?,
        "{name} already exists. Choose a new directory."
    );
    if matches!(kind, Kind::Audio) {
        ensure!(
            publisher.is_none() && author.is_none(),
            "Audio packs use the repository owner. Omit --publisher and --author."
        );
        fs::create_dir(root)?;
        fs::create_dir(root.join("recordings"))?;
        fs::write(
            root.join("clips.json"),
            serde_json::to_string_pretty(&json!([{
                "expression":"雪","reading":"ゆき","source":name,"file":"recordings/snow.webm"
            }]))?
                + "\n",
        )?;
        fs::write(
            root.join(".gitignore"),
            "/target/\n*.manatanaudio\n/recordings/\n.env\n",
        )?;
        fs::write(
            root.join("README.md"),
            format!(
                "# {name}\n\nAdd your own WebM recordings under `recordings/` and edit `clips.json`. Set `github` in `manatan.json` to your public `OWNER/REPO`. Publish each update with `cargo manatan publish`.\n\n```sh\ncargo manatan check\ncargo manatan publish --dry-run\n```\n"
            ),
        )?;
        println!(
            "  Created {name}/clips.json\n\n  cd {name}\n  Add recordings/snow.webm or edit clips.json, then run\n  cargo manatan check\n  Set github in manatan.json if needed, then run cargo manatan publish --dry-run"
        );
        return Ok(());
    }
    if matches!(kind, Kind::Dictionary) {
        ensure!(
            publisher.is_none() && author.is_none(),
            "Dictionaries use the repository owner. Omit --publisher and --author."
        );
        fs::create_dir(root)?;
        fs::write(
            root.join("manifest.json"),
            serde_json::to_string_pretty(&json!({
                "kind":"dictionary","id":name,"version":"1.0.0","file":"dictionary.zip"
            }))? + "\n",
        )?;
        fs::write(root.join(".gitignore"), "/target/\n/dictionary.zip\n.env\n")?;
        fs::write(
            root.join("README.md"),
            format!(
                "# {name}\n\nPut your Yomitan dictionary here as `dictionary.zip`. Its own title appears in the store. Increase `version` in `manifest.json` before each update.\n\nYou can also add `description` and `license` to `manifest.json`. Both are optional.\n\n```sh\ncargo manatan check\ncargo manatan publish --dry-run\n```\n"
            ),
        )?;
        println!(
            "  Created {name}/manifest.json\n\n  cd {name}\n  Add your Yomitan dictionary as dictionary.zip, then run\n  cargo manatan check\n  cargo manatan publish --dry-run"
        );
        return Ok(());
    }
    let flash = matches!(kind, Kind::Flashcards);
    let mut manifest: Value = serde_json::from_str(if flash {
        include_str!("../templates/flashcards.json")
    } else {
        include_str!("../templates/media.json")
    })?;
    let title = name
        .split('-')
        .filter(|s| !s.is_empty())
        .map(|part| part[..1].to_uppercase() + &part[1..])
        .collect::<Vec<_>>()
        .join(" ");
    manifest["name"] = json!(title);
    manifest["version"] = json!("0.1.0");
    manifest["wasm"] = json!(format!("{name}.wasm"));
    manifest["description"] = json!(format!("{title} for Manatan"));
    manifest["author"] = json!(author.unwrap_or_else(|| name.to_owned()));
    let (source, deps) = if flash {
        ensure!(
            publisher.is_none(),
            "Flashcards uses your gallery account. Omit --publisher."
        );
        manifest["id"] = json!(name);
        (
            include_str!("../templates/flashcards.rs").to_owned(),
            "manatan-flashcards-sdk = \"0.1.1\"",
        )
    } else {
        let id = publisher
            .context("Media packages need a stable identity. Add --publisher org.example")?;
        let key = signing_key(&id, true)?;
        let (label, types, methods) = match kind {
            Kind::Manga => (
                "Manga",
                "MangaChapter, MangaPage",
                "fn chapters(&mut self, _: CatalogItem) -> Result<Vec<MangaChapter>> { Ok(vec![]) }\n    fn pages(&mut self, _: CatalogItem, _: MangaChapter) -> Result<Vec<MangaPage>> { Ok(vec![]) }",
            ),
            Kind::Novel => (
                "Novel",
                "NovelChapter, NovelText",
                "fn chapters(&mut self, _: CatalogItem) -> Result<Vec<NovelChapter>> { Ok(vec![]) }\n    fn text(&mut self, _: CatalogItem, _: NovelChapter) -> Result<NovelText> { Ok(NovelText::default()) }",
            ),
            Kind::Video => (
                "Video",
                "VideoEpisode, VideoStream",
                "fn episodes(&mut self, _: CatalogItem) -> Result<Vec<VideoEpisode>> { Ok(vec![]) }\n    fn streams(&mut self, _: CatalogItem, _: VideoEpisode) -> Result<Vec<VideoStream>> { Ok(vec![]) }",
            ),
            _ => unreachable!(),
        };
        let kind = label.to_lowercase();
        manifest["id"] = json!(format!("{id}.{name}"));
        manifest["publisher"] =
            json!({"id":id,"publicKey":hex::encode(key.verifying_key().as_bytes())});
        manifest["contentType"] = json!(kind);
        let s = &mut manifest["sources"][0];
        s["contentType"] = json!(kind);
        s["id"] = json!(name);
        s["name"] = json!(title);
        (
            include_str!("../templates/media.rs")
                .replace("KIND", label)
                .replace("TYPES", types)
                .replace("METHODS", methods)
                .replace("REGISTER", &kind)
                .replace("SOURCE_ID", name),
            "manatan-sdk = \"2.1.1\"\nserde_json = \"1\"",
        )
    };
    fs::create_dir(root)?;
    fs::create_dir(root.join("src"))?;
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\n{deps}\n\n[workspace]\n"
        ),
    )?;
    fs::write(root.join("src/lib.rs"), source)?;
    fs::write(
        root.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    fs::write(root.join(".gitignore"), "/target/\n*.key\n.env\n")?;
    fs::write(
        root.join("README.md"),
        format!(
            "# {title}\n\nEdit `src/lib.rs` and `manifest.json`. Run `cargo manatan check`, then `cargo manatan package`. Test the archive in Manatan before running `cargo manatan publish --dry-run`.\n"
        ),
    )?;
    println!("  Created {name}\n\n  cd {name}\n  cargo manatan check\n  cargo manatan package");
    Ok(())
}
