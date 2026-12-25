use archive_core::packs::validate_pack_id;
use serde::Deserialize;
use std::collections::HashMap;

const DEFAULT_PACKS_TOML: &str = include_str!("../packs.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct SourcesConfig {
    pub collections: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PackConfig {
    pub id: String,
    #[allow(dead_code)]
    pub label: String,
    #[allow(dead_code)]
    pub description: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub default_installed: bool,
    #[serde(default = "default_true")]
    #[cfg_attr(not(test), allow(dead_code))]
    pub export: bool,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub title_keywords: Vec<String>,
    #[serde(default)]
    pub weak_title_keywords: Vec<String>,
    #[serde(default)]
    pub exclude_keywords: Vec<String>,
    #[serde(default)]
    pub exclude_collections: Vec<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub category_rules: HashMap<String, Vec<String>>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct PacksConfig {
    pub sources: SourcesConfig,
    pub packs: Vec<PackConfig>,
}

impl PacksConfig {
    pub fn load_default() -> Result<Self, String> {
        Self::parse_toml(DEFAULT_PACKS_TOML)
    }

    pub fn parse_toml(raw: &str) -> Result<Self, String> {
        let cfg: PacksConfig =
            toml::from_str(raw).map_err(|e| format!("Failed to parse packs.toml: {e}"))?;
        for pack in &cfg.packs {
            validate_pack_id(&pack.id)?;
        }
        Ok(cfg)
    }

    pub fn pack_by_id(&self, id: &str) -> Option<&PackConfig> {
        self.packs.iter().find(|p| p.id == id)
    }

    #[cfg(test)]
    pub fn exported_packs(&self) -> Vec<&PackConfig> {
        self.packs.iter().filter(|p| p.export).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_default_packs_toml_with_six_exported_and_newspapers_staged_only() {
        let cfg = PacksConfig::load_default().unwrap();
        assert!(!cfg.sources.collections.is_empty());

        let exported: Vec<&str> = cfg
            .exported_packs()
            .into_iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(
            exported,
            vec![
                "magazines",
                "pulps",
                "comics",
                "manga",
                "zines",
                "newsletters",
                "catalogs"
            ]
        );

        let magazines = cfg.pack_by_id("magazines").unwrap();
        assert!(magazines.default_installed);
        assert!(magazines.categories.contains(&"General".to_string()));

        let newspapers = cfg.pack_by_id("newspapers").unwrap();
        assert!(!newspapers.export);
        let books = cfg.pack_by_id("books").unwrap();
        assert!(!books.export);
    }

    #[test]
    fn rejects_invalid_pack_id_in_toml() {
        let bad = r#"
[sources]
collections = ["magazine_rack"]

[[packs]]
id = "staging"
label = "Bad"
description = "Reserved"
"#;
        assert!(PacksConfig::parse_toml(bad).is_err());
    }
}
