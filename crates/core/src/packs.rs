use serde::{Deserialize, Serialize};

pub const SYNC_KEY_PACK_ID: &str = "pack_id";
pub const SYNC_KEY_PACK_LABEL: &str = "pack_label";
pub const SYNC_KEY_PACK_DESCRIPTION: &str = "pack_description";
pub const SYNC_KEY_PACK_DEFAULT_INSTALLED: &str = "pack_default_installed";
pub const SYNC_KEY_PACK_CATEGORIES_JSON: &str = "pack_categories_json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackMeta {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub default_installed: bool,
    #[serde(default)]
    pub categories: Vec<String>,
}

/// Returns `true` if `id` is a valid pack slug:
/// 1–49 chars, starting with ASCII lowercase alphanumeric (`a-z`, `0-9`),
/// followed by ASCII lowercase alphanumeric, `_`, or `-`, and not `"staging"`.
pub fn is_valid_pack_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 49 || id == "staging" {
        return false;
    }
    let bytes = id.as_bytes();
    if !matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

pub fn validate_pack_id(id: &str) -> Result<&str, String> {
    if is_valid_pack_id(id) {
        Ok(id)
    } else {
        Err(format!(
            "Invalid pack id '{id}': must be 1-49 chars matching ^[a-z0-9][a-z0-9_-]{{0,48}}$ and must not be 'staging'"
        ))
    }
}

pub fn catalog_db_filename(pack_id: &str) -> Result<String, String> {
    validate_pack_id(pack_id)?;
    Ok(format!("catalog-{pack_id}.db"))
}

/// Extracts a validated pack ID from a filename matching `catalog-<id>.db`.
/// Automatically ignores `catalog.db`, `catalog-staging.db`, `*.tmp`, `*.bak`,
/// and invalid slugs.
pub fn parse_pack_id_from_filename(filename: &str) -> Option<&str> {
    let rest = filename.strip_prefix("catalog-")?;
    let id = rest.strip_suffix(".db")?;
    if is_valid_pack_id(id) {
        Some(id)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pack_ids() {
        let max_len = "a".repeat(49);
        for valid in [
            "magazines",
            "pulps",
            "game-manuals",
            "rpg_sourcebooks",
            "a",
            "0pack",
            max_len.as_str(),
        ] {
            assert!(is_valid_pack_id(valid), "expected valid: {valid}");
            assert_eq!(validate_pack_id(valid).unwrap(), valid);
        }

        let too_long = "a".repeat(50);
        for invalid in [
            "",
            "staging",
            "-bad",
            "_bad",
            "Bad",
            "../etc",
            "a/b",
            "foo.bar",
            too_long.as_str(),
        ] {
            assert!(!is_valid_pack_id(invalid), "expected invalid: {invalid}");
            assert!(validate_pack_id(invalid).is_err());
        }
    }

    #[test]
    fn builds_and_parses_catalog_db_filenames() {
        assert_eq!(
            catalog_db_filename("magazines").unwrap(),
            "catalog-magazines.db"
        );
        assert_eq!(
            catalog_db_filename("game-manuals").unwrap(),
            "catalog-game-manuals.db"
        );
        assert!(catalog_db_filename("staging").is_err());
        assert!(catalog_db_filename("../evil").is_err());

        assert_eq!(
            parse_pack_id_from_filename("catalog-magazines.db"),
            Some("magazines")
        );
        assert_eq!(
            parse_pack_id_from_filename("catalog-game-manuals.db"),
            Some("game-manuals")
        );

        for ignored in [
            "catalog.db",
            "catalog-staging.db",
            "catalog-magazines.db.tmp",
            "catalog-magazines.db.bak",
            "catalog-.db",
            "catalog-BAD.db",
        ] {
            assert_eq!(
                parse_pack_id_from_filename(ignored),
                None,
                "expected None for {ignored}"
            );
        }
    }

    #[test]
    fn pack_meta_round_trips_json_camel_case() {
        let meta = PackMeta {
            id: "magazines".into(),
            label: "Magazines".into(),
            description: "General magazines".into(),
            default_installed: true,
            categories: vec!["Computing".into(), "Science".into()],
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert!(json.contains("\"defaultInstalled\":true"));
        let decoded: PackMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, meta);
    }
}
