use archive_core::paths::AppPaths;
use archive_core::types::{ReadingProgressRow, WikiFacts};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct UserSeriesPrefRow {
    pub series_id: String,
    pub name: Option<String>,
    pub cadence: Option<String>,
    pub timeline_mode: Option<String>,
    pub wiki_title: Option<String>,
    pub wiki_summary: Option<String>,
    pub wiki_url: Option<String>,
    pub wiki_thumbnail: Option<String>,
    pub wiki_wikidata_id: Option<String>,
    pub wiki_facts_json: Option<String>,
    pub wiki_status: Option<String>,
    pub topics: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct UserIssueOverrideRow {
    pub identifier: String,
    pub pub_year: Option<i64>,
    pub pub_month: Option<i64>,
    pub pub_month_end: Option<i64>,
    pub volume: Option<i64>,
    pub issue_number: Option<i64>,
    pub is_special: Option<i64>,
    pub special_label: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct IssueOverridePatch {
    pub pub_year: Option<Option<i64>>,
    pub pub_month: Option<Option<i64>>,
    pub pub_month_end: Option<Option<i64>>,
    pub volume: Option<Option<i64>>,
    pub issue_number: Option<Option<i64>>,
    pub is_special: Option<bool>,
    pub special_label: Option<Option<String>>,
}

pub struct UserDb {
    conn: Mutex<Connection>,
}

const IN_QUERY_CHUNK_SIZE: usize = 500;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl UserDb {
    pub fn open(paths: &AppPaths) -> rusqlite::Result<Self> {
        let _ = paths.ensure_dirs();
        let conn = Connection::open(&paths.user_db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 10000;

             CREATE TABLE IF NOT EXISTS reading_progress (
               identifier TEXT PRIMARY KEY,
               current_page INTEGER NOT NULL DEFAULT 0,
               total_pages INTEGER NOT NULL DEFAULT 0,
               bookmarks_json TEXT NOT NULL DEFAULT '[]',
               last_read_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS user_series_prefs (
               series_id TEXT PRIMARY KEY,
               name TEXT,
               cadence TEXT,
               timeline_mode TEXT,
               wiki_title TEXT,
               wiki_summary TEXT,
               wiki_url TEXT,
               wiki_thumbnail TEXT,
               wiki_wikidata_id TEXT,
               wiki_facts_json TEXT,
               wiki_status TEXT,
               topics TEXT,
               country TEXT,
               language TEXT,
               updated_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS user_issue_overrides (
               identifier TEXT PRIMARY KEY,
               pub_year INTEGER,
               pub_month INTEGER,
               pub_month_end INTEGER,
               volume INTEGER,
               issue_number INTEGER,
               is_special INTEGER,
               special_label TEXT,
               updated_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS user_series_merges (
               source_series_id TEXT PRIMARY KEY,
               target_series_id TEXT NOT NULL,
               created_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS app_settings (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )?;

        // One-time migration of reading_progress from legacy archive.db if user.db is empty
        if paths.legacy_db_path.exists() {
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM reading_progress", [], |r| r.get(0))
                .unwrap_or(0);
            if count == 0 {
                if let Ok(legacy) = Connection::open_with_flags(
                    &paths.legacy_db_path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                ) {
                    if let Ok(mut stmt) = legacy.prepare(
                        "SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress",
                    ) {
                        if let Ok(rows) = stmt.query_map([], |r| {
                            Ok(ReadingProgressRow {
                                identifier: r.get(0)?,
                                current_page: r.get(1)?,
                                total_pages: r.get(2)?,
                                bookmarks_json: r.get(3)?,
                                last_read_at: r.get(4)?,
                            })
                        }) {
                            let collected: Vec<ReadingProgressRow> =
                                rows.filter_map(Result::ok).collect();
                            if !collected.is_empty() {
                                if let Ok(mut ins) = conn.prepare(
                                    "INSERT OR IGNORE INTO reading_progress (identifier, current_page, total_pages, bookmarks_json, last_read_at) VALUES (?, ?, ?, ?, ?)",
                                ) {
                                    for r in collected {
                                        let _ = ins.execute(params![
                                            r.identifier,
                                            r.current_page,
                                            r.total_pages,
                                            r.bookmarks_json,
                                            r.last_read_at
                                        ]);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn get_app_setting(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?",
            [key],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_app_setting(&self, key: &str, value: &str) {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        );
    }

    pub fn get_reading_progress(&self, identifier: &str) -> Option<ReadingProgressRow> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress WHERE identifier = ?",
            [identifier],
            |r| {
                Ok(ReadingProgressRow {
                    identifier: r.get(0)?,
                    current_page: r.get(1)?,
                    total_pages: r.get(2)?,
                    bookmarks_json: r.get(3)?,
                    last_read_at: r.get(4)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn get_progress_map_for_identifiers(
        &self,
        identifiers: &[String],
    ) -> HashMap<String, (i64, i64)> {
        let mut map = HashMap::new();
        if identifiers.is_empty() {
            return map;
        }
        let mut seen = HashSet::with_capacity(identifiers.len());
        let unique: Vec<&str> = identifiers
            .iter()
            .map(String::as_str)
            .filter(|id| seen.insert(*id))
            .collect();
        let conn = self.conn.lock().unwrap();
        for chunk in unique.chunks(IN_QUERY_CHUNK_SIZE) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT identifier, current_page, total_pages FROM reading_progress WHERE identifier IN ({placeholders})"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(chunk.iter().copied()), |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        map.insert(row.0, (row.1, row.2));
                    }
                }
            }
        }
        map
    }

    pub fn save_reading_progress(
        &self,
        identifier: &str,
        current_page: i64,
        total_pages: i64,
        bookmarks: Option<&[i64]>,
    ) -> ReadingProgressRow {
        let existing = self.get_reading_progress(identifier);
        let bookmarks_json = match bookmarks {
            Some(bm) => serde_json::to_string(bm).unwrap_or_else(|_| "[]".to_string()),
            None => existing
                .map(|e| e.bookmarks_json)
                .unwrap_or_else(|| "[]".to_string()),
        };
        let now = now_ms();
        {
            let conn = self.conn.lock().unwrap();
            let _ = conn.execute(
                "INSERT INTO reading_progress (identifier, current_page, total_pages, bookmarks_json, last_read_at)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(identifier) DO UPDATE SET
                   current_page = excluded.current_page,
                   total_pages = CASE WHEN excluded.total_pages > 0 THEN excluded.total_pages ELSE reading_progress.total_pages END,
                   bookmarks_json = excluded.bookmarks_json,
                   last_read_at = excluded.last_read_at",
                params![identifier, current_page, total_pages, bookmarks_json, now],
            );
        }
        self.get_reading_progress(identifier)
            .unwrap_or(ReadingProgressRow {
                identifier: identifier.to_string(),
                current_page,
                total_pages,
                bookmarks_json,
                last_read_at: now,
            })
    }

    pub fn get_recent_reading_rows(&self, limit: Option<i64>) -> Vec<ReadingProgressRow> {
        let conn = self.conn.lock().unwrap();
        let sql = match limit {
            Some(l) if l > 0 => format!(
                "SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress ORDER BY last_read_at DESC LIMIT {l}"
            ),
            _ => "SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress ORDER BY last_read_at DESC".to_string(),
        };
        let mut stmt = match conn.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], |r| {
            Ok(ReadingProgressRow {
                identifier: r.get(0)?,
                current_page: r.get(1)?,
                total_pages: r.get(2)?,
                bookmarks_json: r.get(3)?,
                last_read_at: r.get(4)?,
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn get_reading_history_count(&self) -> i64 {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM reading_progress", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn delete_reading_progress(&self, identifier: &str) -> bool {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM reading_progress WHERE identifier = ?",
            [identifier],
        )
        .map(|n| n > 0)
        .unwrap_or(false)
    }

    pub fn clear_reading_history(&self) -> usize {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM reading_progress", []).unwrap_or(0)
    }

    pub fn get_user_series_pref(&self, series_id: &str) -> Option<UserSeriesPrefRow> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT series_id, name, cadence, timeline_mode, wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id, wiki_facts_json, wiki_status, topics, country, language, updated_at
             FROM user_series_prefs WHERE series_id = ?",
            [series_id],
            |r| {
                Ok(UserSeriesPrefRow {
                    series_id: r.get(0)?,
                    name: r.get(1)?,
                    cadence: r.get(2)?,
                    timeline_mode: r.get(3)?,
                    wiki_title: r.get(4)?,
                    wiki_summary: r.get(5)?,
                    wiki_url: r.get(6)?,
                    wiki_thumbnail: r.get(7)?,
                    wiki_wikidata_id: r.get(8)?,
                    wiki_facts_json: r.get(9)?,
                    wiki_status: r.get(10)?,
                    topics: r.get(11)?,
                    country: r.get(12)?,
                    language: r.get(13)?,
                    updated_at: r.get(14)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn save_user_series_settings(
        &self,
        series_id: &str,
        name: Option<&str>,
        cadence: Option<&str>,
        timeline_mode: Option<&str>,
    ) {
        let clean_name = name.map(|s| s.trim()).filter(|s| !s.is_empty());
        let now = now_ms();
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "INSERT INTO user_series_prefs (series_id, name, cadence, timeline_mode, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(series_id) DO UPDATE SET
               name = COALESCE(excluded.name, user_series_prefs.name),
               cadence = COALESCE(excluded.cadence, user_series_prefs.cadence),
               timeline_mode = COALESCE(excluded.timeline_mode, user_series_prefs.timeline_mode),
               updated_at = excluded.updated_at",
            params![series_id, clean_name, cadence, timeline_mode, now],
        );
    }

    pub fn save_user_series_wiki(
        &self,
        series_id: &str,
        status: &str,
        title: Option<&str>,
        summary: Option<&str>,
        url: Option<&str>,
        thumbnail: Option<&str>,
        wikidata_id: Option<&str>,
        facts: Option<&WikiFacts>,
    ) {
        let now = now_ms();
        let topics = facts
            .and_then(|f| f.genre.as_ref())
            .filter(|g| !g.is_empty())
            .map(|g| g.join(", "));
        let country = facts
            .and_then(|f| f.country.as_ref())
            .filter(|c| !c.is_empty())
            .map(|c| c.join(", "));
        let language = facts
            .and_then(|f| f.language.as_deref())
            .filter(|l| !l.is_empty());
        let facts_json = facts.and_then(|f| serde_json::to_string(f).ok());

        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "INSERT INTO user_series_prefs (
               series_id, wiki_status, wiki_title, wiki_summary, wiki_url, wiki_thumbnail,
               wiki_wikidata_id, wiki_facts_json, topics, country, language, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(series_id) DO UPDATE SET
               wiki_status = excluded.wiki_status,
               wiki_title = excluded.wiki_title,
               wiki_summary = excluded.wiki_summary,
               wiki_url = excluded.wiki_url,
               wiki_thumbnail = excluded.wiki_thumbnail,
               wiki_wikidata_id = excluded.wiki_wikidata_id,
               wiki_facts_json = excluded.wiki_facts_json,
               topics = COALESCE(excluded.topics, user_series_prefs.topics),
               country = COALESCE(excluded.country, user_series_prefs.country),
               language = COALESCE(excluded.language, user_series_prefs.language),
               updated_at = excluded.updated_at",
            params![
                series_id,
                status,
                title,
                summary,
                url,
                thumbnail,
                wikidata_id,
                facts_json,
                topics,
                country,
                language,
                now
            ],
        );
    }

    pub fn get_user_issue_override(&self, identifier: &str) -> Option<UserIssueOverrideRow> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label, updated_at
             FROM user_issue_overrides WHERE identifier = ?",
            [identifier],
            |r| {
                Ok(UserIssueOverrideRow {
                    identifier: r.get(0)?,
                    pub_year: r.get(1)?,
                    pub_month: r.get(2)?,
                    pub_month_end: r.get(3)?,
                    volume: r.get(4)?,
                    issue_number: r.get(5)?,
                    is_special: r.get(6)?,
                    special_label: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn get_user_issue_overrides_map(
        &self,
        identifiers: &[String],
    ) -> HashMap<String, UserIssueOverrideRow> {
        let mut map = HashMap::new();
        if identifiers.is_empty() {
            return map;
        }
        let mut seen = HashSet::with_capacity(identifiers.len());
        let unique: Vec<&str> = identifiers
            .iter()
            .map(String::as_str)
            .filter(|id| seen.insert(*id))
            .collect();
        let conn = self.conn.lock().unwrap();
        for chunk in unique.chunks(IN_QUERY_CHUNK_SIZE) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label, updated_at FROM user_issue_overrides WHERE identifier IN ({placeholders})"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(chunk.iter().copied()), |r| {
                    Ok(UserIssueOverrideRow {
                        identifier: r.get(0)?,
                        pub_year: r.get(1)?,
                        pub_month: r.get(2)?,
                        pub_month_end: r.get(3)?,
                        volume: r.get(4)?,
                        issue_number: r.get(5)?,
                        is_special: r.get(6)?,
                        special_label: r.get(7)?,
                        updated_at: r.get(8)?,
                    })
                }) {
                    for row in rows.flatten() {
                        map.insert(row.identifier.clone(), row);
                    }
                }
            }
        }
        map
    }

    pub fn save_user_issue_override(&self, identifier: &str, patch: &IssueOverridePatch) {
        let existing = self.get_user_issue_override(identifier);
        let pub_year = patch
            .pub_year
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.pub_year));
        let pub_month = patch
            .pub_month
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.pub_month));
        let pub_month_end = patch
            .pub_month_end
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.pub_month_end));
        let volume = patch
            .volume
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.volume));
        let issue_number = patch
            .issue_number
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.issue_number));
        let is_special = match patch.is_special {
            Some(b) => Some(if b { 1 } else { 0 }),
            None => existing.as_ref().and_then(|e| e.is_special),
        };
        let special_label = patch
            .special_label
            .clone()
            .unwrap_or_else(|| existing.as_ref().and_then(|e| e.special_label.clone()));

        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "INSERT INTO user_issue_overrides (
               identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(identifier) DO UPDATE SET
               pub_year = excluded.pub_year,
               pub_month = excluded.pub_month,
               pub_month_end = excluded.pub_month_end,
               volume = excluded.volume,
               issue_number = excluded.issue_number,
               is_special = excluded.is_special,
               special_label = excluded.special_label,
               updated_at = excluded.updated_at",
            params![
                identifier,
                pub_year,
                pub_month,
                pub_month_end,
                volume,
                issue_number,
                is_special,
                special_label,
                now_ms()
            ],
        );
    }

    pub fn get_merged_source_ids_set(&self) -> HashSet<String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn.prepare("SELECT source_series_id FROM user_series_merges") {
            Ok(s) => s,
            Err(_) => return HashSet::new(),
        };
        stmt.query_map([], |r| r.get::<_, String>(0))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn get_sources_merged_into(&self, target_series_id: &str) -> Vec<String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = match conn
            .prepare("SELECT source_series_id FROM user_series_merges WHERE target_series_id = ?")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([target_series_id], |r| r.get::<_, String>(0))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn resolve_merged_target_id(&self, series_id: &str) -> String {
        let conn = self.conn.lock().unwrap();
        let mut current = series_id.to_string();
        let mut visited = HashSet::new();
        visited.insert(current.clone());
        let Ok(mut stmt) = conn.prepare(
            "SELECT target_series_id FROM user_series_merges WHERE source_series_id = ?",
        ) else {
            return current;
        };
        loop {
            let next: Option<String> = stmt
                .query_row([&current], |r| r.get(0))
                .optional()
                .ok()
                .flatten();
            match next {
                Some(target) if !target.is_empty() && visited.insert(target.clone()) => {
                    current = target;
                }
                _ => break,
            }
        }
        current
    }

    pub fn save_user_series_merge(&self, target_series_id: &str, source_series_ids: &[String]) {
        let valid: Vec<&String> = source_series_ids
            .iter()
            .filter(|s| !s.is_empty() && s.as_str() != target_series_id)
            .collect();
        if valid.is_empty() {
            return;
        }
        let now = now_ms();
        let mut conn = self.conn.lock().unwrap();
        if let Ok(tx) = conn.transaction() {
            let ok = {
                let prepared = (
                    tx.prepare(
                        "INSERT INTO user_series_merges (source_series_id, target_series_id, created_at)
                         VALUES (?, ?, ?)
                         ON CONFLICT(source_series_id) DO UPDATE SET target_series_id = excluded.target_series_id",
                    ),
                    tx.prepare(
                        "UPDATE user_series_merges SET target_series_id = ? WHERE target_series_id = ?",
                    ),
                );
                if let (Ok(mut ins), Ok(mut repoint)) = prepared {
                    for src in valid {
                        let _ = ins.execute(params![src, target_series_id, now]);
                        let _ = repoint.execute(params![target_series_id, src]);
                    }
                    true
                } else {
                    false
                }
            };
            if ok {
                let _ = tx.commit();
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_temp_user_db(prefix: &str) -> (std::path::PathBuf, UserDb) {
        let base_dir = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let db = UserDb::open(&paths).unwrap();
        (base_dir, db)
    }

    #[test]
    fn resolve_merged_target_id_handles_unmerged_single_chain_and_cycle() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_merge");

        assert_eq!(db.resolve_merged_target_id("solo"), "solo");

        db.save_user_series_merge("b", &["a".to_string()]);
        assert_eq!(db.resolve_merged_target_id("a"), "b");
        assert_eq!(db.resolve_merged_target_id("b"), "b");

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO user_series_merges (source_series_id, target_series_id, created_at) VALUES ('b', 'c', 0)",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.resolve_merged_target_id("a"), "c");

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT OR REPLACE INTO user_series_merges (source_series_id, target_series_id, created_at) VALUES ('c', 'a', 0)",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.resolve_merged_target_id("a"), "c");

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn get_progress_map_for_identifiers_chunks_over_500_items() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_progress_chunk");

        let idents: Vec<String> = (0..600).map(|i| format!("issue-{i}")).collect();
        for (idx, page) in [(0, 1), (499, 2), (500, 3), (599, 4)] {
            db.save_reading_progress(&idents[idx], page, 100, None);
        }
        db.save_reading_progress("unrequested-issue", 42, 100, None);

        let map = db.get_progress_map_for_identifiers(&idents);
        assert_eq!(map.len(), 4);
        assert_eq!(map.get("issue-0"), Some(&(1, 100)));
        assert_eq!(map.get("issue-499"), Some(&(2, 100)));
        assert_eq!(map.get("issue-500"), Some(&(3, 100)));
        assert_eq!(map.get("issue-599"), Some(&(4, 100)));
        assert!(!map.contains_key("unrequested-issue"));

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn get_user_issue_overrides_map_chunks_over_500_items() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_overrides_chunk");

        let idents: Vec<String> = (0..600).map(|i| format!("issue-{i}")).collect();
        for (idx, year) in [(0, 1980), (499, 1981), (500, 1982), (599, 1983)] {
            db.save_user_issue_override(
                &idents[idx],
                &IssueOverridePatch {
                    pub_year: Some(Some(year)),
                    ..Default::default()
                },
            );
        }
        db.save_user_issue_override(
            "unrequested-issue",
            &IssueOverridePatch {
                pub_year: Some(Some(1999)),
                ..Default::default()
            },
        );

        let map = db.get_user_issue_overrides_map(&idents);
        assert_eq!(map.len(), 4);
        assert_eq!(map.get("issue-0").and_then(|r| r.pub_year), Some(1980));
        assert_eq!(map.get("issue-499").and_then(|r| r.pub_year), Some(1981));
        assert_eq!(map.get("issue-500").and_then(|r| r.pub_year), Some(1982));
        assert_eq!(map.get("issue-599").and_then(|r| r.pub_year), Some(1983));
        assert!(!map.contains_key("unrequested-issue"));

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
