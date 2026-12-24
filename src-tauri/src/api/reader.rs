use crate::api::AppState;
use crate::services::iiif::IiifService;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
pub struct RecentQuery {
    all: Option<String>,
    limit: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct PageQuery {
    w: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressPutBody {
    current_page: Option<i64>,
    total_pages: Option<i64>,
    bookmarks: Option<Vec<i64>>,
}

pub async fn reading_recent(
    State(state): State<AppState>,
    Query(params): Query<RecentQuery>,
) -> Json<Value> {
    let show_all = params.all.as_deref() == Some("1");
    let limit = params
        .limit
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&n| n != 0)
        .unwrap_or(8)
        .clamp(1, 100);

    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let result = tokio::task::spawn_blocking(move || {
        let rows = if show_all {
            user_db.get_recent_reading_rows(None)
        } else {
            user_db.get_recent_reading_rows(Some(limit))
        };
        let issue_ids: Vec<String> = rows.iter().map(|r| r.identifier.clone()).collect();
        let issues_map = catalog.get_issues_by_ids(&user_db, &issue_ids);

        let mut needed_series_ids: Vec<String> = issues_map
            .values()
            .map(|iss| iss.series_id.clone())
            .collect();
        needed_series_ids.sort();
        needed_series_ids.dedup();
        let series_map = catalog.get_series_by_ids(&user_db, &needed_series_ids);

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

        // Compute visible totalCount matching currently installed packs.
        let total_visible = if show_all {
            recent.len()
        } else {
            let all_rows = user_db.get_recent_reading_rows(None);
            let all_ids: Vec<String> = all_rows.into_iter().map(|r| r.identifier).collect();
            let existing = catalog.get_issues_by_ids(&user_db, &all_ids);
            existing.len()
        };

        (recent, total_visible)
    })
    .await;

    match result {
        Ok((recent, total_count)) => Json(json!({
            "recent": recent,
            "totalCount": total_count,
        })),
        Err(_) => Json(json!({ "recent": [], "totalCount": 0 })),
    }
}

pub async fn reading_delete_one(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> (StatusCode, Json<Value>) {
    let user_db = state.user_db.clone();
    match tokio::task::spawn_blocking(move || {
        let deleted = user_db.delete_reading_progress(&identifier)?;
        let total = user_db.get_reading_history_count();
        Ok::<_, String>((deleted, total))
    })
    .await
    {
        Ok(Ok((deleted, total))) => (
            StatusCode::OK,
            Json(json!({ "deleted": deleted, "totalCount": total })),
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

pub async fn reading_clear_all(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let user_db = state.user_db.clone();
    match tokio::task::spawn_blocking(move || user_db.clear_reading_history()).await {
        Ok(Ok(deleted_count)) => (
            StatusCode::OK,
            Json(json!({ "deletedCount": deleted_count })),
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

pub async fn reader_manifest(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> (StatusCode, Json<Value>) {
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let id_lookup = identifier.clone();
    let (issue, progress) = tokio::task::spawn_blocking(move || {
        (
            catalog.get_issue_by_id(&user_db, &id_lookup),
            user_db.get_reading_progress(&id_lookup),
        )
    })
    .await
    .unwrap_or((None, None));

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

    match state
        .iiif
        .get_reader_manifest(&state.paths, &identifier)
        .await
    {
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

pub async fn reader_page(
    State(state): State<AppState>,
    Path((identifier, page_index)): Path<(String, isize)>,
    Query(params): Query<PageQuery>,
) -> Response {
    if page_index < 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid page index" })),
        )
            .into_response();
    }
    let catalog = state.catalog.clone();
    let id_check = identifier.clone();
    let is_restricted = tokio::task::spawn_blocking(move || catalog.is_issue_restricted(&id_check))
        .await
        .unwrap_or(false);
    if is_restricted {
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
        .w
        .as_deref()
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
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))).into_response(),
    }
}

pub async fn reader_progress_put(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
    Json(body): Json<ProgressPutBody>,
) -> (StatusCode, Json<Value>) {
    let user_db = state.user_db.clone();
    let res = tokio::task::spawn_blocking(move || {
        user_db.save_reading_progress(
            &identifier,
            body.current_page.unwrap_or(0),
            body.total_pages.unwrap_or(0),
            body.bookmarks.as_deref(),
        )
    })
    .await;
    match res {
        Ok(Ok(saved)) => {
            let bookmarks: Vec<i64> =
                serde_json::from_str(&saved.bookmarks_json).unwrap_or_default();
            (
                StatusCode::OK,
                Json(json!({
                    "progress": {
                        "currentPage": saved.current_page,
                        "totalPages": saved.total_pages,
                        "bookmarks": bookmarks,
                    }
                })),
            )
        }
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

pub async fn cover_image(
    State(state): State<AppState>,
    Path(identifier): Path<String>,
) -> Response {
    // Fast path: skip CatalogReader lookup completely when the cover is already cached on disk.
    let is_restricted = if IiifService::has_cached_cover(&state.paths, &identifier) {
        false
    } else {
        let catalog = state.catalog.clone();
        let id_check = identifier.clone();
        tokio::task::spawn_blocking(move || catalog.is_issue_restricted(&id_check))
            .await
            .unwrap_or(false)
    };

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
