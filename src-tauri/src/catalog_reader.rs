use crate::featured::FEATURED_MAGAZINES;
use crate::user_db::{UserDb, UserIssueOverrideRow};
use archive_core::language::normalize_language;
use archive_core::packs::{
    parse_pack_id_from_filename, PackMeta, SYNC_KEY_PACK_CATEGORIES_JSON,
    SYNC_KEY_PACK_DEFAULT_INSTALLED, SYNC_KEY_PACK_DESCRIPTION, SYNC_KEY_PACK_ID,
    SYNC_KEY_PACK_LABEL,
};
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

#[derive(Debug, Clone, Default)]
pub struct SeriesSearchFilters {
    pub pack: Option<String>,
    pub decade: Option<String>,
    pub min_issues: Option<i64>,
    pub category: Option<String>,
    pub tag: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub open_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPackInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub default_installed: bool,
    pub categories: Vec<String>,
    pub version: Option<String>,
    pub built_at: Option<i64>,
    pub issue_count: i64,
    pub series_count: i64,
    pub db_size_bytes: u64,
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
    pub installed_packs: Vec<InstalledPackInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AvailableFilters {
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub countries: Vec<String>,
    pub languages: Vec<String>,
    pub publishers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSearchHit {
    pub identifier: String,
    pub series_id: String,
    pub series_name: String,
    pub pack_id: String,
    pub title: String,
    pub pub_year: Option<i64>,
    pub pub_month: Option<i64>,
    pub volume: Option<i64>,
    pub issue_number: Option<i64>,
    pub downloads: i64,
    pub access_restricted: i64,
    pub tags: Option<String>,
    pub description: Option<String>,
}

pub struct FeaturedEntry {
    pub issue_count: i64,
    pub cover_identifier: Option<String>,
}

struct PackHandle {
    meta: PackMeta,
    conn: Connection,
    version: Option<String>,
    built_at: Option<i64>,
    issue_count: i64,
    series_count: i64,
    series_count_over_5: i64,
    db_size_bytes: u64,
    language_reverse_map: HashMap<String, Vec<String>>,
}

impl PackHandle {
    fn info(&self) -> InstalledPackInfo {
        InstalledPackInfo {
            id: self.meta.id.clone(),
            label: self.meta.label.clone(),
            description: self.meta.description.clone(),
            default_installed: self.meta.default_installed,
            categories: self.meta.categories.clone(),
            version: self.version.clone(),
            built_at: self.built_at,
            issue_count: self.issue_count,
            series_count: self.series_count,
            db_size_bytes: self.db_size_bytes,
        }
    }
}

pub struct CatalogReader {
    paths: AppPaths,
    packs: Mutex<Option<HashMap<String, PackHandle>>>,
    available_filters_cache: Mutex<HashMap<String, AvailableFilters>>,
}

fn humanize_pack_id(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_sync_state(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM sync_state WHERE key = ?", [key], |r| {
        r.get(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn open_pack_handle(pack_id: &str, path: &std::path::Path) -> Option<PackHandle> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).ok()?;
    let _ = conn.execute_batch(
        "PRAGMA busy_timeout = 10000;
         PRAGMA cache_size = -16000;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 67108864;",
    );

    let id = read_sync_state(&conn, SYNC_KEY_PACK_ID)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| pack_id.to_string());
    let label = read_sync_state(&conn, SYNC_KEY_PACK_LABEL)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| humanize_pack_id(pack_id));
    let description = read_sync_state(&conn, SYNC_KEY_PACK_DESCRIPTION).unwrap_or_default();
    let default_installed = read_sync_state(&conn, SYNC_KEY_PACK_DEFAULT_INSTALLED)
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1");
    let categories: Vec<String> = read_sync_state(&conn, SYNC_KEY_PACK_CATEGORIES_JSON)
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec!["General".to_string()]);

    let version = read_sync_state(&conn, "catalog_version");
    let built_at = read_sync_state(&conn, "catalog_built_at")
        .or_else(|| read_sync_state(&conn, "scrape_last_at"))
        .and_then(|s| s.parse::<i64>().ok());

    let issue_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))
        .unwrap_or(0);
    let series_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM series WHERE issue_count > 0",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let series_count_over_5: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM series WHERE issue_count > 5",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let db_size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    let mut language_reverse_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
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
                        language_reverse_map
                            .entry(key)
                            .or_default()
                            .push(val.clone());
                    }
                }
            }
        }
    }

    Some(PackHandle {
        meta: PackMeta {
            id,
            label,
            description,
            default_installed,
            categories,
        },
        conn,
        version,
        built_at,
        issue_count,
        series_count,
        series_count_over_5,
        db_size_bytes,
        language_reverse_map,
    })
}

fn sort_installed_packs(list: &mut [InstalledPackInfo]) {
    list.sort_by(|a, b| {
        b.default_installed
            .cmp(&a.default_installed)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });
}

fn append_common_series_filters(
    where_clauses: &mut Vec<String>,
    params: &mut Vec<Value>,
    filters: &SeriesSearchFilters,
    handle: &PackHandle,
) {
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
                where_clauses.push("s.first_year IS NOT NULL AND s.first_year < 1950".to_string());
            } else if decade == "2020" {
                where_clauses.push("COALESCE(s.last_year, s.first_year) >= 2020".to_string());
            } else if let Ok(dec) = decade.parse::<i64>() {
                where_clauses.push(
                    "s.first_year IS NOT NULL AND s.first_year <= ? AND COALESCE(s.last_year, s.first_year) >= ?".to_string(),
                );
                params.push(Value::from(dec + 9));
                params.push(Value::from(dec));
            }
        }
    }
    if let Some(ref category) = filters.category {
        if !category.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.categories, '')) LIKE ?".to_string());
            params.push(Value::from(format!("%{}%", category.to_lowercase())));
        }
    }
    if let Some(ref tag) = filters.tag {
        let trimmed = tag.trim();
        if !trimmed.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.tags, '')) LIKE ?".to_string());
            params.push(Value::from(format!("%{}%", trimmed.to_lowercase())));
        }
    }
    if let Some(ref country) = filters.country {
        if !country.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.country, '')) LIKE ?".to_string());
            params.push(Value::from(format!("%{}%", country.to_lowercase())));
        }
    }
    if let Some(ref language) = filters.language {
        if !language.is_empty() {
            let norm_lang = normalize_language(Some(language))
                .unwrap_or_else(|| language.trim().to_string());
            if let Some(raw_values) = handle.language_reverse_map.get(&norm_lang.to_lowercase()) {
                if !raw_values.is_empty() {
                    let ph = vec!["?"; raw_values.len()].join(", ");
                    where_clauses.push(format!("s.language IN ({ph})"));
                    for rv in raw_values {
                        params.push(Value::from(rv.clone()));
                    }
                }
            } else {
                where_clauses.push("LOWER(COALESCE(s.language, '')) LIKE ?".to_string());
                params.push(Value::from(format!("%{}%", language.to_lowercase())));
            }
        }
    }
    if let Some(ref publisher) = filters.publisher {
        if !publisher.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.publisher, '')) LIKE ?".to_string());
            params.push(Value::from(format!("%{}%", publisher.to_lowercase())));
        }
    }
}

fn build_fts_prefix_query(trimmed: &str) -> Option<String> {
    let cleaned = NON_WORD_RE.replace_all(trimmed, " ");
    let tokens: Vec<String> = cleaned
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| format!("{t}*"))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

impl CatalogReader {
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            packs: Mutex::new(None),
            available_filters_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn close(&self) {
        self.available_filters_cache.lock().unwrap().clear();
        *self.packs.lock().unwrap() = None;
    }

    pub fn reload(&self) {
        self.close();
        self.with_packs(|_| ());
    }

    fn discover_packs(&self) -> HashMap<String, PackHandle> {
        let mut map = HashMap::new();
        let Ok(entries) = fs::read_dir(&self.paths.data_dir) else {
            return map;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(pack_id) = parse_pack_id_from_filename(filename) else {
                continue;
            };
            if let Some(handle) = open_pack_handle(pack_id, &path) {
                map.insert(pack_id.to_string(), handle);
            }
        }
        map
    }

    fn with_packs<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&HashMap<String, PackHandle>) -> R,
    {
        let mut guard = self.packs.lock().unwrap();
        if guard.is_none() {
            *guard = Some(self.discover_packs());
        }
        f(guard.as_ref().unwrap())
    }

    pub fn get_installed_packs(&self) -> Vec<InstalledPackInfo> {
        let mut list: Vec<InstalledPackInfo> = self.with_packs(|packs| {
            packs.values().map(PackHandle::info).collect()
        });
        sort_installed_packs(&mut list);
        list
    }

    pub fn get_catalog_info(&self) -> CatalogInfo {
        let mut installed_packs = self.get_installed_packs();
        sort_installed_packs(&mut installed_packs);
        let available = !installed_packs.is_empty();
        let issue_count: i64 = installed_packs.iter().map(|p| p.issue_count).sum();
        let series_count: i64 = installed_packs.iter().map(|p| p.series_count).sum();
        let series_count_over_5: i64 = self.with_packs(|packs| {
            packs.values().map(|p| p.series_count_over_5).sum()
        });
        let db_size_bytes: u64 = installed_packs.iter().map(|p| p.db_size_bytes).sum();
        let built_at = installed_packs.iter().filter_map(|p| p.built_at).max();
        let version = installed_packs
            .iter()
            .find(|p| p.default_installed)
            .or_else(|| installed_packs.first())
            .and_then(|p| p.version.clone());

        CatalogInfo {
            available,
            version,
            built_at,
            last_full_sync_date: None,
            issue_count,
            series_count,
            series_count_over_5,
            db_size_bytes,
            installed_packs,
        }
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
        let row = self.with_packs(|packs| {
            for handle in packs.values() {
                if let Ok(Some(row)) = handle
                    .conn
                    .query_row(
                        &format!("SELECT {SERIES_COLS} FROM series WHERE id = ?"),
                        [id],
                        row_to_series,
                    )
                    .optional()
                {
                    return Some(row);
                }
            }
            None
        })?;
        Some(self.overlay_series_pref(user_db, row))
    }

    pub fn get_issues_for_series(&self, user_db: &UserDb, series_id: &str) -> Vec<IssueRow> {
        let mut rows: Vec<IssueRow> = self.with_packs(|packs| {
            let mut collected = Vec::new();
            for handle in packs.values() {
                let sql = format!("SELECT {ISSUE_COLS} FROM issues WHERE series_id = ?");
                if let Ok(mut stmt) = handle.conn.prepare(&sql) {
                    if let Ok(iter) = stmt.query_map([series_id], row_to_issue) {
                        collected.extend(iter.filter_map(Result::ok));
                    }
                }
                if !collected.is_empty() {
                    break;
                }
            }
            collected
        });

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
        let mut row = self.with_packs(|packs| {
            for handle in packs.values() {
                if let Ok(Some(row)) = handle
                    .conn
                    .query_row(
                        &format!("SELECT {ISSUE_COLS} FROM issues WHERE identifier = ?"),
                        [identifier],
                        row_to_issue,
                    )
                    .optional()
                {
                    return Some(row);
                }
            }
            None
        })?;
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
        let mut map: HashMap<String, IssueRow> = self.with_packs(|packs| {
            let mut collected = HashMap::new();
            for handle in packs.values() {
                for chunk in identifiers.chunks(500) {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql = format!(
                        "SELECT {ISSUE_COLS} FROM issues WHERE identifier IN ({placeholders})"
                    );
                    let mut stmt = match handle.conn.prepare(&sql) {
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
            }
            collected
        });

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
        let rows: Vec<SeriesRow> = self.with_packs(|packs| {
            let mut collected = Vec::new();
            for handle in packs.values() {
                for chunk in ids.chunks(500) {
                    let placeholders = vec!["?"; chunk.len()].join(", ");
                    let sql =
                        format!("SELECT {SERIES_COLS} FROM series WHERE id IN ({placeholders})");
                    let mut stmt = match handle.conn.prepare(&sql) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                    if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_series) {
                        collected.extend(iter.filter_map(Result::ok));
                    };
                }
            }
            collected
        });

        rows.into_iter()
            .map(|r| {
                let id = r.id.clone();
                (id, self.overlay_series_pref(user_db, r))
            })
            .collect()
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
        let limit = if trimmed.is_empty() { 220usize } else { 120usize };

        let mut rows: Vec<SeriesRow> = self.with_packs(|packs| {
            let mut collected = Vec::new();
            for (pack_id, handle) in packs {
                if let Some(ref filter_pack) = filters.pack {
                    if !filter_pack.is_empty() && filter_pack != pack_id {
                        continue;
                    }
                }

                let mut where_clauses = vec!["s.issue_count > 0".to_string()];
                let mut params: Vec<Value> = Vec::new();
                append_common_series_filters(&mut where_clauses, &mut params, filters, handle);
                let where_sql = where_clauses.join(" AND ");

                let run_like_fallback = |db: &Connection, p: &[Value]| -> Vec<SeriesRow> {
                    let sql = format!(
                        "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} AND s.name LIKE ? ORDER BY {order_by} LIMIT {limit}"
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

                let pack_rows = if trimmed.is_empty() {
                    let sql = format!(
                        "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} ORDER BY {order_by} LIMIT {limit}"
                    );
                    handle
                        .conn
                        .prepare(&sql)
                        .and_then(|mut st| {
                            st.query_map(params_from_iter(params), row_to_series)
                                .map(|it| it.filter_map(Result::ok).collect())
                        })
                        .unwrap_or_default()
                } else if let Some(fts_query) = build_fts_prefix_query(trimmed) {
                    let sql = format!(
                        "SELECT {SERIES_COLS_S} FROM series s
                         JOIN series_fts f ON s.rowid = f.rowid
                         WHERE series_fts MATCH ? AND {where_sql}
                         ORDER BY {order_by}
                         LIMIT {limit}"
                    );
                    let mut p_fts = Vec::with_capacity(1 + params.len());
                    p_fts.push(Value::from(fts_query));
                    p_fts.extend(params.clone());
                    match handle.conn.prepare(&sql).and_then(|mut st| {
                        st.query_map(params_from_iter(p_fts), row_to_series)
                            .map(|it| it.filter_map(Result::ok).collect::<Vec<_>>())
                    }) {
                        Ok(r) => r,
                        Err(_) => run_like_fallback(&handle.conn, &params),
                    }
                } else {
                    run_like_fallback(&handle.conn, &params)
                };

                collected.extend(pack_rows);
            }
            collected
        });

        rows.sort_by(|a, b| match sort {
            "name" => a.sort_name.cmp(&b.sort_name),
            "year" => a
                .first_year
                .unwrap_or(9999)
                .cmp(&b.first_year.unwrap_or(9999))
                .then_with(|| a.sort_name.cmp(&b.sort_name)),
            "issues" => b
                .issue_count
                .cmp(&a.issue_count)
                .then_with(|| a.sort_name.cmp(&b.sort_name)),
            _ => b
                .total_downloads
                .cmp(&a.total_downloads)
                .then_with(|| b.issue_count.cmp(&a.issue_count)),
        });

        let mut seen_ids = HashSet::with_capacity(rows.len());
        rows.retain(|r| seen_ids.insert(r.id.clone()));
        rows.truncate(limit);

        rows.into_iter()
            .map(|r| self.overlay_series_pref(user_db, r))
            .collect()
    }

    pub fn search_issues_local(
        &self,
        user_db: &UserDb,
        query: &str,
        filters: &SeriesSearchFilters,
        limit: usize,
        offset: usize,
    ) -> Vec<IssueSearchHit> {
        let trimmed = query.trim();
        let Some(fts_query) = build_fts_prefix_query(trimmed) else {
            return Vec::new();
        };
        let clamped_limit = limit.clamp(1, 100);
        let fetch_limit = clamped_limit + offset;

        let mut scored: Vec<(f64, IssueSearchHit)> = self.with_packs(|packs| {
            let mut collected = Vec::new();
            for (pack_id, handle) in packs {
                if let Some(ref filter_pack) = filters.pack {
                    if !filter_pack.is_empty() && filter_pack != pack_id {
                        continue;
                    }
                }

                let mut where_clauses = vec!["s.issue_count > 0".to_string()];
                let mut params: Vec<Value> = Vec::new();
                append_common_series_filters(&mut where_clauses, &mut params, filters, handle);
                if filters.open_only {
                    where_clauses.push("i.access_restricted = 0".to_string());
                }
                let where_sql = where_clauses.join(" AND ");

                // Weighted BM25 across external-content issues_fts(title, tags, description).
                let sql = format!(
                    "SELECT i.identifier, i.series_id, s.name, i.title, i.pub_year, i.pub_month,
                            i.volume, i.issue_number, i.downloads, i.access_restricted, i.tags,
                            i.description, bm25(issues_fts, 10.0, 5.0, 2.0) AS rank
                     FROM issues_fts
                     JOIN issues i ON i.rowid = issues_fts.rowid
                     JOIN series s ON s.id = i.series_id
                     WHERE issues_fts MATCH ? AND {where_sql}
                     ORDER BY rank ASC, i.downloads DESC
                     LIMIT {fetch_limit}"
                );
                let mut p_fts = Vec::with_capacity(1 + params.len());
                p_fts.push(Value::from(fts_query.clone()));
                p_fts.extend(params);

                if let Ok(mut stmt) = handle.conn.prepare(&sql) {
                    if let Ok(iter) = stmt.query_map(params_from_iter(p_fts), |r| {
                        Ok((
                            r.get::<_, f64>(12)?,
                            IssueSearchHit {
                                identifier: r.get(0)?,
                                series_id: r.get(1)?,
                                series_name: r.get(2)?,
                                pack_id: pack_id.clone(),
                                title: r.get(3)?,
                                pub_year: r.get(4)?,
                                pub_month: r.get(5)?,
                                volume: r.get(6)?,
                                issue_number: r.get(7)?,
                                downloads: r.get(8)?,
                                access_restricted: r.get(9)?,
                                tags: r.get(10)?,
                                description: r.get(11)?,
                            },
                        ))
                    }) {
                        collected.extend(iter.filter_map(Result::ok));
                    }
                }
            }
            collected
        });

        scored.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.1.downloads.cmp(&a.1.downloads))
        });

        let mut seen_idents = HashSet::with_capacity(scored.len());
        let mut page: Vec<IssueSearchHit> = scored
            .into_iter()
            .filter(|(_, hit)| seen_idents.insert(hit.identifier.clone()))
            .skip(offset)
            .take(clamped_limit)
            .map(|(_, hit)| hit)
            .collect();

        if !page.is_empty() {
            let idents: Vec<String> = page.iter().map(|h| h.identifier.clone()).collect();
            let overrides = user_db.get_user_issue_overrides_map(&idents);
            for hit in &mut page {
                if let Some(ov) = overrides.get(&hit.identifier) {
                    if ov.pub_year.is_some() {
                        hit.pub_year = ov.pub_year;
                    }
                    if ov.pub_month.is_some() {
                        hit.pub_month = ov.pub_month;
                    }
                    if ov.volume.is_some() {
                        hit.volume = ov.volume;
                    }
                    if ov.issue_number.is_some() {
                        hit.issue_number = ov.issue_number;
                    }
                }
            }
        }

        page
    }

    pub fn get_available_filters(&self, pack: Option<&str>) -> AvailableFilters {
        let cache_key = pack.unwrap_or("").trim().to_string();
        if let Some(cached) = self.available_filters_cache.lock().unwrap().get(&cache_key) {
            return cached.clone();
        }

        let filters = self.with_packs(|packs| {
            let mut categories: Vec<String> = Vec::new();
            let mut seen_cats: HashSet<String> = HashSet::new();
            let mut tag_freq: HashMap<String, usize> = HashMap::new();
            let mut country_freq: HashMap<String, usize> = HashMap::new();
            let mut language_freq: HashMap<String, usize> = HashMap::new();
            let mut publisher_freq: HashMap<String, usize> = HashMap::new();

            for (pack_id, handle) in packs {
                if !cache_key.is_empty() && cache_key != *pack_id {
                    continue;
                }
                for cat in &handle.meta.categories {
                    if seen_cats.insert(cat.clone()) {
                        categories.push(cat.clone());
                    }
                }

                let count_col = |col: &str, freq: &mut HashMap<String, usize>| {
                    let sql = format!(
                        "SELECT {col} FROM series WHERE {col} IS NOT NULL AND {col} != '' AND issue_count > 0"
                    );
                    if let Ok(mut stmt) = handle.conn.prepare(&sql) {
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
                };
                count_col("country", &mut country_freq);
                count_col("publisher", &mut publisher_freq);
                count_col("tags", &mut tag_freq);

                if let Ok(mut stmt) = handle.conn.prepare(
                    "SELECT language FROM series WHERE language IS NOT NULL AND language != '' AND issue_count > 0",
                ) {
                    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                        for val in rows.flatten() {
                            let mut seen = HashSet::new();
                            for part in val.split(',') {
                                if let Some(norm) = normalize_language(Some(part)) {
                                    if seen.insert(norm.clone()) {
                                        *language_freq.entry(norm).or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let top_n = |freq: HashMap<String, usize>, limit: usize| -> Vec<String> {
                let mut entries: Vec<(String, usize)> = freq.into_iter().collect();
                entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                entries.into_iter().take(limit).map(|e| e.0).collect()
            };

            AvailableFilters {
                categories,
                tags: top_n(tag_freq, 60),
                countries: top_n(country_freq, 30),
                languages: top_n(language_freq, 30),
                publishers: top_n(publisher_freq, 30),
            }
        });

        self.available_filters_cache
            .lock()
            .unwrap()
            .insert(cache_key, filters.clone());
        filters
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
        self.with_packs(|packs| {
            let mut map = HashMap::with_capacity(FEATURED_MAGAZINES.len());
            for handle in packs.values() {
                if let Ok(mut stmt) = handle.conn.prepare(&sql) {
                    if let Ok(rows) = stmt.query_map(params_from_iter(params.clone()), |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    }) {
                        for (id, issue_count, cover_identifier) in rows.flatten() {
                            map.entry(id).or_insert(FeaturedEntry {
                                issue_count,
                                cover_identifier,
                            });
                        }
                    }
                }
            }
            map
        })
    }
}

const SERIES_COLS: &str = "id, name, sort_name, ia_collection, description, cover_identifier, issue_count, first_year, last_year, cadence, timeline_mode, wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id, wiki_facts_json, wiki_status, wiki_fetched_at, content_type, categories, tags, country, language, publisher, total_downloads, open_issue_count, updated_at";
const SERIES_COLS_S: &str = "s.id, s.name, s.sort_name, s.ia_collection, s.description, s.cover_identifier, s.issue_count, s.first_year, s.last_year, s.cadence, s.timeline_mode, s.wiki_title, s.wiki_summary, s.wiki_url, s.wiki_thumbnail, s.wiki_wikidata_id, s.wiki_facts_json, s.wiki_status, s.wiki_fetched_at, s.content_type, s.categories, s.tags, s.country, s.language, s.publisher, s.total_downloads, s.open_issue_count, s.updated_at";
const ISSUE_COLS: &str = "identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day, volume, issue_number, issue_number_end, is_special, special_label, downloads, access_restricted, collections_json, user_override, tags, description, created_at";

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
        content_type: r.get(19)?,
        categories: r.get(20)?,
        tags: r.get(21)?,
        country: r.get(22)?,
        language: r.get(23)?,
        publisher: r.get(24)?,
        total_downloads: r.get(25)?,
        open_issue_count: r.get(26)?,
        updated_at: r.get(27)?,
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
        tags: r.get(17)?,
        description: r.get(18)?,
        created_at: r.get(19)?,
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
    if ov.is_special.is_some() {
        r.is_special = ov.is_special.unwrap_or(0);
    }
    if ov.special_label.is_some() {
        r.special_label = ov.special_label.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_pack(path: &std::path::Path, pack_id: &str, series_rows: &[(&str, &str, i64)], issue_rows: &[(&str, &str, &str)]) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE series (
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
             CREATE VIRTUAL TABLE series_fts USING fts5(
               name, categories, tags, description, publisher,
               content='series', content_rowid='rowid', tokenize='unicode61'
             );
             CREATE TABLE issues (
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
               created_at INTEGER NOT NULL
             );
             CREATE VIRTUAL TABLE issues_fts USING fts5(
               title, tags, description,
               content='issues', content_rowid='rowid', tokenize='unicode61'
             );
             CREATE TABLE sync_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();

        conn.execute(
            "INSERT INTO sync_state (key, value) VALUES (?, ?)",
            [SYNC_KEY_PACK_ID, pack_id],
        )
        .unwrap();

        for (id, name, count) in series_rows {
            conn.execute(
                "INSERT INTO series (id, name, sort_name, issue_count, total_downloads, open_issue_count, updated_at)
                 VALUES (?, ?, ?, ?, 100, ?, 0)",
                rusqlite::params![id, name, name.to_lowercase(), count, count],
            )
            .unwrap();
        }
        for (ident, series_id, title) in issue_rows {
            conn.execute(
                "INSERT INTO issues (identifier, series_id, title, downloads, created_at)
                 VALUES (?, ?, ?, 50, 0)",
                rusqlite::params![ident, series_id, title],
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO series_fts(series_fts) VALUES('rebuild');
             INSERT INTO issues_fts(issues_fts) VALUES('rebuild');",
        )
        .unwrap();
    }

    #[test]
    fn deduplicates_overlapping_series_and_issues_across_packs() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_dedup_packs_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let _ = fs::create_dir_all(&paths.data_dir);

        create_test_pack(
            &paths.data_dir.join("catalog-computers.db"),
            "computers",
            &[("apple-ug", "Apple User Group", 12), ("byte", "BYTE", 200)],
            &[("apple-ug-1", "apple-ug", "Apple User Group Issue 1")],
        );
        create_test_pack(
            &paths.data_dir.join("catalog-newsletters.db"),
            "newsletters",
            &[("apple-ug", "Apple User Group", 12), ("club-news", "Club News", 8)],
            &[("apple-ug-1", "apple-ug", "Apple User Group Issue 1")],
        );

        let reader = CatalogReader::new(paths.clone());
        let user_db = UserDb::open(&paths).unwrap();

        let series = reader.search_series_local(&user_db, "", "name", &SeriesSearchFilters::default());
        let ids: Vec<&str> = series.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["apple-ug", "byte", "club-news"]);

        let hits = reader.search_issues_local(&user_db, "apple", &SeriesSearchFilters::default(), 20, 0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].identifier, "apple-ug-1");

        drop(reader);
        drop(user_db);
        let _ = fs::remove_dir_all(&base_dir);
    }
}
