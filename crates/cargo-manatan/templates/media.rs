use manatan_sdk::{CatalogItem, Paged, Result, KINDSource, TYPES};

struct Catalog;

impl KINDSource for Catalog {
    fn popular(&mut self, page: u32) -> Result<Paged<CatalogItem>> {
        self.search("", page, &serde_json::Value::Null)
    }

    fn search(&mut self, query: &str, page: u32, _: &serde_json::Value) -> Result<Paged<CatalogItem>> {
        let mut entries = Vec::new();
        if page == 1 && "First story".to_lowercase().contains(&query.to_lowercase()) {
            entries.push(CatalogItem {
                key: "first-story".into(),
                title: "First story".into(),
                ..Default::default()
            });
        }
        Ok(Paged::new(entries, false))
    }

    fn details(&mut self, item: CatalogItem) -> Result<CatalogItem> {
        Ok(item)
    }

    METHODS
}

manatan_sdk::export_extension!(manatan_sdk::Extension::new().REGISTER("SOURCE_ID", Catalog));
