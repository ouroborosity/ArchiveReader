use crate::api::AppState;
use crate::catalog_updater::UpdaterError;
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
    (
        StatusCode::OK,
        Json(json!({
            "manifestUrl": state.updater.get_configured_manifest_url(&state.user_db)
        })),
    )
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
