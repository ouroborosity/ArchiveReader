use crate::classify::{
    classify_series_compiled, classify_series_detailed_compiled, CompiledPacksConfig,
    PackScoreBreakdown, SeriesClassificationInput, MAX_SERIES_TAGS,
};
use crate::packs_config::PacksConfig;
use crate::parser::parse_ia_item;
use archive_core::paths::AppPaths;
use archive_core::types::{IssueRow, ParsedIssue, RawIAItem};
use regex::Regex;
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

const DEFAULT_ALIASES_TOML: &str = include_str!("../aliases.toml");
pub const AUTO_MERGE_MIN_SCORE: i32 = 75;

static LEAD_ARTICLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:the|a|an)\s+").unwrap());
static STRAGGLER_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[vn]\d+.*|no?\d+.*|iss\d+.*|pt\d+|part-?\d+|vol-?\d+.*|book-?\d+|\d{1,4}(?:-\d{1,4})?|rev\d+|scan|ocr|uk|us|usa)$").unwrap()
});

pub struct CatalogDb {
    pub conn: Connection,
    pub paths: AppPaths,
    pub db_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct PackCandidateRow {
    pub identifier: String,
    pub downloads: i64,
    pub access_restricted: i64,
    pub collections_json: String,
    pub raw_date: Option<String>,
    pub tags: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SeriesMetadataUpdate {
    pub series_slug: String,
    pub tags: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCategoryStats {
    pub series_count: usize,
    pub issue_count: usize,
    pub general_only_series: usize,
    pub general_fallback_pct: f64,
    pub categories: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReclassifySummary {
    pub total_series: usize,
    pub total_issues: usize,
    pub packs: BTreeMap<String, PackCategoryStats>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackCountPair {
    pub series_count: usize,
    pub issue_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyAuditEntry {
    pub series_id: String,
    pub series_name: String,
    pub issue_count: usize,
    pub old_pack: String,
    pub new_pack: String,
    pub moved: bool,
    pub margin: f64,
    pub categories: Vec<String>,
    pub scores: Vec<PackScoreBreakdown>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyAuditReport {
    pub total_moved: usize,
    pub transitions: BTreeMap<String, usize>,
    pub proposed_packs: BTreeMap<String, PackCountPair>,
    pub total_matching: usize,
    pub shown: usize,
    pub entries: Vec<ClassifyAuditEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedMerge {
    pub from_id: String,
    pub to_id: String,
    pub content_type: String,
    pub score: i32,
    pub reasons: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AliasesFile {
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn to_sort_name(name: &str) -> String {
    LEAD_ARTICLE_RE.replace(name, "").trim().to_lowercase()
}

fn levenshtein_bounded(a: &str, b: &str, max_dist: usize) -> Option<usize> {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.len().abs_diff(b_chars.len()) > max_dist {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];

    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        let mut row_min = curr[0];
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
            if curr[j + 1] < row_min {
                row_min = curr[j + 1];
            }
        }
        if row_min > max_dist {
            return None;
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let dist = prev[b_chars.len()];
    if dist <= max_dist {
        Some(dist)
    } else {
        None
    }
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for row in rows {
        if row? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn ensure_v2_columns(conn: &Connection) -> rusqlite::Result<()> {
    for (table, col, col_type) in [
        ("series", "content_type", "TEXT"),
        ("series", "categories", "TEXT"),
        ("series", "tags", "TEXT"),
        ("issues", "tags", "TEXT"),
        ("issues", "description", "TEXT"),
    ] {
        if !table_has_column(conn, table, col)? {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {col_type};"))?;
        }
    }
    Ok(())
}

impl CatalogDb {
    #[cfg(test)]
    pub fn open(paths: AppPaths) -> rusqlite::Result<Self> {
        let db_path = paths.staging_db_path();
        Self::open_at(paths, db_path)
    }

    pub fn open_at(paths: AppPaths, db_path: PathBuf) -> rusqlite::Result<Self> {
        let _ = paths.ensure_dirs();
        if let Some(parent) = db_path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let conn = Connection::open(&db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 10000;
             PRAGMA foreign_keys = ON;",
        )?;
        conn.execute_batch(archive_core::schema::CATALOG_PACK_TABLES_SQL)?;
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_issues_date ON issues(series_id, pub_year, pub_month);
             CREATE INDEX IF NOT EXISTS idx_issues_downloads ON issues(downloads DESC);

             CREATE TABLE IF NOT EXISTS series_aliases (
               alias_slug TEXT PRIMARY KEY,
               target_series_id TEXT NOT NULL,
               created_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS unpacked_packs (
               identifier TEXT PRIMARY KEY,
               subfile_count INTEGER NOT NULL DEFAULT 0,
               checked_at INTEGER NOT NULL
             );",
        )?;

        ensure_v2_columns(&conn)?;

        Ok(Self {
            conn,
            paths,
            db_path,
        })
    }

    pub fn get_sync_state(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM sync_state WHERE key = ?", [key], |row| {
                row.get(0)
            })
            .optional()
    }

    pub fn set_sync_state(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO sync_state (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_root_issue_count(&self) -> rusqlite::Result<i64> {
        self.conn.query_row(
            "SELECT COUNT(DISTINCT CASE WHEN instr(identifier, '/') > 0 THEN substr(identifier, 1, instr(identifier, '/') - 1) ELSE identifier END) FROM issues",
            [],
            |r| r.get(0),
        )
    }

    pub fn get_catalog_counts(&self) -> rusqlite::Result<(i64, i64)> {
        let issue_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))?;
        let series_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM series WHERE issue_count > 0",
            [],
            |r| r.get(0),
        )?;
        Ok((issue_count, series_count))
    }

    pub fn get_db_size_bytes(&self) -> (u64, u64, u64) {
        let db_bytes = fs::metadata(&self.db_path).map(|m| m.len()).unwrap_or(0);
        let wal_path = format!("{}-wal", self.db_path.display());
        let wal_bytes = fs::metadata(wal_path).map(|m| m.len()).unwrap_or(0);
        (db_bytes, wal_bytes, db_bytes + wal_bytes)
    }

    fn load_alias_map(&self) -> rusqlite::Result<HashMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT alias_slug, target_series_id FROM series_aliases")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn seed_aliases_from_toml(&mut self) -> rusqlite::Result<usize> {
        let parsed: AliasesFile = toml::from_str(DEFAULT_ALIASES_TOML)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.apply_aliases_map(&parsed.aliases)
    }

    pub fn apply_aliases_map(
        &mut self,
        aliases: &BTreeMap<String, String>,
    ) -> rusqlite::Result<usize> {
        if aliases.is_empty() {
            return Ok(0);
        }
        let now = now_ms();
        let mut reassigned = 0usize;
        let tx = self.conn.transaction()?;
        {
            let mut upsert_alias = tx.prepare(
                "INSERT INTO series_aliases (alias_slug, target_series_id, created_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT(alias_slug) DO UPDATE SET
                   target_series_id = excluded.target_series_id",
            )?;
            let mut series_exists = tx.prepare("SELECT 1 FROM series WHERE id = ?")?;
            let mut move_issues =
                tx.prepare("UPDATE issues SET series_id = ? WHERE series_id = ?")?;

            for (alias_slug, target_id) in aliases {
                if alias_slug == target_id {
                    continue;
                }
                upsert_alias.execute(params![alias_slug, target_id, now])?;

                let target_present: bool = series_exists
                    .query_row([target_id], |_| Ok(true))
                    .optional()?
                    .unwrap_or(false);
                if target_present {
                    reassigned += move_issues.execute(params![target_id, alias_slug])?;
                }
            }
        }
        tx.commit()?;
        Ok(reassigned)
    }

    pub fn apply_series_metadata_batch(
        &mut self,
        updates: &[SeriesMetadataUpdate],
    ) -> rusqlite::Result<usize> {
        if updates.is_empty() {
            return Ok(0);
        }
        let alias_map = self.load_alias_map()?;

        struct Agg {
            tags: Vec<String>,
            tags_set: HashSet<String>,
            language: Option<String>,
            publisher: Option<String>,
        }
        let mut agg: HashMap<String, Agg> = HashMap::new();

        for u in updates {
            let target_id = alias_map
                .get(&u.series_slug)
                .cloned()
                .unwrap_or_else(|| u.series_slug.clone());
            let entry = agg.entry(target_id).or_insert_with(|| Agg {
                tags: Vec::new(),
                tags_set: HashSet::new(),
                language: None,
                publisher: None,
            });
            for t in &u.tags {
                if entry.tags.len() < MAX_SERIES_TAGS && entry.tags_set.insert(t.clone()) {
                    entry.tags.push(t.clone());
                }
            }
            if entry.language.is_none() {
                entry.language = u.language.clone();
            }
            if entry.publisher.is_none() {
                entry.publisher = u.publisher.clone();
            }
        }

        let tx = self.conn.transaction()?;
        let mut touched = 0usize;
        {
            let mut stmt = tx.prepare(
                "UPDATE series SET
                   tags = COALESCE(NULLIF(tags, ''), ?),
                   language = COALESCE(NULLIF(language, ''), ?),
                   publisher = COALESCE(NULLIF(publisher, ''), ?)
                 WHERE id = ?",
            )?;
            for (id, meta) in agg {
                let tags_str = if meta.tags.is_empty() {
                    None
                } else {
                    Some(meta.tags.join(", "))
                };
                if tags_str.is_none() && meta.language.is_none() && meta.publisher.is_none() {
                    continue;
                }
                let changes = stmt.execute(params![tags_str, meta.language, meta.publisher, id])?;
                touched += changes;
            }
        }
        tx.commit()?;
        Ok(touched)
    }

    /// Non-destructively populates `collections_json`, `tags`, and `description` on
    /// existing issue rows (respecting `user_override = 0` and leaving dates, volumes,
    /// issue numbers, and `unpacked_packs` untouched).
    pub fn apply_issue_metadata_batch(&mut self, items: &[ParsedIssue]) -> rusqlite::Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut touched = 0usize;
        {
            let mut stmt = tx.prepare(
                "UPDATE issues SET
                   collections_json = CASE
                     WHEN (collections_json IS NULL OR collections_json = '' OR collections_json = '[]') AND ? IS NOT NULL
                     THEN ? ELSE collections_json END,
                   tags = CASE
                     WHEN (tags IS NULL OR tags = '') AND ? IS NOT NULL
                     THEN ? ELSE tags END,
                   description = CASE
                     WHEN (description IS NULL OR description = '') AND ? IS NOT NULL
                     THEN ? ELSE description END
                 WHERE identifier = ? AND user_override = 0",
            )?;
            for item in items {
                let cols_json = if !item.collections.is_empty() {
                    serde_json::to_string(&item.collections).ok()
                } else {
                    item.ia_collection
                        .as_ref()
                        .and_then(|c| serde_json::to_string(&vec![c]).ok())
                };
                let tags_str = if item.tags.is_empty() {
                    None
                } else {
                    Some(item.tags.join(", "))
                };
                let desc = item
                    .description
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string());
                if cols_json.is_none() && tags_str.is_none() && desc.is_none() {
                    continue;
                }
                touched += stmt.execute(params![
                    cols_json,
                    cols_json,
                    tags_str,
                    tags_str,
                    desc,
                    desc,
                    item.identifier
                ])?;
            }
        }
        tx.commit()?;
        Ok(touched)
    }

    /// Atomically upserts unpacked sub-issues, deletes the parent pack row, and marks the
    /// parent checked in a single SQLite transaction.
    pub fn apply_unpacked_pack(
        &mut self,
        parent_id: &str,
        sub_count: i64,
        parsed_sub_issues: &[ParsedIssue],
    ) -> rusqlite::Result<usize> {
        let now = now_ms();
        let alias_map = self.load_alias_map()?;
        let tx = self.conn.transaction()?;
        {
            let mut insert_series_fast = tx.prepare(
                "INSERT OR IGNORE INTO series (id, name, sort_name, ia_collection, updated_at)
                 VALUES (?, ?, ?, ?, ?)",
            )?;
            let mut upsert_issue = tx.prepare(
                "INSERT INTO issues (
                   identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day,
                   volume, issue_number, issue_number_end, is_special, special_label,
                   downloads, access_restricted, collections_json, user_override, tags, description, created_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)
                 ON CONFLICT(identifier) DO UPDATE SET
                   series_id = excluded.series_id,
                   title = excluded.title,
                   raw_date = excluded.raw_date,
                   pub_year = excluded.pub_year,
                   pub_month = excluded.pub_month,
                   pub_month_end = excluded.pub_month_end,
                   pub_day = excluded.pub_day,
                   volume = excluded.volume,
                   issue_number = excluded.issue_number,
                   issue_number_end = excluded.issue_number_end,
                   is_special = excluded.is_special,
                   special_label = excluded.special_label,
                   downloads = excluded.downloads,
                   access_restricted = excluded.access_restricted,
                   collections_json = excluded.collections_json,
                   tags = excluded.tags,
                   description = excluded.description
                 WHERE issues.user_override = 0",
            )?;

            for item in parsed_sub_issues {
                let target_series_id = alias_map
                    .get(&item.series_slug)
                    .cloned()
                    .unwrap_or_else(|| item.series_slug.clone());

                insert_series_fast.execute(params![
                    target_series_id,
                    item.series_name,
                    to_sort_name(&item.series_name),
                    item.ia_collection,
                    now
                ])?;

                let collections_json = if !item.collections.is_empty() {
                    serde_json::to_string(&item.collections).unwrap_or_else(|_| "[]".to_string())
                } else if let Some(ref col) = item.ia_collection {
                    serde_json::to_string(&vec![col]).unwrap_or_else(|_| "[]".to_string())
                } else {
                    "[]".to_string()
                };
                let tags_str = if item.tags.is_empty() {
                    None
                } else {
                    Some(item.tags.join(", "))
                };
                let restricted_int: i64 = if item.access_restricted { 1 } else { 0 };
                let special_int: i64 = if item.is_special { 1 } else { 0 };

                upsert_issue.execute(params![
                    item.identifier,
                    target_series_id,
                    item.title,
                    item.raw_date,
                    item.pub_year,
                    item.pub_month,
                    item.pub_month_end,
                    item.pub_day,
                    item.volume,
                    item.issue_number,
                    item.issue_number_end,
                    special_int,
                    item.special_label,
                    item.downloads,
                    restricted_int,
                    collections_json,
                    tags_str,
                    item.description,
                    now
                ])?;
            }

            tx.execute("DELETE FROM issues WHERE identifier = ?", [parent_id])?;
            tx.execute(
                "INSERT INTO unpacked_packs (identifier, subfile_count, checked_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT(identifier) DO UPDATE SET
                   subfile_count = excluded.subfile_count,
                   checked_at = excluded.checked_at",
                params![parent_id, sub_count, now],
            )?;
        }
        tx.commit()?;
        Ok(parsed_sub_issues.len())
    }

    pub fn upsert_issues(&mut self, parsed_items: &[ParsedIssue]) -> rusqlite::Result<usize> {
        let now = now_ms();
        let alias_map = self.load_alias_map()?;

        let tx = self.conn.transaction()?;
        {
            let mut insert_series_fast = tx.prepare(
                "INSERT OR IGNORE INTO series (id, name, sort_name, ia_collection, updated_at)
                 VALUES (?, ?, ?, ?, ?)",
            )?;
            let mut select_existing =
                tx.prepare("SELECT user_override FROM issues WHERE identifier = ?")?;
            let mut insert_stmt = tx.prepare(
                "INSERT INTO issues (
                   identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day,
                   volume, issue_number, issue_number_end, is_special, special_label,
                   downloads, access_restricted, collections_json, user_override, tags, description, created_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
            )?;
            let mut update_auto_stmt = tx.prepare(
                "UPDATE issues SET
                   series_id = ?, title = ?, raw_date = ?, pub_year = ?, pub_month = ?, pub_month_end = ?, pub_day = ?,
                   volume = ?, issue_number = ?, issue_number_end = ?, is_special = ?, special_label = ?,
                   downloads = ?, access_restricted = ?, collections_json = ?, tags = ?, description = ?
                 WHERE identifier = ? AND user_override = 0",
            )?;
            let mut update_dl_stmt = tx.prepare(
                "UPDATE issues SET downloads = ?, access_restricted = ? WHERE identifier = ?",
            )?;

            for item in parsed_items {
                let target_series_id = alias_map
                    .get(&item.series_slug)
                    .cloned()
                    .unwrap_or_else(|| item.series_slug.clone());

                insert_series_fast.execute(params![
                    target_series_id,
                    item.series_name,
                    to_sort_name(&item.series_name),
                    item.ia_collection,
                    now
                ])?;

                let existing_override: Option<i64> = select_existing
                    .query_row([&item.identifier], |r| r.get(0))
                    .optional()?;

                let collections_json = if !item.collections.is_empty() {
                    serde_json::to_string(&item.collections).unwrap_or_else(|_| "[]".to_string())
                } else if let Some(ref col) = item.ia_collection {
                    serde_json::to_string(&vec![col]).unwrap_or_else(|_| "[]".to_string())
                } else {
                    "[]".to_string()
                };
                let tags_str = if item.tags.is_empty() {
                    None
                } else {
                    Some(item.tags.join(", "))
                };
                let restricted_int: i64 = if item.access_restricted { 1 } else { 0 };
                let special_int: i64 = if item.is_special { 1 } else { 0 };

                match existing_override {
                    None => {
                        insert_stmt.execute(params![
                            item.identifier,
                            target_series_id,
                            item.title,
                            item.raw_date,
                            item.pub_year,
                            item.pub_month,
                            item.pub_month_end,
                            item.pub_day,
                            item.volume,
                            item.issue_number,
                            item.issue_number_end,
                            special_int,
                            item.special_label,
                            item.downloads,
                            restricted_int,
                            collections_json,
                            tags_str,
                            item.description,
                            now
                        ])?;
                    }
                    Some(1) => {
                        update_dl_stmt.execute(params![
                            item.downloads,
                            restricted_int,
                            item.identifier
                        ])?;
                    }
                    Some(_) => {
                        update_auto_stmt.execute(params![
                            target_series_id,
                            item.title,
                            item.raw_date,
                            item.pub_year,
                            item.pub_month,
                            item.pub_month_end,
                            item.pub_day,
                            item.volume,
                            item.issue_number,
                            item.issue_number_end,
                            special_int,
                            item.special_label,
                            item.downloads,
                            restricted_int,
                            collections_json,
                            tags_str,
                            item.description,
                            item.identifier
                        ])?;
                    }
                }
            }
        }
        tx.commit()?;

        let meta_updates: Vec<SeriesMetadataUpdate> = parsed_items
            .iter()
            .map(|p| SeriesMetadataUpdate {
                series_slug: p.series_slug.clone(),
                tags: p.tags.clone(),
                language: p.language.clone(),
                publisher: p.publisher.clone(),
            })
            .collect();
        self.apply_series_metadata_batch(&meta_updates)?;

        Ok(parsed_items.len())
    }

    pub fn refresh_all_series_stats(&mut self) -> rusqlite::Result<()> {
        let now = now_ms();
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "UPDATE series SET
               issue_count = 0,
               first_year = NULL,
               last_year = NULL,
               total_downloads = 0,
               open_issue_count = 0;",
        )?;

        tx.execute(
            "UPDATE series SET
               issue_count = agg.cnt,
               first_year = agg.min_year,
               last_year = agg.max_year,
               total_downloads = agg.sum_dl,
               open_issue_count = agg.open_cnt,
               updated_at = ?
             FROM (
               SELECT
                 series_id,
                 COUNT(*) as cnt,
                 MIN(CASE WHEN pub_year IS NOT NULL THEN pub_year END) as min_year,
                 MAX(CASE WHEN pub_year IS NOT NULL THEN pub_year END) as max_year,
                 COALESCE(SUM(downloads), 0) as sum_dl,
                 COALESCE(SUM(CASE WHEN access_restricted = 0 THEN 1 ELSE 0 END), 0) as open_cnt
               FROM issues
               GROUP BY series_id
             ) agg
             WHERE series.id = agg.series_id",
            params![now],
        )?;

        tx.execute_batch(
            "UPDATE series SET
               cover_identifier = (
                 SELECT i.identifier FROM issues i
                 WHERE i.series_id = series.id
                 ORDER BY i.access_restricted ASC, (i.pub_year IS NULL) ASC, i.downloads DESC
                 LIMIT 1
               )
             WHERE issue_count > 0 AND cover_identifier IS NULL;",
        )?;

        tx.commit()?;
        Ok(())
    }

    pub(crate) fn collect_classification_inputs(
        &self,
        only_series_id: Option<&str>,
    ) -> rusqlite::Result<Vec<(String, SeriesClassificationInput)>> {
        let series_rows: Vec<(String, String, Option<String>)> = if let Some(sid) = only_series_id {
            let mut stmt = self
                .conn
                .prepare("SELECT id, name, ia_collection FROM series WHERE id = ?")?;
            let rows = stmt.query_map([sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        } else {
            let mut stmt = self
                .conn
                .prepare("SELECT id, name, ia_collection FROM series WHERE issue_count > 0")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut inputs: HashMap<String, SeriesClassificationInput> =
            HashMap::with_capacity(series_rows.len());
        for (id, name, ia_col) in series_rows {
            let mut collections = HashMap::new();
            if let Some(col) = ia_col {
                let c = col.to_lowercase();
                if !c.is_empty() {
                    *collections.entry(c).or_insert(0) += 1;
                }
            }
            inputs.insert(
                id,
                SeriesClassificationInput {
                    series_name: name,
                    collections,
                    ..Default::default()
                },
            );
        }

        // Order by is_special ASC, downloads DESC so representative main issues are
        // sampled ahead of occasional annuals, supplements, or flyers.
        let issue_sql = if only_series_id.is_some() {
            "SELECT series_id, title, collections_json, tags, description
             FROM issues WHERE series_id = ?
             ORDER BY is_special ASC, downloads DESC, identifier ASC"
        } else {
            "SELECT series_id, title, collections_json, tags, description
             FROM issues
             ORDER BY is_special ASC, downloads DESC, identifier ASC"
        };

        type IssueClassifyRow = (String, String, String, Option<String>, Option<String>);
        {
            let mut stmt = self.conn.prepare(issue_sql)?;
            let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<IssueClassifyRow> {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            };
            let mut process = |row: rusqlite::Result<IssueClassifyRow>| -> rusqlite::Result<()> {
                let (series_id, title, cols_json, tags_opt, desc_opt) = row?;
                let Some(entry) = inputs.get_mut(&series_id) else {
                    return Ok(());
                };
                entry.issue_count += 1;
                if let Ok(cols) = serde_json::from_str::<Vec<String>>(&cols_json) {
                    for c in cols {
                        let lc = c.to_lowercase();
                        if !lc.is_empty() {
                            *entry.collections.entry(lc).or_insert(0) += 1;
                        }
                    }
                }
                if let Some(tags_str) = tags_opt {
                    let mut had_tag = false;
                    for t in tags_str.split(',') {
                        let lt = t.trim().to_lowercase();
                        if !lt.is_empty() {
                            *entry.tags.entry(lt).or_insert(0) += 1;
                            had_tag = true;
                        }
                    }
                    if had_tag {
                        entry.tagged_issue_count += 1;
                    }
                }
                if entry.sample_titles.len() < 20 {
                    entry.sample_titles.push(title);
                }
                if entry.sample_descriptions.len() < 8 {
                    if let Some(desc) = desc_opt {
                        if !desc.is_empty() {
                            entry.sample_descriptions.push(desc);
                        }
                    }
                }
                Ok(())
            };
            if let Some(sid) = only_series_id {
                let rows = stmt.query_map([sid], map_row)?;
                for row in rows {
                    process(row)?;
                }
            } else {
                let rows = stmt.query_map([], map_row)?;
                for row in rows {
                    process(row)?;
                }
            }
        }

        Ok(inputs.into_iter().collect())
    }

    /// Bounded batch lookup of classification inputs for specific series IDs (chunked <= 500 params).
    pub(crate) fn collect_classification_inputs_for_ids(
        &self,
        series_ids: &[String],
    ) -> rusqlite::Result<HashMap<String, SeriesClassificationInput>> {
        let mut inputs: HashMap<String, SeriesClassificationInput> =
            HashMap::with_capacity(series_ids.len());
        if series_ids.is_empty() {
            return Ok(inputs);
        }

        for chunk in series_ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql =
                format!("SELECT id, name, ia_collection FROM series WHERE id IN ({placeholders})");
            let mut stmt = self.conn.prepare(&sql)?;
            let qparams: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
            let rows = stmt.query_map(params_from_iter(qparams), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, name, ia_col) = row?;
                let mut collections = HashMap::new();
                if let Some(col) = ia_col {
                    let c = col.to_lowercase();
                    if !c.is_empty() {
                        *collections.entry(c).or_insert(0) += 1;
                    }
                }
                inputs.insert(
                    id,
                    SeriesClassificationInput {
                        series_name: name,
                        collections,
                        ..Default::default()
                    },
                );
            }
        }

        if inputs.is_empty() {
            return Ok(inputs);
        }

        let found_ids: Vec<String> = inputs.keys().cloned().collect();
        for chunk in found_ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT series_id, title, collections_json, tags, description
                 FROM issues
                 WHERE series_id IN ({placeholders})
                 ORDER BY is_special ASC, downloads DESC, identifier ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let qparams: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
            let rows = stmt.query_map(params_from_iter(qparams), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })?;
            for row in rows {
                let (series_id, title, cols_json, tags_opt, desc_opt) = row?;
                let Some(entry) = inputs.get_mut(&series_id) else {
                    continue;
                };
                entry.issue_count += 1;
                if let Ok(cols) = serde_json::from_str::<Vec<String>>(&cols_json) {
                    for c in cols {
                        let lc = c.to_lowercase();
                        if !lc.is_empty() {
                            *entry.collections.entry(lc).or_insert(0) += 1;
                        }
                    }
                }
                if let Some(tags_str) = tags_opt {
                    let mut had_tag = false;
                    for t in tags_str.split(',') {
                        let lt = t.trim().to_lowercase();
                        if !lt.is_empty() {
                            *entry.tags.entry(lt).or_insert(0) += 1;
                            had_tag = true;
                        }
                    }
                    if had_tag {
                        entry.tagged_issue_count += 1;
                    }
                }
                if entry.sample_titles.len() < 20 {
                    entry.sample_titles.push(title);
                }
                if entry.sample_descriptions.len() < 8 {
                    if let Some(desc) = desc_opt {
                        if !desc.is_empty() {
                            entry.sample_descriptions.push(desc);
                        }
                    }
                }
            }
        }

        Ok(inputs)
    }

    pub fn reclassify_all_series(
        &mut self,
        packs: &PacksConfig,
    ) -> rusqlite::Result<ReclassifySummary> {
        let compiled = CompiledPacksConfig::compile(packs);
        let inputs = self.collect_classification_inputs(None)?;

        let mut summary = ReclassifySummary {
            total_series: 0,
            total_issues: 0,
            packs: BTreeMap::new(),
        };

        let tx = self.conn.transaction()?;
        {
            let mut update_stmt = tx.prepare(
                "UPDATE series SET content_type = ?, categories = ?, tags = ? WHERE id = ?",
            )?;
            for (series_id, input) in inputs {
                let (content_type, categories) = classify_series_compiled(&input, &compiled);

                let mut tag_counts: Vec<(&String, &usize)> = input.tags.iter().collect();
                tag_counts.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
                let top_tags: Vec<String> = tag_counts
                    .into_iter()
                    .take(MAX_SERIES_TAGS)
                    .map(|(t, _)| t.clone())
                    .collect();

                let cats_str = categories.join(", ");
                let tags_str = if top_tags.is_empty() {
                    None
                } else {
                    Some(top_tags.join(", "))
                };

                update_stmt.execute(params![content_type, cats_str, tags_str, series_id])?;

                summary.total_series += 1;
                summary.total_issues += input.issue_count;

                let pstat =
                    summary
                        .packs
                        .entry(content_type)
                        .or_insert_with(|| PackCategoryStats {
                            series_count: 0,
                            issue_count: 0,
                            general_only_series: 0,
                            general_fallback_pct: 0.0,
                            categories: BTreeMap::new(),
                        });
                pstat.series_count += 1;
                pstat.issue_count += input.issue_count;
                if categories.len() == 1 && categories[0].eq_ignore_ascii_case("General") {
                    pstat.general_only_series += 1;
                }
                for c in categories {
                    *pstat.categories.entry(c).or_insert(0) += 1;
                }
            }
        }
        tx.commit()?;

        for pstat in summary.packs.values_mut() {
            if pstat.series_count > 0 {
                let pct = (pstat.general_only_series as f64 / pstat.series_count as f64) * 100.0;
                pstat.general_fallback_pct = (pct * 100.0).round() / 100.0;
            }
        }

        Ok(summary)
    }

    pub fn audit_classifications(
        &self,
        packs: &PacksConfig,
        series_filter: Option<&str>,
        pack_filter: Option<&str>,
        borderline_only: bool,
        margin_limit: f64,
        limit: usize,
    ) -> rusqlite::Result<ClassifyAuditReport> {
        let current_packs: HashMap<String, String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, COALESCE(content_type, 'magazines') FROM series WHERE issue_count > 0",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<Result<HashMap<_, _>, _>>()?
        };

        let compiled = CompiledPacksConfig::compile(packs);
        let inputs = self.collect_classification_inputs(series_filter)?;
        let mut moved_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut pack_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut items: Vec<ClassifyAuditEntry> = Vec::new();
        let mut total_moved = 0usize;

        for (series_id, input) in inputs {
            let (new_pack, categories, breakdowns) =
                classify_series_detailed_compiled(&input, &compiled);
            let old_pack = current_packs
                .get(&series_id)
                .cloned()
                .unwrap_or_else(|| "magazines".to_string());

            let entry_stat = pack_counts.entry(new_pack.clone()).or_insert((0, 0));
            entry_stat.0 += 1;
            entry_stat.1 += input.issue_count;

            let moved = old_pack != new_pack;
            if moved {
                total_moved += 1;
                let key = format!("{old_pack} -> {new_pack}");
                *moved_counts.entry(key).or_insert(0) += 1;
            }

            if let Some(pf) = pack_filter {
                if new_pack != pf && old_pack != pf {
                    continue;
                }
            }

            let winner_score = breakdowns
                .iter()
                .find(|b| b.pack_id == new_pack)
                .map(|b| b.total)
                .unwrap_or(0.0);
            let runner_up = breakdowns
                .iter()
                .find(|b| b.pack_id != new_pack && b.total > 0.0);
            let margin = runner_up
                .map(|r| winner_score - r.total)
                .unwrap_or(winner_score);

            if borderline_only && (runner_up.is_none() || margin > margin_limit) {
                continue;
            }

            let kept_breakdowns: Vec<PackScoreBreakdown> = breakdowns
                .into_iter()
                .filter(|b| b.total != 0.0 || b.pack_id == new_pack || series_filter.is_some())
                .collect();

            items.push(ClassifyAuditEntry {
                series_id,
                series_name: input.series_name,
                issue_count: input.issue_count,
                old_pack,
                new_pack,
                moved,
                margin: (margin * 100.0).round() / 100.0,
                categories,
                scores: kept_breakdowns,
            });
        }

        if borderline_only {
            items.sort_by(|a, b| {
                a.margin
                    .partial_cmp(&b.margin)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b.issue_count.cmp(&a.issue_count))
            });
        } else {
            items.sort_by(|a, b| {
                b.issue_count
                    .cmp(&a.issue_count)
                    .then_with(|| a.series_id.cmp(&b.series_id))
            });
        }

        let total_matching = items.len();
        items.truncate(limit);

        Ok(ClassifyAuditReport {
            total_moved,
            transitions: moved_counts,
            proposed_packs: pack_counts
                .into_iter()
                .map(|(k, (sc, ic))| {
                    (
                        k,
                        PackCountPair {
                            series_count: sc,
                            issue_count: ic,
                        },
                    )
                })
                .collect(),
            total_matching,
            shown: items.len(),
            entries: items,
        })
    }

    pub fn propose_straggler_merges(&self, min_score: i32) -> rusqlite::Result<Vec<ProposedMerge>> {
        #[derive(Clone)]
        struct SeriesBrief {
            id: String,
            content_type: String,
            language: Option<String>,
            publisher: Option<String>,
            issue_count: i64,
        }

        let all_series: Vec<SeriesBrief> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, COALESCE(content_type, 'magazines'), language, publisher, issue_count
                 FROM series WHERE issue_count > 0",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(SeriesBrief {
                    id: r.get(0)?,
                    content_type: r.get(1)?,
                    language: r.get(2)?,
                    publisher: r.get(3)?,
                    issue_count: r.get(4)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut majors_by_type: HashMap<String, HashMap<String, SeriesBrief>> = HashMap::new();
        let mut majors_by_type_first: HashMap<(String, char), Vec<SeriesBrief>> = HashMap::new();
        let mut small_rows: Vec<SeriesBrief> = Vec::new();

        for s in all_series {
            if s.issue_count >= 5 {
                if let Some(first) = s.id.chars().next() {
                    majors_by_type_first
                        .entry((s.content_type.clone(), first))
                        .or_default()
                        .push(s.clone());
                }
                majors_by_type
                    .entry(s.content_type.clone())
                    .or_default()
                    .insert(s.id.clone(), s);
            } else if (1..=4).contains(&s.issue_count) {
                small_rows.push(s);
            }
        }

        if majors_by_type.is_empty() || small_rows.is_empty() {
            return Ok(Vec::new());
        }

        type IssueKeyTuple = (Option<i64>, Option<i64>, Option<i64>);
        type IssueKeyMap = HashMap<String, HashSet<IssueKeyTuple>>;

        // Load `(year, month, issue_number)` tuples for collision detection.
        let mut issue_keys: IssueKeyMap = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT series_id, pub_year, pub_month, issue_number FROM issues")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            })?;
            for row in rows {
                let (sid, y, m, n) = row?;
                if y.is_some() || n.is_some() {
                    issue_keys.entry(sid).or_default().insert((y, m, n));
                }
            }
        }

        let mut proposals: Vec<ProposedMerge> = Vec::new();
        for small in small_rows {
            // Skip pure-numeric slugs like "01-01" or "2006-02".
            if !small.id.chars().any(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let Some(majors) = majors_by_type.get(&small.content_type) else {
                continue;
            };

            let mut best: Option<(SeriesBrief, i32, Vec<String>)> = None;
            let parts: Vec<&str> = small.id.split('-').collect();

            if parts.len() >= 2 {
                for cut in (1..parts.len()).rev() {
                    let prefix = parts[..cut].join("-");
                    if !prefix.chars().any(|c| c.is_ascii_alphabetic()) {
                        continue;
                    }
                    let Some(target) = majors.get(&prefix) else {
                        continue;
                    };
                    let suffix = parts[cut..].join("-");
                    let (base_score, label) = if STRAGGLER_SUFFIX_RE.is_match(&suffix) {
                        (60, format!("prefix+suffix({suffix})"))
                    } else if parts.len() - cut == 1 && suffix.len() <= 6 {
                        (35, format!("prefix+short({suffix})"))
                    } else {
                        continue;
                    };
                    let (score, reasons) =
                        score_pair(&small, target, base_score, label, &issue_keys);
                    if best.as_ref().is_none_or(|b| score > b.1) {
                        best = Some((target.clone(), score, reasons));
                    }
                    break;
                }
            }

            if best.as_ref().is_none_or(|b| b.1 < min_score) && small.id.len() >= 10 {
                let small_digits: String =
                    small.id.chars().filter(|c| c.is_ascii_digit()).collect();
                if let Some(first) = small.id.chars().next() {
                    if let Some(bucket) =
                        majors_by_type_first.get(&(small.content_type.clone(), first))
                    {
                        for target in bucket {
                            if target.id == small.id || target.id.len() < 10 {
                                continue;
                            }
                            if !target.id.chars().any(|c| c.is_ascii_alphabetic()) {
                                continue;
                            }
                            // Never Levenshtein-merge slugs with different digits (e.g. 1984 vs 1994, 2015 vs 2016).
                            let target_digits: String =
                                target.id.chars().filter(|c| c.is_ascii_digit()).collect();
                            if small_digits != target_digits {
                                continue;
                            }
                            if let Some(dist) = levenshtein_bounded(&small.id, &target.id, 2) {
                                let base = if dist == 1 { 45 } else { 35 };
                                let (score, reasons) = score_pair(
                                    &small,
                                    target,
                                    base,
                                    format!("levenshtein({dist})"),
                                    &issue_keys,
                                );
                                if best.as_ref().is_none_or(|b| score > b.1) {
                                    best = Some((target.clone(), score, reasons));
                                }
                            }
                        }
                    }
                }
            }

            if let Some((target, score, reasons)) = best {
                if score >= min_score {
                    proposals.push(ProposedMerge {
                        from_id: small.id,
                        to_id: target.id,
                        content_type: small.content_type,
                        score,
                        reasons,
                    });
                }
            }
        }

        fn score_pair(
            small: &SeriesBrief,
            target: &SeriesBrief,
            base: i32,
            base_reason: String,
            issue_keys: &IssueKeyMap,
        ) -> (i32, Vec<String>) {
            let mut score = base;
            let mut reasons = vec![base_reason];

            if let (Some(sl), Some(tl)) = (&small.language, &target.language) {
                if sl.eq_ignore_ascii_case(tl) {
                    score += 15;
                    reasons.push("same_language(+15)".to_string());
                } else {
                    score -= 50;
                    reasons.push(format!("language_conflict({sl}!={tl},-50)"));
                }
            }

            if let (Some(sp), Some(tp)) = (&small.publisher, &target.publisher) {
                if !sp.trim().is_empty() && sp.eq_ignore_ascii_case(tp) {
                    score += 20;
                    reasons.push("same_publisher(+20)".to_string());
                }
            }

            if let (Some(sk), Some(tk)) = (issue_keys.get(&small.id), issue_keys.get(&target.id)) {
                let collides = sk.iter().any(|k| tk.contains(k));
                if collides {
                    score -= 25;
                    reasons.push("issue_collision(-25)".to_string());
                } else {
                    score += 10;
                    reasons.push("non_colliding_range(+10)".to_string());
                }
            }

            (score, reasons)
        }

        proposals.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.from_id.cmp(&b.from_id))
        });
        Ok(proposals)
    }

    pub fn fold_obvious_stragglers(&mut self) -> rusqlite::Result<usize> {
        let alias_moves = self.seed_aliases_from_toml()?;
        if alias_moves > 0 {
            self.refresh_all_series_stats()?;
            println!("[builder] Applied {alias_moves} issue move(s) from aliases.toml.");
        }

        let proposals = self.propose_straggler_merges(AUTO_MERGE_MIN_SCORE)?;
        if proposals.is_empty() {
            println!("[builder] Auto-merged 0 straggler series.");
            return Ok(0);
        }

        let now = now_ms();
        let move_count = proposals.len();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare("UPDATE issues SET series_id = ? WHERE series_id = ?")?;
            let mut alias_stmt = tx.prepare(
                "INSERT INTO series_aliases (alias_slug, target_series_id, created_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT(alias_slug) DO UPDATE SET
                   target_series_id = excluded.target_series_id",
            )?;
            for m in &proposals {
                stmt.execute(params![m.to_id, m.from_id])?;
                alias_stmt.execute(params![m.from_id, m.to_id, now])?;
            }
        }
        tx.commit()?;

        println!("[builder] Auto-merged {move_count} straggler series (min_score={AUTO_MERGE_MIN_SCORE}).");
        self.refresh_all_series_stats()?;
        Ok(move_count)
    }

    pub fn reorganize_catalog(&mut self, packs: &PacksConfig) -> rusqlite::Result<(usize, i64)> {
        let rows: Vec<IssueRow> = {
            let mut stmt = self.conn.prepare(
                "SELECT identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day, volume, issue_number, issue_number_end, is_special, special_label, downloads, access_restricted, collections_json, user_override, tags, description, created_at FROM issues WHERE user_override = 0",
            )?;
            let mapped = stmt.query_map([], |r| {
                Ok(IssueRow {
                    identifier: r.get(0)?,
                    series_id: r.get(1)?,
                    title: r.get(2)?,
                    raw_date: r.get(3)?,
                    pub_year: r.get(4)?,
                    pub_month: r.get(5)?,
                    pub_month_end: r.get(6)?,
                    pub_day: r.get(7)?,
                    volume: r.get(8)?,
                    issue_number: r.get(9)?,
                    issue_number_end: r.get(10)?,
                    is_special: r.get(11)?,
                    special_label: r.get(12)?,
                    downloads: r.get(13)?,
                    access_restricted: r.get(14)?,
                    collections_json: r.get(15)?,
                    user_override: r.get(16)?,
                    tags: r.get(17)?,
                    description: r.get(18)?,
                    created_at: r.get(19)?,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let parsed: Vec<ParsedIssue> = rows
            .iter()
            .map(|r| {
                let cols: serde_json::Value =
                    serde_json::from_str(&r.collections_json).unwrap_or(serde_json::json!([]));
                let subject_val = r.tags.as_deref().map(|t| {
                    serde_json::Value::String(
                        t.split(',').map(str::trim).collect::<Vec<_>>().join("; "),
                    )
                });
                let mut item = parse_ia_item(&RawIAItem {
                    identifier: r.identifier.clone(),
                    title: Some(serde_json::Value::String(r.title.clone())),
                    date: r.raw_date.clone().map(serde_json::Value::String),
                    collection: Some(cols),
                    downloads: Some(serde_json::Value::Number(r.downloads.into())),
                    access_restricted_item: Some(serde_json::Value::String(
                        if r.access_restricted == 1 {
                            "true".to_string()
                        } else {
                            "false".to_string()
                        },
                    )),
                    subject: subject_val,
                    description: r.description.clone().map(serde_json::Value::String),
                    ..Default::default()
                });
                if item.description.is_none() {
                    item.description = r.description.clone();
                }
                item
            })
            .collect();

        if !parsed.is_empty() {
            let alias_map = self.load_alias_map()?;
            let now = now_ms();
            for chunk in parsed.chunks(5000) {
                let tx = self.conn.transaction()?;
                {
                    let mut insert_series_fast = tx.prepare(
                        "INSERT OR IGNORE INTO series (id, name, sort_name, ia_collection, updated_at)
                         VALUES (?, ?, ?, ?, ?)",
                    )?;
                    let mut upsert_issue = tx.prepare(
                        "INSERT INTO issues (
                           identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day,
                           volume, issue_number, issue_number_end, is_special, special_label,
                           downloads, access_restricted, collections_json, user_override, tags, description, created_at
                         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)
                         ON CONFLICT(identifier) DO UPDATE SET
                           series_id = excluded.series_id,
                           title = excluded.title,
                           raw_date = excluded.raw_date,
                           pub_year = excluded.pub_year,
                           pub_month = excluded.pub_month,
                           pub_month_end = excluded.pub_month_end,
                           pub_day = excluded.pub_day,
                           volume = excluded.volume,
                           issue_number = excluded.issue_number,
                           issue_number_end = excluded.issue_number_end,
                           is_special = excluded.is_special,
                           special_label = excluded.special_label,
                           downloads = excluded.downloads,
                           access_restricted = excluded.access_restricted,
                           collections_json = excluded.collections_json,
                           tags = excluded.tags,
                           description = excluded.description
                         WHERE issues.user_override = 0",
                    )?;
                    for item in chunk {
                        let target_series_id = alias_map
                            .get(&item.series_slug)
                            .cloned()
                            .unwrap_or_else(|| item.series_slug.clone());
                        insert_series_fast.execute(params![
                            target_series_id,
                            item.series_name,
                            to_sort_name(&item.series_name),
                            item.ia_collection,
                            now
                        ])?;
                        let collections_json = if !item.collections.is_empty() {
                            serde_json::to_string(&item.collections)
                                .unwrap_or_else(|_| "[]".to_string())
                        } else if let Some(ref col) = item.ia_collection {
                            serde_json::to_string(&vec![col]).unwrap_or_else(|_| "[]".to_string())
                        } else {
                            "[]".to_string()
                        };
                        let tags_str = if item.tags.is_empty() {
                            None
                        } else {
                            Some(item.tags.join(", "))
                        };
                        let restricted_int: i64 = if item.access_restricted { 1 } else { 0 };
                        let special_int: i64 = if item.is_special { 1 } else { 0 };
                        upsert_issue.execute(params![
                            item.identifier,
                            target_series_id,
                            item.title,
                            item.raw_date,
                            item.pub_year,
                            item.pub_month,
                            item.pub_month_end,
                            item.pub_day,
                            item.volume,
                            item.issue_number,
                            item.issue_number_end,
                            special_int,
                            item.special_label,
                            item.downloads,
                            restricted_int,
                            collections_json,
                            tags_str,
                            item.description,
                            now
                        ])?;
                    }
                }
                tx.commit()?;
            }
        }
        self.refresh_all_series_stats()?;
        self.reclassify_all_series(packs)?;
        let merged = self.fold_obvious_stragglers()?;
        self.conn
            .execute("DELETE FROM series WHERE issue_count = 0", [])?;
        if merged > 0 {
            self.reclassify_all_series(packs)?;
        }

        let series_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM series", [], |r| r.get(0))?;
        Ok((parsed.len(), series_count))
    }

    /// Compacts the staging DB and removes any FTS5 tables so `catalog-staging.db.gz`
    /// stays well below GitHub's 2 GB per-asset limit.
    pub fn compact_database(&self) -> rusqlite::Result<(u64, u64, u64)> {
        self.conn.execute_batch(
            "DROP TABLE IF EXISTS series_fts;
             DROP TABLE IF EXISTS issues_fts;
             DROP INDEX IF EXISTS idx_issues_series;
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        Ok(self.get_db_size_bytes())
    }

    #[cfg(test)]
    pub fn mark_pack_checked(&self, identifier: &str, subfile_count: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO unpacked_packs (identifier, subfile_count, checked_at)
             VALUES (?, ?, ?)
             ON CONFLICT(identifier) DO UPDATE SET
               subfile_count = excluded.subfile_count,
               checked_at = excluded.checked_at",
            params![identifier, subfile_count, now_ms()],
        )?;
        Ok(())
    }

    pub fn mark_packs_checked_batch(&mut self, entries: &[(String, i64)]) -> rusqlite::Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let now = now_ms();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO unpacked_packs (identifier, subfile_count, checked_at)
                 VALUES (?, ?, ?)
                 ON CONFLICT(identifier) DO UPDATE SET
                   subfile_count = excluded.subfile_count,
                   checked_at = excluded.checked_at",
            )?;
            for (id, cnt) in entries {
                stmt.execute(params![id, cnt, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn prune_missing_root_identifiers(
        &mut self,
        seen_root_ids: &HashSet<String>,
    ) -> rusqlite::Result<(usize, usize)> {
        let stale_issues: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT identifier FROM issues")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut stale = Vec::new();
            for row in rows {
                let id = row?;
                let root = id.split('/').next().unwrap_or(id.as_str());
                if !seen_root_ids.contains(root) {
                    stale.push(id);
                }
            }
            stale
        };

        let stale_packs: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT identifier FROM unpacked_packs")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut stale = Vec::new();
            for row in rows {
                let id = row?;
                if !seen_root_ids.contains(id.as_str()) {
                    stale.push(id);
                }
            }
            stale
        };

        let tx = self.conn.transaction()?;
        let mut deleted_issues = 0usize;
        if !stale_issues.is_empty() {
            let mut del_stmt = tx.prepare("DELETE FROM issues WHERE identifier = ?")?;
            for id in &stale_issues {
                deleted_issues += del_stmt.execute([id])?;
            }
        }

        let mut deleted_packs = 0usize;
        if !stale_packs.is_empty() {
            let mut del_stmt = tx.prepare("DELETE FROM unpacked_packs WHERE identifier = ?")?;
            for id in &stale_packs {
                deleted_packs += del_stmt.execute([id])?;
            }
        }

        if deleted_issues > 0 {
            tx.execute_batch(
                "UPDATE series SET cover_identifier = NULL
                 WHERE cover_identifier IS NOT NULL
                   AND cover_identifier NOT IN (SELECT identifier FROM issues);",
            )?;
        }
        tx.commit()?;

        Ok((deleted_issues, deleted_packs))
    }

    pub fn get_unpack_counts(&self) -> rusqlite::Result<(i64, i64)> {
        let checked: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM unpacked_packs", [], |r| r.get(0))?;
        let remaining: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM issues i
             LEFT JOIN series s ON s.id = i.series_id
             WHERE i.identifier NOT LIKE '%/%'
               AND COALESCE(s.content_type, '') NOT IN ('newspapers', 'books')
               AND NOT EXISTS (SELECT 1 FROM unpacked_packs u WHERE u.identifier = i.identifier)",
            [],
            |r| r.get(0),
        )?;
        Ok((checked, remaining))
    }

    pub fn get_pack_candidates(
        &self,
        id: Option<&str>,
        limit: Option<usize>,
        force: bool,
    ) -> rusqlite::Result<Vec<PackCandidateRow>> {
        if let Some(id) = id {
            let mut stmt = self.conn.prepare(
                "SELECT identifier, downloads, access_restricted, collections_json, raw_date, tags, description
                 FROM issues WHERE identifier = ?",
            )?;
            let row = stmt
                .query_row([id], |r| {
                    Ok(PackCandidateRow {
                        identifier: r.get(0)?,
                        downloads: r.get(1)?,
                        access_restricted: r.get(2)?,
                        collections_json: r.get(3)?,
                        raw_date: r.get(4)?,
                        tags: r.get(5)?,
                        description: r.get(6)?,
                    })
                })
                .optional()?;
            return Ok(row.into_iter().collect());
        }

        let checked_clause = if force {
            ""
        } else {
            "AND NOT EXISTS (SELECT 1 FROM unpacked_packs u WHERE u.identifier = i.identifier)"
        };
        let limit_clause = match limit {
            Some(l) if l > 0 => format!("LIMIT {l}"),
            _ => String::new(),
        };

        let sql = format!(
            "SELECT i.identifier, i.downloads, i.access_restricted, i.collections_json, i.raw_date, i.tags, i.description
             FROM issues i
             LEFT JOIN series s ON s.id = i.series_id
             WHERE i.identifier NOT LIKE '%/%'
               AND COALESCE(s.content_type, '') NOT IN ('newspapers', 'books')
               {checked_clause}
             ORDER BY i.downloads DESC
             {limit_clause}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(PackCandidateRow {
                identifier: r.get(0)?,
                downloads: r.get(1)?,
                access_restricted: r.get(2)?,
                collections_json: r.get(3)?,
                raw_date: r.get(4)?,
                tags: r.get(5)?,
                description: r.get(6)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_catalog_db(prefix: &str) -> (std::path::PathBuf, CatalogDb) {
        let base_dir = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let db = CatalogDb::open(paths).unwrap();
        (base_dir, db)
    }

    fn seed_issue(
        db: &CatalogDb,
        identifier: &str,
        series_id: &str,
        series_name: &str,
        title: &str,
    ) {
        db.conn
            .execute(
                "INSERT OR IGNORE INTO series (id, name, sort_name, updated_at)
                 VALUES (?, ?, ?, 0)",
                params![series_id, series_name, to_sort_name(series_name)],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO issues (identifier, series_id, title, created_at)
                 VALUES (?, ?, ?, 0)",
                params![identifier, series_id, title],
            )
            .unwrap();
    }

    #[test]
    fn prunes_removed_top_level_and_composite_issues_and_stale_packs() {
        let (base_dir, mut db) = temp_catalog_db("ar_catalog_prune");
        let packs = PacksConfig::load_default().unwrap();

        seed_issue(&db, "keep-top", "mag-a", "Mag A", "Mag A #1");
        seed_issue(&db, "removed-top", "mag-a", "Mag A", "Mag A #2");
        seed_issue(&db, "keep-pack/sub_1", "mag-b", "Mag B", "Mag B #1");
        seed_issue(&db, "removed-pack/sub_1", "mag-c", "Mag C", "Mag C #1");

        db.mark_pack_checked("keep-pack", 1).unwrap();
        db.mark_pack_checked("removed-pack", 1).unwrap();

        db.conn
            .execute(
                "UPDATE series SET cover_identifier = 'removed-top' WHERE id = 'mag-a'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE series SET cover_identifier = 'removed-pack/sub_1' WHERE id = 'mag-c'",
                [],
            )
            .unwrap();

        let seen: HashSet<String> =
            HashSet::from(["keep-top".to_string(), "keep-pack".to_string()]);
        let (del_issues, del_packs) = db.prune_missing_root_identifiers(&seen).unwrap();
        assert_eq!(del_issues, 2);
        assert_eq!(del_packs, 1);

        let cover_a: Option<String> = db
            .conn
            .query_row(
                "SELECT cover_identifier FROM series WHERE id = 'mag-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cover_a, None);

        let remaining_issues: Vec<String> = {
            let mut stmt = db
                .conn
                .prepare("SELECT identifier FROM issues ORDER BY identifier")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(remaining_issues, vec!["keep-pack/sub_1", "keep-top"]);

        let remaining_packs: Vec<String> = {
            let mut stmt = db
                .conn
                .prepare("SELECT identifier FROM unpacked_packs ORDER BY identifier")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(remaining_packs, vec!["keep-pack"]);

        db.reorganize_catalog(&packs).unwrap();
        let new_cover_a: Option<String> = db
            .conn
            .query_row(
                "SELECT cover_identifier FROM series WHERE id = 'mag-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new_cover_a.as_deref(), Some("keep-top"));

        let mag_c_count: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM series WHERE id = 'mag-c'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(mag_c_count, 0);

        drop(db);
        let _ = fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn get_pack_candidates_returns_untagged_top_level_non_newspapers_by_downloads() {
        let (base_dir, db) = temp_catalog_db("ar_pack_candidates");

        seed_issue(
            &db,
            "the-captain_202505",
            "the-captain",
            "The Captain",
            "The Captain May 2025",
        );
        seed_issue(&db, "low-dl", "other-mag", "Other Mag", "Other Mag 1");
        seed_issue(
            &db,
            "already-checked",
            "checked-mag",
            "Checked Mag",
            "Checked Mag 1",
        );
        seed_issue(
            &db,
            "composite-pack/sub_1",
            "comp-mag",
            "Comp Mag",
            "Comp Mag 1",
        );
        seed_issue(
            &db,
            "paper-1",
            "daily-paper",
            "Daily Paper",
            "Daily Paper 1990",
        );

        db.conn
            .execute(
                "UPDATE issues SET downloads = 500 WHERE identifier = 'the-captain_202505'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE issues SET downloads = 50 WHERE identifier = 'low-dl'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE issues SET downloads = 999 WHERE identifier = 'already-checked'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE issues SET downloads = 1000 WHERE identifier = 'paper-1'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE series SET content_type = 'newspapers' WHERE id = 'daily-paper'",
                [],
            )
            .unwrap();
        db.mark_pack_checked("already-checked", 1).unwrap();

        let candidates = db.get_pack_candidates(None, Some(10), false).unwrap();
        let ids: Vec<&str> = candidates.iter().map(|c| c.identifier.as_str()).collect();
        assert_eq!(ids, vec!["the-captain_202505", "low-dl"]);

        drop(db);
        let _ = fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn seeds_aliases_before_scored_straggler_merging() {
        let (base_dir, mut db) = temp_catalog_db("ar_merge_scoring");

        // Canonical target with >= 5 issues.
        for i in 1..=5 {
            seed_issue(
                &db,
                &format!("pc-mag-{i}"),
                "pc-magazine",
                "PC Magazine",
                &format!("PC Magazine #{i}"),
            );
        }
        // Known alias slug from aliases.toml.
        seed_issue(&db, "alias-1", "pc-mag", "PC Mag", "PC Mag #99");
        // Straggler matching prefix + suffix and same language/content_type.
        seed_issue(
            &db,
            "straggler-1",
            "pc-magazine-uk",
            "PC Magazine UK",
            "PC Magazine UK #1",
        );
        // Conflicting language should NOT be auto-merged.
        seed_issue(
            &db,
            "conflict-1",
            "pc-magazine-fr",
            "PC Magazine FR",
            "PC Magazine FR #1",
        );

        db.conn
            .execute("UPDATE series SET content_type = 'magazines', language = 'English' WHERE id IN ('pc-magazine', 'pc-mag', 'pc-magazine-uk')", [])
            .unwrap();
        db.conn
            .execute("UPDATE series SET content_type = 'magazines', language = 'French' WHERE id = 'pc-magazine-fr'", [])
            .unwrap();
        db.refresh_all_series_stats().unwrap();

        let merged = db.fold_obvious_stragglers().unwrap();
        assert_eq!(merged, 1);

        let moved_alias: String = db
            .conn
            .query_row(
                "SELECT series_id FROM issues WHERE identifier = 'alias-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(moved_alias, "pc-magazine");

        let moved_straggler: String = db
            .conn
            .query_row(
                "SELECT series_id FROM issues WHERE identifier = 'straggler-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(moved_straggler, "pc-magazine");

        let conflict_series: String = db
            .conn
            .query_row(
                "SELECT series_id FROM issues WHERE identifier = 'conflict-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(conflict_series, "pc-magazine-fr");

        drop(db);
        let _ = fs::remove_dir_all(&base_dir);
    }
}
