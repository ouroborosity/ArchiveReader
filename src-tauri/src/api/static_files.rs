use axum::body::Body;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../client/dist"]
struct ClientAssets;

pub async fn static_handler(uri: axum::http::Uri, headers: HeaderMap) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let req_path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    // Never mask missing API routes or missing static asset files with SPA index.html.
    let asset = match ClientAssets::get(req_path) {
        Some(a) => Some((a, req_path)),
        None => {
            let last_seg = req_path.rsplit('/').next().unwrap_or(req_path);
            let looks_like_file = last_seg.contains('.');
            if req_path.starts_with("api/") || req_path == "api" || looks_like_file {
                return (StatusCode::NOT_FOUND, "Not Found").into_response();
            }
            ClientAssets::get("index.html").map(|a| (a, "index.html"))
        }
    };

    let Some((file, effective_path)) = asset else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };

    let etag = format!("\"{}\"", hex::encode(file.metadata.sha256_hash()));
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if inm.trim() == etag {
            return Response::builder()
                .status(StatusCode::NOT_MODIFIED)
                .header(header::ETAG, etag)
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
        }
    }

    let mime = mime_guess::from_path(effective_path).first_or_octet_stream();
    let cache_control = if effective_path == "index.html" {
        "no-cache"
    } else if effective_path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=86400"
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::ETAG, etag)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(Body::from(file.data.into_owned()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
