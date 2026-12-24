use crate::api::AppState;
use crate::services::app_update::InstallError;
use crate::services::cache::ClearTarget;
use crate::services::external_url::{open_external_url, validate_external_url};
use crate::user_db::UserDb;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

fn deserialize_opt_opt_string<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CachePatchInner {
    covers_limit_mb: Option<f64>,
    pages_limit_mb: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UiPreferencesPatch {
    home_sort: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_opt_string")]
    home_pack: Option<Option<String>>,
    home_filters: Option<Value>,
    show_gaps: Option<bool>,
    reader_prefs: Option<Value>,
}

#[derive(Deserialize, Default)]
pub struct SettingsPutBody {
    cache: Option<CachePatchInner>,
    preferences: Option<UiPreferencesPatch>,
}

#[derive(Deserialize, Default)]
pub struct ClearCacheBody {
    target: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct AppUpdateCheckBody {
    force: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct OpenUrlBody {
    url: String,
}

fn normalize_ui_preferences(raw: Option<String>) -> Value {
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
    let reader_prefs = parsed
        .get("readerPrefs")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));

    let mut out = json!({
        "homeSort": home_sort,
        "homeFilters": home_filters,
        "showGaps": show_gaps,
        "readerPrefs": reader_prefs,
    });
    if let Some(pack) = home_pack {
        out["homePack"] = json!(pack);
    } else {
        out["homePack"] = Value::Null;
    }
    out
}

fn get_ui_preferences(user_db: &UserDb) -> Value {
    normalize_ui_preferences(user_db.get_app_setting("ui_preferences"))
}

fn save_ui_preferences(user_db: &UserDb, patch: &UiPreferencesPatch) -> Result<Value, String> {
    let serialized = user_db.update_app_setting("ui_preferences", |existing| {
        let mut current = normalize_ui_preferences(existing);
        if let Value::Object(ref mut map) = current {
            if let Some(ref sort) = patch.home_sort {
                if matches!(sort.as_str(), "popular" | "issues" | "name" | "year") {
                    map.insert("homeSort".to_string(), json!(sort));
                }
            }
            if let Some(ref pack_opt) = patch.home_pack {
                match pack_opt {
                    Some(pack) if !pack.trim().is_empty() => {
                        map.insert("homePack".to_string(), json!(pack));
                    }
                    _ => {
                        map.insert("homePack".to_string(), Value::Null);
                    }
                }
            }
            if let Some(ref filters) = patch.home_filters {
                if filters.is_object() {
                    map.insert("homeFilters".to_string(), filters.clone());
                }
            }
            if let Some(show_gaps) = patch.show_gaps {
                map.insert("showGaps".to_string(), json!(show_gaps));
            }
            if let Some(ref rp) = patch.reader_prefs {
                if rp.is_object() {
                    let mut merged = map
                        .get("readerPrefs")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(obj) = rp.as_object() {
                        for (k, v) in obj {
                            merged.insert(k.clone(), v.clone());
                        }
                    }
                    map.insert("readerPrefs".to_string(), Value::Object(merged));
                }
            }
        }
        serde_json::to_string(&current).unwrap_or_else(|_| "{}".to_string())
    })?;
    Ok(normalize_ui_preferences(Some(serialized)))
}

pub async fn health() -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "time": chrono::Utc::now().timestamp_millis()
    }))
}

pub async fn settings_get(State(state): State<AppState>) -> Json<Value> {
    let cache = state.cache.clone();
    let user_db = state.user_db.clone();
    let paths = state.paths.clone();
    let result = tokio::task::spawn_blocking(move || {
        json!({
            "appVersion": env!("CARGO_PKG_VERSION"),
            "cache": cache.get_cache_settings(&user_db),
            "cacheStats": cache.get_cache_stats(&paths),
            "readingHistoryCount": user_db.get_reading_history_count(),
            "preferences": get_ui_preferences(&user_db),
        })
    })
    .await;
    Json(result.unwrap_or_else(|_| json!({})))
}

pub async fn settings_put(
    State(state): State<AppState>,
    body: Option<Json<SettingsPutBody>>,
) -> (StatusCode, Json<Value>) {
    let body = body.map(|b| b.0).unwrap_or_default();
    let cache = state.cache.clone();
    let user_db = state.user_db.clone();
    let paths = state.paths.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let cache_settings = match body.cache {
            Some(patch) => cache.save_cache_settings(
                &user_db,
                &paths,
                patch.covers_limit_mb,
                patch.pages_limit_mb,
            )?,
            None => cache.get_cache_settings(&user_db),
        };
        let preferences = match body.preferences {
            Some(ref patch) => save_ui_preferences(&user_db, patch)?,
            None => get_ui_preferences(&user_db),
        };
        Ok(json!({
            "cache": cache_settings,
            "cacheStats": cache.get_cache_stats(&paths),
            "preferences": preferences,
        }))
    })
    .await;

    match result {
        Ok(Ok(val)) => (StatusCode::OK, Json(val)),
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

pub async fn settings_cache_clear(
    State(state): State<AppState>,
    body: Option<Json<ClearCacheBody>>,
) -> Json<Value> {
    let target = match body.and_then(|b| b.0.target).as_deref() {
        Some("covers") => ClearTarget::Covers,
        Some("pages") => ClearTarget::Pages,
        Some("manifests") => ClearTarget::Manifests,
        _ => ClearTarget::All,
    };
    let cache = state.cache.clone();
    let paths = state.paths.clone();
    let iiif = state.iiif.clone();
    let val = tokio::task::spawn_blocking(move || {
        let (deleted_files, freed_bytes) = cache.clear_cache(target, &paths);
        if matches!(target, ClearTarget::Manifests | ClearTarget::All) {
            iiif.clear_manifest_cache();
        }
        json!({
            "deletedFiles": deleted_files,
            "freedBytes": freed_bytes,
            "cacheStats": cache.get_cache_stats(&paths),
        })
    })
    .await;
    Json(val.unwrap_or_else(|_| json!({})))
}

pub async fn app_update_get(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match state
        .app_update
        .check_for_update(&state.http_client, &state.user_db, false)
        .await
    {
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

pub async fn app_update_check(
    State(state): State<AppState>,
    body: Option<Json<AppUpdateCheckBody>>,
) -> (StatusCode, Json<Value>) {
    let force = body.and_then(|b| b.0.force).unwrap_or(false);
    match state
        .app_update
        .check_for_update(&state.http_client, &state.user_db, force)
        .await
    {
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

pub async fn app_update_install(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match state
        .app_update
        .install_windows_update(&state.http_client, &state.user_db, &state.paths.data_dir)
        .await
    {
        Ok(res) => {
            let shutdown_tx = state.shutdown_tx.clone();
            let user_db = state.user_db.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                user_db.checkpoint();
                let _ = shutdown_tx.send(true);
                tokio::time::sleep(Duration::from_millis(200)).await;
                std::process::exit(0);
            });
            (StatusCode::OK, Json(res))
        }
        Err(InstallError::BadRequest(err)) => {
            (StatusCode::BAD_REQUEST, Json(json!({ "error": err })))
        }
        Err(InstallError::Failed(err)) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))),
    }
}

pub async fn app_open_url(Json(body): Json<OpenUrlBody>) -> (StatusCode, Json<Value>) {
    let validated = match validate_external_url(&body.url) {
        Ok(u) => u,
        Err(err) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    };
    let res = tokio::task::spawn_blocking(move || open_external_url(&validated)).await;
    match res {
        Ok(Ok(())) => (StatusCode::OK, Json(json!({ "opened": true }))),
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
