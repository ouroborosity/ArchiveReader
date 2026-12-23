use crate::catalog_reader::{CatalogReader, SeriesSearchFilters};
use crate::catalog_updater::CatalogUpdater;
use crate::featured::FEATURED_MAGAZINES;
use crate::services::app_update::{AppUpdateService, InstallError};
use crate::services::cache::{CacheManager, ClearTarget};
use crate::services::external_url::{open_external_url, validate_external_url};
use crate::services::iiif::IiifService;
use crate::services::wikipedia::{
    fetch_magazine_guide, fetch_wikipedia_by_title, search_wikipedia_candidates,
    MagazineGuideContext,
};
use crate::timeline::build_series_timeline;
use crate::user_db::{IssueOverridePatch, UserDb};
use archive_core::paths::AppPaths;
use archive_core::types::{SeriesRow, WikiFacts};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use reqwest::Client;
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Embed)]
#[folder = "../client/dist"]
struct ClientAssets;

#[derive(Clone)]
pub struct AppState {
    pub paths: AppPaths,
    pub user_db: Arc<UserDb>,
    pub catalog: Arc<CatalogReader>,
    pub updater: Arc<CatalogUpdater>,
    pub app_update: Arc<AppUpdateService>,
    pub cache: Arc<CacheManager>,
    pub iiif: Arc<IiifService>,
    pub http_client: Client,
}

impl AppState {
    pub fn new(paths: AppPaths) -> Result<Self, String> {
        paths.ensure_dirs().map_err(|e| e.to_string())?;
        let user_db = Arc::new(UserDb::open(&paths).map_err(|e| e.to_string())?);
        let catalog = Arc::new(CatalogReader::new(paths.clone()));
        let updater = Arc::new(CatalogUpdater::new());
        let app_update = Arc::new(AppUpdateService::new());
        let cache = Arc::new(CacheManager::new());
        let iiif = Arc::new(IiifService::new());
        let http_client = Client::builder()
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());

        {
            let cache_bg = Arc::clone(&cache);
            let user_db_bg = Arc::clone(&user_db);
            let paths_bg = paths.clone();
            std::thread::spawn(move || {
                cache_bg.enforce_cache_limits(&user_db_bg, &paths_bg);
            });
        }

        Ok(Self {
            paths,
            user_db,
            catalog,
            updater,
            app_update,
            cache,
            iiif,
            http_client,
        })
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/featured", get(featured))
        .route("/api/filters", get(filters))
        .route("/api/shelves", get(shelves_list).post(shelves_create))
        .route("/api/shelves/{id}", delete(shelves_delete))
        .route("/api/search", get(search_all))
        .route("/api/series", get(series_list))
        .route(
            "/api/series/{id}",
            get(series_detail).patch(series_patch),
        )
        .route("/api/series/{id}/guide", get(series_guide))
        .route("/api/series/{id}/wiki/search", get(series_wiki_search))
        .route("/api/series/{id}/wiki", put(series_wiki_put))
        .route("/api/issues/{identifier}", patch(issue_patch))
        .route("/api/settings", get(settings_get).put(settings_put))
        .route("/api/settings/cache/clear", post(settings_cache_clear))
        .route("/api/app/update", get(app_update_get))
        .route("/api/app/update/check", post(app_update_check))
        .route("/api/app/update/install", post(app_update_install))
        .route("/api/app/open-url", post(app_open_url))
        .route("/api/catalog/status", get(catalog_status))
        .route("/api/catalog/packs", get(catalog_packs_list))
        .route("/api/catalog/packs/{id}/install", post(catalog_pack_install))
        .route("/api/catalog/packs/{id}", delete(catalog_pack_remove))
        .route("/api/catalog/settings", put(catalog_settings_put))
        .route("/api/catalog/check", post(catalog_check))
        .route("/api/catalog/update", post(catalog_update))
        .route("/api/reading/recent", get(reading_recent))
        .route("/api/reading/{identifier}", delete(reading_delete_one))
        .route("/api/reading", delete(reading_clear_all))
        .route(
            "/api/reader/{identifier}/manifest",
            get(reader_manifest),
        )
        .route(
            "/api/reader/{identifier}/page/{pageIndex}",
            get(reader_page),
        )
        .route(
            "/api/reader/{identifier}/progress",
            put(reader_progress_put),
        )
        .route("/api/img/{identifier}", get(cover_image))
        .fallback(static_handler)
        .with_state(state)
}

fn series_with_wiki_facts(series: &SeriesRow) -> Value {
    let mut val = serde_json::to_value(series).unwrap_or(Value::Null);
    let wiki_facts: Option<WikiFacts> = series
        .wiki_facts_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    if let Value::Object(ref mut map) = val {
        map.insert(
            "wikiFacts".to_string(),
            wiki_facts
                .map(|f| serde_json::to_value(f).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
        );
    }
    val
}

async fn health() -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "time": chrono::Utc::now().timestamp_millis()
    }))
}

async fn featured(State(state): State<AppState>) -> Json<Value> {
    let map = state.catalog.get_featured_series_map();
    let list: Vec<Value> = FEATURED_MAGAZINES
        .iter()
        .map(|f| {
            let local = map.get(f.id);
            json!({
                "id": f.id,
                "name": f.name,
                "tagline": f.tagline,
                "yearsHint": f.years_hint,
                "imported": local.is_some_and(|l| l.issue_count > 0),
                "issueCount": local.map(|l| l.issue_count).unwrap_or(0),
                "coverIdentifier": local.and_then(|l| l.cover_identifier.clone()),
            })
        })
        .collect();
    Json(json!({ "featured": list }))
}

async fn filters(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let pack = params.get("pack").map(String::as_str).filter(|s| !s.is_empty());
    Json(serde_json::to_value(state.catalog.get_available_filters(pack)).unwrap_or(json!({})))
}

#[derive(Deserialize)]
struct SaveShelfBody {
    id: Option<String>,
    name: String,
    #[serde(default)]
    query: String,
    #[serde(default = "default_shelf_sort")]
    sort: String,
    #[serde(default)]
    filters: Value,
}

fn default_shelf_sort() -> String {
    "popular".to_string()
}

fn shelf_to_json(row: crate::user_db::SmartShelfRow) -> Value {
    let filters: Value = serde_json::from_str(&row.filters_json).unwrap_or_else(|_| json!({}));
    json!({
        "id": row.id,
        "name": row.name,
        "query": row.query,
        "sort": row.sort,
        "filters": filters,
        "createdAt": row.created_at,
    })
}

async fn shelves_list(State(state): State<AppState>) -> Json<Value> {
    let shelves: Vec<Value> = state
        .user_db
        .list_smart_shelves()
        .into_iter()
        .map(shelf_to_json)
        .collect();
    Json(json!({ "shelves": shelves }))
}

async fn shelves_create(
    State(state): State<AppState>,
    Json(body): Json<SaveShelfBody>,
) -> Response {
    let name = body.name.trim();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Shelf name is required" })),
        )
            .into_response();
    }
    let id = body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            let slug: String = name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
                .split('-')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            let suffix = chrono::Utc::now().timestamp_millis() % 100_000;
            if slug.is_empty() {
                format!("shelf-{suffix}")
            } else {
                format!("{slug}-{suffix}")
            }
        });
    let filters_json = if body.filters.is_object() {
        serde_json::to_string(&body.filters).unwrap_or_else(|_| "{}".to_string())
    } else {
        "{}".to_string()
    };
    let row = state
        .user_db
        .save_smart_shelf(&id, name, body.query.trim(), body.sort.trim(), &filters_json);
    (StatusCode::OK, Json(json!({ "shelf": shelf_to_json(row) }))).into_response()
}

async fn shelves_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Json<Value> {
    let deleted = state.user_db.delete_smart_shelf(&id);
    Json(json!({ "deleted": deleted }))
}

fn parse_filters(params: &HashMap<String, String>) -> SeriesSearchFilters {
    let min_raw = params
        .get("minIssues")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    SeriesSearchFilters {
        pack: params.get("pack").filter(|s| !s.is_empty()).cloned(),
        decade: params.get("decade").filter(|s| !s.is_empty()).cloned(),
        min_issues: if min_raw > 1 { Some(min_raw) } else { None },
        category: params
            .get("category")
            .or_else(|| params.get("topic"))
            .filter(|s| !s.is_empty())
            .cloned(),
        tag: params.get("tag").filter(|s| !s.is_empty()).cloned(),
        country: params.get("country").filter(|s| !s.is_empty()).cloned(),
        language: params.get("language").filter(|s| !s.is_empty()).cloned(),
        publisher: params.get("publisher").filter(|s| !s.is_empty()).cloned(),
        open_only: params.get("openOnly").is_some_and(|v| v == "1"),
    }
}

async fn search_all(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let q = params.get("q").map(String::as_str).unwrap_or("");
    let sort = match params.get("sort").map(String::as_str) {
        Some("name") => "name",
        Some("year") => "year",
        Some("issues") => "issues",
        _ => "popular",
    };
    let limit = params
        .get("issueLimit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(40);
    let offset = params
        .get("issueOffset")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let filters = parse_filters(&params);
    let series = state
        .catalog
        .search_series_local(&state.user_db, q, sort, &filters);
    let issues = state
        .catalog
        .search_issues_local(&state.user_db, q, &filters, limit, offset);
    Json(json!({ "series": series, "issues": issues }))
}

async fn series_list(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let q = params.get("q").map(String::as_str).unwrap_or("");
    let sort = match params.get("sort").map(String::as_str) {
        Some("name") => "name",
        Some("year") => "year",
        Some("issues") => "issues",
        _ => "popular",
    };
    let filters = parse_filters(&params);
    let series = state
        .catalog
        .search_series_local(&state.user_db, q, sort, &filters);
    if !q.trim().is_empty() {
        let issues = state
            .catalog
            .search_issues_local(&state.user_db, q, &filters, 40, 0);
        Json(json!({ "series": series, "issues": issues }))
    } else {
        Json(json!({ "series": series, "issues": [] }))
    }
}

async fn series_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let hide_restricted = params.get("hideRestricted").is_some_and(|v| v == "1");
    let Some(series) = state.catalog.get_series_by_id(&state.user_db, &id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Magazine not found in catalog" })),
        );
    };

    let issues = state.catalog.get_issues_for_series(&state.user_db, &series.id);
    let timeline = build_series_timeline(&series, &issues, hide_restricted);
    let idents: Vec<String> = issues.iter().map(|i| i.identifier.clone()).collect();
    let progress_raw = state.user_db.get_progress_map_for_identifiers(&idents);
    let progress_map: HashMap<String, Value> = progress_raw
        .into_iter()
        .map(|(k, (cp, tp))| (k, json!({ "currentPage": cp, "totalPages": tp })))
        .collect();

    (
        StatusCode::OK,
        Json(json!({
            "series": series_with_wiki_facts(&series),
            "timeline": timeline,
            "progressMap": progress_map,
        })),
    )
}

async fn series_guide(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let Some(mut series) = state.catalog.get_series_by_id(&state.user_db, &id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        );
    };

    if series.wiki_status == "pending" {
        let ctx = MagazineGuideContext {
            ia_collection: series.ia_collection.clone(),
            cover_identifier: series.cover_identifier.clone(),
            issue_count: series.issue_count,
            first_year: series.first_year,
            last_year: series.last_year,
            cadence: series.cadence.clone(),
        };
        let guide = fetch_magazine_guide(&state.http_client, &series.name, &ctx).await;
        state.user_db.save_user_series_wiki(
            &series.id,
            "matched",
            Some(&guide.title),
            Some(&guide.summary),
            Some(&guide.url),
            guide.thumbnail.as_deref(),
            guide.wikidata_id.as_deref(),
            Some(&guide.facts),
        );
        if let Some(updated) = state.catalog.get_series_by_id(&state.user_db, &series.id) {
            series = updated;
        }
    }

    (
        StatusCode::OK,
        Json(json!({ "series": series_with_wiki_facts(&series) })),
    )
}

#[derive(Deserialize)]
struct SeriesPatchBody {
    name: Option<String>,
    cadence: Option<String>,
    timeline_mode: Option<String>,
}

async fn series_patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SeriesPatchBody>,
) -> (StatusCode, Json<Value>) {
    if state.catalog.get_series_by_id(&state.user_db, &id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        );
    }
    state.user_db.save_user_series_settings(
        &id,
        body.name.as_deref(),
        body.cadence.as_deref(),
        body.timeline_mode.as_deref(),
    );
    let updated = state.catalog.get_series_by_id(&state.user_db, &id);
    (StatusCode::OK, Json(json!({ "series": updated })))
}

async fn series_wiki_search(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let q = params.get("q").map(String::as_str).unwrap_or("");
    if q.trim().is_empty() {
        return Json(json!({ "candidates": [] }));
    }
    let candidates = search_wikipedia_candidates(&state.http_client, q).await;
    Json(json!({ "candidates": candidates }))
}

#[derive(Deserialize)]
struct WikiPutBody {
    action: String,
    title: Option<String>,
}

async fn series_wiki_put(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<WikiPutBody>,
) -> (StatusCode, Json<Value>) {
    let Some(series) = state.catalog.get_series_by_id(&state.user_db, &id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        );
    };

    if body.action == "unlink" {
        state.user_db.save_user_series_wiki(
            &id,
            "unlinked",
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let updated = state.catalog.get_series_by_id(&state.user_db, &id);
        return (StatusCode::OK, Json(json!({ "series": updated })));
    }

    if body.action == "assign" {
        if let Some(ref title) = body.title {
            let Some(guide) = fetch_wikipedia_by_title(&state.http_client, title).await else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Wikipedia article not found" })),
                );
            };
            state.user_db.save_user_series_wiki(
                &id,
                "matched",
                Some(&guide.title),
                Some(&guide.summary),
                Some(&guide.url),
                guide.thumbnail.as_deref(),
                guide.wikidata_id.as_deref(),
                Some(&guide.facts),
            );
            let Some(updated) = state.catalog.get_series_by_id(&state.user_db, &id) else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Series not found" })),
                );
            };
            return (
                StatusCode::OK,
                Json(json!({ "series": series_with_wiki_facts(&updated) })),
            );
        }
    }

    let ctx = MagazineGuideContext {
        ia_collection: series.ia_collection.clone(),
        cover_identifier: series.cover_identifier.clone(),
        issue_count: series.issue_count,
        first_year: series.first_year,
        last_year: series.last_year,
        cadence: series.cadence.clone(),
    };
    let guide = fetch_magazine_guide(&state.http_client, &series.name, &ctx).await;
    state.user_db.save_user_series_wiki(
        &id,
        "matched",
        Some(&guide.title),
        Some(&guide.summary),
        Some(&guide.url),
        guide.thumbnail.as_deref(),
        guide.wikidata_id.as_deref(),
        Some(&guide.facts),
    );
    let Some(updated) = state.catalog.get_series_by_id(&state.user_db, &id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        );
    };
    (
        StatusCode::OK,
        Json(json!({ "series": series_with_wiki_facts(&updated) })),
    )
}

async fn issue_patch(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
    Json(patch_val): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(_existing) = state.catalog.get_issue_by_id(&state.user_db, &identifier) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Issue not found" })),
        );
    };

    let patch: IssueOverridePatch = match serde_json::from_value(patch_val) {
        Ok(p) => p,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("Invalid issue patch payload: {err}") })),
            );
        }
    };
    state.user_db.save_user_issue_override(&identifier, &patch);

    let updated = state.catalog.get_issue_by_id(&state.user_db, &identifier);
    (StatusCode::OK, Json(json!({ "issue": updated })))
}

fn get_ui_preferences(user_db: &UserDb) -> Value {
    let raw = user_db.get_app_setting("ui_preferences");
    let parsed: Value = raw
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}));

    let home_sort = parsed
        .get("homeSort")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "popular" | "issues" | "name" | "year"))
        .unwrap_or("popular");
    let home_pack = parsed.get("homePack").and_then(Value::as_str);
    let home_filters = parsed
        .get("homeFilters")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let show_gaps = parsed
        .get("showGaps")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let mut out = json!({
        "homeSort": home_sort,
        "homeFilters": home_filters,
        "showGaps": show_gaps,
    });
    if let Some(pack) = home_pack {
        out["homePack"] = json!(pack);
    }
    out
}

fn save_ui_preferences(user_db: &UserDb, patch: &UiPreferencesPatch) -> Value {
    let mut current = get_ui_preferences(user_db);
    if let Value::Object(ref mut map) = current {
        if let Some(ref sort) = patch.home_sort {
            if matches!(sort.as_str(), "popular" | "issues" | "name" | "year") {
                map.insert("homeSort".to_string(), json!(sort));
            }
        }
        if let Some(ref pack) = patch.home_pack {
            map.insert("homePack".to_string(), json!(pack));
        }
        if let Some(ref filters) = patch.home_filters {
            if filters.is_object() {
                map.insert("homeFilters".to_string(), filters.clone());
            }
        }
        if let Some(show_gaps) = patch.show_gaps {
            map.insert("showGaps".to_string(), json!(show_gaps));
        }
    }
    if let Ok(serialized) = serde_json::to_string(&current) {
        user_db.set_app_setting("ui_preferences", &serialized);
    }
    current
}

async fn settings_get(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "cache": state.cache.get_cache_settings(&state.user_db),
        "cacheStats": state.cache.get_cache_stats(&state.paths),
        "readingHistoryCount": state.user_db.get_reading_history_count(),
        "preferences": get_ui_preferences(&state.user_db),
    }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CachePatchInner {
    covers_limit_mb: Option<f64>,
    pages_limit_mb: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UiPreferencesPatch {
    home_sort: Option<String>,
    home_pack: Option<String>,
    home_filters: Option<Value>,
    show_gaps: Option<bool>,
}

#[derive(Deserialize, Default)]
struct SettingsPutBody {
    cache: Option<CachePatchInner>,
    preferences: Option<UiPreferencesPatch>,
}

async fn settings_put(
    State(state): State<AppState>,
    body: Option<Json<SettingsPutBody>>,
) -> Json<Value> {
    let body = body.map(|b| b.0).unwrap_or_default();
    let cache = match body.cache {
        Some(patch) => state.cache.save_cache_settings(
            &state.user_db,
            &state.paths,
            patch.covers_limit_mb,
            patch.pages_limit_mb,
        ),
        None => state.cache.get_cache_settings(&state.user_db),
    };
    let preferences = match body.preferences {
        Some(ref patch) => save_ui_preferences(&state.user_db, patch),
        None => get_ui_preferences(&state.user_db),
    };
    Json(json!({
        "cache": cache,
        "cacheStats": state.cache.get_cache_stats(&state.paths),
        "preferences": preferences,
    }))
}

#[derive(Deserialize, Default)]
struct ClearCacheBody {
    target: Option<String>,
}

async fn settings_cache_clear(
    State(state): State<AppState>,
    body: Option<Json<ClearCacheBody>>,
) -> Json<Value> {
    let target = match body.and_then(|b| b.0.target).as_deref() {
        Some("covers") => ClearTarget::Covers,
        Some("pages") => ClearTarget::Pages,
        Some("manifests") => ClearTarget::Manifests,
        _ => ClearTarget::All,
    };
    let (deleted_files, freed_bytes) = state.cache.clear_cache(target, &state.paths);
    if matches!(target, ClearTarget::Manifests | ClearTarget::All) {
        state.iiif.clear_manifest_cache();
    }
    Json(json!({
        "deletedFiles": deleted_files,
        "freedBytes": freed_bytes,
        "cacheStats": state.cache.get_cache_stats(&state.paths),
    }))
}

async fn catalog_status(State(state): State<AppState>) -> Json<Value> {
    let mut val = serde_json::to_value(state.catalog.get_catalog_info()).unwrap_or(json!({}));
    if let Value::Object(ref mut map) = val {
        map.insert(
            "manifestUrl".to_string(),
            Value::String(state.updater.get_configured_manifest_url(&state.user_db)),
        );
    }
    Json(val)
}

async fn catalog_packs_list(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    let installed = state.catalog.get_installed_packs();
    let manifest_url = state.updater.get_configured_manifest_url(&state.user_db);
    let include_remote = params.get("remote").is_some_and(|v| v == "1");

    if !include_remote {
        return (
            StatusCode::OK,
            Json(json!({
                "manifestUrl": manifest_url,
                "installed": installed,
                "remote": Value::Null,
            })),
        );
    }

    match state
        .updater
        .fetch_remote_manifest(&state.http_client, &state.user_db, None)
        .await
    {
        Ok((resolved_url, remote)) => {
            let installed_map: HashMap<String, Option<String>> = installed
                .iter()
                .map(|p| (p.id.clone(), p.version.clone()))
                .collect();
            let packs: Vec<Value> = remote
                .packs
                .iter()
                .map(|rp| {
                    let inst_ver = installed_map.get(&rp.id).cloned().flatten();
                    let is_installed = installed_map.contains_key(&rp.id);
                    let update_available =
                        is_installed && inst_ver.as_deref() != Some(rp.version.as_str());
                    json!({
                        "id": rp.id,
                        "label": rp.label,
                        "description": rp.description,
                        "defaultInstalled": rp.default_installed,
                        "categories": rp.categories,
                        "installed": is_installed,
                        "installedVersion": inst_ver,
                        "remoteVersion": rp.version,
                        "updateAvailable": update_available,
                        "issueCount": rp.issue_count,
                        "seriesCount": rp.series_count,
                        "uncompressedBytes": rp.uncompressed_bytes,
                        "compressedBytes": rp.compressed_bytes,
                    })
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "manifestUrl": resolved_url,
                    "installed": installed,
                    "remote": remote,
                    "packs": packs,
                })),
            )
        }
        Err(err) => (
            StatusCode::OK,
            Json(json!({
                "manifestUrl": manifest_url,
                "installed": installed,
                "remote": Value::Null,
                "remoteError": err,
            })),
        ),
    }
}

async fn catalog_pack_install(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<CatalogManifestOverrideBody>>,
) -> (StatusCode, Json<Value>) {
    let override_url = body.and_then(|b| b.0.manifest_url);
    match state
        .updater
        .install_or_update_pack(
            &state.http_client,
            &state.user_db,
            &state.catalog,
            &state.paths,
            &id,
            override_url.as_deref(),
        )
        .await
    {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn catalog_pack_remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    match state.updater.remove_pack(&state.catalog, &state.paths, &id).await {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogSettingsBody {
    manifest_url: Option<String>,
}

async fn catalog_settings_put(
    State(state): State<AppState>,
    Json(body): Json<CatalogSettingsBody>,
) -> Json<Value> {
    if let Some(url) = body.manifest_url {
        state
            .user_db
            .set_app_setting("catalog_manifest_url", url.trim());
    }
    Json(json!({
        "manifestUrl": state.updater.get_configured_manifest_url(&state.user_db)
    }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CatalogManifestOverrideBody {
    manifest_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct AppUpdateCheckBody {
    force: Option<bool>,
}

async fn app_update_get(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match state
        .app_update
        .check_for_update(&state.http_client, &state.user_db, false)
        .await
    {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn app_update_check(
    State(state): State<AppState>,
    body: Option<Json<AppUpdateCheckBody>>,
) -> (StatusCode, Json<Value>) {
    let force = body.and_then(|b| b.0.force).unwrap_or(false);
    match state
        .app_update
        .check_for_update(&state.http_client, &state.user_db, force)
        .await
    {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn app_update_install(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match state
        .app_update
        .install_windows_update(&state.http_client, &state.user_db)
        .await
    {
        Ok(res) => {
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(0);
            });
            (StatusCode::OK, Json(res))
        }
        Err(InstallError::BadRequest(err)) => {
            (StatusCode::BAD_REQUEST, Json(json!({ "error": err })))
        }
        Err(InstallError::Failed(err)) => {
            (StatusCode::BAD_GATEWAY, Json(json!({ "error": err })))
        }
    }
}

#[derive(Debug, Deserialize)]
struct OpenUrlBody {
    url: String,
}

async fn app_open_url(Json(body): Json<OpenUrlBody>) -> (StatusCode, Json<Value>) {
    let validated = match validate_external_url(&body.url) {
        Ok(u) => u,
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    };
    match open_external_url(&validated) {
        Ok(()) => (StatusCode::OK, Json(json!({ "opened": true }))),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
    }
}

async fn catalog_check(
    State(state): State<AppState>,
    body: Option<Json<CatalogManifestOverrideBody>>,
) -> (StatusCode, Json<Value>) {
    let override_url = body.and_then(|b| b.0.manifest_url);
    match state
        .updater
        .check_for_update(
            &state.http_client,
            &state.user_db,
            &state.catalog,
            override_url.as_deref(),
        )
        .await
    {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn catalog_update(
    State(state): State<AppState>,
    body: Option<Json<CatalogManifestOverrideBody>>,
) -> (StatusCode, Json<Value>) {
    let override_url = body.and_then(|b| b.0.manifest_url);
    match state
        .updater
        .apply_update(
            &state.http_client,
            &state.user_db,
            &state.catalog,
            &state.paths,
            override_url.as_deref(),
        )
        .await
    {
        Ok(res) => (StatusCode::OK, Json(serde_json::to_value(res).unwrap())),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

async fn reading_recent(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let show_all = params.get("all").is_some_and(|v| v == "1");
    let limit_raw = params
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&n| n != 0)
        .unwrap_or(8);
    let limit = limit_raw.clamp(1, 100);
    let rows = if show_all {
        state.user_db.get_recent_reading_rows(None)
    } else {
        state.user_db.get_recent_reading_rows(Some(limit))
    };

    let issue_ids: Vec<String> = rows.iter().map(|r| r.identifier.clone()).collect();
    let issues_map = state.catalog.get_issues_by_ids(&state.user_db, &issue_ids);

    let mut needed_series_ids: Vec<String> = issues_map
        .values()
        .map(|iss| iss.series_id.clone())
        .collect();
    needed_series_ids.sort();
    needed_series_ids.dedup();
    let series_map = state
        .catalog
        .get_series_by_ids(&state.user_db, &needed_series_ids);

    let recent: Vec<Value> = rows
        .into_iter()
        .filter_map(|r| {
            let iss = issues_map.get(&r.identifier)?;
            let ser = series_map.get(&iss.series_id);
            Some(json!({
                "identifier": r.identifier,
                "current_page": r.current_page,
                "total_pages": r.total_pages,
                "bookmarks_json": r.bookmarks_json,
                "last_read_at": r.last_read_at,
                "title": iss.title,
                "series_id": iss.series_id,
                "series_name": ser.map(|s| s.name.clone()).unwrap_or_else(|| iss.series_id.clone()),
                "pub_year": iss.pub_year,
                "pub_month": iss.pub_month,
            }))
        })
        .collect();

    Json(json!({
        "recent": recent,
        "totalCount": state.user_db.get_reading_history_count(),
    }))
}

async fn reading_delete_one(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> Json<Value> {
    let deleted = state.user_db.delete_reading_progress(&identifier);
    Json(json!({
        "deleted": deleted,
        "totalCount": state.user_db.get_reading_history_count(),
    }))
}

async fn reading_clear_all(State(state): State<AppState>) -> Json<Value> {
    let deleted_count = state.user_db.clear_reading_history();
    Json(json!({ "deletedCount": deleted_count }))
}

async fn reader_manifest(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> (StatusCode, Json<Value>) {
    let issue = state.catalog.get_issue_by_id(&state.user_db, &identifier);
    if issue.as_ref().is_some_and(|i| i.access_restricted == 1) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "This issue is borrow-only on Internet Archive and cannot be streamed directly in ArchiveReader. Open it on Archive.org to borrow it with an Internet Archive account.",
                "issue": issue,
                "accessRestricted": true,
            })),
        );
    }
    let progress = state.user_db.get_reading_progress(&identifier);

    match state.iiif.get_reader_manifest(&state.paths, &identifier).await {
        Ok(manifest) => {
            let prog_json = match progress {
                Some(p) => {
                    let bookmarks: Vec<i64> =
                        serde_json::from_str(&p.bookmarks_json).unwrap_or_default();
                    json!({
                        "currentPage": p.current_page,
                        "totalPages": p.total_pages,
                        "bookmarks": bookmarks,
                    })
                }
                None => json!({
                    "currentPage": 0,
                    "totalPages": manifest.page_count,
                    "bookmarks": [],
                }),
            };
            (
                StatusCode::OK,
                Json(json!({
                    "manifest": manifest,
                    "issue": issue,
                    "progress": prog_json,
                })),
            )
        }
        Err(err) => {
            let restricted = issue.as_ref().is_some_and(|i| i.access_restricted == 1);
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": err,
                    "issue": issue,
                    "accessRestricted": restricted,
                })),
            )
        }
    }
}

async fn reader_page(
    State(state): State<AppState>,
    Path((identifier, page_index)): Path<(String, isize)>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if page_index < 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid page index" })),
        )
            .into_response();
    }
    if state
        .catalog
        .get_issue_by_id(&state.user_db, &identifier)
        .is_some_and(|i| i.access_restricted == 1)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "This issue is borrow-only on Internet Archive and must be borrowed on Archive.org.",
                "accessRestricted": true,
            })),
        )
            .into_response();
    }
    let width = params
        .get("w")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&n| n != 0)
        .unwrap_or(1200);

    match state
        .iiif
        .fetch_page_image(
            &state.paths,
            &state.user_db,
            &state.cache,
            &identifier,
            page_index as usize,
            width,
        )
        .await
    {
        Ok((bytes, ct)) => {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                ct.parse().unwrap_or_else(|_| "image/jpeg".parse().unwrap()),
            );
            headers.insert(
                header::CACHE_CONTROL,
                "public, max-age=604800".parse().unwrap(),
            );
            (StatusCode::OK, headers, bytes).into_response()
        }
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressPutBody {
    current_page: Option<i64>,
    total_pages: Option<i64>,
    bookmarks: Option<Vec<i64>>,
}

async fn reader_progress_put(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
    Json(body): Json<ProgressPutBody>,
) -> Json<Value> {
    let saved = state.user_db.save_reading_progress(
        &identifier,
        body.current_page.unwrap_or(0),
        body.total_pages.unwrap_or(0),
        body.bookmarks.as_deref(),
    );
    let bookmarks: Vec<i64> = serde_json::from_str(&saved.bookmarks_json).unwrap_or_default();
    Json(json!({
        "progress": {
            "currentPage": saved.current_page,
            "totalPages": saved.total_pages,
            "bookmarks": bookmarks,
        }
    }))
}

async fn cover_image(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> Response {
    let is_restricted = state
        .catalog
        .get_issue_by_id(&state.user_db, &identifier)
        .is_some_and(|i| i.access_restricted == 1);
    match state
        .iiif
        .fetch_cover_image(
            &state.paths,
            &state.user_db,
            &state.cache,
            &identifier,
            is_restricted,
        )
        .await
    {
        Ok((bytes, ct, is_fallback)) => {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                ct.parse().unwrap_or_else(|_| "image/jpeg".parse().unwrap()),
            );
            let cache_val = if is_fallback {
                "public, max-age=300"
            } else {
                "public, max-age=604800"
            };
            headers.insert(header::CACHE_CONTROL, cache_val.parse().unwrap());
            (StatusCode::OK, headers, bytes).into_response()
        }
        Err(_) => (StatusCode::NOT_FOUND, "Cover not found").into_response(),
    }
}

async fn static_handler(uri: axum::http::Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let req_path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    let (asset, effective_path) = match ClientAssets::get(req_path) {
        Some(a) => (Some(a), req_path),
        None => (ClientAssets::get("index.html"), "index.html"),
    };

    let Some(file) = asset else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };

    let mime = mime_guess::from_path(effective_path).first_or_octet_stream();
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref());

    if effective_path == "index.html" || effective_path == "sw.js" {
        builder = builder.header(header::CACHE_CONTROL, "no-cache");
    } else if effective_path.starts_with("assets/") {
        builder = builder.header(
            header::CACHE_CONTROL,
            "public, max-age=31536000, immutable",
        );
    } else {
        builder = builder.header(header::CACHE_CONTROL, "public, max-age=86400");
    }

    builder
        .body(Body::from(file.data.into_owned()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn axum_route_decodes_percent_2f_composite_identifier() {
        let app = Router::new().route(
            "/api/reader/{identifier}/manifest",
            get(|Path(identifier): Path<String>| async move {
                Json(json!({ "identifier": identifier }))
            }),
        );

        let req = Request::builder()
            .uri("/api/reader/OMNI197908%2FBest_of_OMNI_1_1980/manifest")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["identifier"], "OMNI197908/Best_of_OMNI_1_1980");
    }

    fn create_v2_pack_db(
        path: &std::path::Path,
        pack_id: &str,
        label: &str,
        categories_json: &str,
        default_installed: bool,
        sql_seed: &str,
    ) {
        let conn = rusqlite::Connection::open(path).unwrap();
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
               name, categories, tags, description, publisher, content='series', content_rowid='rowid', tokenize='unicode61'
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
               title, tags, description, content='issues', content_rowid='rowid', tokenize='unicode61'
             );
             CREATE TABLE sync_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute_batch(sql_seed).unwrap();
        for (k, v) in [
            (archive_core::packs::SYNC_KEY_PACK_ID, pack_id),
            (archive_core::packs::SYNC_KEY_PACK_LABEL, label),
            (archive_core::packs::SYNC_KEY_PACK_DESCRIPTION, "Test pack"),
            (
                archive_core::packs::SYNC_KEY_PACK_DEFAULT_INSTALLED,
                if default_installed { "true" } else { "false" },
            ),
            (
                archive_core::packs::SYNC_KEY_PACK_CATEGORIES_JSON,
                categories_json,
            ),
        ] {
            conn.execute(
                "INSERT INTO sync_state (key, value) VALUES (?, ?)",
                [k, v],
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO series_fts(series_fts) VALUES('rebuild');
             INSERT INTO issues_fts(issues_fts) VALUES('rebuild');",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn borrow_only_issue_short_circuits_manifest_and_page_with_403() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_restricted_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        paths.ensure_dirs().unwrap();

        create_v2_pack_db(
            &paths.pack_db_path("magazines").unwrap(),
            "magazines",
            "Magazines",
            r#"["Computers & Tech","General"]"#,
            true,
            "INSERT INTO series (id, name, sort_name, content_type, categories, issue_count, updated_at)
             VALUES ('test-mag', 'Test Mag', 'test mag', 'magazines', 'General', 1, 0);
             INSERT INTO issues (identifier, series_id, title, access_restricted, created_at)
             VALUES ('restricted-issue-1', 'test-mag', 'Test Mag #1', 1, 0);",
        );

        let state = AppState::new(paths).unwrap();
        let app = build_router(state);

        let manifest_req = Request::builder()
            .uri("/api/reader/restricted-issue-1/manifest")
            .body(Body::empty())
            .unwrap();
        let manifest_res = app.clone().oneshot(manifest_req).await.unwrap();
        assert_eq!(manifest_res.status(), StatusCode::FORBIDDEN);
        let manifest_bytes = manifest_res.into_body().collect().await.unwrap().to_bytes();
        let manifest_json: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        assert_eq!(manifest_json["accessRestricted"], true);
        assert_eq!(manifest_json["issue"]["identifier"], "restricted-issue-1");

        let page_req = Request::builder()
            .uri("/api/reader/restricted-issue-1/page/0")
            .body(Body::empty())
            .unwrap();
        let page_res = app.oneshot(page_req).await.unwrap();
        assert_eq!(page_res.status(), StatusCode::FORBIDDEN);
        let page_bytes = page_res.into_body().collect().await.unwrap().to_bytes();
        let page_json: Value = serde_json::from_slice(&page_bytes).unwrap();
        assert_eq!(page_json["accessRestricted"], true);

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn multi_pack_discovery_search_and_non_destructive_pack_removal() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_multipack_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        paths.ensure_dirs().unwrap();

        create_v2_pack_db(
            &paths.pack_db_path("magazines").unwrap(),
            "magazines",
            "Magazines",
            r#"["Computers & Tech","General"]"#,
            true,
            "INSERT INTO series (id, name, sort_name, content_type, categories, tags, issue_count, updated_at)
             VALUES ('byte', 'Byte', 'byte', 'magazines', 'Computers & Tech', 'computers', 1, 0);
             INSERT INTO issues (identifier, series_id, title, tags, description, created_at)
             VALUES ('byte-1980', 'byte', 'Byte 1980', 'computers', 'Microcomputer review', 0);",
        );
        create_v2_pack_db(
            &paths.pack_db_path("pulps").unwrap(),
            "pulps",
            "Pulps",
            r#"["Science Fiction","General"]"#,
            false,
            "INSERT INTO series (id, name, sort_name, content_type, categories, tags, description, issue_count, updated_at)
             VALUES ('astounding', 'Astounding', 'astounding', 'pulps', 'Science Fiction', 'science fiction, short stories', 'Science fiction short story pulp', 1, 0);
             INSERT INTO issues (identifier, series_id, title, tags, description, created_at)
             VALUES ('astounding-1950', 'astounding', 'Astounding 1950', 'science fiction, short stories', 'Classic science fiction short story issue', 0);",
        );
        // Should be ignored by dynamic pack discovery.
        let _ = rusqlite::Connection::open(paths.staging_db_path()).unwrap();

        let state = AppState::new(paths).unwrap();
        state
            .user_db
            .save_reading_progress("astounding-1950", 5, 20, None);
        let app = build_router(state.clone());

        // /api/catalog/packs sees magazines + pulps, ignores catalog-staging.db.
        let packs_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/catalog/packs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(packs_res.status(), StatusCode::OK);
        let packs_json: Value =
            serde_json::from_slice(&packs_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(packs_json["installed"].as_array().unwrap().len(), 2);

        // /api/filters?pack=pulps returns curated categories from sync_state.
        let filters_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/filters?pack=pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(filters_res.status(), StatusCode::OK);
        let filters_json: Value =
            serde_json::from_slice(&filters_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(filters_json["categories"], json!(["Science Fiction", "General"]));

        // /api/search returns both matching series and matching issue.
        let search_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/search?q=science%20fiction%20short%20story&pack=pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(search_res.status(), StatusCode::OK);
        let search_json: Value =
            serde_json::from_slice(&search_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(search_json["series"][0]["id"], "astounding");
        assert_eq!(search_json["issues"][0]["identifier"], "astounding-1950");

        // Removing pulps skips its row in /api/reading/recent but keeps it in user.db.
        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/catalog/packs/pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        let recent_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/reading/recent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let recent_json: Value =
            serde_json::from_slice(&recent_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(recent_json["recent"].as_array().unwrap().len(), 0);
        assert!(state
            .user_db
            .get_reading_progress("astounding-1950")
            .is_some());

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
