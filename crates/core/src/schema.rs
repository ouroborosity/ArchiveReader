/// Sync state key storing the catalog pack SQLite schema version.
pub const SYNC_KEY_SCHEMA_VERSION: &str = "schema_version";

/// Core relational tables for a v3 catalog pack database (`catalog-<id>.db`).
pub const CATALOG_PACK_TABLES_SQL: &str = "
CREATE TABLE IF NOT EXISTS series (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  sort_name TEXT NOT NULL,
  ia_collection TEXT,
  description TEXT,
  cover_identifier TEXT,
  issue_count INTEGER NOT NULL DEFAULT 0,
  first_year INTEGER,
  last_year INTEGER,
  cadence TEXT NOT NULL DEFAULT 'auto',
  timeline_mode TEXT NOT NULL DEFAULT 'auto',
  wiki_title TEXT,
  wiki_summary TEXT,
  wiki_url TEXT,
  wiki_thumbnail TEXT,
  wiki_wikidata_id TEXT,
  wiki_facts_json TEXT,
  wiki_status TEXT NOT NULL DEFAULT 'pending',
  wiki_fetched_at INTEGER,
  content_type TEXT,
  categories TEXT,
  tags TEXT,
  country TEXT,
  language TEXT,
  publisher TEXT,
  total_downloads INTEGER NOT NULL DEFAULT 0,
  open_issue_count INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS series_categories (
  series_id TEXT NOT NULL,
  category TEXT NOT NULL,
  PRIMARY KEY (series_id, category),
  FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS series_tags (
  series_id TEXT NOT NULL,
  tag TEXT NOT NULL,
  PRIMARY KEY (series_id, tag),
  FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS issues (
  identifier TEXT PRIMARY KEY,
  series_id TEXT NOT NULL,
  title TEXT NOT NULL,
  raw_date TEXT,
  pub_year INTEGER,
  pub_month INTEGER,
  pub_month_end INTEGER,
  pub_day INTEGER,
  volume INTEGER,
  issue_number INTEGER,
  issue_number_end INTEGER,
  is_special INTEGER NOT NULL DEFAULT 0,
  special_label TEXT,
  downloads INTEGER NOT NULL DEFAULT 0,
  access_restricted INTEGER NOT NULL DEFAULT 0,
  collections_json TEXT NOT NULL DEFAULT '[]',
  user_override INTEGER NOT NULL DEFAULT 0,
  tags TEXT,
  description TEXT,
  created_at INTEGER NOT NULL,
  FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS sync_state (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
";

/// FTS5 external-content virtual tables for exported v3 catalog packs.
pub const CATALOG_PACK_FTS_SQL: &str = "
CREATE VIRTUAL TABLE IF NOT EXISTS series_fts USING fts5(
  name,
  categories,
  tags,
  description,
  publisher,
  content='series',
  content_rowid='rowid',
  tokenize='unicode61'
);

CREATE VIRTUAL TABLE IF NOT EXISTS issues_fts USING fts5(
  title,
  tags,
  description,
  content='issues',
  content_rowid='rowid',
  tokenize='unicode61'
);
";

/// Secondary indexes for fast browse, sort, and facet queries in v3 catalog packs.
pub const CATALOG_PACK_INDEXES_SQL: &str = "
CREATE INDEX IF NOT EXISTS idx_series_downloads ON series(total_downloads DESC, issue_count DESC) WHERE issue_count > 0;
CREATE INDEX IF NOT EXISTS idx_series_sort_name ON series(sort_name ASC) WHERE issue_count > 0;
CREATE INDEX IF NOT EXISTS idx_series_issue_count ON series(issue_count DESC, sort_name ASC) WHERE issue_count > 0;
CREATE INDEX IF NOT EXISTS idx_series_first_year ON series(first_year ASC, sort_name ASC) WHERE issue_count > 0;
CREATE INDEX IF NOT EXISTS idx_series_open_downloads ON series(total_downloads DESC, issue_count DESC) WHERE open_issue_count > 0;
CREATE INDEX IF NOT EXISTS idx_series_categories_cat ON series_categories(category, series_id);
CREATE INDEX IF NOT EXISTS idx_series_tags_tag ON series_tags(tag, series_id);
CREATE INDEX IF NOT EXISTS idx_issues_date ON issues(series_id, pub_year, pub_month);
";

/// Split a comma-separated category/tag column into deduplicated, trimmed values.
/// When `lowercase` is true, entries are lowercased for normalized tag matching.
pub fn split_csv_terms(raw: Option<&str>, lowercase: bool) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val = if lowercase {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        };
        if !out.contains(&val) {
            out.push(val);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_deduplicates_csv_terms() {
        assert_eq!(
            split_csv_terms(Some(" Computers, Gaming , computers, , Retro "), true),
            vec!["computers", "gaming", "retro"]
        );
        assert_eq!(
            split_csv_terms(Some("Computers & Tech, General, Computers & Tech"), false),
            vec!["Computers & Tech", "General"]
        );
        assert!(split_csv_terms(None, true).is_empty());
        assert!(split_csv_terms(Some("  ,  "), false).is_empty());
    }
}
