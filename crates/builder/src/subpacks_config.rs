use archive_core::packs::validate_pack_id;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const DEFAULT_SUBPACKS_TOML: &str = include_str!("../subpacks.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct SubpackConfig {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub default_installed: bool,
    #[serde(default)]
    pub min_issues: Option<i64>,
    #[serde(default)]
    pub catch_all: bool,
    /// Allowed `series.content_type` values (empty = any non-newspaper type).
    #[serde(default)]
    pub source_types: Vec<String>,
    /// Series matches if any of its categories equals one of these (case-insensitive).
    /// When empty and not `catch_all`, all series matching `source_types` are included.
    #[serde(default)]
    pub match_categories: Vec<String>,
    /// Explicit series IDs to force-include (still respects `min_issues`).
    #[serde(default)]
    pub include_series: Vec<String>,
    /// Explicit series IDs to exclude.
    #[serde(default)]
    pub exclude_series: Vec<String>,
    /// Categories advertised in `catalog-manifest.json` and `sync_state`.
    #[serde(default)]
    pub categories: Vec<String>,
}

impl SubpackConfig {
    pub fn effective_min_issues(&self, default_min: i64) -> i64 {
        self.min_issues.unwrap_or(default_min).max(1)
    }

    pub fn effective_categories(&self) -> Vec<String> {
        if self.categories.is_empty() {
            vec!["General".to_string()]
        } else {
            self.categories.clone()
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubpacksConfig {
    #[serde(default = "default_min_issues")]
    pub default_min_issues: i64,
    pub subpacks: Vec<SubpackConfig>,
}

fn default_min_issues() -> i64 {
    5
}

pub fn parse_series_categories(raw: Option<&str>) -> Vec<String> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    if text.starts_with('[') {
        if let Ok(arr) = serde_json::from_str::<Vec<String>>(text) {
            return arr
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    text.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn is_excluded_content_type(content_type: &str) -> bool {
    content_type.eq_ignore_ascii_case("newspapers") || content_type.eq_ignore_ascii_case("books")
}

/// Returns true for unresolvable catch-all / generic parser bucket IDs that
/// should never be exported as standalone magazines.
pub fn is_junk_bucket_series_id(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    matches!(
        trimmed,
        "uncategorized"
            | "issue"
            | "volume"
            | "vol"
            | "number"
            | "no"
            | "part"
            | "untitled"
            | "misc"
            | "comics"
            | "magazine"
            | "magazines"
            | "newsletter"
            | "newsletters"
            | "zine"
            | "zines"
            | "catalog"
            | "catalogs"
    )
}

pub struct SeriesMatchRow<'a> {
    pub id: &'a str,
    pub content_type: &'a str,
    pub issue_count: i64,
    pub categories: &'a [String],
}

impl SubpacksConfig {
    pub fn load_default() -> Result<Self, String> {
        Self::parse_toml(DEFAULT_SUBPACKS_TOML)
    }

    #[allow(dead_code)]
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        Self::parse_toml(&content)
    }

    pub fn parse_toml(raw: &str) -> Result<Self, String> {
        let cfg: SubpacksConfig =
            toml::from_str(raw).map_err(|e| format!("Failed to parse subpacks.toml: {e}"))?;
        let mut seen = HashSet::new();
        for sp in &cfg.subpacks {
            validate_pack_id(&sp.id)?;
            if !seen.insert(sp.id.clone()) {
                return Err(format!("Duplicate subpack id '{}' in subpacks.toml", sp.id));
            }
        }
        Ok(cfg)
    }

    pub fn subpack_by_id(&self, id: &str) -> Option<&SubpackConfig> {
        self.subpacks.iter().find(|p| p.id == id)
    }

    /// Returns true if a non-catch-all subpack matches the given series row.
    pub fn matches_non_catch_all(&self, sp: &SubpackConfig, row: &SeriesMatchRow<'_>) -> bool {
        if sp.catch_all
            || is_excluded_content_type(row.content_type)
            || is_junk_bucket_series_id(row.id)
        {
            return false;
        }
        let min_issues = sp.effective_min_issues(self.default_min_issues);
        if row.issue_count < min_issues {
            return false;
        }
        if sp.exclude_series.iter().any(|id| id == row.id) {
            return false;
        }
        if sp.include_series.iter().any(|id| id == row.id) {
            return true;
        }
        if !sp.source_types.is_empty()
            && !sp
                .source_types
                .iter()
                .any(|t| t.eq_ignore_ascii_case(row.content_type))
        {
            return false;
        }
        if sp.match_categories.is_empty() {
            return true;
        }
        row.categories.iter().any(|cat| {
            sp.match_categories
                .iter()
                .any(|mc| mc.eq_ignore_ascii_case(cat))
        })
    }

    /// Returns all subpack IDs that a series lands in during export (excluding
    /// staged-only content types like newspapers/books and junk parser buckets).
    pub fn matching_subpack_ids(&self, row: &SeriesMatchRow<'_>) -> Vec<String> {
        if is_excluded_content_type(row.content_type)
            || is_junk_bucket_series_id(row.id)
            || row.issue_count <= 0
        {
            return Vec::new();
        }
        let mut matched: Vec<String> = Vec::new();
        for sp in &self.subpacks {
            if self.matches_non_catch_all(sp, row) {
                matched.push(sp.id.clone());
            }
        }
        if matched.is_empty() {
            for sp in &self.subpacks {
                if sp.catch_all
                    && row.issue_count >= sp.effective_min_issues(self.default_min_issues)
                {
                    matched.push(sp.id.clone());
                }
            }
        }
        matched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_default_subpacks_toml_with_min_5_and_uncategorized() {
        let cfg = SubpacksConfig::load_default().unwrap();
        assert_eq!(cfg.default_min_issues, 5);
        assert!(cfg.subpack_by_id("computers").unwrap().default_installed);
        assert!(cfg.subpack_by_id("gaming").is_some());
        assert!(cfg.subpack_by_id("scientific").is_some());
        assert!(cfg.subpack_by_id("lifestyle").is_some());
        let uncat = cfg.subpack_by_id("uncategorized").unwrap();
        assert!(uncat.catch_all);
        assert!(!uncat.default_installed);
        assert_eq!(uncat.effective_min_issues(cfg.default_min_issues), 5);
    }

    #[test]
    fn series_can_match_multiple_subpacks_and_respects_min_issues() {
        let cfg = SubpacksConfig::load_default().unwrap();
        let cats = vec!["Computing & User Groups".to_string()];
        let row = SeriesMatchRow {
            id: "apple-user-group",
            content_type: "newsletters",
            issue_count: 12,
            categories: &cats,
        };
        let matched: Vec<&str> = cfg
            .subpacks
            .iter()
            .filter(|sp| cfg.matches_non_catch_all(sp, &row))
            .map(|sp| sp.id.as_str())
            .collect();
        assert!(matched.contains(&"computers"));
        assert!(matched.contains(&"newsletters"));

        let small_row = SeriesMatchRow {
            id: "tiny-zine",
            content_type: "zines",
            issue_count: 4,
            categories: &cats,
        };
        assert!(!cfg
            .subpacks
            .iter()
            .any(|sp| cfg.matches_non_catch_all(sp, &small_row)));
    }

    #[test]
    fn parses_comma_and_json_categories() {
        assert_eq!(
            parse_series_categories(Some("Video Games, Computers & Tech")),
            vec!["Video Games", "Computers & Tech"]
        );
        assert_eq!(
            parse_series_categories(Some("[\"Science & Nature\",\"General\"]")),
            vec!["Science & Nature", "General"]
        );
        assert!(parse_series_categories(None).is_empty());
    }

    #[test]
    fn validates_subpacks_against_packs_config_and_checks_duplicate_keywords() {
        let packs_cfg = crate::packs_config::PacksConfig::load_default().unwrap();
        let subpacks_cfg = SubpacksConfig::load_default().unwrap();

        let all_pack_categories: HashSet<String> = packs_cfg
            .packs
            .iter()
            .flat_map(|p| p.categories.iter().map(|c| c.to_lowercase()))
            .collect();

        for sp in &subpacks_cfg.subpacks {
            let advertised: HashSet<String> =
                sp.categories.iter().map(|c| c.to_lowercase()).collect();
            for mc in &sp.match_categories {
                let mc_low = mc.to_lowercase();
                assert!(
                    all_pack_categories.contains(&mc_low),
                    "subpack '{}' references unknown match_category '{}' not present in packs.toml",
                    sp.id,
                    mc
                );
                assert!(
                    advertised.contains(&mc_low),
                    "subpack '{}' match_category '{}' is missing from advertised categories",
                    sp.id,
                    mc
                );
            }
        }

        for pack in &packs_cfg.packs {
            for (cat, kws) in &pack.category_rules {
                let mut seen = HashSet::new();
                for kw in kws {
                    let norm = kw.trim().to_lowercase();
                    assert!(
                        seen.insert(norm.clone()),
                        "duplicate keyword '{}' in pack '{}' category '{}'",
                        kw,
                        pack.id,
                        cat
                    );
                }
            }
        }
    }
}
