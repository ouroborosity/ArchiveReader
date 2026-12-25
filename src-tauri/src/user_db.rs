use archive_core::paths::AppPaths;
use archive_core::types::{ReadingProgressRow, WikiFacts};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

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
    pub country: Option<String>,
    pub language: Option<String>,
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
}

/// Deserializes an optional JSON field while distinguishing omitted (`None`)
/// from explicit `null` (`Some(None)`) and a concrete value (`Some(Some(v))`).
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct IssueOverridePatch {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub pub_year: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub pub_month: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub pub_month_end: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub volume: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub issue_number: Option<Option<i64>>,
    #[serde(default)]
    pub is_special: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub special_label: Option<Option<String>>,
}

#[derive(Debug, Clone)]
pub struct SmartShelfRow {
    pub id: String,
    pub name: String,
    pub query: String,
    pub sort: String,
    pub filters_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortingReportRow {
    pub id: i64,
    pub series_id: String,
    pub series_name: String,
    pub reported_from_pack: Option<String>,
    pub suggested_pack: Option<String>,
    pub current_content_type: Option<String>,
    pub current_categories: Option<String>,
    pub current_tags: Option<String>,
    pub note: Option<String>,
    pub status: String,
    pub issue_url: Option<String>,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub sent_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct NewSortingReport {
    pub series_id: String,
    pub series_name: String,
    pub reported_from_pack: Option<String>,
    pub suggested_pack: Option<String>,
    pub current_content_type: Option<String>,
    pub current_categories: Option<String>,
    pub current_tags: Option<String>,
    pub note: Option<String>,
}

pub struct UserDb {
    conn: Mutex<Connection>,
}

const IN_QUERY_CHUNK_SIZE: usize = 500;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn lock_conn(mutex: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    mutex.lock().unwrap_or_else(|e| {
        tracing::error!("Recovering poisoned UserDb mutex");
        e.into_inner()
    })
}

fn row_to_series_pref(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserSeriesPrefRow> {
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
        country: r.get(11)?,
        language: r.get(12)?,
    })
}

fn row_to_issue_override(r: &rusqlite::Row<'_>) -> rusqlite::Result<UserIssueOverrideRow> {
    Ok(UserIssueOverrideRow {
        identifier: r.get(0)?,
        pub_year: r.get(1)?,
        pub_month: r.get(2)?,
        pub_month_end: r.get(3)?,
        volume: r.get(4)?,
        issue_number: r.get(5)?,
        is_special: r.get(6)?,
        special_label: r.get(7)?,
    })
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
             CREATE INDEX IF NOT EXISTS idx_reading_progress_last_read ON reading_progress(last_read_at DESC);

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

             CREATE TABLE IF NOT EXISTS app_settings (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS smart_shelves (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               query TEXT NOT NULL DEFAULT '',
               sort TEXT NOT NULL DEFAULT 'popular',
               filters_json TEXT NOT NULL DEFAULT '{}',
               created_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS sorting_reports (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               series_id TEXT NOT NULL,
               series_name TEXT NOT NULL,
               reported_from_pack TEXT,
               suggested_pack TEXT,
               current_content_type TEXT,
               current_categories TEXT,
               current_tags TEXT,
               note TEXT,
               status TEXT NOT NULL DEFAULT 'pending',
               issue_url TEXT,
               last_error TEXT,
               created_at INTEGER NOT NULL,
               sent_at INTEGER
             );
             CREATE INDEX IF NOT EXISTS idx_sorting_reports_series ON sorting_reports(series_id);
             CREATE INDEX IF NOT EXISTS idx_sorting_reports_status ON sorting_reports(status, created_at DESC);",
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

    pub fn checkpoint(&self) {
        let conn = lock_conn(&self.conn);
        if let Err(err) = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
            tracing::warn!(error = %err, "Failed to checkpoint user.db WAL");
        }
    }

    pub fn get_app_setting(&self, key: &str) -> Option<String> {
        let conn = lock_conn(&self.conn);
        let res = conn
            .prepare_cached("SELECT value FROM app_settings WHERE key = ?")
            .ok()?
            .query_row([key], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        res
    }

    pub fn set_app_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map(|_| ())
        .map_err(|e| {
            tracing::error!(key = key, error = %e, "Failed to save app setting");
            format!("Failed to save app setting: {e}")
        })
    }

    /// Atomically update `app_settings[key]` using a transform closure under a single lock.
    pub fn update_app_setting<F>(&self, key: &str, f: F) -> Result<String, String>
    where
        F: FnOnce(Option<String>) -> String,
    {
        let conn = lock_conn(&self.conn);
        let existing: Option<String> = conn
            .query_row("SELECT value FROM app_settings WHERE key = ?", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| format!("Failed to read app setting: {e}"))?;
        let next = f(existing);
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, next],
        )
        .map_err(|e| {
            tracing::error!(key = key, error = %e, "Failed to update app setting");
            format!("Failed to update app setting: {e}")
        })?;
        Ok(next)
    }

    pub fn get_reading_progress(&self, identifier: &str) -> Option<ReadingProgressRow> {
        let conn = lock_conn(&self.conn);
        let res = conn
            .prepare_cached(
                "SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress WHERE identifier = ?",
            )
            .ok()?
            .query_row([identifier], |r| {
                Ok(ReadingProgressRow {
                    identifier: r.get(0)?,
                    current_page: r.get(1)?,
                    total_pages: r.get(2)?,
                    bookmarks_json: r.get(3)?,
                    last_read_at: r.get(4)?,
                })
            })
            .optional()
            .ok()
            .flatten();
        res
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
        let conn = lock_conn(&self.conn);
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
    ) -> Result<ReadingProgressRow, String> {
        let now = now_ms();
        let conn = lock_conn(&self.conn);
        let existing_bm: Option<String> = conn
            .query_row(
                "SELECT bookmarks_json FROM reading_progress WHERE identifier = ?",
                [identifier],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Failed to read existing progress: {e}"))?;
        let bookmarks_json = match bookmarks {
            Some(bm) => serde_json::to_string(bm).unwrap_or_else(|_| "[]".to_string()),
            None => existing_bm.unwrap_or_else(|| "[]".to_string()),
        };
        conn.execute(
            "INSERT INTO reading_progress (identifier, current_page, total_pages, bookmarks_json, last_read_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(identifier) DO UPDATE SET
               current_page = excluded.current_page,
               total_pages = CASE WHEN excluded.total_pages > 0 THEN excluded.total_pages ELSE reading_progress.total_pages END,
               bookmarks_json = excluded.bookmarks_json,
               last_read_at = excluded.last_read_at",
            params![identifier, current_page, total_pages, bookmarks_json, now],
        )
        .map_err(|e| {
            tracing::error!(identifier = identifier, error = %e, "Failed to save reading progress");
            format!("Failed to save reading progress: {e}")
        })?;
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
        .map_err(|e| format!("Failed to read back reading progress: {e}"))
    }

    pub fn get_recent_reading_rows(&self, limit: Option<i64>) -> Vec<ReadingProgressRow> {
        let conn = lock_conn(&self.conn);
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
        let conn = lock_conn(&self.conn);
        conn.query_row("SELECT COUNT(*) FROM reading_progress", [], |r| r.get(0))
            .unwrap_or(0)
    }

    pub fn delete_reading_progress(&self, identifier: &str) -> Result<bool, String> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "DELETE FROM reading_progress WHERE identifier = ?",
            [identifier],
        )
        .map(|n| n > 0)
        .map_err(|e| format!("Failed to delete reading progress: {e}"))
    }

    pub fn clear_reading_history(&self) -> Result<usize, String> {
        let conn = lock_conn(&self.conn);
        conn.execute("DELETE FROM reading_progress", [])
            .map_err(|e| format!("Failed to clear reading history: {e}"))
    }

    pub fn get_user_series_pref(&self, series_id: &str) -> Option<UserSeriesPrefRow> {
        let conn = lock_conn(&self.conn);
        let res = conn
            .prepare_cached(
                "SELECT series_id, name, cadence, timeline_mode, wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id, wiki_facts_json, wiki_status, country, language
                 FROM user_series_prefs WHERE series_id = ?",
            )
            .ok()?
            .query_row([series_id], row_to_series_pref)
            .optional()
            .ok()
            .flatten();
        res
    }

    pub fn get_user_series_prefs_map(
        &self,
        series_ids: &[String],
    ) -> HashMap<String, UserSeriesPrefRow> {
        let mut map = HashMap::new();
        if series_ids.is_empty() {
            return map;
        }
        let mut seen = HashSet::with_capacity(series_ids.len());
        let unique: Vec<&str> = series_ids
            .iter()
            .map(String::as_str)
            .filter(|id| seen.insert(*id))
            .collect();
        let conn = lock_conn(&self.conn);
        for chunk in unique.chunks(IN_QUERY_CHUNK_SIZE) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT series_id, name, cadence, timeline_mode, wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id, wiki_facts_json, wiki_status, country, language
                 FROM user_series_prefs WHERE series_id IN ({placeholders})"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) =
                    stmt.query_map(params_from_iter(chunk.iter().copied()), row_to_series_pref)
                {
                    for row in rows.flatten() {
                        map.insert(row.series_id.clone(), row);
                    }
                }
            }
        }
        map
    }

    pub fn save_user_series_settings(
        &self,
        series_id: &str,
        name: Option<&str>,
        cadence: Option<&str>,
        timeline_mode: Option<&str>,
    ) -> Result<(), String> {
        let clean_name = name.map(|s| s.trim()).filter(|s| !s.is_empty());
        let now = now_ms();
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO user_series_prefs (series_id, name, cadence, timeline_mode, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(series_id) DO UPDATE SET
               name = COALESCE(excluded.name, user_series_prefs.name),
               cadence = COALESCE(excluded.cadence, user_series_prefs.cadence),
               timeline_mode = COALESCE(excluded.timeline_mode, user_series_prefs.timeline_mode),
               updated_at = excluded.updated_at",
            params![series_id, clean_name, cadence, timeline_mode, now],
        )
        .map(|_| ())
        .map_err(|e| {
            tracing::error!(series_id = series_id, error = %e, "Failed to save series settings");
            format!("Failed to save series settings: {e}")
        })
    }

    #[allow(clippy::too_many_arguments)]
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
    ) -> Result<(), String> {
        let now = now_ms();
        let is_unlink = status == "unlinked";
        let country = facts
            .and_then(|f| f.country.as_ref())
            .filter(|c| !c.is_empty())
            .map(|c| c.join(", "));
        let language = facts
            .and_then(|f| f.language.as_deref())
            .filter(|l| !l.is_empty());
        let facts_json = facts.and_then(|f| serde_json::to_string(f).ok());

        let conn = lock_conn(&self.conn);
        if is_unlink {
            conn.execute(
                "INSERT INTO user_series_prefs (
                   series_id, wiki_status, wiki_title, wiki_summary, wiki_url, wiki_thumbnail,
                   wiki_wikidata_id, wiki_facts_json, country, language, updated_at
                 ) VALUES (?, 'unlinked', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, ?)
                 ON CONFLICT(series_id) DO UPDATE SET
                   wiki_status = 'unlinked',
                   wiki_title = NULL,
                   wiki_summary = NULL,
                   wiki_url = NULL,
                   wiki_thumbnail = NULL,
                   wiki_wikidata_id = NULL,
                   wiki_facts_json = NULL,
                   country = NULL,
                   language = NULL,
                   updated_at = excluded.updated_at",
                params![series_id, now],
            )
        } else {
            conn.execute(
                "INSERT INTO user_series_prefs (
                   series_id, wiki_status, wiki_title, wiki_summary, wiki_url, wiki_thumbnail,
                   wiki_wikidata_id, wiki_facts_json, country, language, updated_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(series_id) DO UPDATE SET
                   wiki_status = excluded.wiki_status,
                   wiki_title = excluded.wiki_title,
                   wiki_summary = excluded.wiki_summary,
                   wiki_url = excluded.wiki_url,
                   wiki_thumbnail = excluded.wiki_thumbnail,
                   wiki_wikidata_id = excluded.wiki_wikidata_id,
                   wiki_facts_json = excluded.wiki_facts_json,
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
                    country,
                    language,
                    now
                ],
            )
        }
        .map(|_| ())
        .map_err(|e| {
            tracing::error!(series_id = series_id, error = %e, "Failed to save series wiki");
            format!("Failed to save series wiki: {e}")
        })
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
        let conn = lock_conn(&self.conn);
        for chunk in unique.chunks(IN_QUERY_CHUNK_SIZE) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label FROM user_issue_overrides WHERE identifier IN ({placeholders})"
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(
                    params_from_iter(chunk.iter().copied()),
                    row_to_issue_override,
                ) {
                    for row in rows.flatten() {
                        map.insert(row.identifier.clone(), row);
                    }
                }
            }
        }
        map
    }

    pub fn save_user_issue_override(
        &self,
        identifier: &str,
        patch: &IssueOverridePatch,
    ) -> Result<(), String> {
        let conn = lock_conn(&self.conn);
        let existing: Option<UserIssueOverrideRow> = conn
            .query_row(
                "SELECT identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label
                 FROM user_issue_overrides WHERE identifier = ?",
                [identifier],
                row_to_issue_override,
            )
            .optional()
            .map_err(|e| format!("Failed to read existing issue override: {e}"))?;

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
        let special_label = match &patch.special_label {
            Some(opt) => opt.clone(),
            None => existing.as_ref().and_then(|e| e.special_label.clone()),
        };

        conn.execute(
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
        )
        .map(|_| ())
        .map_err(|e| {
            tracing::error!(identifier = identifier, error = %e, "Failed to save issue override");
            format!("Failed to save issue override: {e}")
        })
    }

    pub fn list_smart_shelves(&self) -> Vec<SmartShelfRow> {
        let conn = lock_conn(&self.conn);
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, name, query, sort, filters_json, created_at
             FROM smart_shelves
             ORDER BY created_at ASC, name ASC",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| {
            Ok(SmartShelfRow {
                id: r.get(0)?,
                name: r.get(1)?,
                query: r.get(2)?,
                sort: r.get(3)?,
                filters_json: r.get(4)?,
                created_at: r.get(5)?,
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    pub fn save_smart_shelf(
        &self,
        id: &str,
        name: &str,
        query: &str,
        sort: &str,
        filters_json: &str,
    ) -> Result<SmartShelfRow, String> {
        let created_at = now_ms();
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO smart_shelves (id, name, query, sort, filters_json, created_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               query = excluded.query,
               sort = excluded.sort,
               filters_json = excluded.filters_json",
            params![id, name, query, sort, filters_json, created_at],
        )
        .map_err(|e| format!("Failed to save smart shelf: {e}"))?;
        let persisted_created_at: i64 = conn
            .query_row(
                "SELECT created_at FROM smart_shelves WHERE id = ?",
                [id],
                |r| r.get(0),
            )
            .unwrap_or(created_at);
        Ok(SmartShelfRow {
            id: id.to_string(),
            name: name.to_string(),
            query: query.to_string(),
            sort: sort.to_string(),
            filters_json: filters_json.to_string(),
            created_at: persisted_created_at,
        })
    }

    pub fn delete_smart_shelf(&self, id: &str) -> Result<bool, String> {
        let conn = lock_conn(&self.conn);
        conn.execute("DELETE FROM smart_shelves WHERE id = ?", [id])
            .map(|n| n > 0)
            .map_err(|e| format!("Failed to delete smart shelf: {e}"))
    }

    pub fn insert_sorting_report(
        &self,
        input: &NewSortingReport,
    ) -> Result<SortingReportRow, String> {
        let created_at = now_ms();
        let conn = lock_conn(&self.conn);
        conn.execute(
            "INSERT INTO sorting_reports (
               series_id, series_name, reported_from_pack, suggested_pack,
               current_content_type, current_categories, current_tags, note,
               status, created_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?)",
            params![
                input.series_id,
                input.series_name,
                input.reported_from_pack,
                input.suggested_pack,
                input.current_content_type,
                input.current_categories,
                input.current_tags,
                input.note,
                created_at
            ],
        )
        .map_err(|e| format!("Failed to save sorting report: {e}"))?;
        let id = conn.last_insert_rowid();
        Ok(SortingReportRow {
            id,
            series_id: input.series_id.clone(),
            series_name: input.series_name.clone(),
            reported_from_pack: input.reported_from_pack.clone(),
            suggested_pack: input.suggested_pack.clone(),
            current_content_type: input.current_content_type.clone(),
            current_categories: input.current_categories.clone(),
            current_tags: input.current_tags.clone(),
            note: input.note.clone(),
            status: "pending".to_string(),
            issue_url: None,
            last_error: None,
            created_at,
            sent_at: None,
        })
    }

    pub fn get_sorting_report(&self, id: i64) -> Option<SortingReportRow> {
        let conn = lock_conn(&self.conn);
        conn.query_row(
            "SELECT id, series_id, series_name, reported_from_pack, suggested_pack,
                    current_content_type, current_categories, current_tags, note,
                    status, issue_url, last_error, created_at, sent_at
             FROM sorting_reports WHERE id = ?",
            [id],
            row_to_sorting_report,
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn list_sorting_reports(&self, limit: usize) -> Vec<SortingReportRow> {
        let conn = lock_conn(&self.conn);
        let lim = limit.clamp(1, 500) as i64;
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, series_id, series_name, reported_from_pack, suggested_pack,
                    current_content_type, current_categories, current_tags, note,
                    status, issue_url, last_error, created_at, sent_at
             FROM sorting_reports
             ORDER BY created_at DESC, id DESC
             LIMIT ?",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([lim], row_to_sorting_report) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    pub fn list_pending_sorting_reports(&self, limit: usize) -> Vec<SortingReportRow> {
        let conn = lock_conn(&self.conn);
        let lim = limit.clamp(1, 200) as i64;
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, series_id, series_name, reported_from_pack, suggested_pack,
                    current_content_type, current_categories, current_tags, note,
                    status, issue_url, last_error, created_at, sent_at
             FROM sorting_reports
             WHERE status != 'sent'
             ORDER BY created_at ASC, id ASC
             LIMIT ?",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([lim], row_to_sorting_report) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    pub fn list_reported_series_ids(&self) -> Vec<String> {
        let conn = lock_conn(&self.conn);
        let Ok(mut stmt) =
            conn.prepare("SELECT DISTINCT series_id FROM sorting_reports ORDER BY series_id ASC")
        else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    pub fn mark_sorting_report_sent(&self, id: i64, issue_url: Option<&str>) -> Result<(), String> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "UPDATE sorting_reports
             SET status = 'sent', issue_url = ?, last_error = NULL, sent_at = ?
             WHERE id = ?",
            params![issue_url, now_ms(), id],
        )
        .map(|_| ())
        .map_err(|e| format!("Failed to update sorting report status: {e}"))
    }

    pub fn mark_sorting_report_failed(&self, id: i64, error: &str) -> Result<(), String> {
        let conn = lock_conn(&self.conn);
        conn.execute(
            "UPDATE sorting_reports
             SET status = 'failed', last_error = ?
             WHERE id = ?",
            params![error, id],
        )
        .map(|_| ())
        .map_err(|e| format!("Failed to record sorting report error: {e}"))
    }

    pub fn delete_sorting_report(&self, id: i64) -> Result<bool, String> {
        let conn = lock_conn(&self.conn);
        conn.execute("DELETE FROM sorting_reports WHERE id = ?", [id])
            .map(|n| n > 0)
            .map_err(|e| format!("Failed to delete sorting report: {e}"))
    }
}

fn row_to_sorting_report(r: &rusqlite::Row<'_>) -> rusqlite::Result<SortingReportRow> {
    Ok(SortingReportRow {
        id: r.get(0)?,
        series_id: r.get(1)?,
        series_name: r.get(2)?,
        reported_from_pack: r.get(3)?,
        suggested_pack: r.get(4)?,
        current_content_type: r.get(5)?,
        current_categories: r.get(6)?,
        current_tags: r.get(7)?,
        note: r.get(8)?,
        status: r.get(9)?,
        issue_url: r.get(10)?,
        last_error: r.get(11)?,
        created_at: r.get(12)?,
        sent_at: r.get(13)?,
    })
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
    fn get_progress_map_for_identifiers_chunks_over_500_items() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_progress_chunk");

        let idents: Vec<String> = (0..600).map(|i| format!("issue-{i}")).collect();
        for (idx, page) in [(0, 1), (499, 2), (500, 3), (599, 4)] {
            db.save_reading_progress(&idents[idx], page, 100, None)
                .unwrap();
        }
        db.save_reading_progress("unrequested-issue", 42, 100, None)
            .unwrap();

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
            )
            .unwrap();
        }
        db.save_user_issue_override(
            "unrequested-issue",
            &IssueOverridePatch {
                pub_year: Some(Some(1999)),
                ..Default::default()
            },
        )
        .unwrap();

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

    #[test]
    fn issue_override_patch_distinguishes_omitted_and_explicit_null() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_override_null");
        let patch_set: IssueOverridePatch =
            serde_json::from_str(r#"{"pub_year": 1984, "pub_month": 5}"#).unwrap();
        db.save_user_issue_override("iss-1", &patch_set).unwrap();

        // Omitting pub_month keeps it; explicit null clears pub_year.
        let patch_clear: IssueOverridePatch =
            serde_json::from_str(r#"{"pub_year": null}"#).unwrap();
        assert_eq!(patch_clear.pub_year, Some(None));
        assert_eq!(patch_clear.pub_month, None);
        db.save_user_issue_override("iss-1", &patch_clear).unwrap();

        let map = db.get_user_issue_overrides_map(&["iss-1".to_string()]);
        let row = map.get("iss-1").unwrap();
        assert_eq!(row.pub_year, None);
        assert_eq!(row.pub_month, Some(5));

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn get_user_series_prefs_map_chunks_over_500_items() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_series_prefs_chunk");
        let ids: Vec<String> = (0..550).map(|i| format!("series-{i}")).collect();
        db.save_user_series_settings(&ids[0], Some("Zero"), None, None)
            .unwrap();
        db.save_user_series_settings(&ids[520], Some("FiveTwenty"), None, None)
            .unwrap();
        let map = db.get_user_series_prefs_map(&ids);
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get(&ids[0]).and_then(|p| p.name.as_deref()),
            Some("Zero")
        );
        assert_eq!(
            map.get(&ids[520]).and_then(|p| p.name.as_deref()),
            Some("FiveTwenty")
        );

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn smart_shelves_crud_persists_in_user_db() {
        let (base_dir, db) = open_temp_user_db("ar_userdb_smart_shelves");
        assert!(db.list_smart_shelves().is_empty());

        let saved = db
            .save_smart_shelf(
                "scifi-stories",
                "Sci-Fi Short Stories",
                "short stories",
                "popular",
                r#"{"pack":"pulps","tag":"science fiction"}"#,
            )
            .unwrap();
        assert_eq!(saved.id, "scifi-stories");

        let list = db.list_smart_shelves();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Sci-Fi Short Stories");
        assert_eq!(list[0].query, "short stories");

        assert!(db.delete_smart_shelf("scifi-stories").unwrap());
        assert!(!db.delete_smart_shelf("scifi-stories").unwrap());
        assert!(db.list_smart_shelves().is_empty());

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
