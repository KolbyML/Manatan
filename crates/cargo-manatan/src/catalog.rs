//! Publish immutable project assets first, then switch the store's latest pointer.
use crate::{Kind, audio, package::Project, pages, share, site, wire, write};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const CONFIG: &str = "manatan-store.json";

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path).with_context(
        || format!("Cannot read {}", path.display()),
    )?)?)
}
fn save(value: &Value) -> Result<()> {
    write(
        Path::new("./manatan-store.json"),
        &serde_json::to_vec_pretty(value)?,
    )
}
fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Missing {key}"))
}
/// Read the optional community link. Apps open it for people browsing the store,
/// so it can only lead to a Discord invite.
fn discord(cfg: &Value) -> Result<Option<&str>> {
    let Some(value) = cfg.get("discord").filter(|v| !v.is_null() && *v != "") else {
        return Ok(None);
    };
    let link = value.as_str().filter(|link| {
        ["https://discord.gg/", "https://discord.com/invite/"]
            .iter()
            .find_map(|prefix| link.strip_prefix(prefix))
            .is_some_and(|code| {
                (2..=100).contains(&code.len())
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })
    });
    Ok(Some(link.context(
        "Set discord in manatan-store.json to an invite link such as https://discord.gg/CODE",
    )?))
}
/// Forward one external catalog, without granting it native package privileges.
pub fn forward(path: &Path, out: &Path) -> Result<()> {
    let cfg = read(path)?;
    let name = field(&cfg, "name")?;
    let media = field(&cfg, "media")?;
    let key = field(&cfg, "signingKey")?;
    let target = field(&cfg, "forward")?;
    let site = field(&cfg, "site")?;
    let invite = discord(&cfg)?.context("Missing discord invite")?;
    ensure!(
        name.len() <= 100 && matches!(media, "manga" | "video"),
        "Invalid name or media"
    );
    ensure!(
        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a SHA-256 signing key fingerprint"
    );
    let home = url::Url::parse(site)?;
    ensure!(
        site.len() <= 300
            && home.scheme() == "https"
            && home.username().is_empty()
            && home.password().is_none()
            && site.ends_with('/')
            && home.query().is_none()
            && home.fragment().is_none(),
        "Expected an HTTPS storefront URL ending in /"
    );
    let index = url::Url::parse(target)?;
    ensure!(
        target.len() <= 1024
            && index.scheme() == "https"
            && index.host_str() == Some("raw.githubusercontent.com")
            && index.port().is_none()
            && index.username().is_empty()
            && index.password().is_none()
            && index.query().is_none()
            && index.fragment().is_none()
            && index.path_segments().is_some_and(|p| p.count() >= 4)
            && (index.path().ends_with("/index.pb") || index.path().ends_with("/index.json")),
        "Expected a direct GitHub raw index.pb or index.json URL"
    );
    ensure!(
        !out.join(wire::FILE).try_exists()?,
        "Output already contains store.mns"
    );
    fs::create_dir_all(out)?;
    let frame = json!({"schema":3,"media":media,"name":name,"signingKey":key,"forward":index.as_str(),"site":site,"discord":invite});
    println!(
        "    Forwarding store {}",
        wire::publish(out, &frame)?.display()
    );
    Ok(())
}

fn valid_id(id: &str) -> bool {
    id.len() <= 192
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
pub fn init(github: Option<String>, name: Option<String>) -> Result<()> {
    ensure!(
        !Path::new(CONFIG).try_exists()?,
        "Store already initialized"
    );
    if let Some(repo) = &github {
        share::validate_repo(repo)?;
    }
    let name = name.unwrap_or_else(|| {
        env::current_dir()
            .ok()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "My store".into())
    });
    save(&json!({"name":name,"description":"","github":github,"projects":[]}))?;
    println!("Created {CONFIG}. Next: cargo manatan store add ./PROJECT");
    Ok(())
}
pub fn add(path: PathBuf, id: Option<String>) -> Result<()> {
    let mut cfg = read(Path::new(CONFIG)).context("Run cargo manatan store init first")?;
    let dir = path.canonicalize()?;
    let audio =
        dir.join("manatan.json").is_file() && read(&dir.join("manatan.json"))?["kind"] == "audio";
    let mut entry = json!({"path":path});
    if audio {
        ensure!(dir.join("clips.json").is_file(), "Missing clips.json");
        entry["id"] = json!(id.unwrap_or_else(|| {
            dir.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }));
        entry["version"] = json!("1.0.0");
        entry["kind"] = json!("audio");
    } else {
        ensure!(id.is_none(), "Extension IDs come from manifest.json");
        let m = read(&dir.join("manifest.json"))?;
        entry["id"] = m["id"].clone();
        entry["kind"] = json!(Kind::from_manifest(&m)?.content().id);
    }
    let id = field(&entry, "id")?;
    ensure!(
        valid_id(id),
        "Use a stable alphanumeric project ID with dots, dashes or underscores"
    );
    let projects = cfg["projects"].as_array_mut().context("Missing projects")?;
    ensure!(
        !projects.iter().any(|p| p["id"] == id
            || p["path"]
                .as_str()
                .and_then(|p| Path::new(p).canonicalize().ok())
                .as_ref()
                == Some(&dir)),
        "Project already registered"
    );
    println!("Adding {id} ({})", field(&entry, "kind")?);
    projects.push(entry);
    save(&cfg)
}

fn gh(repo: &str, action: &str) -> Command {
    let mut c = Command::new("gh");
    c.args(["release", action, "--repo", repo]);
    c
}
fn query(cmd: &mut Command) -> Result<Value> {
    let out = cmd
        .output()
        .context("Install GitHub CLI and sign in with gh auth login")?;
    ensure!(
        out.status.success(),
        "GitHub failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}
fn latest(repo: &str) -> Result<Option<String>> {
    let releases = query(gh(repo, "list").args([
        "--exclude-drafts",
        "--exclude-pre-releases",
        "--limit",
        "100",
        "--json",
        "tagName,isLatest",
    ]))?;
    let rows = releases.as_array().context("Invalid release response")?;
    if rows.is_empty() {
        return Ok(None);
    }
    let tag = field(
        rows.iter()
            .find(|v| v["isLatest"] == true)
            .context("Could not determine latest store release")?,
        "tagName",
    )?;
    ensure!(
        tag.starts_with("store-") && valid_id(tag),
        "Use an empty repository or an existing multi-project store"
    );
    Ok(Some(tag.into()))
}

fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}
struct Release {
    tag: String,
    files: Vec<PathBuf>,
    summary: Value,
    page: site::Project,
}

/// The website uses full project details. Read unchanged projects from their
/// immutable releases and keep a verified copy for the next publish.
fn published(repo: &str, summary: &Value, cache: &Path) -> Result<site::Project> {
    let tag = format!("{}-v{}", field(summary, "id")?, field(summary, "version")?);
    ensure!(valid_id(&tag), "Invalid project tag");
    let dir = cache.join(&tag);
    let file = dir.join(wire::FILE);
    let verified = || -> Result<bool> {
        Ok(file.is_file() && summary["metadataHash"] == json!(digest(&file)?))
    };
    if !verified()? {
        fs::create_dir_all(cache)?;
        let temp = tempfile::tempdir_in(cache)?;
        ensure!(
            gh(repo, "download")
                .arg(&tag)
                .args(["--pattern", wire::FILE, "--pattern", "store-*", "--dir"])
                .arg(temp.path())
                .status()?
                .success(),
            "Cannot read {tag}"
        );
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::rename(temp.keep(), &dir)?;
        ensure!(verified()?, "Published details changed for {tag}");
    }
    let mut meta = wire::read(&file)?;
    restore_date(&mut meta, summary);
    Ok(site::Project { meta, dir })
}
fn restore_date(meta: &mut Value, summary: &Value) {
    if let Some(time) = summary["store"].get("published") {
        meta["store"]["published"] = time.clone();
    }
}

fn prepare(
    entry: &Value,
    repo: &str,
    version: &str,
    locked: bool,
    resume: bool,
    part_mib: u64,
) -> Result<Release> {
    let id = field(entry, "id")?;
    let tag = format!("{id}-v{version}");
    let mut files = if entry["kind"] == "audio" {
        let stage = Path::new("target/manatan/store").join(&tag);
        fs::create_dir_all(&stage)?;
        let pack = stage.join("audio.manatanaudio");
        if !resume || !pack.exists() {
            let temp = tempfile::tempdir_in(&stage)?;
            let output = temp.path().join("audio.manatanaudio");
            audio::run(audio::Audio::Build {
                manifest: "clips.json".into(),
                output: output.clone(),
            })?;
            fs::rename(output, &pack)?;
        }
        audio::execute(
            audio::Audio::Publish {
                pack,
                github: repo.into(),
                version: version.into(),
                part_mib,
                dry_run: true,
                resume: false,
            },
            Some(&stage),
        )?
    } else {
        let mut p = Project::load()?;
        ensure!(
            p.id == id && p.content.id == entry["kind"] && p.version == version,
            "Project identity changed"
        );
        p.compile(false, locked)?;
        let artifact = p.package()?;
        share::prepare(&p, artifact, repo)?
    };
    files.retain(|p| p.extension().is_none_or(|e| e != "json"));
    let meta = files
        .iter()
        .find(|p| p.ends_with(wire::FILE))
        .context("Missing project metadata")?;
    let mut summary = wire::read(meta)?;
    if entry["kind"] == "audio" {
        summary["id"] = json!(id);
        summary["name"] = entry.get("name").cloned().unwrap_or_else(|| json!(id));
        ensure!(
            field(&summary, "name")?.len() <= 200,
            "Audio title too long"
        );
    }
    // A rebuild changes the artifact timestamp. Keep it in the catalog only
    // so a resumed upload has identical immutable project metadata.
    let published = summary["store"]
        .as_object_mut()
        .and_then(|m| m.remove("published"));
    wire::publish(meta.parent().unwrap(), &summary)?;
    if let Some(time) = published {
        summary["store"]["published"] = time;
    }
    summary["metadataHash"] = json!(digest(meta)?);
    let page = site::Project {
        meta: summary.clone(),
        dir: env::current_dir()?.join(meta.parent().unwrap()),
    };
    summary.as_object_mut().unwrap().remove("parts");
    if let Some(listing) = summary["store"].as_object_mut() {
        listing.retain(|k, _| {
            matches!(
                k.as_str(),
                "icon" | "title" | "subtitle" | "language" | "published"
            )
        });
    }
    Ok(Release {
        tag,
        files: files
            .into_iter()
            .map(|p| env::current_dir().unwrap().join(p))
            .collect(),
        summary,
        page,
    })
}

fn upload(repo: &str, release: &Release, resume: bool) -> Result<()> {
    let tag = &release.tag;
    let marker = format!(
        "Manatan project {tag} • {}",
        field(&release.summary, "metadataHash")?
    );
    let inspect = || {
        gh(repo, "view")
            .arg(tag)
            .args(["--json", "isDraft,body,assets"])
            .output()
    };
    let prior = if resume { Some(inspect()?) } else { None };
    let mut assets = Vec::new();
    if let Some(out) = prior.filter(|o| o.status.success()) {
        let v: Value = serde_json::from_slice(&out.stdout)?;
        ensure!(
            v["body"].as_str().is_some_and(|s| s.trim() == marker),
            "Release belongs to a different build"
        );
        assets = v["assets"]
            .as_array()
            .context("Missing release assets")?
            .clone();
        if v["isDraft"] != true {
            ensure!(
                assets.iter().any(|a| a["name"] == wire::FILE
                    && a["digest"]
                        == format!(
                            "sha256:{}",
                            release.summary["metadataHash"].as_str().unwrap()
                        )),
                "Published project differs. Bump its version"
            );
            return Ok(());
        }
    } else {
        ensure!(
            gh(repo, "create")
                .arg(tag)
                .args([
                    "--draft",
                    "--prerelease",
                    "--title",
                    tag,
                    "--notes",
                    &marker
                ])
                .status()?
                .success(),
            "Could not create {tag}. Retry an interrupted publish with --resume"
        );
    }
    for file in &release.files {
        let name = file.file_name().unwrap().to_string_lossy();
        if let Some(asset) = assets.iter().find(|a| a["name"] == name.as_ref()) {
            ensure!(
                asset["digest"] == format!("sha256:{}", digest(file)?),
                "Draft differs from {name}. Inspect {tag} before retrying"
            );
            continue;
        }
        ensure!(
            gh(repo, "upload").arg(tag).arg(file).status()?.success(),
            "Upload interrupted. Repeat with --resume"
        );
    }
    let uploaded = query(
        gh(repo, "view")
            .arg(tag)
            .args(["--json", "isDraft,body,assets"]),
    )?;
    let actual = uploaded["assets"].as_array().context("Missing assets")?;
    ensure!(
        uploaded["isDraft"] == true && actual.len() == release.files.len(),
        "Unexpected assets in {tag}"
    );
    for file in &release.files {
        let name = file.file_name().unwrap().to_string_lossy();
        let hash = format!("sha256:{}", digest(file)?);
        ensure!(
            actual.iter().any(|a| a["name"] == name.as_ref()
                && a["digest"] == hash
                && a["state"] == "uploaded"),
            "Asset verification failed for {name}. Check the draft"
        );
    }
    ensure!(
        gh(repo, "edit")
            .arg(tag)
            .args(["--draft=false", "--prerelease", "--latest=false"])
            .status()?
            .success(),
        "Could not finish {tag}. Repeat with --resume"
    );
    Ok(())
}

pub fn publish(
    selected: Option<PathBuf>,
    locked: bool,
    dry: bool,
    resume: bool,
    part_mib: u64,
) -> Result<()> {
    let root = env::current_dir()?;
    let cfg = read(Path::new(CONFIG))?;
    let repo = cfg["github"]
        .as_str()
        .or(dry.then_some("example/preview"))
        .context("Set github in manatan-store.json")?;
    share::validate_repo(repo)?;
    let name = field(&cfg, "name")?;
    let description = cfg["description"].as_str().unwrap_or("");
    ensure!(
        name.len() <= 100 && description.len() <= 1024,
        "Shorten the store name or description"
    );
    let discord = discord(&cfg)?;
    let additional = site::additional_stores(&cfg)?;
    let out = root.join("target/manatan/catalog");
    fs::create_dir_all(&out)?;
    let previous = if dry { None } else { latest(repo)? };
    let mut projects = Vec::<Value>::new();
    let (mut old_site, mut old_description) = (String::new(), String::new());
    if let Some(tag) = &previous {
        let tmp = tempfile::tempdir_in(&out)?;
        ensure!(
            gh(repo, "download")
                .arg(tag)
                .args(["--pattern", wire::FILE, "--dir"])
                .arg(tmp.path())
                .status()?
                .success(),
            "Cannot read published catalog"
        );
        let existing = wire::read(&tmp.path().join(wire::FILE))?;
        ensure!(
            existing["schema"] == 2 && existing.get("required").is_none_or(|r| r == &json!([])),
            "Unsupported store version"
        );
        old_site = existing["site"].as_str().unwrap_or("").into();
        old_description = existing["description"].as_str().unwrap_or("").into();
        projects = existing["projects"]
            .as_array()
            .context("Missing project list")?
            .clone();
    }
    let mut changes = Vec::new();
    let mut paths = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    let mut matched = false;
    for entry in cfg["projects"].as_array().context("Missing projects")? {
        let dir = Path::new(field(entry, "path")?);
        let id = field(entry, "id")?;
        ensure!(
            valid_id(id) && seen.insert(id),
            "Invalid or duplicate project ID {id}"
        );
        if let Some(sel) = &selected
            && sel != Path::new(id)
            && sel != dir
            && (sel.canonicalize().is_err() || sel.canonicalize().ok() != dir.canonicalize().ok())
        {
            continue;
        }
        ensure!(selected.is_none() || !matched, "Ambiguous project selector");
        ensure!(
            paths.insert(dir.canonicalize()?),
            "Each project must have a distinct directory"
        );
        matched = true;
        let audio = entry["kind"] == "audio";
        let m = if audio {
            entry.clone()
        } else {
            read(&dir.join("manifest.json"))?
        };
        if !audio {
            ensure!(
                m["id"] == id && Kind::from_manifest(&m)?.content().id == entry["kind"],
                "Project identity changed for {id}"
            );
        }
        let version = field(&m, "version")?;
        let v = semver::Version::parse(version)?;
        ensure!(
            v.pre.is_empty() && v.build.is_empty(),
            "Use a stable version"
        );
        let old = projects.iter().position(|p| p["id"] == id);
        if let Some(i) = old {
            let before = &projects[i];
            ensure!(
                before["kind"] == entry["kind"],
                "Project type changed for {id}"
            );
            let prior = semver::Version::parse(field(before, "version")?)?;
            ensure!(v >= prior, "Cannot downgrade {id}");
            if v == prior {
                println!(" Unchanged {id} v{v}");
                continue;
            }
            if before["catalog"].is_array() {
                ensure!(
                    m["versionCode"].as_u64() > before["versionCode"].as_u64(),
                    "Increase versionCode for {id}"
                );
            }
        }
        println!(" Preparing {id} v{version}");
        env::set_current_dir(dir)?;
        let prepared = prepare(entry, repo, version, locked, resume, part_mib);
        env::set_current_dir(&root)?;
        let release = prepared.with_context(|| format!("Building {id}"))?;
        if let Some(i) = old {
            projects[i] = release.summary.clone()
        } else {
            projects.push(release.summary.clone())
        }
        changes.push(release);
    }
    ensure!(
        matched && projects.len() <= 1000,
        "Select a registered project or add one with cargo manatan store add (maximum 1000)"
    );
    let mut catalog = json!({"schema":2,"name":name,"description":description,"projects":projects});
    if let Some(link) = discord {
        catalog["discord"] = json!(link);
    }
    let mut branding = Vec::new();
    let icon = Path::new("store/icon.png");
    if icon.try_exists()? {
        ensure!(
            fs::symlink_metadata("store")?.is_dir(),
            "Store artwork directory must not be a symlink"
        );
        catalog["icon"] = crate::store::asset(icon, &out, "icon", &mut branding)?;
    }
    println!(
        " Catalog {} projects, {} changed",
        projects.len(),
        changes.len()
    );
    let website = cfg["site"] != false;
    if !dry {
        for release in &changes {
            println!(" Uploading {}", release.tag);
            upload(repo, release, resume)?;
        }
        ensure!(
            latest(repo)? == previous,
            "Catalog changed during upload. Reconcile before resuming"
        );
    }
    let mut pages_list = Vec::new();
    let mut address = None;
    if website {
        // Release assets are public before the site links to them. The catalog
        // goes last so the app never sees a storefront that failed to publish.
        let deployed = (|| -> Result<String> {
            for summary in &projects {
                let page = match changes
                    .iter()
                    .position(|r| r.summary["id"] == summary["id"])
                {
                    Some(i) => site::Project {
                        meta: changes[i].page.meta.clone(),
                        dir: changes[i].page.dir.clone(),
                    },
                    None => published(repo, summary, &out.join("pages"))?,
                };
                pages_list.push(page);
            }
            let site = site::Site {
                repo,
                name,
                description,
                discord,
                additional: &additional,
                icon: icon.is_file().then(|| icon.into()),
                projects: &pages_list,
                standalone: false,
                local: dry,
            };
            if dry {
                let dir = out.join("site");
                clean(&dir)?;
                site.build(&dir, &pages::address(repo))?;
                println!("    Website {}", dir.join("index.html").display());
                return Ok(pages::address(repo));
            }
            println!(" Publishing storefront");
            pages::deploy(repo, &|dir, url| site.build(dir, url))
        })();
        match deployed {
            Ok(url) => {
                catalog["site"] = json!(url);
                address = Some(url);
            }
            Err(error) if dry => return Err(error),
            Err(error) => {
                pages::report(repo, &error);
                // A temporary failure leaves the previous deployment online.
                if !old_site.is_empty() {
                    catalog["site"] = json!(old_site);
                }
            }
        }
    }
    let file = wire::publish(&out, &catalog)?;
    let tag = format!("store-{}", &digest(&file)?[..24]);
    println!("      Index {}", file.display());
    if dry {
        return Ok(());
    }
    let link = share::repository_link(repo);
    if previous.as_ref() != Some(&tag) {
        let notes = match &address {
            Some(url) => format!("[Open the storefront]({url})"),
            None => share::instructions(repo),
        };
        ensure!(
            gh(repo, "create")
                .arg(tag)
                .args(["--latest=true", "--title", name, "--notes", &notes])
                .args(branding)
                .arg(file)
                .status()?
                .success(),
            "Could not publish catalog. Repeat with --resume"
        );
    }
    let Some(url) = address else {
        println!(" Share {link}");
        return Ok(());
    };
    let profile = pages::Profile {
        repo,
        url: &url,
        name,
        description,
        previous_url: &old_site,
        previous_description: &old_description,
        projects: &pages_list,
        standalone: false,
    };
    match profile.apply() {
        Ok(tips) => tips.iter().for_each(|tip| println!("  Note {tip}")),
        Err(error) => eprintln!("  Note Could not update the repository details • {error:#}"),
    }
    println!(" Share {url}\n       A new site can take a few minutes to appear.");
    Ok(())
}

/// Generated folders are rebuilt from scratch so removed projects disappear.
pub fn clean(dir: &Path) -> Result<()> {
    if dir.try_exists()? {
        fs::remove_dir_all(dir)?;
    }
    Ok(fs::create_dir_all(dir)?)
}

/// Render the whole storefront from local listings without compiling.
pub fn preview(out: &Path) -> Result<()> {
    let cfg = read(Path::new(CONFIG))?;
    let repo = cfg["github"].as_str().unwrap_or("example/preview");
    share::validate_repo(repo)?;
    let stage = tempfile::tempdir()?;
    let mut projects = Vec::new();
    for (i, entry) in cfg["projects"]
        .as_array()
        .context("Missing projects")?
        .iter()
        .enumerate()
    {
        let id = field(entry, "id")?;
        ensure!(valid_id(id), "Invalid project ID {id}");
        let dir = stage.path().join(i.to_string());
        fs::create_dir(&dir)?;
        let root = Path::new(field(entry, "path")?);
        let mut meta = crate::store::describe(root, &dir, field(entry, "kind")?)
            .with_context(|| format!("Reading {id}"))?;
        meta["id"] = json!(id);
        if entry["kind"] == "audio" {
            meta["name"] = entry.get("name").cloned().unwrap_or_else(|| json!(id));
            meta["version"] = entry["version"].clone();
        }
        projects.push(site::Project { meta, dir });
    }
    let icon = Path::new("store/icon.png");
    site::Site {
        repo,
        name: field(&cfg, "name")?,
        description: cfg["description"].as_str().unwrap_or(""),
        discord: discord(&cfg)?,
        additional: &site::additional_stores(&cfg)?,
        icon: icon.is_file().then(|| icon.into()),
        projects: &projects,
        standalone: false,
        local: true,
    }
    .build(out, &pages::address(repo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarding_writes_metadata_only_and_refuses_chains() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("forward.json");
        let out = root.path().join("site");
        let mut value = json!({"name":"Books","media":"manga","site":"https://example.org/library/",
            "discord":"https://discord.gg/willow","signingKey":"a".repeat(64),
            "forward":"https://raw.githubusercontent.com/example/books/repo/index.pb"});
        for (field, bad) in [
            (
                "forward",
                "https://raw.githubusercontent.com/example/books/repo/store.mns",
            ),
            ("forward", "https://example.org/index.json"),
            ("signingKey", "bad"),
            ("media", "audio"),
            ("discord", "https://example.org/"),
        ] {
            let mut invalid = value.clone();
            invalid[field] = json!(bad);
            fs::write(&file, invalid.to_string())?;
            assert!(forward(&file, &out).is_err());
        }
        fs::write(&file, value.to_string())?;
        forward(&file, &out)?;
        value["schema"] = json!(3);
        assert_eq!(wire::read(&out.join(wire::FILE))?, value);
        assert!(forward(&file, &out).is_err());
        Ok(())
    }

    #[test]
    fn discord_accepts_only_invites() {
        for link in [
            "https://discord.gg/willow-club",
            "https://discord.com/invite/Ab3dE",
        ] {
            assert_eq!(discord(&json!({"discord":link})).unwrap(), Some(link));
        }
        for unset in [json!({}), json!({"discord":null}), json!({"discord":""})] {
            assert_eq!(discord(&unset).unwrap(), None);
        }
        for bad in [
            json!("http://discord.gg/willow"),
            json!("https://discord.gg/"),
            json!("https://discord.gg/a/../b"),
            json!("https://discord.gg.example.org/willow"),
            json!("willow"),
            json!(7),
        ] {
            assert!(discord(&json!({"discord":bad})).is_err());
        }
    }
}
