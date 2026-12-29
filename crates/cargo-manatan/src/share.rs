use super::{
    package::{Artifact, Project},
    write,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::process::Command;

const GALLERY: &str = "https://manatan.com/srs/extensions";

/// The link to paste into the app. Each store lives on its publisher's account.
pub fn repository_link(repo: &str) -> String {
    format!("https://github.com/{repo}")
}

/// Opening line of generated release notes. The app hides notes starting with it.
pub fn instructions(repo: &str) -> String {
    format!(
        "To install, open More → Stores → Add in Manatan and paste {}",
        repository_link(repo)
    )
}

pub fn validate(project: &Project, repo: Option<&str>, gallery: bool, dry: bool) -> Result<()> {
    ensure!(
        dry || repo.is_some() || gallery,
        "Choose --github OWNER/REPO or --gallery. Use --dry-run to preview locally"
    );
    ensure!(
        !gallery || project.content.handler == crate::Handler::Flashcards,
        "The gallery accepts Flashcards packages. Use --github OWNER/REPO for other projects"
    );
    if let Some(repo) = repo {
        validate_repo(repo)?;
    }
    Ok(())
}

pub fn create_repo(repo: &str) -> Result<()> {
    validate_repo(repo)?;
    let status = Command::new("gh")
        .args(["repo", "create", repo, "--public", "--add-readme"])
        .status()
        .context("Install GitHub CLI and run gh auth login")?;
    ensure!(
        status.success(),
        "Could not create {repo}. Check gh auth status and the repository name."
    );
    Ok(())
}

pub fn validate_repo(repo: &str) -> Result<()> {
    ensure!(
        repo.split('/').count() == 2
            && repo.split('/').all(
                |p| p.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            ),
        "Expected --github OWNER/REPO"
    );
    Ok(())
}

pub fn prepare(p: &Project, a: Artifact, repo: &str) -> Result<Vec<std::path::PathBuf>> {
    let mut files = Vec::new();
    let version = semver::Version::parse(&p.version)?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Use a stable version for GitHub updates"
    );
    let tag = format!("{}-v{}", p.id, p.version);
    let url = format!("https://github.com/{repo}/releases/download/{tag}");
    let size = a.path.metadata()?.len();
    ensure!(
        size <= p.content.limit_mib() * 1024 * 1024,
        "Shared extensions must fit within {} MiB",
        p.content.limit_mib()
    );
    let mut release = json!({
        "schema":1, "kind":p.content.id,
        "filename":a.path.file_name().and_then(|n|n.to_str()).context("Invalid package filename")?,
        "id":p.id,"name":p.manifest["name"],"version":p.version,
        "publisherId":p.manifest["publisher"]["id"], "publisherPublicKey":p.manifest["publisher"]["publicKey"],
        "versionCode":p.manifest["versionCode"], "sha256":a.digest, "size":size
    });

    super::store::attach(&mut release, &a.path, &p.out, &p.manifest, &mut files)?;
    let metadata = p.out.join(
        p.content
            .legacy_release_file()
            .context("Missing release filename")?,
    );
    write(&metadata, &serde_json::to_vec_pretty(&release)?)?;
    files.extend([metadata, a.path.clone(), a.checksum]);

    if p.content.is_media() {
        let m = &p.manifest;
        let entry = json!([{
            "schemaVersion":2,
            "pkgName":format!("manatan:{}",p.id),
            "name":m["name"],
            "versionName":p.version,
            "versionCode":m["versionCode"],
            "extensionType":"manatan2",
            "contentType":m["contentType"],
            "sources":m["sources"],
            "packageUrl":format!("{url}/{}",a.path.file_name().unwrap().to_string_lossy()),
            "sha256":a.digest,
            "publisher":{"id":m["publisher"]["id"],"publicKey":m["publisher"]["publicKey"]}
        }]);
        let index = p.out.join("index.json");
        write(&index, &serde_json::to_vec_pretty(&entry)?)?;
        files.push(index);
        release["catalog"] = entry;
    }
    files.push(crate::wire::publish(&p.out, &release)?);
    Ok(files)
}

/// Publish the website for a finished standalone release.
pub fn storefront(repo: &str, tag: &str, notes: &str, files: &[std::path::PathBuf]) {
    let result = (|| {
        let config = std::path::Path::new("manatan.json");
        if config.is_file() {
            let config: serde_json::Value = serde_json::from_slice(&std::fs::read(config)?)?;
            if config["site"] == false {
                return Ok(None);
            }
        }
        let file = files
            .iter()
            .find(|f| f.ends_with(crate::wire::FILE))
            .context("Missing project metadata")?;
        let mut meta = crate::wire::read(file)?;
        if meta["name"].is_null() {
            meta["name"] = json!(crate::site::repository_title(repo));
        }
        let dir = file.parent().context("Missing release directory")?.into();
        crate::pages::standalone(repo, crate::site::Project { meta, dir }, tag, notes).map(Some)
    })();
    match result {
        Ok(Some(url)) => {
            println!("      Share {url}\n            A new site can take a few minutes to appear.");
        }
        Ok(None) => {}
        Err(error) => crate::pages::report(repo, &error),
    }
}

pub fn publish(
    p: &Project,
    a: Artifact,
    repo: Option<String>,
    gallery: bool,
    dry: bool,
) -> Result<Vec<std::path::PathBuf>> {
    let mut files = Vec::new();
    if let Some(repo) = repo {
        let version = semver::Version::parse(&p.version)?;
        let tag = format!("{}-v{}", p.id, p.version);
        let digest = a.digest.clone();
        files = prepare(p, a, &repo)?;
        let install = repository_link(&repo);
        println!("   Install {install}");
        println!("    Release {repo} • {tag}");
        for file in &files {
            println!("            {}", file.display());
        }
        if !dry {
            let previous = Command::new("gh")
                .args([
                    "release",
                    "list",
                    "--repo",
                    &repo,
                    "--exclude-drafts",
                    "--exclude-pre-releases",
                    "--limit",
                    "100",
                    "--json",
                    "tagName",
                ])
                .output()
                .context("Install GitHub CLI and run gh auth login")?;
            ensure!(
                previous.status.success(),
                "Cannot inspect releases for {repo}"
            );
            for item in serde_json::from_slice::<Vec<serde_json::Value>>(&previous.stdout)? {
                let prior = item["tagName"]
                    .as_str()
                    .and_then(|t| t.strip_prefix(&format!("{}-v", p.id)))
                    .context("Use a dedicated GitHub repository for each project")?;
                ensure!(
                    version > semver::Version::parse(prior)?,
                    "Bump manifest.json version above {prior}"
                );
            }
            let notes = format!("{}\n\nSHA-256: {digest}", instructions(&repo));
            let status = Command::new("gh")
                .args([
                    "release",
                    "create",
                    &tag,
                    "--repo",
                    &repo,
                    "--title",
                    &format!("{} {}", p.manifest["name"].as_str().unwrap(), p.version),
                    "--notes",
                    &notes,
                    "--latest=true",
                ])
                .args(&files)
                .status()
                .context("Install GitHub CLI and run gh auth login")?;
            ensure!(
                status.success(),
                "GitHub release failed. Check gh auth status, repository access and whether {tag} already exists"
            );
            storefront(&repo, &tag, &notes, &files);
        }
    } else if gallery || p.content.handler == crate::Handler::Flashcards {
        println!(
            "    Gallery {GALLERY}\n            Sign in, choose Publish and select {}. Review the listing there.",
            a.path.display()
        );
        if !dry {
            open::that(GALLERY)?;
        }
    } else {
        println!(
            "      Share the archive directly or use --github OWNER/REPO to include a repository index."
        );
    }
    if dry {
        println!("    Dry run complete. Nothing was uploaded.");
    }
    Ok(files)
}
