//! Built-in content contracts. Release manifests select an ID, never a policy.
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    Manga,
    Video,
    Novel,
    Flashcards,
    Audio,
    Dictionary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    Media,
    Flashcards,
    Audio,
    Dictionary,
    Deck,
}

#[derive(Clone, Copy)]
pub struct Content {
    pub id: &'static str,
    pub label: &'static str,
    pub handler: Handler,
}

impl Kind {
    pub const fn content(self) -> Content {
        use Handler::*;
        let (id, label, handler) = match self {
            Self::Manga => ("manga", "Manga", Media),
            Self::Video => ("video", "Video", Media),
            Self::Novel => ("novel", "Novels", Media),
            Self::Flashcards => ("flashcards", "Flashcard extensions", Flashcards),
            Self::Audio => ("audio", "Word audio", Audio),
            Self::Dictionary => ("dictionary", "Dictionaries", Dictionary),
        };
        Content { id, label, handler }
    }

    pub fn parse(id: &str) -> Result<Self> {
        Self::from_str(id, false).map_err(|_| {
            anyhow::anyhow!("Unsupported project type {id:?}. Run cargo manatan store types")
        })
    }

    pub fn from_manifest(m: &Value) -> Result<Self> {
        if m["kind"] == "dictionary" {
            return Ok(Self::Dictionary);
        }
        let kind = match m["schemaVersion"].as_u64() {
            Some(2) => Self::parse(
                m["contentType"]
                    .as_str()
                    .context("Missing media contentType")?,
            )?,
            Some(1) => Self::Flashcards,
            _ => anyhow::bail!("Unsupported extension manifest schemaVersion"),
        };
        ensure!(
            kind.content().is_media() == (m["schemaVersion"] == 2),
            "Project type does not match manifest schemaVersion"
        );
        Ok(kind)
    }
}

impl Content {
    pub const fn is_media(self) -> bool {
        matches!(self.handler, Handler::Media)
    }
    pub const fn suffix(self) -> &'static str {
        match self.handler {
            Handler::Media => "manatanext",
            Handler::Flashcards => "manatancards",
            Handler::Audio => "manatanaudio",
            Handler::Dictionary => "zip",
            Handler::Deck => "apkg",
        }
    }
    pub const fn limit_mib(self) -> u64 {
        match self.handler {
            Handler::Media => 64,
            Handler::Flashcards => 32,
            Handler::Audio => 8191,
            // The app imports uploads of up to 1 GiB including their framing.
            Handler::Dictionary => 1023,
            Handler::Deck => 100,
        }
    }
    pub const fn sdk(self) -> Option<&'static str> {
        match self.handler {
            Handler::Media => Some("manatan-sdk"),
            Handler::Flashcards => Some("manatan-flashcards-sdk"),
            Handler::Audio => Some("manatan-audio-sdk"),
            Handler::Dictionary | Handler::Deck => None,
        }
    }
    pub const fn release_file(self) -> Option<&'static str> {
        match self.handler {
            Handler::Deck => None,
            _ => Some(crate::wire::FILE),
        }
    }
    pub const fn legacy_release_file(self) -> Option<&'static str> {
        match self.handler {
            Handler::Media | Handler::Flashcards | Handler::Dictionary => Some("manatan.json"),
            Handler::Audio => Some("audio.json"),
            Handler::Deck => None,
        }
    }
    fn export(self) -> Value {
        let (handler, preview, approval, updates) = match self.handler {
            Handler::Media => ("media", "screenshots", "publisher", "versionCode"),
            Handler::Flashcards => ("flashcards", "card", "permissions", "version"),
            Handler::Audio => ("audio", "clips", "replacePack", "version"),
            Handler::Dictionary => ("dictionary", "card", "addDictionary", "version"),
            Handler::Deck => ("deck", "samples", "mergeCollection", "revision"),
        };
        json!({"id":self.id,"label":self.label,"handler":handler,"sdk":self.sdk(),
            "extension":self.suffix(),"maxMiB":self.limit_mib(),"releaseFile":self.release_file(),
            "hosting":if self.handler==Handler::Deck {"central"}else{"repository"},
            "preview":preview,"approval":approval,"updates":updates})
    }
}

fn all() -> impl Iterator<Item = Content> {
    Kind::value_variants()
        .iter()
        .map(|k| k.content())
        .chain([Content {
            id: "deck",
            label: "Decks",
            handler: Handler::Deck,
        }])
}

pub fn describe(machine: bool) -> Result<()> {
    if machine {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"schema":1,"types":all().map(Content::export).collect::<Vec<_>>() })
            )?
        );
    } else {
        println!(
            "{:<14} {:<24} {:<21} SDK / hosting",
            "TYPE", "STORE CATEGORY", "FILE"
        );
        for c in all() {
            println!(
                "{:<14} {:<24} {:<21} {}",
                c.id,
                c.label,
                format!(".{}", c.suffix()),
                c.sdk().unwrap_or(match c.handler {
                    Handler::Dictionary => "Existing dictionary file",
                    _ => "Manatan shared decks",
                })
            );
        }
        println!(
            "\nUse cargo manatan new NAME --kind TYPE to start a project.\nShare decks at https://manatan.com/srs/shared-decks"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sdk_ids_round_trip_and_decks_stay_central() {
        let mut seen = std::collections::HashSet::new();
        for c in all() {
            assert!(seen.insert(c.id));
            if c.handler == Handler::Deck {
                assert!(Kind::parse(c.id).is_err());
                assert!(c.release_file().is_none());
            } else {
                assert_eq!(Kind::parse(c.id).unwrap().content().id, c.id);
                assert!(c.release_file().is_some());
                assert_eq!(c.sdk().is_none(), c.handler == Handler::Dictionary);
            }
        }
    }
    #[test]
    fn rejects_cross_format_dispatch() {
        for id in ["audio", "flashcards", "dictionary", "deck", "unknown"] {
            assert!(Kind::from_manifest(&json!({"schemaVersion":2,"contentType":id})).is_err());
        }
    }
}
