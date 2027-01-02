use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Subcommand)]
pub enum Store {
    /// Create a store workspace in this directory.
    Init {
        #[arg(long)]
        github: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Register a local project. Audio uses a stable ID independent of its pack UUID.
    Add {
        path: PathBuf,
        #[arg(long)]
        id: Option<String>,
    },
    /// Build and publish a catalog. Use --project PATH to update one member.
    Publish {
        #[arg(long, conflicts_with = "resume")]
        dry_run: bool,
        #[arg(long)]
        resume: bool,
        #[arg(long,default_value_t=1024,value_parser=clap::value_parser!(u64).range(1..=1900))]
        part_mib: u64,
    },
    /// Write a forwarding store from a JSON descriptor, without copying packages.
    Forward {
        descriptor: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// List supported types, package limits and distribution channels.
    Types {
        #[arg(long)]
        json: bool,
    },
    /// Render the website for a store or project without compiling or publishing.
    Preview {
        /// Write the HTML without launching a browser.
        #[arg(long)]
        no_open: bool,
    },
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "{} must be a regular file up to {limit} bytes",
        path.display()
    );
    Ok(fs::read(path)?)
}

pub(crate) fn asset(
    path: &Path,
    out: &Path,
    role: &str,
    files: &mut Vec<PathBuf>,
) -> Result<Value> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let sound = role.starts_with("sample");
    let bytes = read(path, if sound { 4_194_304 } else { 2_097_152 })?;
    let valid = match ext {
        "png" if !sound => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" if !sound => bytes.starts_with(&[255, 216, 255]),
        "webp" if !sound => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "webm" if sound => bytes.starts_with(&[26, 69, 223, 163]),
        "mp3" if sound => {
            bytes.starts_with(b"ID3")
                || (bytes.first() == Some(&255) && bytes.get(1).is_some_and(|v| v & 224 == 224))
        }
        _ => false,
    };
    ensure!(
        valid,
        "Check the file type and contents of {}",
        path.display()
    );
    let hash = hex::encode(Sha256::digest(&bytes));
    let name = format!("store-{role}-{}.{ext}", &hash[..16]);
    let dest = out.join(&name);
    super::write(&dest, &bytes)?;
    files.push(dest);
    Ok(json!({"file":name,"size":bytes.len(),"sha256":hash}))
}

fn listing(
    root: &Path,
    out: &Path,
    kind: &str,
    manifest: &Value,
    files: &mut Vec<PathBuf>,
) -> Result<Value> {
    let mut data = json!({});
    if let Some(description) = manifest["description"].as_str().filter(|v| v.len() <= 4096) {
        data["description"] = json!(description);
    }
    if !manifest["license"].is_null() {
        let license = manifest["license"].as_str().unwrap_or("").trim();
        ensure!(
            !license.is_empty() && license.len() <= 300,
            "Use up to 300 bytes of text for license, or leave it out"
        );
        data["license"] = json!(license);
    }
    if !root.try_exists()? {
        return Ok(data);
    }
    ensure!(
        fs::symlink_metadata(root)?.is_dir(),
        "store must be a directory, not a symlink"
    );
    let config = root.join("listing.json");
    if config.try_exists()? {
        let raw: Value = serde_json::from_slice(&read(&config, 16384)?)?;
        let fields = raw
            .as_object()
            .context("store/listing.json must be an object")?;
        for (key, value) in fields {
            ensure!(
                matches!(
                    key.as_str(),
                    "title"
                        | "subtitle"
                        | "language"
                        | "voice"
                        | "quality"
                        | "front"
                        | "back"
                        | "notes"
                ),
                "Unknown store field {key}"
            );
            let text = value.as_str().context("Use text for store fields")?.trim();
            ensure!(
                !text.is_empty() && text.len() <= if key == "notes" { 4096 } else { 300 },
                "Check store field {key}"
            );
            data[key] = json!(text);
        }
        ensure!(
            data["front"].is_null() == data["back"].is_null(),
            "Include both front and back for a sample card"
        );
    }
    let desc = root.join("description.md");
    if desc.try_exists()? {
        data["description"] = json!(String::from_utf8(read(&desc, 4096)?)?.trim());
    }
    for role in ["icon", "banner"] {
        let path = root.join(format!("{role}.png"));
        if path.try_exists()? {
            data[role] = asset(&path, out, role, files)?;
        }
    }
    for (dir, role, limit) in [("screenshots", "screen", 6), ("previews", "sample", 3)] {
        let folder = root.join(dir);
        if !folder.try_exists()? {
            continue;
        }
        ensure!(
            fs::symlink_metadata(&folder)?.is_dir(),
            "Use a regular {dir} directory"
        );
        let mut entries = fs::read_dir(folder)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.retain(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'));
        entries.sort();
        ensure!(
            entries.len() <= limit,
            "Use at most {limit} files in store/{dir}"
        );
        ensure!(
            role != "sample"
                || crate::Kind::parse(kind)?.content().handler == crate::Handler::Audio
                || entries.is_empty(),
            "Sound previews require an audio project"
        );
        let mut items = Vec::new();
        for (i, path) in entries.iter().enumerate() {
            items.push(asset(path, out, &format!("{role}{i}"), files)?);
        }
        if !items.is_empty() {
            data[dir] = json!(items);
        }
    }
    Ok(data)
}

pub fn attach(
    release: &mut Value,
    artifact: &Path,
    out: &Path,
    manifest: &Value,
    files: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut data = listing(
        Path::new("store"),
        out,
        release["kind"].as_str().unwrap_or("audio"),
        manifest,
        files,
    )?;
    // Use the artifact time so an interrupted upload reproduces its manifest.
    if let Ok(time) = artifact
        .metadata()?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
    {
        data["published"] = json!(time.as_secs());
    }
    release["store"] = data;
    Ok(())
}

pub fn run(action: Store) -> Result<()> {
    let no_open = match action {
        Store::Publish { .. } => unreachable!(),
        Store::Forward { descriptor, out } => return crate::catalog::forward(&descriptor, &out),
        Store::Init { github, name } => return crate::catalog::init(github, name),
        Store::Add { path, id } => return crate::catalog::add(path, id),
        Store::Types { json } => return crate::registry::describe(json),
        Store::Preview { no_open } => no_open,
    };
    let root = Path::new("target/manatan/preview");
    crate::catalog::clean(root)?;
    if Path::new("manatan-store.json").is_file() {
        crate::catalog::preview(root)?;
    } else {
        let config = json_file(Path::new("manatan.json"))?;
        let manifest = json_file(Path::new("manifest.json"))?;
        let kind = config["kind"]
            .as_str()
            .or(manifest["kind"].as_str())
            .or(manifest["contentType"].as_str())
            .unwrap_or("flashcards")
            .to_lowercase();
        let stage = tempfile::tempdir()?;
        let repo = config["github"].as_str().unwrap_or("example/preview");
        let mut meta = describe(Path::new("."), stage.path(), &kind)?;
        if meta["name"].is_null() {
            let dir = std::env::current_dir()?;
            meta["name"] = json!(crate::site::repository_title(
                &dir.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        let projects = [crate::site::Project {
            meta,
            dir: stage.path().into(),
        }];
        crate::site::Site {
            repo,
            name: projects[0].title(),
            description: "",
            discord: None,
            additional: &[],
            icon: None,
            projects: &projects,
            standalone: true,
            local: true,
        }
        .build(root, &crate::pages::address(repo))?;
    }
    let file = root.join("index.html").canonicalize()?;
    println!("   Preview {}", file.display());
    if !no_open {
        open::that(file)?;
    }
    Ok(())
}

fn json_file(path: &Path) -> Result<Value> {
    if path.try_exists()? {
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    } else {
        Ok(json!({}))
    }
}

/// The archive names itself, so the store shows the title people see after
/// installing. Its description is used unless the publisher wrote one.
pub fn name_dictionary(manifest: &mut Value, root: &Path) -> Result<()> {
    let file = manifest["file"].as_str().unwrap_or("dictionary.zip");
    let index = crate::dictionary::details(&root.join(file))?;
    manifest["name"] = json!(index["title"].as_str().unwrap_or_default().trim());
    if manifest["description"].is_null()
        && let Some(text) = index["description"].as_str().map(str::trim)
        && !text.is_empty()
    {
        manifest["description"] = json!(text);
    }
    Ok(())
}

/// Build unpublished project details from local files for a preview.
pub fn describe(root: &Path, out: &Path, kind: &str) -> Result<Value> {
    let mut manifest = json_file(&root.join("manifest.json"))?;
    if crate::Kind::parse(kind)? == crate::Kind::Dictionary {
        name_dictionary(&mut manifest, root)?;
    }
    ensure!(
        crate::Kind::parse(kind)?.content().handler == crate::Handler::Audio
            || manifest["name"].is_string(),
        "Run from a Manatan project"
    );
    let store = listing(&root.join("store"), out, kind, &manifest, &mut Vec::new())?;
    Ok(
        json!({"kind":kind,"id":manifest.get("id").cloned().unwrap_or_else(||json!("audio")),
        "name":manifest["name"],"version":manifest["version"],
        "publisherId":manifest["publisher"]["id"],"store":store}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_files_are_numbered_and_checked_as_audio() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("store");
        fs::create_dir_all(root.join("previews"))?;
        fs::write(root.join("previews/01.webm"), [26, 69, 223, 163, 0])?;
        let mut files = Vec::new();
        let data = listing(&root, temp.path(), "audio", &json!({}), &mut files)?;
        assert!(
            data["previews"][0]["file"]
                .as_str()
                .unwrap()
                .starts_with("store-sample0-")
        );
        assert!(listing(&root, temp.path(), "manga", &json!({}), &mut files).is_err());
        Ok(())
    }

    #[test]
    fn minimal_and_enhanced_listings() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("store");
        let mut files = Vec::new();
        let make =
            |files: &mut Vec<PathBuf>| listing(&root, temp.path(), "flashcards", &json!({}), files);
        assert_eq!(make(&mut files)?, json!({}));
        fs::create_dir(&root)?;
        fs::write(root.join("listing.json"), r#"{"front":"one"}"#)?;
        assert!(make(&mut files).is_err());
        fs::write(root.join("listing.json"), r#"{"front":"one","back":"two"}"#)?;
        fs::write(root.join("icon.png"), b"not an image")?;
        assert!(make(&mut files).is_err());
        fs::write(root.join("icon.png"), b"\x89PNG\r\n\x1a\nfixture")?;
        let data = make(&mut files)?;
        assert_eq!(data["front"], "one");
        assert_eq!(files.len(), 1);
        assert!(files[0].is_file());
        Ok(())
    }
}
