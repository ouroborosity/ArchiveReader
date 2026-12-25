use crate::user_db::{NewSortingReport, SortingReportRow, UserDb};
use archive_core::paths::AppPaths;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::OpenOptions;
use std::io::Write;
use std::time::Duration;

pub const SETTING_SORTING_REPORT_ENDPOINT: &str = "sorting_report_endpoint";

#[cfg(not(test))]
const DEFAULT_REPORT_ENDPOINT: &str =
    "https://archivereader-catalog-reports.ouroborosity.workers.dev/report";

#[cfg(test)]
const DEFAULT_REPORT_ENDPOINT: &str = "";

/// Default endpoint for automatic catalog sorting reports.
/// Override at build time via `ARCHIVEREADER_REPORT_ENDPOINT` or at runtime
/// in Settings -> Catalog.
pub const COMPILE_TIME_DEFAULT_REPORT_ENDPOINT: &str =
    match option_env!("ARCHIVEREADER_REPORT_ENDPOINT") {
        Some(v) => v,
        None => DEFAULT_REPORT_ENDPOINT,
    };

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlushReportsSummary {
    pub attempted: usize,
    pub sent: usize,
    pub failed: usize,
    pub remaining_pending: usize,
    pub endpoint_configured: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerReportResponse {
    issue_url: Option<String>,
}

pub fn validate_report_endpoint(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
    {
        Ok(trimmed.to_string())
    } else {
        Err(
            "Report endpoint must start with https:// (or http://localhost for testing)"
                .to_string(),
        )
    }
}

pub fn get_configured_report_endpoint(user_db: &UserDb) -> String {
    if let Some(saved) = user_db.get_app_setting(SETTING_SORTING_REPORT_ENDPOINT) {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(env_url) = std::env::var("ARCHIVEREADER_REPORT_ENDPOINT") {
        let trimmed = env_url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    COMPILE_TIME_DEFAULT_REPORT_ENDPOINT.trim().to_string()
}

fn mirror_report_to_jsonl(paths: &AppPaths, row: &SortingReportRow, catalog_version: Option<&str>) {
    let jsonl_path = paths.sorting_reports_jsonl_path();
    let payload = json!({
        "id": row.id,
        "seriesId": row.series_id,
        "seriesName": row.series_name,
        "reportedFromPack": row.reported_from_pack,
        "suggestedPack": row.suggested_pack,
        "currentContentType": row.current_content_type,
        "currentCategories": row.current_categories,
        "currentTags": row.current_tags,
        "note": row.note,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "catalogVersion": catalog_version,
        "createdAt": row.created_at,
    });
    if let Ok(line) = serde_json::to_string(&payload) {
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&jsonl_path)
        {
            let _ = writeln!(file, "{line}");
        }
    }
}

async fn send_report_to_endpoint(
    http_client: &Client,
    endpoint: &str,
    row: &SortingReportRow,
    catalog_version: Option<&str>,
) -> Result<Option<String>, String> {
    let body = json!({
        "seriesId": row.series_id,
        "seriesName": row.series_name,
        "reportedFromPack": row.reported_from_pack,
        "suggestedPack": row.suggested_pack,
        "currentContentType": row.current_content_type,
        "currentCategories": row.current_categories,
        "currentTags": row.current_tags,
        "note": row.note,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "catalogVersion": catalog_version,
    });

    let mut req = http_client
        .post(endpoint)
        .timeout(Duration::from_secs(15))
        .header(
            "User-Agent",
            format!("ArchiveReader/{}", env!("CARGO_PKG_VERSION")),
        )
        .json(&body);

    if let Ok(api_key) = std::env::var("ARCHIVEREADER_REPORT_API_KEY") {
        let trimmed = api_key.trim();
        if !trimmed.is_empty() {
            req = req.header("X-Report-Key", trimmed);
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Network error sending report: {e}"))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let detail = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        return Err(detail);
    }

    let parsed = serde_json::from_str::<WorkerReportResponse>(&text).ok();
    Ok(parsed.and_then(|p| p.issue_url))
}

pub async fn submit_report(
    http_client: &Client,
    user_db: &UserDb,
    paths: &AppPaths,
    input: NewSortingReport,
    catalog_version: Option<String>,
) -> Result<(SortingReportRow, bool), String> {
    let row = user_db.insert_sorting_report(&input)?;
    mirror_report_to_jsonl(paths, &row, catalog_version.as_deref());

    let endpoint = get_configured_report_endpoint(user_db);
    if endpoint.is_empty() {
        return Ok((row, false));
    }

    match send_report_to_endpoint(http_client, &endpoint, &row, catalog_version.as_deref()).await {
        Ok(issue_url) => {
            let _ = user_db.mark_sorting_report_sent(row.id, issue_url.as_deref());
            let updated = user_db.get_sorting_report(row.id).unwrap_or(row);
            Ok((updated, true))
        }
        Err(err) => {
            let _ = user_db.mark_sorting_report_failed(row.id, &err);
            let updated = user_db.get_sorting_report(row.id).unwrap_or(row);
            Ok((updated, true))
        }
    }
}

pub async fn flush_pending_reports(
    http_client: &Client,
    user_db: &UserDb,
    catalog_version: Option<String>,
) -> FlushReportsSummary {
    let endpoint = get_configured_report_endpoint(user_db);
    let pending = user_db.list_pending_sorting_reports(50);
    if endpoint.is_empty() {
        return FlushReportsSummary {
            attempted: 0,
            sent: 0,
            failed: 0,
            remaining_pending: pending.len(),
            endpoint_configured: false,
        };
    }

    let mut sent = 0usize;
    let mut failed = 0usize;
    let attempted = pending.len();

    for row in pending {
        match send_report_to_endpoint(http_client, &endpoint, &row, catalog_version.as_deref())
            .await
        {
            Ok(issue_url) => {
                let _ = user_db.mark_sorting_report_sent(row.id, issue_url.as_deref());
                sent += 1;
            }
            Err(err) => {
                let _ = user_db.mark_sorting_report_failed(row.id, &err);
                failed += 1;
            }
        }
    }

    let remaining_pending = user_db.list_pending_sorting_reports(200).len();
    FlushReportsSummary {
        attempted,
        sent,
        failed,
        remaining_pending,
        endpoint_configured: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_report_endpoints() {
        assert_eq!(validate_report_endpoint("").unwrap(), "");
        assert_eq!(
            validate_report_endpoint("https://reports.example.workers.dev/report").unwrap(),
            "https://reports.example.workers.dev/report"
        );
        assert!(validate_report_endpoint("http://localhost:8787/report").is_ok());
        assert!(validate_report_endpoint("http://evil.example/report").is_err());
        assert!(validate_report_endpoint("javascript:alert(1)").is_err());
    }
}
