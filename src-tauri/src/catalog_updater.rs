use crate::catalog_reader::CatalogReader;
use crate::user_db::UserDb;
use archive_core::packs::validate_pack_id;
use archive_core::paths::AppPaths;
use archive_core::rate_limit::{fetch_with_retry, RetryOptions};
use flate2::read::GzDecoder;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;
use url::Url;

pub const DEFAULT_CATALOG_MANIFEST_URL: &str =
    "https://github.com/ouroborosity/ArchiveReader/releases/download/catalog-latest/catalog-manifest.json";

fn default_schema_version() -> u32 {
    archive_core::CATALOG_SCHEMA_VERSION
}

fn validate_manifest(remote: &RemoteCatalogManifest) -> Result<(), UpdaterError> {
    if remote.schema_version > archive_core::CATALOG_SCHEMA_VERSION {
        return Err(UpdaterError::Upstream(format!(
            "This catalog snapshot requires a newer version of ArchiveReader (schema v{}, supported v{}). Please update ArchiveReader from GitHub Releases.",
            remote.schema_version,
            archive_core::CATALOG_SCHEMA_VERSION
        )));
    }
    for pack in &remote.packs {
        validate_pack_id(&pack.id).map_err(UpdaterError::InvalidPackId)?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub enum UpdaterError {
    InvalidPackId(String),
    NotFound(String),
    Io(String),
    Upstream(String),
}

impl UpdaterError {
    pub fn message(&self) -> &str {
        match self {
            UpdaterError::InvalidPackId(s)
            | UpdaterError::NotFound(s)
            | UpdaterError::Io(s)
            | UpdaterError::Upstream(s) => s,
        }
    }
}

impl std::fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

struct TempFileGuard {
    paths: Vec<PathBuf>,
}

impl TempFileGuard {
    fn new(paths: Vec<PathBuf>) -> Self {
        Self { paths }
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        for p in &self.paths {
            let _ = fs::remove_file(p);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePackManifestEntry {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(default)]
    pub default_installed: bool,
    pub version: String,
    pub issue_count: i64,
    pub series_count: i64,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub sha256: String,
    pub file_name: String,
    pub url: String,
    #[serde(default)]
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCatalogManifest {
    pub version: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub built_at: i64,
    pub packs: Vec<RemotePackManifestEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdateStatus {
    pub id: String,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub remote_version: String,
    pub update_available: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckUpdateResult {
    pub manifest_url: String,
    pub current_version: Option<String>,
    pub remote: RemoteCatalogManifest,
    pub update_available: bool,
    pub packs: Vec<PackUpdateStatus>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPackResult {
    pub id: String,
    pub version: String,
    pub issue_count: i64,
    pub series_count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovePackResult {
    pub id: String,
    pub removed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyUpdateResult {
    pub version: String,
    pub issue_count: i64,
    pub series_count: i64,
    pub updated_packs: Vec<InstallPackResult>,
}

pub struct CatalogUpdater {
    update_lock: Mutex<()>,
}

fn local_manifests_allowed() -> bool {
    cfg!(test)
        || std::env::var("ARCHIVEREADER_ALLOW_LOCAL_MANIFEST")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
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
    ) -> Result<RemoteCatalogManifest, UpdaterError> {
        if is_http_url(source) {
            let res = fetch_with_retry(
                client,
                source,
                |c, u| {
                    c.get(u)
                        .header("Accept", "application/json")
                        .header("User-Agent", archive_core::USER_AGENT)
                },
                RetryOptions {
                    timeout_ms: Some(15_000),
                    ..Default::default()
                },
            )
            .await
            .map_err(UpdaterError::Upstream)?;
            if !res.status().is_success() {
                return Err(UpdaterError::Upstream(format!(
                    "Manifest HTTP {}",
                    res.status()
                )));
            }
            return res
                .json::<RemoteCatalogManifest>()
                .await
                .map_err(|e| UpdaterError::Upstream(e.to_string()));
        }

        if !local_manifests_allowed() {
            return Err(UpdaterError::InvalidPackId(
                "Manifest URL must use http:// or https://".to_string(),
            ));
        }

        let source_owned = source.to_string();
        tokio::task::spawn_blocking(move || {
            let path = Path::new(&source_owned);
            if !path.exists() {
                return Err(UpdaterError::NotFound(format!(
                    "Local manifest not found at {source_owned}"
                )));
            }
            let raw = fs::read_to_string(path).map_err(|e| UpdaterError::Io(e.to_string()))?;
            serde_json::from_str(&raw).map_err(|e| UpdaterError::Upstream(e.to_string()))
        })
        .await
        .map_err(|e| UpdaterError::Io(e.to_string()))?
    }

    pub async fn fetch_remote_manifest(
        &self,
        client: &Client,
        user_db: &UserDb,
        override_url: Option<&str>,
    ) -> Result<(String, RemoteCatalogManifest), UpdaterError> {
        let manifest_url = override_url
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| self.get_configured_manifest_url(user_db));

        let remote = self.read_manifest(client, &manifest_url).await?;
        validate_manifest(&remote)?;
        Ok((manifest_url, remote))
    }

    pub async fn check_for_update(
        &self,
        client: &Client,
        user_db: &UserDb,
        catalog: &CatalogReader,
        override_url: Option<&str>,
    ) -> Result<CheckUpdateResult, UpdaterError> {
        let (manifest_url, remote) = self
            .fetch_remote_manifest(client, user_db, override_url)
            .await?;

        let installed_list = catalog.get_installed_packs();
        let installed_map: HashMap<String, Option<String>> = installed_list
            .iter()
            .map(|p| (p.id.clone(), p.version.clone()))
            .collect();

        let pack_statuses: Vec<PackUpdateStatus> = remote
            .packs
            .iter()
            .map(|rp| {
                let installed_version = installed_map.get(&rp.id).cloned().flatten();
                let installed = installed_map.contains_key(&rp.id);
                let update_available =
                    installed && installed_version.as_deref() != Some(rp.version.as_str());
                PackUpdateStatus {
                    id: rp.id.clone(),
                    installed,
                    installed_version,
                    remote_version: rp.version.clone(),
                    update_available,
                }
            })
            .collect();

        let current = catalog.get_catalog_info();
        let update_available =
            !current.available || pack_statuses.iter().any(|p| p.update_available);

        Ok(CheckUpdateResult {
            manifest_url,
            current_version: current.version,
            remote,
            update_available,
            packs: pack_statuses,
        })
    }

    async fn install_pack_locked(
        &self,
        client: &Client,
        catalog: &CatalogReader,
        paths: &AppPaths,
        manifest_url: &str,
        entry: &RemotePackManifestEntry,
    ) -> Result<InstallPackResult, UpdaterError> {
        validate_pack_id(&entry.id).map_err(UpdaterError::InvalidPackId)?;
        let target_db_path = paths
            .pack_db_path(&entry.id)
            .map_err(UpdaterError::InvalidPackId)?;

        let gz_source = if is_http_url(&entry.url) {
            entry.url.clone()
        } else if is_http_url(manifest_url) {
            Url::parse(manifest_url)
                .and_then(|base| base.join(&entry.url))
                .map(|u| u.to_string())
                .map_err(|e| UpdaterError::Upstream(e.to_string()))?
        } else if local_manifests_allowed() {
            let parent = Path::new(manifest_url)
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .canonicalize()
                .map_err(|e| UpdaterError::Io(e.to_string()))?;
            let joined = parent
                .join(&entry.url)
                .canonicalize()
                .map_err(|e| UpdaterError::Io(e.to_string()))?;
            if !joined.starts_with(&parent) {
                return Err(UpdaterError::InvalidPackId(
                    "Pack path escapes manifest directory".to_string(),
                ));
            }
            joined.to_string_lossy().to_string()
        } else {
            return Err(UpdaterError::InvalidPackId(
                "Pack URL must use http:// or https://".to_string(),
            ));
        };

        let tmp_gz_path = target_db_path.with_extension("db.gz.tmp");
        let tmp_db_path = target_db_path.with_extension("db.tmp");
        let _cleanup = TempFileGuard::new(vec![tmp_gz_path.clone(), tmp_db_path.clone()]);

        if is_http_url(&gz_source) {
            let res = fetch_with_retry(
                client,
                &gz_source,
                |c, u| {
                    c.get(u)
                        .header("Accept-Encoding", "identity")
                        .header("User-Agent", archive_core::USER_AGENT)
                },
                RetryOptions {
                    timeout_ms: Some(180_000),
                    ..Default::default()
                },
            )
            .await
            .map_err(UpdaterError::Upstream)?;
            if !res.status().is_success() {
                return Err(UpdaterError::Upstream(format!(
                    "Pack '{}' download HTTP {}",
                    entry.id,
                    res.status()
                )));
            }
            let tmp_gz_writer = tmp_gz_path.clone();
            let mut stream = res;
            let mut file = tokio::task::spawn_blocking(move || File::create(&tmp_gz_writer))
                .await
                .map_err(|e| UpdaterError::Io(e.to_string()))?
                .map_err(|e| UpdaterError::Io(e.to_string()))?;
            while let Some(chunk) = stream
                .chunk()
                .await
                .map_err(|e| UpdaterError::Upstream(e.to_string()))?
            {
                let chunk_vec = chunk.to_vec();
                file = tokio::task::spawn_blocking(move || -> Result<File, String> {
                    file.write_all(&chunk_vec).map_err(|e| e.to_string())?;
                    Ok(file)
                })
                .await
                .map_err(|e| UpdaterError::Io(e.to_string()))?
                .map_err(UpdaterError::Io)?;
            }
            tokio::task::spawn_blocking(move || file.flush())
                .await
                .map_err(|e| UpdaterError::Io(e.to_string()))?
                .map_err(|e| UpdaterError::Io(e.to_string()))?;
        } else {
            let src = gz_source.clone();
            let dst = tmp_gz_path.clone();
            tokio::task::spawn_blocking(move || fs::copy(&src, &dst))
                .await
                .map_err(|e| UpdaterError::Io(e.to_string()))?
                .map_err(|e| UpdaterError::Io(e.to_string()))?;
        }

        let expected_sha = entry.sha256.trim().to_string();
        if expected_sha.is_empty() {
            return Err(UpdaterError::Upstream(format!(
                "Manifest entry for pack '{}' is missing a SHA-256 checksum",
                entry.id
            )));
        }

        let pack_id = entry.id.clone();
        let tmp_gz_verify = tmp_gz_path.clone();
        let tmp_db_verify = tmp_db_path.clone();
        tokio::task::spawn_blocking(move || -> Result<(), UpdaterError> {
            let mut hasher = Sha256::new();
            let mut f = File::open(&tmp_gz_verify).map_err(|e| UpdaterError::Io(e.to_string()))?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = f
                    .read(&mut buf)
                    .map_err(|e| UpdaterError::Io(e.to_string()))?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            let actual = hex::encode(hasher.finalize());
            if !actual.eq_ignore_ascii_case(&expected_sha) {
                return Err(UpdaterError::Upstream(format!(
                    "Pack '{pack_id}' SHA-256 checksum mismatch"
                )));
            }

            let src = File::open(&tmp_gz_verify).map_err(|e| UpdaterError::Io(e.to_string()))?;
            let mut decoder = GzDecoder::new(src);
            let mut dst =
                File::create(&tmp_db_verify).map_err(|e| UpdaterError::Io(e.to_string()))?;
            loop {
                let n = decoder
                    .read(&mut buf)
                    .map_err(|e| UpdaterError::Io(e.to_string()))?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n])
                    .map_err(|e| UpdaterError::Io(e.to_string()))?;
            }
            dst.flush().map_err(|e| UpdaterError::Io(e.to_string()))?;

            validate_sqlite_pack(&tmp_db_verify).map_err(UpdaterError::Upstream)?;
            Ok(())
        })
        .await
        .map_err(|e| UpdaterError::Io(e.to_string()))??;

        let backup_db_path = target_db_path.with_extension("db.bak");
        let pack_id_swap = entry.id.clone();
        catalog.with_exclusive_swap(&pack_id_swap, || -> Result<(), UpdaterError> {
            let _ = fs::remove_file(&backup_db_path);
            let had_existing = target_db_path.exists();
            if had_existing {
                fs::rename(&target_db_path, &backup_db_path).map_err(|e| {
                    UpdaterError::Io(format!(
                        "Failed to back up current pack '{pack_id_swap}' before swap: {e}"
                    ))
                })?;
            }
            if let Err(e) = fs::rename(&tmp_db_path, &target_db_path) {
                if had_existing {
                    let _ = fs::rename(&backup_db_path, &target_db_path);
                }
                return Err(UpdaterError::Io(format!(
                    "Failed to install pack '{pack_id_swap}': {e}"
                )));
            }
            for suffix in ["-wal", "-shm"] {
                let p = format!("{}{}", target_db_path.display(), suffix);
                let _ = fs::remove_file(p);
            }
            let _ = fs::remove_file(&backup_db_path);
            Ok(())
        })?;

        let installed = catalog
            .get_installed_packs()
            .into_iter()
            .find(|p| p.id == entry.id);

        Ok(InstallPackResult {
            id: entry.id.clone(),
            version: installed
                .as_ref()
                .and_then(|p| p.version.clone())
                .unwrap_or_else(|| entry.version.clone()),
            issue_count: installed
                .as_ref()
                .map(|p| p.issue_count)
                .unwrap_or(entry.issue_count),
            series_count: installed
                .as_ref()
                .map(|p| p.series_count)
                .unwrap_or(entry.series_count),
        })
    }

    pub async fn install_or_update_pack(
        &self,
        client: &Client,
        user_db: &UserDb,
        catalog: &CatalogReader,
        paths: &AppPaths,
        pack_id: &str,
        override_url: Option<&str>,
    ) -> Result<InstallPackResult, UpdaterError> {
        validate_pack_id(pack_id).map_err(UpdaterError::InvalidPackId)?;
        let _guard = self.update_lock.lock().await;

        let (manifest_url, remote) = self
            .fetch_remote_manifest(client, user_db, override_url)
            .await?;
        let entry = remote
            .packs
            .iter()
            .find(|p| p.id == pack_id)
            .ok_or_else(|| {
                UpdaterError::NotFound(format!("Pack '{pack_id}' not found in catalog manifest"))
            })?;

        self.install_pack_locked(client, catalog, paths, &manifest_url, entry)
            .await
    }

    pub async fn remove_pack(
        &self,
        catalog: &CatalogReader,
        paths: &AppPaths,
        pack_id: &str,
    ) -> Result<RemovePackResult, UpdaterError> {
        validate_pack_id(pack_id).map_err(UpdaterError::InvalidPackId)?;
        let _guard = self.update_lock.lock().await;
        let target_db_path = paths
            .pack_db_path(pack_id)
            .map_err(UpdaterError::InvalidPackId)?;

        let existed = catalog.with_exclusive_swap(pack_id, || -> Result<bool, UpdaterError> {
            let existed = target_db_path.exists();
            if existed {
                fs::remove_file(&target_db_path).map_err(|e| {
                    UpdaterError::Io(format!("Failed to remove pack '{pack_id}': {e}"))
                })?;
            }
            for suffix in ["-wal", "-shm"] {
                let p = format!("{}{}", target_db_path.display(), suffix);
                let _ = fs::remove_file(p);
            }
            Ok(existed)
        })?;

        Ok(RemovePackResult {
            id: pack_id.to_string(),
            removed: existed,
        })
    }

    pub async fn apply_update(
        &self,
        client: &Client,
        user_db: &UserDb,
        catalog: &CatalogReader,
        paths: &AppPaths,
        override_url: Option<&str>,
    ) -> Result<ApplyUpdateResult, UpdaterError> {
        let _guard = self.update_lock.lock().await;

        let (manifest_url, remote) = self
            .fetch_remote_manifest(client, user_db, override_url)
            .await?;

        let installed_ids: HashSet<String> = catalog
            .get_installed_packs()
            .into_iter()
            .map(|p| p.id)
            .collect();

        let targets: Vec<&RemotePackManifestEntry> = if installed_ids.is_empty() {
            let defaults: Vec<_> = remote
                .packs
                .iter()
                .filter(|p| p.default_installed)
                .collect();
            if defaults.is_empty() {
                remote.packs.iter().take(1).collect()
            } else {
                defaults
            }
        } else {
            remote
                .packs
                .iter()
                .filter(|p| installed_ids.contains(&p.id))
                .collect()
        };

        let mut updated_packs = Vec::with_capacity(targets.len());
        for entry in targets {
            let res = self
                .install_pack_locked(client, catalog, paths, &manifest_url, entry)
                .await?;
            updated_packs.push(res);
        }

        let info = catalog.get_catalog_info();
        Ok(ApplyUpdateResult {
            version: info.version.unwrap_or(remote.version),
            issue_count: info.issue_count,
            series_count: info.series_count,
            updated_packs,
        })
    }
}

fn validate_sqlite_pack(path: &Path) -> Result<(), String> {
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Downloaded catalog pack is not a valid SQLite database: {e}"))?;
    let table_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('series', 'series_categories', 'series_tags', 'issues', 'series_fts', 'issues_fts', 'sync_state')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("Failed to validate downloaded pack schema: {e}"))?;
    if table_count != 7 {
        return Err("Downloaded catalog pack is missing required Schema v3 tables".to_string());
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
    fn v3_manifest_parses_and_validates_packs() {
        let raw = r#"{
            "version": "2026-12-20T00:00:00.000Z",
            "schemaVersion": 3,
            "builtAt": 1766188800000,
            "packs": [
                {
                    "id": "magazines",
                    "label": "Magazines",
                    "description": "General magazines",
                    "defaultInstalled": true,
                    "version": "2026-12-20T00:00:00.000Z",
                    "issueCount": 100,
                    "seriesCount": 10,
                    "uncompressedBytes": 1024,
                    "compressedBytes": 512,
                    "sha256": "abc",
                    "fileName": "catalog-magazines.db.gz",
                    "url": "catalog-magazines.db.gz",
                    "categories": ["Computers & Tech", "General"]
                }
            ]
        }"#;
        let manifest: RemoteCatalogManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(manifest.schema_version, 3);
        assert_eq!(manifest.packs.len(), 1);
        assert!(validate_manifest(&manifest).is_ok());
    }

    #[test]
    fn manifest_with_newer_schema_version_or_bad_pack_id_is_rejected() {
        let raw = r#"{
            "version": "2026-12-20T00:00:00.000Z",
            "schemaVersion": 99,
            "builtAt": 1766188800000,
            "packs": []
        }"#;
        let manifest: RemoteCatalogManifest = serde_json::from_str(raw).unwrap();
        let err = validate_manifest(&manifest).unwrap_err();
        assert!(err.message().contains("requires a newer version"));

        let bad_id = r#"{
            "version": "2026-12-20T00:00:00.000Z",
            "schemaVersion": 3,
            "builtAt": 1766188800000,
            "packs": [
                {
                    "id": "staging",
                    "label": "Bad",
                    "description": "Reserved",
                    "defaultInstalled": false,
                    "version": "2026-12-20T00:00:00.000Z",
                    "issueCount": 0,
                    "seriesCount": 0,
                    "uncompressedBytes": 0,
                    "compressedBytes": 0,
                    "sha256": "abc",
                    "fileName": "catalog-staging.db.gz",
                    "url": "catalog-staging.db.gz",
                    "categories": []
                }
            ]
        }"#;
        let bad_manifest: RemoteCatalogManifest = serde_json::from_str(bad_id).unwrap();
        assert!(validate_manifest(&bad_manifest).is_err());
    }
}
