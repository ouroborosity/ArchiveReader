use crate::featured::FEATURED_MAGAZINES;
use crate::user_db::{UserDb, UserIssueOverrideRow};
use archive_core::language::normalize_language;
use archive_core::paths::AppPaths;
use archive_core::types::{IssueRow, SeriesRow};
use regex::Regex;
use rusqlite::{params_from_iter, types::Value, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{LazyLock, Mutex};

static NON_WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\s]").unwrap());
static STOP_WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:the|and|for|magazine)$").unwrap());

#[derive(Debug, Clone, Default)]
pub struct SeriesSearchFilters {
    pub decade: Option<String>,
    pub min_issues: Option<i64>,
    pub topic: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub open_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogInfo {
    pub available: bool,
    pub version: Option<String>,
    pub built_at: Option<i64>,
    pub last_full_sync_date: Option<String>,
    pub issue_count: i64,
    pub series_count: i64,
    pub series_count_over_5: i64,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AvailableFilters {
    pub topics: Vec<String>,
    pub countries: Vec<String>,
    pub languages: Vec<String>,
    pub publishers: Vec<String>,
}

pub struct FeaturedEntry {
    pub issue_count: i64,
    pub cover_identifier: Option<String>,
}

pub struct CatalogReader {
    paths: AppPaths,
    conn: Mutex<Option<Connection>>,
    language_reverse_map: Mutex<Option<HashMap<String, Vec<String>>>>,
    available_filters_cache: Mutex<Option<AvailableFilters>>,
}

impl CatalogReader {
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            conn: Mutex::new(None),
            language_reverse_map: Mutex::new(None),
            available_filters_cache: Mutex::new(None),
        }
    }

    fn ensure_catalog_file(&self) {
        if !self.paths.catalog_db_path.exists() && self.paths.legacy_db_path.exists() {
            if let Ok(legacy) = Connection::open(&self.paths.legacy_db_path) {
                let _ = legacy.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
            let _ = fs::copy(&self.paths.legacy_db_path, &self.paths.catalog_db_path);
        }
    }

    pub fn close(&self) {
        *self.language_reverse_map.lock().unwrap() = None;
        *self.available_filters_cache.lock().unwrap() = None;
        *self.conn.lock().unwrap() = None;
    }

    pub fn reload(&self) {
        self.close();
        let _ = self.with_conn(|_| ());
    }

    fn with_conn<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&Connection) -> R,
    {
        let mut guard = self.conn.lock().unwrap();
        if guard.is_none() {
            self.ensure_catalog_file();
            if !self.paths.catalog_db_path.exists() {
                return None;
            }
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let conn = Connection::open_with_flags(&self.paths.catalog_db_path, flags).ok()?;
            let _ = conn.execute_batch(
                "PRAGMA busy_timeout = 10000;
                 PRAGMA cache_size = -16000;
                 PRAGMA temp_store = MEMORY;
                 PRAGMA mmap_size = 67108864;",
            );
            *guard = Some(conn);
        }
        guard.as_ref().map(f)
    }

    pub fn get_catalog_info(&self) -> CatalogInfo {
        let db_size_bytes = fs::metadata(&self.paths.catalog_db_path)
            .map(|m| m.len())
            .unwrap_or(0);

        let Some(info) = self.with_conn(|db| {
            let get_meta = |key: &str| -> Option<String> {
                db.query_row("SELECT value FROM sync_state WHERE key = ?", [key], |r| {
                    r.get(0)
                })
                .optional()
                .ok()
                .flatten()
            };

            let issue_count: i64 = db
                .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))
                .unwrap_or(0);
            let series_count: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM series WHERE issue_count > 0",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let series_count_over_5: i64 = db
                .query_row(
                    "SELECT COUNT(*) FROM series WHERE issue_count > 5",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let built_at = get_meta("catalog_built_at")
                .or_else(|| get_meta("scrape_last_at"))
                .and_then(|s| s.parse::<i64>().ok());

            CatalogInfo {
                available: true,
                version: get_meta("catalog_version"),
                built_at,
                last_full_sync_date: get_meta("last_full_sync_date"),
                issue_count,
                series_count,
                series_count_over_5,
                db_size_bytes,
            }
        }) else {
            return CatalogInfo {
                available: false,
                version: None,
                built_at: None,
                last_full_sync_date: None,
                issue_count: 0,
                series_count: 0,
                series_count_over_5: 0,
                db_size_bytes: 0,
            };
        };

        info
    }

    fn overlay_series_pref(&self, user_db: &UserDb, mut row: SeriesRow) -> SeriesRow {
        if let Some(pref) = user_db.get_user_series_pref(&row.id) {
            if let Some(v) = pref.name {
                row.name = v;
            }
            if let Some(v) = pref.cadence {
                row.cadence = v;
            }
            if let Some(v) = pref.timeline_mode {
                row.timeline_mode = v;
            }
            if let Some(v) = pref.wiki_status {
                row.wiki_status = v;
            }
            if pref.wiki_title.is_some() {
                row.wiki_title = pref.wiki_title;
            }
            if pref.wiki_summary.is_some() {
                row.wiki_summary = pref.wiki_summary;
            }
            if pref.wiki_url.is_some() {
                row.wiki_url = pref.wiki_url;
            }
            if pref.wiki_thumbnail.is_some() {
                row.wiki_thumbnail = pref.wiki_thumbnail;
            }
            if pref.wiki_wikidata_id.is_some() {
                row.wiki_wikidata_id = pref.wiki_wikidata_id;
            }
            if pref.wiki_facts_json.is_some() {
                row.wiki_facts_json = pref.wiki_facts_json;
            }
            if pref.topics.is_some() {
                row.topics = pref.topics;
            }
            if pref.country.is_some() {
                row.country = pref.country;
            }
            if pref.language.is_some() {
                row.language = pref.language;
            }
        }
        row
    }

    pub fn get_series_by_id(&self, user_db: &UserDb, id: &str) -> Option<SeriesRow> {
        let row = self.with_conn(|db| {
            db.query_row(
                &format!("SELECT {SERIES_COLS} FROM series WHERE id = ?"),
                [id],
                row_to_series,
            )
            .optional()
            .ok()
            .flatten()
        })??;
        Some(self.overlay_series_pref(user_db, row))
    }

    pub fn get_issues_for_series(&self, user_db: &UserDb, series_id: &str) -> Vec<IssueRow> {
        let merged_sources = user_db.get_sources_merged_into(series_id);
        let mut all_ids = Vec::with_capacity(1 + merged_sources.len());
        all_ids.push(series_id.to_string());
        all_ids.extend(merged_sources);

        let mut rows: Vec<IssueRow> = self
            .with_conn(|db| {
                let mut collected = Vec::new();
                for chunk in all_ids.chunks(500) {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql = format!(
                        "SELECT {ISSUE_COLS} FROM issues WHERE series_id IN ({placeholders})"
                    );
                    let mut stmt = match db.prepare(&sql) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                    if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_issue) {
                        collected.extend(iter.filter_map(Result::ok));
                    };
                }
                collected
            })
            .unwrap_or_default();

        rows.sort_by(|a, b| {
            a.pub_year
                .unwrap_or(9999)
                .cmp(&b.pub_year.unwrap_or(9999))
                .then_with(|| a.pub_month.unwrap_or(99).cmp(&b.pub_month.unwrap_or(99)))
                .then_with(|| {
                    a.issue_number
                        .unwrap_or(999_999)
                        .cmp(&b.issue_number.unwrap_or(999_999))
                })
                .then_with(|| b.downloads.cmp(&a.downloads))
        });

        let idents: Vec<String> = rows.iter().map(|r| r.identifier.clone()).collect();
        let overrides = user_db.get_user_issue_overrides_map(&idents);

        rows.into_iter()
            .map(|mut r| {
                if let Some(ov) = overrides.get(&r.identifier) {
                    apply_issue_override(&mut r, ov);
                }
                r
            })
            .collect()
    }

    pub fn get_issue_by_id(&self, user_db: &UserDb, identifier: &str) -> Option<IssueRow> {
        let mut row = self
            .with_conn(|db| {
                db.query_row(
                    &format!("SELECT {ISSUE_COLS} FROM issues WHERE identifier = ?"),
                    [identifier],
                    row_to_issue,
                )
                .optional()
                .ok()
                .flatten()
            })
            .flatten()?;
        let overrides = user_db.get_user_issue_overrides_map(&[identifier.to_string()]);
        if let Some(ov) = overrides.get(&row.identifier) {
            apply_issue_override(&mut row, ov);
        }
        Some(row)
    }

    pub fn get_issues_by_ids(
        &self,
        user_db: &UserDb,
        identifiers: &[String],
    ) -> HashMap<String, IssueRow> {
        if identifiers.is_empty() {
            return HashMap::new();
        }
        let mut map: HashMap<String, IssueRow> = self
            .with_conn(|db| {
                let mut collected = HashMap::new();
                for chunk in identifiers.chunks(500) {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql = format!(
                        "SELECT {ISSUE_COLS} FROM issues WHERE identifier IN ({placeholders})"
                    );
                    let mut stmt = match db.prepare(&sql) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                    if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_issue) {
                        for row in iter.filter_map(Result::ok) {
                            collected.insert(row.identifier.clone(), row);
                        }
                    };
                }
                collected
            })
            .unwrap_or_default();

        let idents: Vec<String> = map.keys().cloned().collect();
        let overrides = user_db.get_user_issue_overrides_map(&idents);
        for (id, ov) in overrides {
            if let Some(row) = map.get_mut(&id) {
                apply_issue_override(row, &ov);
            }
        }
        map
    }

    pub fn get_series_by_ids(
        &self,
        user_db: &UserDb,
        ids: &[String],
    ) -> HashMap<String, SeriesRow> {
        if ids.is_empty() {
            return HashMap::new();
        }
        let rows: Vec<SeriesRow> = self
            .with_conn(|db| {
                let mut collected = Vec::new();
                for chunk in ids.chunks(500) {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql =
                        format!("SELECT {SERIES_COLS} FROM series WHERE id IN ({placeholders})");
                    let mut stmt = match db.prepare(&sql) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                    if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_series) {
                        collected.extend(iter.filter_map(Result::ok));
                    };
                }
                collected
            })
            .unwrap_or_default();

        rows.into_iter()
            .map(|r| {
                let id = r.id.clone();
                (id, self.overlay_series_pref(user_db, r))
            })
            .collect()
    }

    fn get_language_reverse_map(&self, db: &Connection) -> HashMap<String, Vec<String>> {
        {
            let guard = self.language_reverse_map.lock().unwrap();
            if let Some(ref map) = *guard {
                return map.clone();
            }
        }
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        if let Ok(mut stmt) = db.prepare(
            "SELECT DISTINCT language FROM series WHERE language IS NOT NULL AND language != '' AND issue_count > 0",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for val in rows.flatten() {
                    let mut seen_for_row = HashSet::new();
                    for part in val.split(',') {
                        let Some(norm) = normalize_language(Some(part)) else {
                            continue;
                        };
                        let key = norm.to_lowercase();
                        if seen_for_row.insert(key.clone()) {
                            map.entry(key).or_default().push(val.clone());
                        }
                    }
                }
            }
        }
        *self.language_reverse_map.lock().unwrap() = Some(map.clone());
        map
    }

    pub fn search_series_local(
        &self,
        user_db: &UserDb,
        query: &str,
        sort: &str,
        filters: &SeriesSearchFilters,
    ) -> Vec<SeriesRow> {
        let trimmed = query.trim();
        let order_by = match sort {
            "name" => "s.sort_name ASC",
            "year" => "COALESCE(s.first_year, 9999) ASC, s.sort_name ASC",
            "issues" => "s.issue_count DESC, s.sort_name ASC",
            _ => "s.total_downloads DESC, s.issue_count DESC",
        };

        let merged_away = user_db.get_merged_source_ids_set();

        let rows: Vec<SeriesRow> = self
            .with_conn(|db| {
                let mut where_clauses = vec!["s.issue_count > 0".to_string()];
                let mut params: Vec<Value> = Vec::new();

                if filters.open_only {
                    where_clauses.push("s.open_issue_count > 0".to_string());
                }
                if let Some(min_issues) = filters.min_issues {
                    if min_issues > 1 {
                        where_clauses.push("s.issue_count >= ?".to_string());
                        params.push(Value::from(min_issues));
                    }
                }
                if let Some(ref decade) = filters.decade {
                    if !decade.is_empty() {
                        if decade == "pre1950" {
                            where_clauses
                                .push("s.first_year IS NOT NULL AND s.first_year < 1950".to_string());
                        } else if decade == "2020" {
                            where_clauses
                                .push("COALESCE(s.last_year, s.first_year) >= 2020".to_string());
                        } else if let Ok(dec) = decade.parse::<i64>() {
                            where_clauses.push(
                                "s.first_year IS NOT NULL AND s.first_year <= ? AND COALESCE(s.last_year, s.first_year) >= ?".to_string(),
                            );
                            params.push(Value::from(dec + 9));
                            params.push(Value::from(dec));
                        }
                    }
                }
                if let Some(ref topic) = filters.topic {
                    if !topic.is_empty() {
                        where_clauses.push(
                            "(LOWER(COALESCE(s.topics, '')) LIKE ? OR LOWER(COALESCE(s.description, '')) LIKE ?)".to_string(),
                        );
                        let pat = format!("%{}%", topic.to_lowercase());
                        params.push(Value::from(pat.clone()));
                        params.push(Value::from(pat));
                    }
                }
                if let Some(ref country) = filters.country {
                    if !country.is_empty() {
                        where_clauses
                            .push("LOWER(COALESCE(s.country, '')) LIKE ?".to_string());
                        params.push(Value::from(format!("%{}%", country.to_lowercase())));
                    }
                }
                if let Some(ref language) = filters.language {
                    if !language.is_empty() {
                        let norm_lang = normalize_language(Some(language))
                            .unwrap_or_else(|| language.trim().to_string());
                        let rev_map = self.get_language_reverse_map(db);
                        if let Some(raw_values) = rev_map.get(&norm_lang.to_lowercase()) {
                            if !raw_values.is_empty() {
                                let ph = vec!["?"; raw_values.len()].join(", ");
                                where_clauses.push(format!("s.language IN ({ph})"));
                                for rv in raw_values {
                                    params.push(Value::from(rv.clone()));
                                }
                            }
                        } else {
                            where_clauses
                                .push("LOWER(COALESCE(s.language, '')) LIKE ?".to_string());
                            params.push(Value::from(format!("%{}%", language.to_lowercase())));
                        }
                    }
                }
                if let Some(ref publisher) = filters.publisher {
                    if !publisher.is_empty() {
                        where_clauses
                            .push("LOWER(COALESCE(s.publisher, '')) LIKE ?".to_string());
                        params.push(Value::from(format!("%{}%", publisher.to_lowercase())));
                    }
                }

                let where_sql = where_clauses.join(" AND ");

                let run_like_fallback = |db: &Connection, p: &[Value]| -> Vec<SeriesRow> {
                    let sql = format!(
                        "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} AND s.name LIKE ? ORDER BY {order_by} LIMIT 120"
                    );
                    let mut p2 = p.to_vec();
                    p2.push(Value::from(format!("%{trimmed}%")));
                    db.prepare(&sql)
                        .and_then(|mut st| {
                            st.query_map(params_from_iter(p2), row_to_series)
                                .map(|it| it.filter_map(Result::ok).collect())
                        })
                        .unwrap_or_default()
                };

                if trimmed.is_empty() {
                    let sql = format!(
                        "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} ORDER BY {order_by} LIMIT 220"
                    );
                    db.prepare(&sql)
                        .and_then(|mut st| {
                            st.query_map(params_from_iter(params), row_to_series)
                                .map(|it| it.filter_map(Result::ok).collect())
                        })
                        .unwrap_or_default()
                } else {
                    let cleaned = NON_WORD_RE.replace_all(trimmed, " ");
                    let tokens: Vec<String> = cleaned
                        .split_whitespace()
                        .filter(|t| !t.is_empty())
                        .map(|t| format!("{t}*"))
                        .collect();
                    if tokens.is_empty() {
                        run_like_fallback(db, &params)
                    } else {
                        let fts_query = tokens.join(" ");
                        let sql = format!(
                            "SELECT {SERIES_COLS_S} FROM series s
                             JOIN series_fts f ON s.id = f.series_id
                             WHERE series_fts MATCH ? AND {where_sql}
                             ORDER BY {order_by}
                             LIMIT 120"
                        );
                        let mut p_fts = Vec::with_capacity(1 + params.len());
                        p_fts.push(Value::from(fts_query));
                        p_fts.extend(params.clone());

                        match db.prepare(&sql).and_then(|mut st| {
                            st.query_map(params_from_iter(p_fts), row_to_series)
                                .map(|it| it.filter_map(Result::ok).collect::<Vec<_>>())
                        }) {
                            Ok(r) => r,
                            Err(_) => run_like_fallback(db, &params),
                        }
                    }
                }
            })
            .unwrap_or_default();

        rows.into_iter()
            .filter(|r| !merged_away.contains(&r.id))
            .map(|r| self.overlay_series_pref(user_db, r))
            .collect()
    }

    pub fn get_available_filters(&self) -> AvailableFilters {
        if let Some(cached) = self.available_filters_cache.lock().unwrap().as_ref() {
            return cached.clone();
        }
        let Some(filters) = self.with_conn(|db| {
            let count_facets = |col: &str| -> Vec<String> {
                let sql = format!(
                    "SELECT {col} FROM series WHERE {col} IS NOT NULL AND {col} != '' AND issue_count > 0"
                );
                let mut freq: HashMap<String, usize> = HashMap::new();
                if let Ok(mut stmt) = db.prepare(&sql) {
                    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                        for val in rows.flatten() {
                            for part in val.split(',') {
                                let clean = part.trim();
                                if clean.chars().count() >= 2 {
                                    *freq.entry(clean.to_string()).or_insert(0) += 1;
                                }
                            }
                        }
                    }
                }
                let mut entries: Vec<(String, usize)> = freq.into_iter().collect();
                entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                entries.into_iter().take(30).map(|e| e.0).collect()
            };

            let count_languages = || -> Vec<String> {
                let mut freq: HashMap<String, usize> = HashMap::new();
                if let Ok(mut stmt) = db.prepare(
                    "SELECT language FROM series WHERE language IS NOT NULL AND language != '' AND issue_count > 0",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                        for val in rows.flatten() {
                            let mut seen = HashSet::new();
                            for part in val.split(',') {
                                if let Some(norm) = normalize_language(Some(part)) {
                                    if seen.insert(norm.clone()) {
                                        *freq.entry(norm).or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                let mut entries: Vec<(String, usize)> = freq.into_iter().collect();
                entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                entries.into_iter().take(30).map(|e| e.0).collect()
            };

            AvailableFilters {
                topics: count_facets("topics"),
                countries: count_facets("country"),
                languages: count_languages(),
                publishers: count_facets("publisher"),
            }
        }) else {
            return AvailableFilters {
                topics: Vec::new(),
                countries: Vec::new(),
                languages: Vec::new(),
                publishers: Vec::new(),
            };
        };

        *self.available_filters_cache.lock().unwrap() = Some(filters.clone());
        filters
    }

    pub fn find_merge_candidates(&self, user_db: &UserDb, series_id: &str) -> Vec<SeriesRow> {
        let Some(current) = self.get_series_by_id(user_db, series_id) else {
            return Vec::new();
        };
        let merged_away = user_db.get_merged_source_ids_set();

        self.with_conn(|db| {
            let mut seen = HashSet::new();
            seen.insert(series_id.to_string());
            let mut results: Vec<SeriesRow> = Vec::new();

            let prefix_sql = format!(
                "SELECT {SERIES_COLS} FROM series
                 WHERE id != ? AND issue_count > 0
                   AND (id LIKE ? OR ? LIKE id || '-%')
                 ORDER BY issue_count DESC
                 LIMIT 16"
            );
            if let Ok(mut stmt) = db.prepare(&prefix_sql) {
                let pat = format!("{series_id}-%");
                if let Ok(rows) = stmt.query_map(
                    rusqlite::params![series_id, pat, series_id],
                    row_to_series,
                ) {
                    for r in rows.flatten() {
                        if !merged_away.contains(&r.id) && seen.insert(r.id.clone()) {
                            results.push(r);
                        }
                    }
                }
            }

            let cleaned = NON_WORD_RE.replace_all(&current.name, " ");
            let words: Vec<String> = cleaned
                .split_whitespace()
                .filter(|w| w.chars().count() >= 3 && !STOP_WORD_RE.is_match(w))
                .take(2)
                .map(|w| format!("{w}*"))
                .collect();

            if !words.is_empty() && results.len() < 12 {
                let fts_query = words.join(" AND ");
                let fts_sql = format!(
                    "SELECT {SERIES_COLS_S} FROM series s
                     JOIN series_fts f ON s.id = f.series_id
                     WHERE series_fts MATCH ? AND s.id != ? AND s.issue_count > 0
                     ORDER BY s.issue_count DESC
                     LIMIT 16"
                );
                if let Ok(mut stmt) = db.prepare(&fts_sql) {
                    if let Ok(rows) =
                        stmt.query_map(rusqlite::params![fts_query, series_id], row_to_series)
                    {
                        for r in rows.flatten() {
                            if results.len() >= 12 {
                                break;
                            }
                            if !merged_away.contains(&r.id) && seen.insert(r.id.clone()) {
                                results.push(r);
                            }
                        }
                    }
                }
            }

            results.sort_by(|a, b| b.issue_count.cmp(&a.issue_count));
            results.truncate(12);
            results
        })
        .unwrap_or_default()
    }

    pub fn get_featured_series_map(&self) -> HashMap<String, FeaturedEntry> {
        if FEATURED_MAGAZINES.is_empty() {
            return HashMap::new();
        }
        let placeholders = vec!["?"; FEATURED_MAGAZINES.len()].join(", ");
        let sql = format!(
            "SELECT id, issue_count, cover_identifier FROM series WHERE issue_count > 0 AND id IN ({placeholders})"
        );
        let params: Vec<Value> = FEATURED_MAGAZINES
            .iter()
            .map(|f| Value::from(f.id.to_string()))
            .collect();
        self.with_conn(|db| {
            let mut map = HashMap::with_capacity(FEATURED_MAGAZINES.len());
            if let Ok(mut stmt) = db.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params_from_iter(params), |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                }) {
                    for (id, issue_count, cover_identifier) in rows.flatten() {
                        map.insert(
                            id,
                            FeaturedEntry {
                                issue_count,
                                cover_identifier,
                            },
                        );
                    }
                }
            }
            map
        })
        .unwrap_or_default()
    }
}

const SERIES_COLS: &str = "id, name, sort_name, ia_collection, description, cover_identifier, issue_count, first_year, last_year, cadence, timeline_mode, wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id, wiki_facts_json, wiki_status, wiki_fetched_at, topics, country, language, publisher, total_downloads, open_issue_count, updated_at";
const SERIES_COLS_S: &str = "s.id, s.name, s.sort_name, s.ia_collection, s.description, s.cover_identifier, s.issue_count, s.first_year, s.last_year, s.cadence, s.timeline_mode, s.wiki_title, s.wiki_summary, s.wiki_url, s.wiki_thumbnail, s.wiki_wikidata_id, s.wiki_facts_json, s.wiki_status, s.wiki_fetched_at, s.topics, s.country, s.language, s.publisher, s.total_downloads, s.open_issue_count, s.updated_at";
const ISSUE_COLS: &str = "identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day, volume, issue_number, issue_number_end, is_special, special_label, downloads, access_restricted, collections_json, user_override, created_at";

fn row_to_series(r: &rusqlite::Row<'_>) -> rusqlite::Result<SeriesRow> {
    Ok(SeriesRow {
        id: r.get(0)?,
        name: r.get(1)?,
        sort_name: r.get(2)?,
        ia_collection: r.get(3)?,
        description: r.get(4)?,
        cover_identifier: r.get(5)?,
        issue_count: r.get(6)?,
        first_year: r.get(7)?,
        last_year: r.get(8)?,
        cadence: r.get(9)?,
        timeline_mode: r.get(10)?,
        wiki_title: r.get(11)?,
        wiki_summary: r.get(12)?,
        wiki_url: r.get(13)?,
        wiki_thumbnail: r.get(14)?,
        wiki_wikidata_id: r.get(15)?,
        wiki_facts_json: r.get(16)?,
        wiki_status: r.get(17)?,
        wiki_fetched_at: r.get(18)?,
        topics: r.get(19)?,
        country: r.get(20)?,
        language: r.get(21)?,
        publisher: r.get(22)?,
        total_downloads: r.get(23)?,
        open_issue_count: r.get(24)?,
        updated_at: r.get(25)?,
    })
}

fn row_to_issue(r: &rusqlite::Row<'_>) -> rusqlite::Result<IssueRow> {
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
}

fn apply_issue_override(r: &mut IssueRow, ov: &UserIssueOverrideRow) {
    if ov.pub_year.is_some() {
        r.pub_year = ov.pub_year;
    }
    if ov.pub_month.is_some() {
        r.pub_month = ov.pub_month;
    }
    if ov.pub_month_end.is_some() {
        r.pub_month_end = ov.pub_month_end;
    }
    if ov.volume.is_some() {
        r.volume = ov.volume;
    }
    if ov.issue_number.is_some() {
        r.issue_number = ov.issue_number;
    }
    if let Some(sp) = ov.is_special {
        r.is_special = sp;
    }
    if ov.special_label.is_some() {
        r.special_label = ov.special_label.clone();
    }
}
