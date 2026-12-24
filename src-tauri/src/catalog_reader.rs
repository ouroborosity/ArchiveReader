use crate::featured::FEATURED_MAGAZINES;
use crate::user_db::{UserDb, UserIssueOverrideRow, UserSeriesPrefRow};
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
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

static NON_WORD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\s]").unwrap());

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
pub struct SeriesSearchPage {
    pub series: Vec<SeriesRow>,
    pub total_count: usize,
    pub has_more: bool,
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

struct PackEntry {
    meta: PackMeta,
    conn: Mutex<Connection>,
    version: Option<String>,
    built_at: Option<i64>,
    issue_count: i64,
    series_count: i64,
    series_count_over_5: i64,
    db_size_bytes: u64,
    language_reverse_map: HashMap<String, Vec<String>>,
}

impl PackEntry {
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

    fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| {
            tracing::error!(pack_id = %self.meta.id, "Recovering poisoned pack connection mutex");
            e.into_inner()
        })
    }
}

type PackMap = BTreeMap<String, Arc<PackEntry>>;

pub struct CatalogReader {
    paths: AppPaths,
    packs: RwLock<Option<PackMap>>,
    available_filters_cache: Mutex<HashMap<String, AvailableFilters>>,
}

fn read_packs_guard(rw: &RwLock<Option<PackMap>>) -> RwLockReadGuard<'_, Option<PackMap>> {
    rw.read().unwrap_or_else(|e| {
        tracing::error!("Recovering poisoned CatalogReader RwLock (read)");
        e.into_inner()
    })
}

fn write_packs_guard(rw: &RwLock<Option<PackMap>>) -> RwLockWriteGuard<'_, Option<PackMap>> {
    rw.write().unwrap_or_else(|e| {
        tracing::error!("Recovering poisoned CatalogReader RwLock (write)");
        e.into_inner()
    })
}

fn lock_filters(
    m: &Mutex<HashMap<String, AvailableFilters>>,
) -> MutexGuard<'_, HashMap<String, AvailableFilters>> {
    m.lock().unwrap_or_else(|e| {
        tracing::error!("Recovering poisoned filters cache mutex");
        e.into_inner()
    })
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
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

fn has_v3_join_tables(conn: &Connection) -> bool {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('series_categories', 'series_tags')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    count == 2
}

fn open_pack_entry(pack_id: &str, path: &Path) -> Option<Arc<PackEntry>> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match Connection::open_with_flags(path, flags) {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!(pack_id = pack_id, error = %err, "Failed to open catalog pack");
            return None;
        }
    };

    #[cfg(mobile)]
    let pragmas = "PRAGMA busy_timeout = 10000;
                   PRAGMA cache_size = -4000;
                   PRAGMA temp_store = MEMORY;
                   PRAGMA mmap_size = 16777216;";
    #[cfg(not(mobile))]
    let pragmas = "PRAGMA busy_timeout = 10000;
                   PRAGMA cache_size = -16000;
                   PRAGMA temp_store = MEMORY;
                   PRAGMA mmap_size = 67108864;";
    let _ = conn.execute_batch(pragmas);

    if !has_v3_join_tables(&conn) {
        tracing::warn!(
            pack_id = pack_id,
            path = %path.display(),
            "Skipping catalog pack missing Schema v3 join tables (please update catalog pack)"
        );
        return None;
    }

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

    Some(Arc::new(PackEntry {
        meta: PackMeta {
            id,
            label,
            description,
            default_installed,
            categories,
        },
        conn: Mutex::new(conn),
        version,
        built_at,
        issue_count,
        series_count,
        series_count_over_5,
        db_size_bytes,
        language_reverse_map,
    }))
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
    entry: &PackEntry,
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
        let trimmed = category.trim();
        if !trimmed.is_empty() {
            where_clauses.push(
                "EXISTS (SELECT 1 FROM series_categories sc WHERE sc.series_id = s.id AND sc.category = ?)".to_string(),
            );
            params.push(Value::from(trimmed.to_string()));
        }
    }
    if let Some(ref tag) = filters.tag {
        let trimmed = tag.trim().to_lowercase();
        if !trimmed.is_empty() {
            where_clauses.push(
                "EXISTS (SELECT 1 FROM series_tags st WHERE st.series_id = s.id AND st.tag LIKE ? ESCAPE '\\')".to_string(),
            );
            params.push(Value::from(format!("%{}%", escape_like(&trimmed))));
        }
    }
    if let Some(ref country) = filters.country {
        let trimmed = country.trim().to_lowercase();
        if !trimmed.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.country, '')) LIKE ? ESCAPE '\\'".to_string());
            params.push(Value::from(format!("%{}%", escape_like(&trimmed))));
        }
    }
    if let Some(ref language) = filters.language {
        if !language.is_empty() {
            let norm_lang =
                normalize_language(Some(language)).unwrap_or_else(|| language.trim().to_string());
            if let Some(raw_values) = entry.language_reverse_map.get(&norm_lang.to_lowercase()) {
                if !raw_values.is_empty() {
                    let ph = vec!["?"; raw_values.len()].join(", ");
                    where_clauses.push(format!("s.language IN ({ph})"));
                    for rv in raw_values {
                        params.push(Value::from(rv.clone()));
                    }
                }
            } else {
                where_clauses
                    .push("LOWER(COALESCE(s.language, '')) LIKE ? ESCAPE '\\'".to_string());
                params.push(Value::from(format!(
                    "%{}%",
                    escape_like(&language.to_lowercase())
                )));
            }
        }
    }
    if let Some(ref publisher) = filters.publisher {
        let trimmed = publisher.trim().to_lowercase();
        if !trimmed.is_empty() {
            where_clauses.push("LOWER(COALESCE(s.publisher, '')) LIKE ? ESCAPE '\\'".to_string());
            params.push(Value::from(format!("%{}%", escape_like(&trimmed))));
        }
    }
}

fn build_fts_prefix_query(trimmed: &str) -> Option<String> {
    let cleaned = NON_WORD_RE.replace_all(trimmed, " ");
    let tokens: Vec<String> = cleaned
        .split_whitespace()
        .filter(|t| !t.is_empty())
        // Quote each token so FTS5 operators (AND, OR, NOT, NEAR) are treated as literal search terms.
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn overlay_series_pref_from(mut row: SeriesRow, pref: Option<&UserSeriesPrefRow>) -> SeriesRow {
    let Some(pref) = pref else {
        return row;
    };
    if let Some(ref v) = pref.name {
        row.name = v.clone();
    }
    if let Some(ref v) = pref.cadence {
        row.cadence = v.clone();
    }
    if let Some(ref v) = pref.timeline_mode {
        row.timeline_mode = v.clone();
    }
    if let Some(ref v) = pref.wiki_status {
        row.wiki_status = v.clone();
    }
    if pref.wiki_status.as_deref() == Some("unlinked") {
        row.wiki_title = None;
        row.wiki_summary = None;
        row.wiki_url = None;
        row.wiki_thumbnail = None;
        row.wiki_wikidata_id = None;
        row.wiki_facts_json = None;
    } else {
        if pref.wiki_title.is_some() {
            row.wiki_title = pref.wiki_title.clone();
        }
        if pref.wiki_summary.is_some() {
            row.wiki_summary = pref.wiki_summary.clone();
        }
        if pref.wiki_url.is_some() {
            row.wiki_url = pref.wiki_url.clone();
        }
        if pref.wiki_thumbnail.is_some() {
            row.wiki_thumbnail = pref.wiki_thumbnail.clone();
        }
        if pref.wiki_wikidata_id.is_some() {
            row.wiki_wikidata_id = pref.wiki_wikidata_id.clone();
        }
        if pref.wiki_facts_json.is_some() {
            row.wiki_facts_json = pref.wiki_facts_json.clone();
        }
    }
    if pref.country.is_some() {
        row.country = pref.country.clone();
    }
    if pref.language.is_some() {
        row.language = pref.language.clone();
    }
    row
}

impl CatalogReader {
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            packs: RwLock::new(None),
            available_filters_cache: Mutex::new(HashMap::new()),
        }
    }

    fn discover_packs(&self) -> PackMap {
        let mut map = BTreeMap::new();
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
            if let Some(handle) = open_pack_entry(pack_id, &path) {
                map.insert(pack_id.to_string(), handle);
            }
        }
        map
    }

    fn ensure_loaded(&self) {
        if read_packs_guard(&self.packs).is_some() {
            return;
        }
        let mut guard = write_packs_guard(&self.packs);
        if guard.is_none() {
            *guard = Some(self.discover_packs());
        }
    }

    fn snapshot_packs(&self, pack_filter: Option<&str>) -> Vec<Arc<PackEntry>> {
        self.ensure_loaded();
        let guard = read_packs_guard(&self.packs);
        let Some(map) = guard.as_ref() else {
            return Vec::new();
        };
        if let Some(filter) = pack_filter.filter(|s| !s.is_empty()) {
            return map.get(filter).cloned().into_iter().collect();
        }
        map.values().cloned().collect()
    }

    /// Run a filesystem swap for `pack_id` while holding the exclusive packs write lock,
    /// ensuring no concurrent reader can reopen the SQLite/mmap handle mid-swap on Windows.
    pub fn with_exclusive_swap<F, T>(&self, pack_id: &str, op: F) -> T
    where
        F: FnOnce() -> T,
    {
        let mut guard = write_packs_guard(&self.packs);
        // Drop any cached handle for this pack so Windows releases file/mmap handles.
        if let Some(map) = guard.as_mut() {
            map.remove(pack_id);
        }
        let result = op();
        // Reload only this single pack (leaving all other pack connections untouched).
        if let Some(map) = guard.as_mut() {
            if let Ok(path) = self.paths.pack_db_path(pack_id) {
                if path.is_file() {
                    if let Some(entry) = open_pack_entry(pack_id, &path) {
                        map.insert(pack_id.to_string(), entry);
                    }
                }
            }
        }
        lock_filters(&self.available_filters_cache).clear();
        result
    }

    pub fn get_installed_packs(&self) -> Vec<InstalledPackInfo> {
        let entries = self.snapshot_packs(None);
        let mut list: Vec<InstalledPackInfo> = entries.iter().map(|e| e.info()).collect();
        sort_installed_packs(&mut list);
        list
    }

    pub fn get_catalog_info(&self) -> CatalogInfo {
        let entries = self.snapshot_packs(None);
        let mut installed_packs: Vec<InstalledPackInfo> =
            entries.iter().map(|e| e.info()).collect();
        sort_installed_packs(&mut installed_packs);
        let available = !installed_packs.is_empty();
        let db_size_bytes: u64 = installed_packs.iter().map(|p| p.db_size_bytes).sum();
        let built_at = installed_packs.iter().filter_map(|p| p.built_at).max();
        let version = installed_packs
            .iter()
            .find(|p| p.default_installed)
            .or_else(|| installed_packs.first())
            .and_then(|p| p.version.clone());

        let (issue_count, series_count, series_count_over_5) = if entries.len() <= 1 {
            (
                entries.iter().map(|e| e.issue_count).sum(),
                entries.iter().map(|e| e.series_count).sum(),
                entries.iter().map(|e| e.series_count_over_5).sum(),
            )
        } else {
            // Deduplicate overlapping series/issues across subpacks for accurate library totals.
            let mut seen_series: HashSet<String> = HashSet::new();
            let mut over_5: i64 = 0;
            let mut total_issues: i64 = 0;
            let mut seen_issues: HashSet<String> = HashSet::new();
            for entry in &entries {
                let conn = entry.lock_conn();
                if let Ok(mut stmt) =
                    conn.prepare_cached("SELECT id, issue_count FROM series WHERE issue_count > 0")
                {
                    if let Ok(rows) =
                        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                    {
                        for (id, cnt) in rows.flatten() {
                            if seen_series.insert(id) && cnt > 5 {
                                over_5 += 1;
                            }
                        }
                    }
                }
                if let Ok(mut stmt) = conn.prepare_cached("SELECT identifier FROM issues") {
                    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                        for id in rows.flatten() {
                            if seen_issues.insert(id) {
                                total_issues += 1;
                            }
                        }
                    }
                };
            }
            (total_issues, seen_series.len() as i64, over_5)
        };

        CatalogInfo {
            available,
            version,
            built_at,
            issue_count,
            series_count,
            series_count_over_5,
            db_size_bytes,
            installed_packs,
        }
    }

    pub fn is_issue_restricted(&self, identifier: &str) -> bool {
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            if let Ok(Some(flag)) = conn
                .prepare_cached("SELECT access_restricted FROM issues WHERE identifier = ?")
                .and_then(|mut st| {
                    st.query_row([identifier], |r| r.get::<_, i64>(0))
                        .optional()
                })
            {
                return flag == 1;
            }
        }
        false
    }

    pub fn get_series_by_id(&self, user_db: &UserDb, id: &str) -> Option<SeriesRow> {
        let mut found = None;
        let sql = format!("SELECT {SERIES_COLS} FROM series WHERE id = ?");
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            if let Ok(Some(row)) = conn
                .prepare_cached(&sql)
                .and_then(|mut st| st.query_row([id], row_to_series).optional())
            {
                found = Some(row);
                break;
            }
        }
        let row = found?;
        let pref = user_db.get_user_series_pref(&row.id);
        Some(overlay_series_pref_from(row, pref.as_ref()))
    }

    pub fn get_issues_for_series(&self, user_db: &UserDb, series_id: &str) -> Vec<IssueRow> {
        let mut rows: Vec<IssueRow> = Vec::new();
        let sql = format!("SELECT {ISSUE_COLS} FROM issues WHERE series_id = ?");
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            if let Ok(mut stmt) = conn.prepare_cached(&sql) {
                if let Ok(iter) = stmt.query_map([series_id], row_to_issue) {
                    rows.extend(iter.filter_map(Result::ok));
                }
            }
            if !rows.is_empty() {
                break;
            }
        }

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
        let mut found = None;
        let sql = format!("SELECT {ISSUE_COLS} FROM issues WHERE identifier = ?");
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            if let Ok(Some(row)) = conn
                .prepare_cached(&sql)
                .and_then(|mut st| st.query_row([identifier], row_to_issue).optional())
            {
                found = Some(row);
                break;
            }
        }
        let mut row = found?;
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
        let mut map: HashMap<String, IssueRow> = HashMap::new();
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            for chunk in identifiers.chunks(500) {
                let placeholders = vec!["?"; chunk.len()].join(", ");
                let sql =
                    format!("SELECT {ISSUE_COLS} FROM issues WHERE identifier IN ({placeholders})");
                let mut stmt = match conn.prepare(&sql) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_issue) {
                    for row in iter.filter_map(Result::ok) {
                        map.entry(row.identifier.clone()).or_insert(row);
                    }
                };
            }
        }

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
        let mut rows: Vec<SeriesRow> = Vec::new();
        let mut seen = HashSet::new();
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            for chunk in ids.chunks(500) {
                let placeholders = vec!["?"; chunk.len()].join(", ");
                let sql = format!("SELECT {SERIES_COLS} FROM series WHERE id IN ({placeholders})");
                let mut stmt = match conn.prepare(&sql) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let params: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
                if let Ok(iter) = stmt.query_map(params_from_iter(params), row_to_series) {
                    for row in iter.filter_map(Result::ok) {
                        if seen.insert(row.id.clone()) {
                            rows.push(row);
                        }
                    }
                };
            }
        }

        let found_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
        let prefs_map = user_db.get_user_series_prefs_map(&found_ids);

        rows.into_iter()
            .map(|r| {
                let id = r.id.clone();
                let pref = prefs_map.get(&id);
                (id, overlay_series_pref_from(r, pref))
            })
            .collect()
    }

    pub fn search_series_local(
        &self,
        user_db: &UserDb,
        query: &str,
        sort: &str,
        filters: &SeriesSearchFilters,
        limit: usize,
        offset: usize,
    ) -> SeriesSearchPage {
        let trimmed = query.trim();
        let clamped_limit = limit.clamp(1, 200);
        let clamped_offset = offset.min(50_000);
        let fetch_limit = clamped_limit.saturating_add(clamped_offset);

        let order_by = match sort {
            "name" => "s.sort_name ASC",
            "year" => "COALESCE(s.first_year, 9999) ASC, s.sort_name ASC",
            "issues" => "s.issue_count DESC, s.sort_name ASC",
            _ => "s.total_downloads DESC, s.issue_count DESC",
        };

        let entries = self.snapshot_packs(filters.pack.as_deref());
        let mut rows: Vec<SeriesRow> = Vec::new();
        let mut total_count: usize = 0;

        for entry in &entries {
            let mut where_clauses = vec!["s.issue_count > 0".to_string()];
            let mut params: Vec<Value> = Vec::new();
            append_common_series_filters(&mut where_clauses, &mut params, filters, entry);
            let where_sql = where_clauses.join(" AND ");

            let conn = entry.lock_conn();

            let run_like_fallback = |db: &Connection, p: &[Value]| -> (usize, Vec<SeriesRow>) {
                let like_val = format!("%{}%", escape_like(trimmed));
                let count_sql = format!(
                    "SELECT COUNT(*) FROM series s WHERE {where_sql} AND s.name LIKE ? ESCAPE '\\'"
                );
                let mut cp = p.to_vec();
                cp.push(Value::from(like_val.clone()));
                let count: usize = db
                    .prepare(&count_sql)
                    .and_then(|mut st| st.query_row(params_from_iter(cp), |r| r.get::<_, i64>(0)))
                    .unwrap_or(0)
                    .max(0) as usize;

                let sql = format!(
                    "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} AND s.name LIKE ? ESCAPE '\\' ORDER BY {order_by} LIMIT {fetch_limit}"
                );
                let mut p2 = p.to_vec();
                p2.push(Value::from(like_val));
                let matched = db
                    .prepare(&sql)
                    .and_then(|mut st| {
                        st.query_map(params_from_iter(p2), row_to_series)
                            .map(|it| it.filter_map(Result::ok).collect())
                    })
                    .unwrap_or_default();
                (count, matched)
            };

            let (pack_total, pack_rows) = if trimmed.is_empty() {
                let count_sql = format!("SELECT COUNT(*) FROM series s WHERE {where_sql}");
                let count: usize = conn
                    .prepare(&count_sql)
                    .and_then(|mut st| {
                        st.query_row(params_from_iter(params.clone()), |r| r.get::<_, i64>(0))
                    })
                    .unwrap_or(0)
                    .max(0) as usize;
                let sql = format!(
                    "SELECT {SERIES_COLS_S} FROM series s WHERE {where_sql} ORDER BY {order_by} LIMIT {fetch_limit}"
                );
                let matched = conn
                    .prepare(&sql)
                    .and_then(|mut st| {
                        st.query_map(params_from_iter(params), row_to_series)
                            .map(|it| it.filter_map(Result::ok).collect())
                    })
                    .unwrap_or_default();
                (count, matched)
            } else if let Some(fts_query) = build_fts_prefix_query(trimmed) {
                let count_sql = format!(
                    "SELECT COUNT(*) FROM series s
                     JOIN series_fts f ON s.rowid = f.rowid
                     WHERE series_fts MATCH ? AND {where_sql}"
                );
                let mut cp = Vec::with_capacity(1 + params.len());
                cp.push(Value::from(fts_query.clone()));
                cp.extend(params.clone());

                let sql = format!(
                    "SELECT {SERIES_COLS_S} FROM series s
                     JOIN series_fts f ON s.rowid = f.rowid
                     WHERE series_fts MATCH ? AND {where_sql}
                     ORDER BY {order_by}
                     LIMIT {fetch_limit}"
                );
                let mut p_fts = Vec::with_capacity(1 + params.len());
                p_fts.push(Value::from(fts_query));
                p_fts.extend(params.clone());
                match conn.prepare(&sql).and_then(|mut st| {
                    st.query_map(params_from_iter(p_fts), row_to_series)
                        .map(|it| it.filter_map(Result::ok).collect::<Vec<_>>())
                }) {
                    Ok(r) => {
                        let count: usize = conn
                            .prepare(&count_sql)
                            .and_then(|mut st| {
                                st.query_row(params_from_iter(cp), |r| r.get::<_, i64>(0))
                            })
                            .unwrap_or(r.len() as i64)
                            .max(0) as usize;
                        (count, r)
                    }
                    Err(err) => {
                        tracing::debug!(error = %err, query = trimmed, "FTS5 series search fallback to LIKE");
                        run_like_fallback(&conn, &params)
                    }
                }
            } else {
                run_like_fallback(&conn, &params)
            };

            total_count = total_count.saturating_add(pack_total);
            rows.extend(pack_rows);
        }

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

        let dedup_total = if entries.len() <= 1 {
            total_count
        } else {
            total_count.max(rows.len())
        };

        let page_rows: Vec<SeriesRow> = rows
            .into_iter()
            .skip(clamped_offset)
            .take(clamped_limit)
            .collect();
        let has_more = clamped_offset.saturating_add(page_rows.len()) < dedup_total
            && page_rows.len() == clamped_limit;

        let ids: Vec<String> = page_rows.iter().map(|r| r.id.clone()).collect();
        let prefs_map = user_db.get_user_series_prefs_map(&ids);

        let series = page_rows
            .into_iter()
            .map(|r| {
                let pref = prefs_map.get(&r.id);
                overlay_series_pref_from(r, pref)
            })
            .collect();

        SeriesSearchPage {
            series,
            total_count: dedup_total,
            has_more,
        }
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
        let clamped_offset = offset.min(10_000);
        let fetch_limit = clamped_limit.saturating_add(clamped_offset);

        let mut scored: Vec<(f64, IssueSearchHit)> = Vec::new();
        for entry in self.snapshot_packs(filters.pack.as_deref()) {
            let mut where_clauses = vec!["s.issue_count > 0".to_string()];
            let mut params: Vec<Value> = Vec::new();
            append_common_series_filters(&mut where_clauses, &mut params, filters, &entry);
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

            let conn = entry.lock_conn();
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(iter) = stmt.query_map(params_from_iter(p_fts), |r| {
                    Ok((
                        r.get::<_, f64>(12)?,
                        IssueSearchHit {
                            identifier: r.get(0)?,
                            series_id: r.get(1)?,
                            series_name: r.get(2)?,
                            pack_id: entry.meta.id.clone(),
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
                    scored.extend(iter.filter_map(Result::ok));
                }
            };
        }

        scored.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.1.downloads.cmp(&a.1.downloads))
        });

        let mut seen_idents = HashSet::with_capacity(scored.len());
        let mut page: Vec<IssueSearchHit> = scored
            .into_iter()
            .filter(|(_, hit)| seen_idents.insert(hit.identifier.clone()))
            .skip(clamped_offset)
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
        if let Some(cached) = lock_filters(&self.available_filters_cache).get(&cache_key) {
            return cached.clone();
        }

        let entries = self.snapshot_packs(if cache_key.is_empty() {
            None
        } else {
            Some(cache_key.as_str())
        });

        let mut categories: Vec<String> = Vec::new();
        let mut seen_cats: HashSet<String> = HashSet::new();
        let mut tag_freq: HashMap<String, usize> = HashMap::new();
        let mut country_freq: HashMap<String, usize> = HashMap::new();
        let mut language_freq: HashMap<String, usize> = HashMap::new();
        let mut publisher_freq: HashMap<String, usize> = HashMap::new();

        for entry in &entries {
            for cat in &entry.meta.categories {
                if seen_cats.insert(cat.clone()) {
                    categories.push(cat.clone());
                }
            }
            let conn = entry.lock_conn();
            // Single pass over series for country/publisher/language instead of 4 separate scans.
            if let Ok(mut stmt) = conn.prepare_cached(
                "SELECT country, publisher, language FROM series WHERE issue_count > 0",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                }) {
                    for (country, publisher, language) in rows.flatten() {
                        if let Some(val) = country {
                            for part in val.split(',') {
                                let clean = part.trim();
                                if clean.chars().count() >= 2 {
                                    *country_freq.entry(clean.to_string()).or_insert(0) += 1;
                                }
                            }
                        }
                        if let Some(val) = publisher {
                            for part in val.split(',') {
                                let clean = part.trim();
                                if clean.chars().count() >= 2 {
                                    *publisher_freq.entry(clean.to_string()).or_insert(0) += 1;
                                }
                            }
                        }
                        if let Some(val) = language {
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

            // Use indexed series_tags join table for top tags.
            if let Ok(mut stmt) = conn.prepare_cached(
                "SELECT tag, COUNT(*) AS c FROM series_tags WHERE LENGTH(tag) >= 2 GROUP BY tag ORDER BY c DESC LIMIT 80",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, usize>(1)?))
                }) {
                    for (tag, cnt) in rows.flatten() {
                        *tag_freq.entry(tag).or_insert(0) += cnt;
                    }
                }
            };
        }

        let top_n = |freq: HashMap<String, usize>, limit: usize| -> Vec<String> {
            let mut entries: Vec<(String, usize)> = freq.into_iter().collect();
            entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            entries.into_iter().take(limit).map(|e| e.0).collect()
        };

        let filters = AvailableFilters {
            categories,
            tags: top_n(tag_freq, 60),
            countries: top_n(country_freq, 30),
            languages: top_n(language_freq, 30),
            publishers: top_n(publisher_freq, 30),
        };

        lock_filters(&self.available_filters_cache).insert(cache_key, filters.clone());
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
        let mut map = HashMap::with_capacity(FEATURED_MAGAZINES.len());
        for entry in self.snapshot_packs(None) {
            let conn = entry.lock_conn();
            if let Ok(mut stmt) = conn.prepare_cached(&sql) {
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
            };
        }
        map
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
    let mut overridden = false;
    if ov.pub_year.is_some() {
        r.pub_year = ov.pub_year;
        overridden = true;
    }
    if ov.pub_month.is_some() {
        r.pub_month = ov.pub_month;
        overridden = true;
    }
    if ov.pub_month_end.is_some() {
        r.pub_month_end = ov.pub_month_end;
        overridden = true;
    }
    if ov.volume.is_some() {
        r.volume = ov.volume;
        overridden = true;
    }
    if ov.issue_number.is_some() {
        r.issue_number = ov.issue_number;
        overridden = true;
    }
    if ov.is_special.is_some() {
        r.is_special = ov.is_special.unwrap_or(0);
        overridden = true;
    }
    if ov.special_label.is_some() {
        r.special_label = ov.special_label.clone();
        overridden = true;
    }
    if overridden {
        r.user_override = 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_pack(
        path: &Path,
        pack_id: &str,
        series_rows: &[(&str, &str, i64, &str, &str)],
        issue_rows: &[(&str, &str, &str)],
    ) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_TABLES_SQL)
            .unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_FTS_SQL)
            .unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_INDEXES_SQL)
            .unwrap();

        conn.execute(
            "INSERT INTO sync_state (key, value) VALUES (?, ?)",
            [SYNC_KEY_PACK_ID, pack_id],
        )
        .unwrap();

        for (id, name, count, cats, tags) in series_rows {
            conn.execute(
                "INSERT INTO series (id, name, sort_name, categories, tags, issue_count, total_downloads, open_issue_count, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, 100, ?, 0)",
                rusqlite::params![id, name, name.to_lowercase(), cats, tags, count, count],
            )
            .unwrap();
            for cat in archive_core::schema::split_csv_terms(Some(cats), false) {
                conn.execute(
                    "INSERT OR IGNORE INTO series_categories (series_id, category) VALUES (?, ?)",
                    rusqlite::params![id, cat],
                )
                .unwrap();
            }
            for tag in archive_core::schema::split_csv_terms(Some(tags), true) {
                conn.execute(
                    "INSERT OR IGNORE INTO series_tags (series_id, tag) VALUES (?, ?)",
                    rusqlite::params![id, tag],
                )
                .unwrap();
            }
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
            &[
                (
                    "apple-ug",
                    "Apple User Group",
                    12,
                    "Computing",
                    "apple,computers",
                ),
                (
                    "byte",
                    "BYTE",
                    200,
                    "Computers & Tech",
                    "computers,hardware",
                ),
            ],
            &[("apple-ug-1", "apple-ug", "Apple User Group Issue 1")],
        );
        create_test_pack(
            &paths.data_dir.join("catalog-newsletters.db"),
            "newsletters",
            &[
                (
                    "apple-ug",
                    "Apple User Group",
                    12,
                    "Computing",
                    "apple,computers",
                ),
                ("club-news", "Club News", 8, "Newsletters", "club"),
            ],
            &[("apple-ug-1", "apple-ug", "Apple User Group Issue 1")],
        );

        let reader = CatalogReader::new(paths.clone());
        let user_db = UserDb::open(&paths).unwrap();

        let page = reader.search_series_local(
            &user_db,
            "",
            "name",
            &SeriesSearchFilters::default(),
            50,
            0,
        );
        let ids: Vec<&str> = page.series.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["apple-ug", "byte", "club-news"]);

        // Exact category filter via series_categories join table.
        let cat_page = reader.search_series_local(
            &user_db,
            "",
            "name",
            &SeriesSearchFilters {
                category: Some("Computers & Tech".to_string()),
                ..Default::default()
            },
            50,
            0,
        );
        assert_eq!(cat_page.series.len(), 1);
        assert_eq!(cat_page.series[0].id, "byte");

        // FTS5 operator words (NOT, AND, OR, NEAR) must not trigger syntax errors.
        let op_page = reader.search_series_local(
            &user_db,
            "NOT OR AND",
            "popular",
            &SeriesSearchFilters::default(),
            50,
            0,
        );
        assert!(op_page.series.is_empty());

        let hits =
            reader.search_issues_local(&user_db, "apple", &SeriesSearchFilters::default(), 20, 0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].identifier, "apple-ug-1");

        // CatalogInfo deduplicates overlapping counts across packs.
        let info = reader.get_catalog_info();
        assert_eq!(info.series_count, 3);
        assert_eq!(info.issue_count, 1);

        drop(reader);
        drop(user_db);
        let _ = fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn wiki_unlink_clears_catalog_wiki_fields() {
        let mut row = SeriesRow {
            id: "byte".to_string(),
            name: "BYTE".to_string(),
            sort_name: "byte".to_string(),
            ia_collection: None,
            description: None,
            cover_identifier: None,
            issue_count: 10,
            first_year: Some(1975),
            last_year: Some(1998),
            cadence: "monthly".to_string(),
            timeline_mode: "calendar".to_string(),
            wiki_title: Some("Byte (magazine)".to_string()),
            wiki_summary: Some("Classic computer magazine".to_string()),
            wiki_url: Some("https://en.wikipedia.org/wiki/Byte_(magazine)".to_string()),
            wiki_thumbnail: Some("https://upload.wikimedia.org/byte.jpg".to_string()),
            wiki_wikidata_id: Some("Q1234".to_string()),
            wiki_facts_json: Some("{}".to_string()),
            wiki_status: "matched".to_string(),
            wiki_fetched_at: None,
            content_type: Some("magazines".to_string()),
            categories: Some("Computers & Tech".to_string()),
            tags: None,
            country: Some("United States".to_string()),
            language: Some("English".to_string()),
            publisher: None,
            total_downloads: 1000,
            open_issue_count: 10,
            updated_at: 0,
        };
        let pref = UserSeriesPrefRow {
            series_id: "byte".to_string(),
            name: None,
            cadence: None,
            timeline_mode: None,
            wiki_title: None,
            wiki_summary: None,
            wiki_url: None,
            wiki_thumbnail: None,
            wiki_wikidata_id: None,
            wiki_facts_json: None,
            wiki_status: Some("unlinked".to_string()),
            country: None,
            language: None,
        };
        row = overlay_series_pref_from(row, Some(&pref));
        assert_eq!(row.wiki_status, "unlinked");
        assert!(row.wiki_title.is_none());
        assert!(row.wiki_summary.is_none());
        assert!(row.wiki_url.is_none());
        assert!(row.wiki_thumbnail.is_none());
        assert!(row.wiki_wikidata_id.is_none());
        assert!(row.wiki_facts_json.is_none());
    }
}
