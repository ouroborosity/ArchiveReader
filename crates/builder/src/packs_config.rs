use archive_core::packs::{validate_pack_id, PackMeta};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const DEFAULT_PACKS_TOML: &str = include_str!("../packs.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct SourcesConfig {
    pub collections: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PackConfig {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub default_installed: bool,
    #[serde(default = "default_true")]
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

impl PackConfig {
    pub fn to_pack_meta(&self) -> PackMeta {
        PackMeta {
            id: self.id.clone(),
            label: self.label.clone(),
            description: self.description.clone(),
            default_installed: self.default_installed,
            categories: self.categories.clone(),
        }
    }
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

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        Self::parse_toml(&content)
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
            vec!["magazines", "pulps", "comics", "zines", "newsletters", "catalogs"]
        );

        let magazines = cfg.pack_by_id("magazines").unwrap();
        assert!(magazines.default_installed);
        assert!(magazines.categories.contains(&"General".to_string()));

        let newspapers = cfg.pack_by_id("newspapers").unwrap();
        assert!(!newspapers.export);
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
