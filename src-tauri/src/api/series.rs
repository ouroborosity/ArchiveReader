use crate::api::AppState;
use crate::catalog_reader::SeriesSearchFilters;
use crate::featured::FEATURED_MAGAZINES;
use crate::services::wikipedia::{
    fetch_magazine_guide, fetch_wikipedia_by_title, search_wikipedia_candidates,
    MagazineGuideContext,
};
use crate::timeline::build_series_timeline;
use crate::user_db::IssueOverridePatch;
use archive_core::types::{SeriesRow, WikiFacts};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn series_with_wiki_facts(series: &SeriesRow) -> Value {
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

fn is_valid_cadence(c: &str) -> bool {
    matches!(
        c,
        "auto"
            | "daily"
            | "weekly"
            | "biweekly"
            | "monthly"
            | "bimonthly"
            | "quarterly"
            | "annual"
            | "sequential"
    )
}

fn is_valid_timeline_mode(m: &str) -> bool {
    matches!(m, "auto" | "calendar" | "sequential")
}

#[derive(Deserialize, Default)]
pub struct FiltersQuery {
    pack: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    q: Option<String>,
    sort: Option<String>,
    pack: Option<String>,
    decade: Option<String>,
    min_issues: Option<String>,
    category: Option<String>,
    topic: Option<String>,
    tag: Option<String>,
    country: Option<String>,
    language: Option<String>,
    publisher: Option<String>,
    open_only: Option<String>,
    limit: Option<String>,
    offset: Option<String>,
    issue_limit: Option<String>,
    issue_offset: Option<String>,
}

impl SearchQuery {
    fn to_filters(&self) -> SeriesSearchFilters {
        let min_raw = self
            .min_issues
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        SeriesSearchFilters {
            pack: self.pack.clone().filter(|s| !s.is_empty()),
            decade: self.decade.clone().filter(|s| !s.is_empty()),
            min_issues: if min_raw > 1 { Some(min_raw) } else { None },
            category: self
                .category
                .clone()
                .or_else(|| self.topic.clone())
                .filter(|s| !s.is_empty()),
            tag: self.tag.clone().filter(|s| !s.is_empty()),
            country: self.country.clone().filter(|s| !s.is_empty()),
            language: self.language.clone().filter(|s| !s.is_empty()),
            publisher: self.publisher.clone().filter(|s| !s.is_empty()),
            open_only: self.open_only.as_deref() == Some("1"),
        }
    }

    fn sort_key(&self) -> &'static str {
        match self.sort.as_deref() {
            Some("name") => "name",
            Some("year") => "year",
            Some("issues") => "issues",
            _ => "popular",
        }
    }
}

pub async fn featured(State(state): State<AppState>) -> Json<Value> {
    let catalog = state.catalog.clone();
    let map = tokio::task::spawn_blocking(move || catalog.get_featured_series_map())
        .await
        .unwrap_or_default();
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

pub async fn filters(
    State(state): State<AppState>,
    Query(params): Query<FiltersQuery>,
) -> Json<Value> {
    let catalog = state.catalog.clone();
    let pack = params.pack.filter(|s| !s.is_empty());
    let available =
        tokio::task::spawn_blocking(move || catalog.get_available_filters(pack.as_deref())).await;
    match available {
        Ok(f) => Json(serde_json::to_value(f).unwrap_or_else(|_| json!({}))),
        Err(_) => Json(json!({})),
    }
}

#[derive(Deserialize)]
pub struct SaveShelfBody {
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

pub async fn shelves_list(State(state): State<AppState>) -> Json<Value> {
    let user_db = state.user_db.clone();
    let rows = tokio::task::spawn_blocking(move || user_db.list_smart_shelves())
        .await
        .unwrap_or_default();
    let shelves: Vec<Value> = rows.into_iter().map(shelf_to_json).collect();
    Json(json!({ "shelves": shelves }))
}

pub async fn shelves_create(
    State(state): State<AppState>,
    Json(body): Json<SaveShelfBody>,
) -> Response {
    let name = body.name.trim().to_string();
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
    let user_db = state.user_db.clone();
    let query = body.query.trim().to_string();
    let sort = body.sort.trim().to_string();
    let res = tokio::task::spawn_blocking(move || {
        user_db.save_smart_shelf(&id, &name, &query, &sort, &filters_json)
    })
    .await;
    match res {
        Ok(Ok(row)) => {
            (StatusCode::OK, Json(json!({ "shelf": shelf_to_json(row) }))).into_response()
        }
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

pub async fn shelves_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let user_db = state.user_db.clone();
    match tokio::task::spawn_blocking(move || user_db.delete_smart_shelf(&id)).await {
        Ok(Ok(deleted)) => (StatusCode::OK, Json(json!({ "deleted": deleted }))),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        ),
    }
}

async fn run_search(
    state: &AppState,
    params: SearchQuery,
    always_include_issues: bool,
) -> Json<Value> {
    let q = params.q.clone().unwrap_or_default();
    let sort = params.sort_key();
    let filters = params.to_filters();
    let default_limit = if q.trim().is_empty() { 60 } else { 120 };
    let limit = params
        .limit
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(default_limit);
    let offset = params
        .offset
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let issue_limit = params
        .issue_limit
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(40);
    let issue_offset = params
        .issue_offset
        .as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let include_issues = always_include_issues || !q.trim().is_empty();

    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let result = tokio::task::spawn_blocking(move || {
        let page = catalog.search_series_local(&user_db, &q, sort, &filters, limit, offset);
        let issues = if include_issues {
            catalog.search_issues_local(&user_db, &q, &filters, issue_limit, issue_offset)
        } else {
            Vec::new()
        };
        (page, issues)
    })
    .await;

    match result {
        Ok((page, issues)) => Json(json!({
            "series": page.series,
            "totalCount": page.total_count,
            "hasMore": page.has_more,
            "issues": issues,
        })),
        Err(_) => Json(json!({
            "series": [],
            "totalCount": 0,
            "hasMore": false,
            "issues": [],
        })),
    }
}

pub async fn search_all(
    State(state): State<AppState>,
    Query(params): Query<SearchQuery>,
) -> Json<Value> {
    run_search(&state, params, true).await
}

pub async fn series_list(
    State(state): State<AppState>,
    Query(params): Query<SearchQuery>,
) -> Json<Value> {
    run_search(&state, params, false).await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SeriesDetailQuery {
    hide_restricted: Option<String>,
}

pub async fn series_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<SeriesDetailQuery>,
) -> (StatusCode, Json<Value>) {
    let hide_restricted = params.hide_restricted.as_deref() == Some("1");
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let result = tokio::task::spawn_blocking(move || {
        let series = catalog.get_series_by_id(&user_db, &id)?;
        let issues = catalog.get_issues_for_series(&user_db, &series.id);
        let timeline = build_series_timeline(&series, &issues, hide_restricted);
        let idents: Vec<String> = issues.iter().map(|i| i.identifier.clone()).collect();
        let progress_raw = user_db.get_progress_map_for_identifiers(&idents);
        let progress_map: HashMap<String, Value> = progress_raw
            .into_iter()
            .map(|(k, (cp, tp))| (k, json!({ "currentPage": cp, "totalPages": tp })))
            .collect();
        Some((series, timeline, progress_map))
    })
    .await;

    match result {
        Ok(Some((series, timeline, progress_map))) => (
            StatusCode::OK,
            Json(json!({
                "series": series_with_wiki_facts(&series),
                "timeline": timeline,
                "progressMap": progress_map,
            })),
        ),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Magazine not found in catalog" })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        ),
    }
}

pub async fn series_guide(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let id_lookup = id.clone();
    let Ok(Some(mut series)) =
        tokio::task::spawn_blocking(move || catalog.get_series_by_id(&user_db, &id_lookup)).await
    else {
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
        };
        let guide = fetch_magazine_guide(&state.http_client, &series.name, &ctx).await;
        let user_db = state.user_db.clone();
        let catalog = state.catalog.clone();
        let series_id = series.id.clone();
        if let Ok(Some(updated)) = tokio::task::spawn_blocking(move || {
            let _ = user_db.save_user_series_wiki(
                &series_id,
                "matched",
                Some(&guide.title),
                Some(&guide.summary),
                Some(&guide.url),
                guide.thumbnail.as_deref(),
                guide.wikidata_id.as_deref(),
                Some(&guide.facts),
            );
            catalog.get_series_by_id(&user_db, &series_id)
        })
        .await
        {
            series = updated;
        }
    }

    (
        StatusCode::OK,
        Json(json!({ "series": series_with_wiki_facts(&series) })),
    )
}

#[derive(Deserialize)]
pub struct SeriesPatchBody {
    name: Option<String>,
    cadence: Option<String>,
    timeline_mode: Option<String>,
}

pub async fn series_patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SeriesPatchBody>,
) -> (StatusCode, Json<Value>) {
    if let Some(ref c) = body.cadence {
        if !is_valid_cadence(c) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("Invalid cadence '{c}'") })),
            );
        }
    }
    if let Some(ref m) = body.timeline_mode {
        if !is_valid_timeline_mode(m) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("Invalid timeline_mode '{m}'") })),
            );
        }
    }
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<Option<SeriesRow>, String> {
        if catalog.get_series_by_id(&user_db, &id).is_none() {
            return Ok(None);
        }
        user_db.save_user_series_settings(
            &id,
            body.name.as_deref(),
            body.cadence.as_deref(),
            body.timeline_mode.as_deref(),
        )?;
        Ok(catalog.get_series_by_id(&user_db, &id))
    })
    .await;

    match result {
        Ok(Ok(Some(updated))) => (
            StatusCode::OK,
            Json(json!({ "series": series_with_wiki_facts(&updated) })),
        ),
        Ok(Ok(None)) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        ),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        ),
    }
}

#[derive(Deserialize, Default)]
pub struct WikiSearchQuery {
    q: Option<String>,
}

pub async fn series_wiki_search(
    State(state): State<AppState>,
    Query(params): Query<WikiSearchQuery>,
) -> Json<Value> {
    let q = params.q.unwrap_or_default();
    if q.trim().is_empty() {
        return Json(json!({ "candidates": [] }));
    }
    let candidates = search_wikipedia_candidates(&state.http_client, &q).await;
    Json(json!({ "candidates": candidates }))
}

#[derive(Deserialize)]
pub struct WikiPutBody {
    action: String,
    title: Option<String>,
}

pub async fn series_wiki_put(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<WikiPutBody>,
) -> (StatusCode, Json<Value>) {
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let id_lookup = id.clone();
    let Ok(Some(series)) =
        tokio::task::spawn_blocking(move || catalog.get_series_by_id(&user_db, &id_lookup)).await
    else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        );
    };

    if body.action == "unlink" {
        let user_db = state.user_db.clone();
        let catalog = state.catalog.clone();
        let res = tokio::task::spawn_blocking(move || -> Result<Option<SeriesRow>, String> {
            user_db.save_user_series_wiki(&id, "unlinked", None, None, None, None, None, None)?;
            Ok(catalog.get_series_by_id(&user_db, &id))
        })
        .await;
        return match res {
            Ok(Ok(Some(updated))) => (
                StatusCode::OK,
                Json(json!({ "series": series_with_wiki_facts(&updated) })),
            ),
            Ok(Err(err)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err })),
            ),
            _ => (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Series not found" })),
            ),
        };
    }

    let guide = if body.action == "assign" {
        if let Some(ref title) = body.title {
            let Some(g) = fetch_wikipedia_by_title(&state.http_client, title).await else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Wikipedia article not found" })),
                );
            };
            g
        } else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Missing Wikipedia title" })),
            );
        }
    } else {
        let ctx = MagazineGuideContext {
            ia_collection: series.ia_collection.clone(),
            cover_identifier: series.cover_identifier.clone(),
            issue_count: series.issue_count,
            first_year: series.first_year,
            last_year: series.last_year,
        };
        fetch_magazine_guide(&state.http_client, &series.name, &ctx).await
    };

    let user_db = state.user_db.clone();
    let catalog = state.catalog.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Option<SeriesRow>, String> {
        user_db.save_user_series_wiki(
            &id,
            "matched",
            Some(&guide.title),
            Some(&guide.summary),
            Some(&guide.url),
            guide.thumbnail.as_deref(),
            guide.wikidata_id.as_deref(),
            Some(&guide.facts),
        )?;
        Ok(catalog.get_series_by_id(&user_db, &id))
    })
    .await;

    match res {
        Ok(Ok(Some(updated))) => (
            StatusCode::OK,
            Json(json!({ "series": series_with_wiki_facts(&updated) })),
        ),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Series not found" })),
        ),
    }
}

pub async fn issue_patch(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
    Json(patch_val): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let patch: IssueOverridePatch = match serde_json::from_value(patch_val) {
        Ok(p) => p,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("Invalid issue patch payload: {err}") })),
            );
        }
    };

    if let Some(Some(y)) = patch.pub_year {
        if !(1700..=2100).contains(&y) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "pub_year must be between 1700 and 2100" })),
            );
        }
    }
    if let Some(Some(m)) = patch.pub_month {
        if !(1..=12).contains(&m) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "pub_month must be between 1 and 12" })),
            );
        }
    }
    if let Some(Some(me)) = patch.pub_month_end {
        if !(1..=12).contains(&me) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "pub_month_end must be between 1 and 12" })),
            );
        }
    }

    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let res = tokio::task::spawn_blocking(
        move || -> Result<Option<archive_core::types::IssueRow>, String> {
            if catalog.get_issue_by_id(&user_db, &identifier).is_none() {
                return Ok(None);
            }
            user_db.save_user_issue_override(&identifier, &patch)?;
            Ok(catalog.get_issue_by_id(&user_db, &identifier))
        },
    )
    .await;

    match res {
        Ok(Ok(Some(updated))) => (StatusCode::OK, Json(json!({ "issue": updated }))),
        Ok(Ok(None)) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Issue not found" })),
        ),
        Ok(Err(err)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err.to_string() })),
        ),
    }
}
