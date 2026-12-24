use axum::body::Body;
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

fn is_loopback_host_header(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Strip port from host (handling bracketed IPv6 like "[::1]:3001").
    let hostname = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    matches!(
        hostname.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

fn is_allowed_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if trimmed == "null" {
        return false;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        return crate::services::external_url::is_loopback_url(&parsed);
    }
    false
}

/// Guards the local loopback API against DNS rebinding and cross-site CSRF requests.
pub async fn security_guard(req: Request<Body>, next: Next) -> Response {
    if let Some(host) = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
    {
        // In test mode (tower::ServiceExt::oneshot), requests may omit Host or use localhost.
        if !is_loopback_host_header(host) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "Forbidden host header" })),
            )
                .into_response();
        }
    }

    let is_mutating = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if is_mutating {
        if let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            if !is_allowed_origin(origin) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "Cross-origin mutation rejected" })),
                )
                    .into_response();
            }
        }
        // If Sec-Fetch-Site is provided by a browser/WebView, block cross-site requests.
        if let Some(site) = req
            .headers()
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
        {
            if site.eq_ignore_ascii_case("cross-site") {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "Cross-site mutation rejected" })),
                )
                    .into_response();
            }
        }
    }

    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert_with(|| HeaderValue::from_static("no-referrer"));
    res
}
