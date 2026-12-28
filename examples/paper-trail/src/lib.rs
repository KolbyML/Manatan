//! Offline catalog example with one title and no network permissions.
use manatan_sdk::{CatalogItem, MangaChapter, MangaPage, MangaSource, Paged, Result};

struct Library;

impl MangaSource for Library {
    fn popular(&mut self, page: u32) -> Result<Paged<CatalogItem>> {
        self.search("", page, &serde_json::Value::Null)
    }

    fn search(
        &mut self,
        query: &str,
        page: u32,
        _: &serde_json::Value,
    ) -> Result<Paged<CatalogItem>> {
        let mut entries = Vec::new();
        if page == 1 && "paper trail".contains(&query.to_lowercase()) {
            entries.push(CatalogItem {
                key: "paper-trail".into(),
                title: "Paper Trail".into(),
                ..Default::default()
            });
        }
        Ok(Paged::new(entries, false))
    }

    fn details(&mut self, item: CatalogItem) -> Result<CatalogItem> {
        Ok(item)
    }

    fn chapters(&mut self, _: CatalogItem) -> Result<Vec<MangaChapter>> {
        Ok(Vec::new())
    }

    fn pages(&mut self, _: CatalogItem, _: MangaChapter) -> Result<Vec<MangaPage>> {
        Ok(Vec::new())
    }
}

manatan_sdk::export_extension!(manatan_sdk::Extension::new().manga("paper-trail", Library));
