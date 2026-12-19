use crate::parser::parse_ia_item;
use archive_core::paths::AppPaths;
use archive_core::types::{IssueRow, ParsedIssue, RawIAItem};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::LazyLock;

static LEAD_ARTICLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:the|a|an)\s+").unwrap());
static STRAGGLER_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[vn]\d+.*|no?\d+.*|iss\d+.*|pt\d+|part-?\d+|vol-?\d+.*|book-?\d+|\d{1,4}(?:-\d{1,4})?|rev\d+|scan|ocr|uk|us|usa)$").unwrap()
});

pub struct CatalogDb {
    pub conn: Connection,
    pub paths: AppPaths,
}

#[derive(Debug, Clone)]
pub struct PackCandidateRow {
    pub identifier: String,
    pub series_id: String,
    pub title: String,
    pub downloads: i64,
    pub access_restricted: i64,
    pub collections_json: String,
}

#[derive(Debug, Clone)]
pub struct SeriesMetadataUpdate {
    pub series_slug: String,
    pub topics: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn to_sort_name(name: &str) -> String {
    LEAD_ARTICLE_RE.replace(name, "").trim().to_lowercase()
}

pub fn migrate_from_legacy_archive_db(paths: &AppPaths) -> rusqlite::Result<bool> {
    if paths.catalog_db_path.exists() || !paths.legacy_db_path.exists() {
        return Ok(false);
    }

    if let Ok(legacy) = Connection::open(&paths.legacy_db_path) {
        let _ = legacy.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    fs::copy(&paths.legacy_db_path, &paths.catalog_db_path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

    let migrated = Connection::open(&paths.catalog_db_path)?;
    migrated.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 10000;
         DROP TABLE IF EXISTS reading_progress;",
    )?;
    Ok(true)
}

impl CatalogDb {
    pub fn open(paths: AppPaths) -> rusqlite::Result<Self> {
        let _ = paths.ensure_dirs();
        let _ = migrate_from_legacy_archive_db(&paths);

        let conn = Connection::open(&paths.catalog_db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 10000;
             PRAGMA foreign_keys = ON;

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
               topics TEXT,
               country TEXT,
               language TEXT,
               publisher TEXT,
               total_downloads INTEGER NOT NULL DEFAULT 0,
               open_issue_count INTEGER NOT NULL DEFAULT 0,
               updated_at INTEGER NOT NULL
             );

             CREATE VIRTUAL TABLE IF NOT EXISTS series_fts USING fts5(
               series_id UNINDEXED,
               name,
               description,
               tokenize='unicode61'
             );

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
               created_at INTEGER NOT NULL,
               FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
             );

             CREATE INDEX IF NOT EXISTS idx_issues_date ON issues(series_id, pub_year, pub_month);

             CREATE TABLE IF NOT EXISTS sync_state (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );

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

        Ok(Self { conn, paths })
    }

    pub fn get_sync_state(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM sync_state WHERE key = ?",
                [key],
                |row| row.get(0),
            )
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

    pub fn get_catalog_counts(&self) -> rusqlite::Result<(i64, i64)> {
        let issue_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))?;
        let series_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM series WHERE issue_count > 0",
            [],
            |r| r.get(0),
        )?;
        Ok((issue_count, series_count))
    }

    pub fn get_db_size_bytes(&self) -> (u64, u64, u64) {
        let db_bytes = fs::metadata(&self.paths.catalog_db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let wal_path = format!("{}-wal", self.paths.catalog_db_path.display());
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

    pub fn apply_series_metadata_batch(
        &mut self,
        updates: &[SeriesMetadataUpdate],
    ) -> rusqlite::Result<usize> {
        if updates.is_empty() {
            return Ok(0);
        }
        let alias_map = self.load_alias_map()?;

        struct Agg {
            topics: Vec<String>,
            topics_set: HashSet<String>,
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
                topics: Vec::new(),
                topics_set: HashSet::new(),
                language: None,
                publisher: None,
            });
            for t in &u.topics {
                if entry.topics.len() < 5 && entry.topics_set.insert(t.clone()) {
                    entry.topics.push(t.clone());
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
                   topics = COALESCE(NULLIF(topics, ''), ?),
                   language = COALESCE(NULLIF(language, ''), ?),
                   publisher = COALESCE(NULLIF(publisher, ''), ?)
                 WHERE id = ?",
            )?;
            for (id, meta) in agg {
                let topics_str = if meta.topics.is_empty() {
                    None
                } else {
                    Some(meta.topics.join(", "))
                };
                if topics_str.is_none() && meta.language.is_none() && meta.publisher.is_none() {
                    continue;
                }
                let changes = stmt.execute(params![
                    topics_str,
                    meta.language,
                    meta.publisher,
                    id
                ])?;
                touched += changes;
            }
        }
        tx.commit()?;
        Ok(touched)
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
                   downloads, access_restricted, collections_json, user_override, created_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
            )?;
            let mut update_auto_stmt = tx.prepare(
                "UPDATE issues SET
                   series_id = ?, title = ?, raw_date = ?, pub_year = ?, pub_month = ?, pub_month_end = ?, pub_day = ?,
                   volume = ?, issue_number = ?, issue_number_end = ?, is_special = ?, special_label = ?,
                   downloads = ?, access_restricted = ?, collections_json = ?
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

                let collections_json = if let Some(ref col) = item.ia_collection {
                    serde_json::to_string(&vec![col]).unwrap_or_else(|_| "[]".to_string())
                } else {
                    "[]".to_string()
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
                topics: p.topics.clone(),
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
             WHERE issue_count > 0 AND cover_identifier IS NULL;

             DELETE FROM series_fts;
             INSERT INTO series_fts (series_id, name, description)
             SELECT id, name, TRIM(COALESCE(description, '') || ' ' || COALESCE(topics, '') || ' ' || COALESCE(publisher, ''))
             FROM series WHERE issue_count > 0;
             INSERT INTO series_fts(series_fts) VALUES('optimize');",
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn fold_obvious_stragglers(&mut self) -> rusqlite::Result<usize> {
        let major_set: HashSet<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM series WHERE issue_count >= 5")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            let mut set = HashSet::new();
            for r in rows {
                set.insert(r?);
            }
            set
        };
        if major_set.is_empty() {
            return Ok(0);
        }

        let small_rows: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM series WHERE issue_count BETWEEN 1 AND 2")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut moves: Vec<(String, String)> = Vec::new();
        for id in small_rows {
            let parts: Vec<&str> = id.split('-').collect();
            if parts.len() < 2 {
                continue;
            }
            for cut in (1..parts.len()).rev() {
                let prefix = parts[..cut].join("-");
                if !major_set.contains(&prefix) {
                    continue;
                }
                let suffix = parts[cut..].join("-");
                if STRAGGLER_SUFFIX_RE.is_match(&suffix) {
                    moves.push((id.clone(), prefix));
                    break;
                }
            }
        }

        if moves.is_empty() {
            return Ok(0);
        }

        let move_count = moves.len();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare("UPDATE issues SET series_id = ? WHERE series_id = ?")?;
            for (from, to) in moves {
                stmt.execute(params![to, from])?;
            }
        }
        tx.commit()?;

        self.refresh_all_series_stats()?;
        Ok(move_count)
    }

    pub fn reorganize_catalog(&mut self) -> rusqlite::Result<(usize, i64)> {
        let rows: Vec<IssueRow> = {
            let mut stmt = self
                .conn
                .prepare("SELECT identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day, volume, issue_number, issue_number_end, is_special, special_label, downloads, access_restricted, collections_json, user_override, created_at FROM issues WHERE user_override = 0")?;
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
                    created_at: r.get(17)?,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let parsed: Vec<ParsedIssue> = rows
            .iter()
            .map(|r| {
                let cols: serde_json::Value =
                    serde_json::from_str(&r.collections_json).unwrap_or(serde_json::json!([]));
                parse_ia_item(&RawIAItem {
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
                    ..Default::default()
                })
            })
            .collect();

        if !parsed.is_empty() {
            self.upsert_issues(&parsed)?;
        }
        self.refresh_all_series_stats()?;
        self.fold_obvious_stragglers()?;
        self.conn.execute("DELETE FROM series WHERE issue_count = 0", [])?;

        let series_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM series", [], |r| r.get(0))?;
        Ok((parsed.len(), series_count))
    }

    pub fn compact_database(&self) -> rusqlite::Result<(u64, u64, u64)> {
        self.conn.execute_batch(
            "UPDATE issues SET collections_json = '[]' WHERE LENGTH(collections_json) > 2;
             DROP INDEX IF EXISTS idx_issues_series;
             INSERT INTO series_fts(series_fts) VALUES('optimize');
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )?;
        Ok(self.get_db_size_bytes())
    }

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

    pub fn delete_issue_by_id(&self, identifier: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM issues WHERE identifier = ?", [identifier])?;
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

    pub fn get_pack_candidates(
        &self,
        id: Option<&str>,
        limit: Option<usize>,
        force: bool,
    ) -> rusqlite::Result<Vec<PackCandidateRow>> {
        if let Some(id) = id {
            let mut stmt = self.conn.prepare(
                "SELECT identifier, series_id, title, downloads, access_restricted, collections_json
                 FROM issues WHERE identifier = ?",
            )?;
            let row = stmt
                .query_row([id], |r| {
                    Ok(PackCandidateRow {
                        identifier: r.get(0)?,
                        series_id: r.get(1)?,
                        title: r.get(2)?,
                        downloads: r.get(3)?,
                        access_restricted: r.get(4)?,
                        collections_json: r.get(5)?,
                    })
                })
                .optional()?;
            return Ok(row.into_iter().collect());
        }

        let checked_clause = if force {
            ""
        } else {
            "AND i.identifier NOT IN (SELECT identifier FROM unpacked_packs)"
        };
        let limit_clause = match limit {
            Some(l) if l > 0 => format!("LIMIT {l}"),
            _ => String::new(),
        };

        let sql = format!(
            "SELECT i.identifier, i.series_id, i.title, i.downloads, i.access_restricted, i.collections_json
             FROM issues i
             LEFT JOIN series s ON s.id = i.series_id
             WHERE i.identifier NOT LIKE '%/%'
               AND (
                 i.collections_json LIKE '%magazine_packs%'
                 OR (s.ia_collection = 'magazine_packs' AND (i.pub_month IS NULL OR s.issue_count <= 5))
                 OR lower(i.title) LIKE '%collection%'
                 OR lower(i.title) LIKE '%archive%'
                 OR lower(i.title) LIKE '%pack%'
                 OR lower(i.title) LIKE '%complete%'
                 OR lower(i.title) LIKE '%bundle%'
               )
               {checked_clause}
             ORDER BY i.downloads DESC
             {limit_clause}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(PackCandidateRow {
                identifier: r.get(0)?,
                series_id: r.get(1)?,
                title: r.get(2)?,
                downloads: r.get(3)?,
                access_restricted: r.get(4)?,
                collections_json: r.get(5)?,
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

        let seen: HashSet<String> = HashSet::from(["keep-top".to_string(), "keep-pack".to_string()]);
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

        db.reorganize_catalog().unwrap();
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
}
