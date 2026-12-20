use crate::catalog_reader::CatalogReader;
use crate::user_db::UserDb;
use archive_core::paths::AppPaths;
use archive_core::rate_limit::{fetch_with_retry, RetryOptions};
use flate2::read::GzDecoder;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use tokio::sync::Mutex;
use url::Url;

pub const DEFAULT_CATALOG_MANIFEST_URL: &str =
    "https://github.com/ouroborosity/ArchiveReader/releases/download/catalog-latest/catalog-manifest.json";

fn default_schema_version() -> u32 {
    1
}

fn validate_schema_version(remote: &RemoteCatalogManifest) -> Result<(), String> {
    if remote.schema_version > archive_core::CATALOG_SCHEMA_VERSION {
        return Err(format!(
            "This catalog snapshot requires a newer version of ArchiveReader (schema v{}, supported v{}). Please update ArchiveReader from GitHub Releases.",
            remote.schema_version,
            archive_core::CATALOG_SCHEMA_VERSION
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCatalogManifest {
    pub version: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub built_at: i64,
    pub issue_count: i64,
    pub series_count: i64,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub sha256: String,
    pub file_name: String,
    pub url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckUpdateResult {
    pub manifest_url: String,
    pub current_version: Option<String>,
    pub remote: RemoteCatalogManifest,
    pub update_available: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyUpdateResult {
    pub version: String,
    pub issue_count: i64,
    pub series_count: i64,
}

pub struct CatalogUpdater {
    update_lock: Mutex<()>,
}

impl CatalogUpdater {
    pub fn new() -> Self {
        Self {
            update_lock: Mutex::new(()),
        }
    }

    pub fn get_configured_manifest_url(&self, user_db: &UserDb) -> String {
        if let Some(v) = user_db.get_app_setting("catalog_manifest_url") {
            if !v.trim().is_empty() {
                return v;
            }
        }
        if let Ok(env_url) = std::env::var("CATALOG_MANIFEST_URL") {
            if !env_url.trim().is_empty() {
                return env_url;
            }
        }
        DEFAULT_CATALOG_MANIFEST_URL.to_string()
    }

    async fn read_manifest(
        &self,
        client: &Client,
        source: &str,
    ) -> Result<RemoteCatalogManifest, String> {
        if is_http_url(source) {
            let res = fetch_with_retry(
                client,
                source,
                |c, u| c.get(u).header("Accept", "application/json"),
                RetryOptions {
                    timeout_ms: Some(15_000),
                    ..Default::default()
                },
            )
            .await?;
            if !res.status().is_success() {
                return Err(format!("Manifest HTTP {}", res.status()));
            }
            return res.json::<RemoteCatalogManifest>().await.map_err(|e| e.to_string());
        }

        let path = Path::new(source);
        if !path.exists() {
            return Err(format!("Local manifest not found at {source}"));
        }
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&raw).map_err(|e| e.to_string())
    }

    pub async fn check_for_update(
        &self,
        client: &Client,
        user_db: &UserDb,
        catalog: &CatalogReader,
        override_url: Option<&str>,
    ) -> Result<CheckUpdateResult, String> {
        let manifest_url = override_url
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| self.get_configured_manifest_url(user_db));

        let remote = self.read_manifest(client, &manifest_url).await?;
        validate_schema_version(&remote)?;
        let current = catalog.get_catalog_info();
        let update_available =
            !current.available || current.version.as_deref() != Some(remote.version.as_str());

        Ok(CheckUpdateResult {
            manifest_url,
            current_version: current.version,
            remote,
            update_available,
        })
    }

    pub async fn apply_update(
        &self,
        client: &Client,
        user_db: &UserDb,
        catalog: &CatalogReader,
        paths: &AppPaths,
        override_url: Option<&str>,
    ) -> Result<ApplyUpdateResult, String> {
        let _guard = self.update_lock.lock().await;

        let manifest_url = override_url
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| self.get_configured_manifest_url(user_db));

        let remote = self.read_manifest(client, &manifest_url).await?;
        validate_schema_version(&remote)?;

        let gz_source = if is_http_url(&remote.url) {
            remote.url.clone()
        } else if is_http_url(&manifest_url) {
            Url::parse(&manifest_url)
                .and_then(|base| base.join(&remote.url))
                .map(|u| u.to_string())
                .map_err(|e| e.to_string())?
        } else {
            let parent = Path::new(&manifest_url)
                .parent()
                .unwrap_or_else(|| Path::new("."));
            parent.join(&remote.url).to_string_lossy().to_string()
        };

        let tmp_gz_path = paths.catalog_db_path.with_extension("db.gz.tmp");
        let tmp_db_path = paths.catalog_db_path.with_extension("db.tmp");

        let result = async {
            if is_http_url(&gz_source) {
                let res = fetch_with_retry(
                    client,
                    &gz_source,
                    |c, u| c.get(u).header("Accept-Encoding", "identity"),
                    RetryOptions {
                        timeout_ms: Some(180_000),
                        ..Default::default()
                    },
                )
                .await?;
                if !res.status().is_success() {
                    return Err(format!("Catalog download HTTP {}", res.status()));
                }
                let mut stream = res;
                let mut out = File::create(&tmp_gz_path).map_err(|e| e.to_string())?;
                while let Some(chunk) = stream
                    .chunk()
                    .await
                    .map_err(|e| e.to_string())?
                {
                    out.write_all(&chunk).map_err(|e| e.to_string())?;
                }
                out.flush().map_err(|e| e.to_string())?;
            } else {
                fs::copy(&gz_source, &tmp_gz_path).map_err(|e| e.to_string())?;
            }

            if remote.sha256.trim().is_empty() {
                return Err("Catalog manifest is missing a SHA-256 checksum".to_string());
            }
            {
                let mut hasher = Sha256::new();
                let mut f = File::open(&tmp_gz_path).map_err(|e| e.to_string())?;
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                }
                let actual = hex::encode(hasher.finalize());
                if !actual.eq_ignore_ascii_case(remote.sha256.trim()) {
                    return Err("Catalog SHA-256 checksum mismatch".to_string());
                }
            }

            {
                let src = File::open(&tmp_gz_path).map_err(|e| e.to_string())?;
                let mut decoder = GzDecoder::new(src);
                let mut dst = File::create(&tmp_db_path).map_err(|e| e.to_string())?;
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = decoder.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    dst.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                }
                dst.flush().map_err(|e| e.to_string())?;
            }

            validate_sqlite_catalog(&tmp_db_path)?;

            let backup_db_path = paths.catalog_db_path.with_extension("db.bak");
            let _ = fs::remove_file(&backup_db_path);

            catalog.close();
            let had_existing = paths.catalog_db_path.exists();
            if had_existing {
                if let Err(e) = fs::rename(&paths.catalog_db_path, &backup_db_path) {
                    catalog.reload();
                    return Err(format!("Failed to back up current catalog before swap: {e}"));
                }
            }

            if let Err(e) = fs::rename(&tmp_db_path, &paths.catalog_db_path) {
                if had_existing {
                    let _ = fs::rename(&backup_db_path, &paths.catalog_db_path);
                }
                catalog.reload();
                return Err(format!("Failed to install updated catalog: {e}"));
            }

            // New catalog is safely in place; remove stale WAL/SHM and backup.
            for suffix in ["-wal", "-shm"] {
                let p = format!("{}{}", paths.catalog_db_path.display(), suffix);
                let _ = fs::remove_file(p);
            }
            let _ = fs::remove_file(&backup_db_path);
            catalog.reload();

            let info = catalog.get_catalog_info();
            Ok(ApplyUpdateResult {
                version: info.version.unwrap_or(remote.version),
                issue_count: info.issue_count,
                series_count: info.series_count,
            })
        }
        .await;

        let _ = fs::remove_file(&tmp_gz_path);
        let _ = fs::remove_file(&tmp_db_path);

        result
    }
}

fn validate_sqlite_catalog(path: &Path) -> Result<(), String> {
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Downloaded catalog is not a valid SQLite database: {e}"))?;
    let table_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('series', 'issues')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("Failed to validate downloaded catalog schema: {e}"))?;
    if table_count != 2 {
        return Err("Downloaded catalog is missing required tables (series/issues)".to_string());
    }
    Ok(())
}

fn is_http_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_without_schema_version_defaults_to_v1_and_passes() {
        let raw = r#"{
            "version": "2026-12-18T00:00:00.000Z",
            "builtAt": 1766016000000,
            "issueCount": 100,
            "seriesCount": 10,
            "uncompressedBytes": 1024,
            "compressedBytes": 512,
            "sha256": "abc",
            "fileName": "catalog.db.gz",
            "url": "catalog.db.gz"
        }"#;
        let manifest: RemoteCatalogManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(manifest.schema_version, 1);
        assert!(validate_schema_version(&manifest).is_ok());
    }

    #[test]
    fn manifest_with_newer_schema_version_is_rejected() {
        let raw = r#"{
            "version": "2026-12-18T00:00:00.000Z",
            "schemaVersion": 99,
            "builtAt": 1766016000000,
            "issueCount": 100,
            "seriesCount": 10,
            "uncompressedBytes": 1024,
            "compressedBytes": 512,
            "sha256": "abc",
            "fileName": "catalog.db.gz",
            "url": "catalog.db.gz"
        }"#;
        let manifest: RemoteCatalogManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(manifest.schema_version, 99);
        let err = validate_schema_version(&manifest).unwrap_err();
        assert!(err.contains("requires a newer version"));
    }
}
