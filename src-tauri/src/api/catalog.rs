use crate::api::AppState;
use crate::catalog_updater::UpdaterError;
use crate::services::sorting_reports::{self, SETTING_SORTING_REPORT_ENDPOINT};
use crate::user_db::NewSortingReport;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

fn updater_err_response(err: UpdaterError) -> (StatusCode, Json<Value>) {
    let status = match err {
        UpdaterError::InvalidPackId(_) => StatusCode::BAD_REQUEST,
        UpdaterError::NotFound(_) => StatusCode::NOT_FOUND,
        UpdaterError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        UpdaterError::Upstream(_) => StatusCode::BAD_GATEWAY,
    };
    (status, Json(json!({ "error": err.message() })))
}

#[derive(Deserialize, Default)]
pub struct PacksQuery {
    remote: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSettingsBody {
    manifest_url: Option<String>,
    report_endpoint: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitCatalogReportBody {
    series_id: String,
    series_name: Option<String>,
    reported_from_pack: Option<String>,
    suggested_pack: Option<String>,
    current_content_type: Option<String>,
    current_categories: Option<String>,
    current_tags: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CatalogManifestOverrideBody {
    manifest_url: Option<String>,
}

pub async fn catalog_status(State(state): State<AppState>) -> Json<Value> {
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let updater = state.updater.clone();
    let (info, manifest_url) = tokio::task::spawn_blocking(move || {
        (
            catalog.get_catalog_info(),
            updater.get_configured_manifest_url(&user_db),
        )
    })
    .await
    .unwrap_or_else(|_| {
        (
            state.catalog.get_catalog_info(),
            state.updater.get_configured_manifest_url(&state.user_db),
        )
    });
    let mut val = serde_json::to_value(info).unwrap_or_else(|_| json!({}));
    if let Value::Object(ref mut map) = val {
        map.insert("manifestUrl".to_string(), Value::String(manifest_url));
    }
    Json(val)
}

pub async fn catalog_packs_list(
    State(state): State<AppState>,
    Query(params): Query<PacksQuery>,
) -> (StatusCode, Json<Value>) {
    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let updater = state.updater.clone();
    let (installed, manifest_url) = tokio::task::spawn_blocking(move || {
        (
            catalog.get_installed_packs(),
            updater.get_configured_manifest_url(&user_db),
        )
    })
    .await
    .unwrap_or_else(|_| (Vec::new(), String::new()));

    let include_remote = params.remote.as_deref() == Some("1");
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
            let remote_ids: std::collections::HashSet<&str> =
                remote.packs.iter().map(|rp| rp.id.as_str()).collect();
            let mut packs: Vec<Value> = remote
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
                        "retired": false,
                        "issueCount": rp.issue_count,
                        "seriesCount": rp.series_count,
                        "uncompressedBytes": rp.uncompressed_bytes,
                        "compressedBytes": rp.compressed_bytes,
                    })
                })
                .collect();
            // Keep retired locally-installed packs visible so users can cleanly remove them.
            for lp in &installed {
                if !remote_ids.contains(lp.id.as_str()) {
                    packs.push(json!({
                        "id": lp.id,
                        "label": lp.label,
                        "description": lp.description,
                        "defaultInstalled": false,
                        "categories": lp.categories,
                        "installed": true,
                        "installedVersion": lp.version,
                        "remoteVersion": "",
                        "updateAvailable": false,
                        "retired": true,
                        "issueCount": lp.issue_count,
                        "seriesCount": lp.series_count,
                        "uncompressedBytes": lp.db_size_bytes,
                        "compressedBytes": lp.db_size_bytes,
                    }));
                }
            }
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
                "remoteError": err.message(),
            })),
        ),
    }
}

pub async fn catalog_pack_install(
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
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => updater_err_response(err),
    }
}

pub async fn catalog_pack_remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    match state
        .updater
        .remove_pack(&state.catalog, &state.paths, &id)
        .await
    {
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => updater_err_response(err),
    }
}

pub async fn catalog_settings_put(
    State(state): State<AppState>,
    Json(body): Json<CatalogSettingsBody>,
) -> (StatusCode, Json<Value>) {
    if let Some(url) = body.manifest_url {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Manifest URL must use http:// or https://" })),
            );
        }
        if let Err(err) = state
            .user_db
            .set_app_setting("catalog_manifest_url", trimmed)
        {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err })),
            );
        }
    }
    if let Some(endpoint) = body.report_endpoint {
        let validated = match sorting_reports::validate_report_endpoint(&endpoint) {
            Ok(v) => v,
            Err(err) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": err })));
            }
        };
        if let Err(err) = state
            .user_db
            .set_app_setting(SETTING_SORTING_REPORT_ENDPOINT, &validated)
        {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err })),
            );
        }
    }
    (
        StatusCode::OK,
        Json(json!({
            "manifestUrl": state.updater.get_configured_manifest_url(&state.user_db),
            "reportEndpoint": sorting_reports::get_configured_report_endpoint(&state.user_db),
        })),
    )
}

fn trim_opt(val: Option<String>, max_len: usize) -> Option<String> {
    val.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(max_len).collect())
}

pub async fn catalog_reports_list(State(state): State<AppState>) -> Json<Value> {
    let user_db = state.user_db.clone();
    let val = tokio::task::spawn_blocking(move || {
        let reports = user_db.list_sorting_reports(200);
        let reported_series_ids = user_db.list_reported_series_ids();
        let endpoint = sorting_reports::get_configured_report_endpoint(&user_db);
        let pending_count = reports.iter().filter(|r| r.status != "sent").count();
        let sent_count = reports.iter().filter(|r| r.status == "sent").count();
        json!({
            "endpoint": endpoint,
            "endpointConfigured": !endpoint.is_empty(),
            "reports": reports,
            "reportedSeriesIds": reported_series_ids,
            "pendingCount": pending_count,
            "sentCount": sent_count,
        })
    })
    .await
    .unwrap_or_else(|_| json!({ "reports": [], "reportedSeriesIds": [] }));
    Json(val)
}

pub async fn catalog_reports_create(
    State(state): State<AppState>,
    Json(body): Json<SubmitCatalogReportBody>,
) -> (StatusCode, Json<Value>) {
    let Some(series_id) = trim_opt(Some(body.series_id), 160) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "seriesId is required" })),
        );
    };

    let catalog = state.catalog.clone();
    let user_db = state.user_db.clone();
    let lookup_id = series_id.clone();
    let (catalog_series, catalog_version) = tokio::task::spawn_blocking(move || {
        let series = catalog.get_series_by_id(&user_db, &lookup_id);
        let info = catalog.get_catalog_info();
        (series, info.version)
    })
    .await
    .unwrap_or((None, None));

    let series_name = trim_opt(body.series_name, 200)
        .or_else(|| catalog_series.as_ref().map(|s| s.name.clone()))
        .unwrap_or_else(|| series_id.clone());
    let current_content_type = trim_opt(body.current_content_type, 64)
        .or_else(|| catalog_series.as_ref().and_then(|s| s.content_type.clone()));
    let current_categories = trim_opt(body.current_categories, 240)
        .or_else(|| catalog_series.as_ref().and_then(|s| s.categories.clone()));
    let current_tags = trim_opt(body.current_tags, 400)
        .or_else(|| catalog_series.as_ref().and_then(|s| s.tags.clone()));

    let input = NewSortingReport {
        series_id,
        series_name,
        reported_from_pack: trim_opt(body.reported_from_pack, 48),
        suggested_pack: trim_opt(body.suggested_pack, 48),
        current_content_type,
        current_categories,
        current_tags,
        note: trim_opt(body.note, 500),
    };

    match sorting_reports::submit_report(
        &state.http_client,
        &state.user_db,
        &state.paths,
        input,
        catalog_version,
    )
    .await
    {
        Ok((report, endpoint_configured)) => (
            StatusCode::OK,
            Json(json!({
                "report": report,
                "endpointConfigured": endpoint_configured,
            })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        ),
    }
}

pub async fn catalog_reports_flush(State(state): State<AppState>) -> Json<Value> {
    let catalog = state.catalog.clone();
    let catalog_version = tokio::task::spawn_blocking(move || catalog.get_catalog_info().version)
        .await
        .ok()
        .flatten();
    let summary =
        sorting_reports::flush_pending_reports(&state.http_client, &state.user_db, catalog_version)
            .await;
    Json(serde_json::to_value(summary).unwrap_or_else(|_| json!({})))
}

pub async fn catalog_reports_delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> (StatusCode, Json<Value>) {
    let user_db = state.user_db.clone();
    match tokio::task::spawn_blocking(move || user_db.delete_sorting_report(id)).await {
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

pub async fn catalog_check(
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
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => updater_err_response(err),
    }
}

pub async fn catalog_update(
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
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => updater_err_response(err),
    }
}
