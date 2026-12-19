use crate::catalog_db::{now_ms, CatalogDb};
use chrono::{DateTime, Utc};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogManifest {
    pub version: String,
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

pub fn export_catalog_release(
    db: &CatalogDb,
    output_dir: Option<PathBuf>,
    base_url: Option<&str>,
) -> Result<CatalogManifest, String> {
    let out_dir = output_dir.unwrap_or_else(|| db.paths.releases_dir.clone());
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    let now = now_ms();
    let dt = DateTime::<Utc>::from_timestamp_millis(now).unwrap_or_else(Utc::now);
    let version = dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);

    db.set_sync_state("catalog_version", &version)
        .map_err(|e| e.to_string())?;
    db.set_sync_state("catalog_built_at", &now.to_string())
        .map_err(|e| e.to_string())?;

    println!("[builder] Compacting catalog.db before export...");
    let (db_bytes, _, _) = db.compact_database().map_err(|e| e.to_string())?;
    let (issue_count, series_count) = db.get_catalog_counts().map_err(|e| e.to_string())?;

    let file_name = "catalog.db.gz".to_string();
    let gz_path = out_dir.join(&file_name);
    println!("[builder] Compressing to {}...", gz_path.display());

    {
        let mut src = File::open(&db.paths.catalog_db_path).map_err(|e| e.to_string())?;
        let dst = File::create(&gz_path).map_err(|e| e.to_string())?;
        let mut encoder = GzEncoder::new(dst, Compression::best());
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = src.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            encoder.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        encoder.finish().map_err(|e| e.to_string())?;
    }

    let mut hasher = Sha256::new();
    {
        let mut gz_file = File::open(&gz_path).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = gz_file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }
    let sha256 = hex::encode(hasher.finalize());
    let compressed_bytes = fs::metadata(&gz_path).map_err(|e| e.to_string())?.len();

    let url = match base_url.map(|s| s.trim_end_matches('/')) {
        Some(b) if !b.is_empty() => format!("{b}/{file_name}"),
        _ => file_name.clone(),
    };

    let manifest = CatalogManifest {
        version,
        schema_version: archive_core::CATALOG_SCHEMA_VERSION,
        built_at: now,
        issue_count,
        series_count,
        uncompressed_bytes: db_bytes,
        compressed_bytes,
        sha256,
        file_name: file_name.clone(),
        url,
    };

    let manifest_path = out_dir.join("catalog-manifest.json");
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&manifest_path, json).map_err(|e| e.to_string())?;

    println!(
        "[builder] Exported {} ({:.1} MB) + catalog-manifest.json",
        file_name,
        compressed_bytes as f64 / (1024.0 * 1024.0)
    );

    Ok(manifest)
}
