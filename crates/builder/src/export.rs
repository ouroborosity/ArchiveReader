use crate::catalog_db::{now_ms, CatalogDb};
use crate::subpacks_config::{
    parse_series_categories, SeriesMatchRow, SubpackConfig, SubpacksConfig,
};
use archive_core::packs::{
    catalog_db_filename, SYNC_KEY_PACK_CATEGORIES_JSON, SYNC_KEY_PACK_DEFAULT_INSTALLED,
    SYNC_KEY_PACK_DESCRIPTION, SYNC_KEY_PACK_ID, SYNC_KEY_PACK_LABEL,
};
use chrono::{DateTime, Utc};
use flate2::write::GzEncoder;
use flate2::Compression;
use rusqlite::{params, params_from_iter, types::Value, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPackManifestEntry {
    pub id: String,
    pub label: String,
    pub description: String,
    pub default_installed: bool,
    pub version: String,
    pub issue_count: i64,
    pub series_count: i64,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub sha256: String,
    pub file_name: String,
    pub url: String,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogManifest {
    pub version: String,
    pub schema_version: u32,
    pub built_at: i64,
    pub packs: Vec<CatalogPackManifestEntry>,
}

fn gzip_file_and_hash(src_path: &Path, gz_path: &Path) -> Result<(u64, u64, String), String> {
    let uncompressed_bytes = fs::metadata(src_path).map_err(|e| e.to_string())?.len();
    {
        let mut src = File::open(src_path).map_err(|e| e.to_string())?;
        let dst = File::create(gz_path).map_err(|e| e.to_string())?;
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
        let mut gz_file = File::open(gz_path).map_err(|e| e.to_string())?;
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
    let compressed_bytes = fs::metadata(gz_path).map_err(|e| e.to_string())?.len();
    Ok((uncompressed_bytes, compressed_bytes, sha256))
}

fn compute_subpack_memberships(
    staging: &CatalogDb,
    subpacks_cfg: &SubpacksConfig,
) -> Result<HashMap<String, Vec<String>>, String> {
    let mut memberships: HashMap<String, Vec<String>> = subpacks_cfg
        .subpacks
        .iter()
        .map(|sp| (sp.id.clone(), Vec::new()))
        .collect();

    let catch_all_ids: Vec<(String, i64)> = subpacks_cfg
        .subpacks
        .iter()
        .filter(|sp| sp.catch_all)
        .map(|sp| {
            (
                sp.id.clone(),
                sp.effective_min_issues(subpacks_cfg.default_min_issues),
            )
        })
        .collect();

    // Only consider non-newspaper series with at least 1 issue.
    let mut stmt = staging
        .conn
        .prepare(
            "SELECT id, COALESCE(content_type, 'magazines'), issue_count, categories
             FROM series
             WHERE COALESCE(content_type, 'magazines') != 'newspapers' AND issue_count > 0",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows {
        let (id, content_type, issue_count, raw_cats) = row.map_err(|e| e.to_string())?;
        let categories = parse_series_categories(raw_cats.as_deref());
        let match_row = SeriesMatchRow {
            id: &id,
            content_type: &content_type,
            issue_count,
            categories: &categories,
        };

        let mut matched_any = false;
        for sp in &subpacks_cfg.subpacks {
            if subpacks_cfg.matches_non_catch_all(sp, &match_row) {
                if let Some(list) = memberships.get_mut(&sp.id) {
                    list.push(id.clone());
                }
                matched_any = true;
            }
        }

        if !matched_any {
            for (ca_id, min_issues) in &catch_all_ids {
                if issue_count >= *min_issues {
                    if let Some(list) = memberships.get_mut(ca_id) {
                        list.push(id.clone());
                    }
                }
            }
        }
    }

    Ok(memberships)
}

fn build_single_pack_db(
    staging: &CatalogDb,
    pack: &SubpackConfig,
    series_ids: &[String],
    tmp_db_path: &Path,
    version: &str,
    built_at: i64,
) -> Result<(i64, i64), String> {
    if tmp_db_path.exists() {
        let _ = fs::remove_file(tmp_db_path);
    }

    let mut pack_conn = Connection::open(tmp_db_path).map_err(|e| e.to_string())?;
    pack_conn
        .execute_batch(
            "PRAGMA journal_mode = DELETE;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;

             CREATE TABLE series (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               sort_name TEXT NOT NULL,
               ia_collection TEXT,
               description TEXT,
               cover_identifier TEXT,
               issue_count INTEGER NOT NULL DEFAULT 0,
               first_year INTEGER,
               last_year INTEGER,
               cadence TEXT NOT NULL DEFAULT 'auto',
               timeline_mode TEXT NOT NULL DEFAULT 'auto',
               wiki_title TEXT,
               wiki_summary TEXT,
               wiki_url TEXT,
               wiki_thumbnail TEXT,
               wiki_wikidata_id TEXT,
               wiki_facts_json TEXT,
               wiki_status TEXT NOT NULL DEFAULT 'pending',
               wiki_fetched_at INTEGER,
               content_type TEXT,
               categories TEXT,
               tags TEXT,
               country TEXT,
               language TEXT,
               publisher TEXT,
               total_downloads INTEGER NOT NULL DEFAULT 0,
               open_issue_count INTEGER NOT NULL DEFAULT 0,
               updated_at INTEGER NOT NULL
             );

             CREATE VIRTUAL TABLE series_fts USING fts5(
               name,
               categories,
               tags,
               description,
               publisher,
               content='series',
               content_rowid='rowid',
               tokenize='unicode61'
             );

             CREATE TABLE issues (
               identifier TEXT PRIMARY KEY,
               series_id TEXT NOT NULL,
               title TEXT NOT NULL,
               raw_date TEXT,
               pub_year INTEGER,
               pub_month INTEGER,
               pub_month_end INTEGER,
               pub_day INTEGER,
               volume INTEGER,
               issue_number INTEGER,
               issue_number_end INTEGER,
               is_special INTEGER NOT NULL DEFAULT 0,
               special_label TEXT,
               downloads INTEGER NOT NULL DEFAULT 0,
               access_restricted INTEGER NOT NULL DEFAULT 0,
               collections_json TEXT NOT NULL DEFAULT '[]',
               user_override INTEGER NOT NULL DEFAULT 0,
               tags TEXT,
               description TEXT,
               created_at INTEGER NOT NULL,
               FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
             );

             CREATE INDEX idx_issues_date ON issues(series_id, pub_year, pub_month);

             CREATE VIRTUAL TABLE issues_fts USING fts5(
               title,
               tags,
               description,
               content='issues',
               content_rowid='rowid',
               tokenize='unicode61'
             );

             CREATE TABLE sync_state (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;

    let mut series_count: i64 = 0;
    let mut issue_count: i64 = 0;

    let tx = pack_conn.transaction().map_err(|e| e.to_string())?;
    {
        let mut dst_series = tx
            .prepare(
                "INSERT INTO series (
                   id, name, sort_name, ia_collection, description, cover_identifier,
                   issue_count, first_year, last_year, cadence, timeline_mode,
                   wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id,
                   wiki_facts_json, wiki_status, wiki_fetched_at, content_type, categories,
                   tags, country, language, publisher, total_downloads, open_issue_count, updated_at
                 ) VALUES (
                   ?, ?, ?, ?, ?, ?,
                   ?, ?, ?, ?, ?,
                   ?, ?, ?, ?, ?,
                   ?, ?, ?, ?, ?,
                   ?, ?, ?, ?, ?, ?, ?
                 )",
            )
            .map_err(|e| e.to_string())?;

        for chunk in series_ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT id, name, sort_name, ia_collection, description, cover_identifier,
                        issue_count, first_year, last_year, cadence, timeline_mode,
                        wiki_title, wiki_summary, wiki_url, wiki_thumbnail, wiki_wikidata_id,
                        wiki_facts_json, wiki_status, wiki_fetched_at, content_type, categories,
                        tags, country, language, publisher, total_downloads, open_issue_count, updated_at
                 FROM series
                 WHERE id IN ({placeholders})"
            );
            let mut src_series = staging.conn.prepare(&sql).map_err(|e| e.to_string())?;
            let qparams: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
            let rows = src_series
                .query_map(params_from_iter(qparams), |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, Option<String>>(13)?,
                        r.get::<_, Option<String>>(14)?,
                        r.get::<_, Option<String>>(15)?,
                        r.get::<_, Option<String>>(16)?,
                        r.get::<_, String>(17)?,
                        r.get::<_, Option<i64>>(18)?,
                        r.get::<_, Option<String>>(19)?,
                        r.get::<_, Option<String>>(20)?,
                        r.get::<_, Option<String>>(21)?,
                        r.get::<_, Option<String>>(22)?,
                        r.get::<_, Option<String>>(23)?,
                        r.get::<_, Option<String>>(24)?,
                        r.get::<_, i64>(25)?,
                        r.get::<_, i64>(26)?,
                        r.get::<_, i64>(27)?,
                    ))
                })
                .map_err(|e| e.to_string())?;

            for row in rows {
                let v = row.map_err(|e| e.to_string())?;
                dst_series
                    .execute(params![
                        v.0, v.1, v.2, v.3, v.4, v.5, v.6, v.7, v.8, v.9, v.10, v.11, v.12, v.13,
                        v.14, v.15, v.16, v.17, v.18, v.19, v.20, v.21, v.22, v.23, v.24, v.25,
                        v.26, v.27
                    ])
                    .map_err(|e| e.to_string())?;
                series_count += 1;
            }
        }
    }

    {
        let mut dst_issues = tx
            .prepare(
                "INSERT INTO issues (
                   identifier, series_id, title, raw_date, pub_year, pub_month,
                   pub_month_end, pub_day, volume, issue_number, issue_number_end,
                   is_special, special_label, downloads, access_restricted,
                   collections_json, user_override, tags, description, created_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .map_err(|e| e.to_string())?;

        for chunk in series_ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT identifier, series_id, title, raw_date, pub_year, pub_month,
                        pub_month_end, pub_day, volume, issue_number, issue_number_end,
                        is_special, special_label, downloads, access_restricted,
                        collections_json, user_override, tags, description, created_at
                 FROM issues
                 WHERE series_id IN ({placeholders})"
            );
            let mut src_issues = staging.conn.prepare(&sql).map_err(|e| e.to_string())?;
            let qparams: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
            let rows = src_issues
                .query_map(params_from_iter(qparams), |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, Option<i64>>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, Option<i64>>(8)?,
                        r.get::<_, Option<i64>>(9)?,
                        r.get::<_, Option<i64>>(10)?,
                        r.get::<_, i64>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, i64>(13)?,
                        r.get::<_, i64>(14)?,
                        r.get::<_, String>(15)?,
                        r.get::<_, i64>(16)?,
                        r.get::<_, Option<String>>(17)?,
                        r.get::<_, Option<String>>(18)?,
                        r.get::<_, i64>(19)?,
                    ))
                })
                .map_err(|e| e.to_string())?;

            for row in rows {
                let v = row.map_err(|e| e.to_string())?;
                dst_issues
                    .execute(params![
                        v.0, v.1, v.2, v.3, v.4, v.5, v.6, v.7, v.8, v.9, v.10, v.11, v.12, v.13,
                        v.14, v.15, v.16, v.17, v.18, v.19
                    ])
                    .map_err(|e| e.to_string())?;
                issue_count += 1;
            }
        }
    }

    tx.execute_batch(
        "INSERT INTO series_fts(series_fts) VALUES('rebuild');
         INSERT INTO series_fts(series_fts) VALUES('optimize');

         INSERT INTO issues_fts(issues_fts) VALUES('rebuild');
         INSERT INTO issues_fts(issues_fts) VALUES('optimize');",
    )
    .map_err(|e| e.to_string())?;

    let categories = pack.effective_categories();
    let categories_json =
        serde_json::to_string(&categories).unwrap_or_else(|_| "[\"General\"]".to_string());
    let default_str = if pack.default_installed {
        "true"
    } else {
        "false"
    };
    {
        let mut set_state = tx
            .prepare("INSERT INTO sync_state (key, value) VALUES (?, ?)")
            .map_err(|e| e.to_string())?;
        for (k, v) in [
            ("catalog_version", version),
            ("catalog_built_at", &built_at.to_string()),
            (SYNC_KEY_PACK_ID, pack.id.as_str()),
            (SYNC_KEY_PACK_LABEL, pack.label.as_str()),
            (SYNC_KEY_PACK_DESCRIPTION, pack.description.as_str()),
            (SYNC_KEY_PACK_DEFAULT_INSTALLED, default_str),
            (SYNC_KEY_PACK_CATEGORIES_JSON, categories_json.as_str()),
        ] {
            set_state
                .execute(params![k, v])
                .map_err(|e| e.to_string())?;
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    pack_conn
        .execute_batch("VACUUM;")
        .map_err(|e| e.to_string())?;
    Ok((issue_count, series_count))
}

pub fn export_catalog_release(
    db: &CatalogDb,
    subpacks_cfg: &SubpacksConfig,
    output_dir: Option<PathBuf>,
    base_url: Option<&str>,
    pack_filter: Option<&str>,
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

    let selected_packs: Vec<&SubpackConfig> = if let Some(pid) = pack_filter {
        let p = subpacks_cfg
            .subpack_by_id(pid)
            .ok_or_else(|| format!("Unknown subpack '{pid}' in subpacks.toml"))?;
        vec![p]
    } else {
        subpacks_cfg.subpacks.iter().collect()
    };

    let memberships = compute_subpack_memberships(db, subpacks_cfg)?;
    let base = base_url.map(|s| s.trim_end_matches('/'));
    let mut entries = Vec::with_capacity(selected_packs.len());

    for pack in selected_packs {
        let db_filename = catalog_db_filename(&pack.id)?;
        let tmp_db_path = out_dir.join(format!("{db_filename}.tmp"));
        let gz_filename = format!("{db_filename}.gz");
        let gz_path = out_dir.join(&gz_filename);
        let series_ids = memberships
            .get(&pack.id)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);

        println!(
            "[builder] Exporting sub-pack '{}' ({} matched series)...",
            pack.id,
            series_ids.len()
        );
        let (issue_count, series_count) =
            build_single_pack_db(db, pack, series_ids, &tmp_db_path, &version, now)?;
        let (uncompressed_bytes, compressed_bytes, sha256) =
            gzip_file_and_hash(&tmp_db_path, &gz_path)?;
        let _ = fs::remove_file(&tmp_db_path);

        let url = match base {
            Some(b) if !b.is_empty() => format!("{b}/{gz_filename}"),
            _ => gz_filename.clone(),
        };

        println!(
            "[builder]   {} ({} issues / {} series, {:.2} MB gz)",
            gz_filename,
            issue_count,
            series_count,
            compressed_bytes as f64 / (1024.0 * 1024.0)
        );

        entries.push(CatalogPackManifestEntry {
            id: pack.id.clone(),
            label: pack.label.clone(),
            description: pack.description.clone(),
            default_installed: pack.default_installed,
            version: version.clone(),
            issue_count,
            series_count,
            uncompressed_bytes,
            compressed_bytes,
            sha256,
            file_name: gz_filename,
            url,
            categories: pack.effective_categories(),
        });
    }

    // Compact staging DB (with FTS tables dropped) and emit catalog-staging.db.gz for CI seeding.
    println!("[builder] Compacting and compressing staging DB...");
    db.compact_database().map_err(|e| e.to_string())?;
    let staging_gz_name = match pack_filter {
        Some(pid) => format!("catalog-staging-{pid}.db.gz"),
        None => "catalog-staging.db.gz".to_string(),
    };
    let staging_gz_path = out_dir.join(&staging_gz_name);
    let (_, staging_gz_bytes, _) = gzip_file_and_hash(&db.db_path, &staging_gz_path)?;
    println!(
        "[builder]   {} ({:.2} MB gz)",
        staging_gz_name,
        staging_gz_bytes as f64 / (1024.0 * 1024.0)
    );

    let manifest = CatalogManifest {
        version,
        schema_version: archive_core::CATALOG_SCHEMA_VERSION,
        built_at: now,
        packs: entries,
    };

    let manifest_path = out_dir.join("catalog-manifest.json");
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&manifest_path, json).map_err(|e| e.to_string())?;
    println!("[builder] Exported catalog-manifest.json (schema v{})", manifest.schema_version);

    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use archive_core::paths::AppPaths;
    use flate2::read::GzDecoder;

    #[test]
    fn splits_subpacks_filters_under_5_allows_overlap_and_populates_uncategorized() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_export_packs_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let db = CatalogDb::open(paths.clone()).unwrap();
        let subpacks_cfg = SubpacksConfig::load_default().unwrap();

        // Seed:
        // - byte (magazines, 5 issues) -> computers
        // - apple-ug (newsletters, 5 issues, Computing & User Groups) -> computers AND newsletters
        // - astounding (pulps, 5 issues) -> pulps
        // - mystery-mag (magazines, 6 issues, General) -> uncategorized
        // - tiny-mag (magazines, 4 issues, Computers & Tech) -> excluded everywhere (< 5)
        // - tiny-uncat (magazines, 3 issues, General) -> excluded from uncategorized (< 5)
        // - diario (newspapers, 10 issues) -> always excluded
        db.conn
            .execute_batch(
                "INSERT INTO series (id, name, sort_name, content_type, categories, tags, issue_count, updated_at)
                 VALUES
                   ('byte', 'Byte', 'byte', 'magazines', 'Computers & Tech', 'computers, hardware', 5, 0),
                   ('apple-ug', 'Apple User Group', 'apple user group', 'newsletters', 'Computing & User Groups', 'computers, apple', 5, 0),
                   ('astounding', 'Astounding', 'astounding', 'pulps', 'Science Fiction', 'science fiction, pulp fiction', 5, 0),
                   ('mystery-mag', 'Mystery Quarterly', 'mystery quarterly', 'magazines', 'General', 'general', 6, 0),
                   ('tiny-mag', 'Tiny Tech', 'tiny tech', 'magazines', 'Computers & Tech', 'computers', 4, 0),
                   ('tiny-uncat', 'Tiny Misc', 'tiny misc', 'magazines', 'General', 'general', 3, 0),
                   ('diario', 'Diario Oficial', 'diario oficial', 'newspapers', 'General', 'official gazette', 10, 0);

                 INSERT INTO issues (identifier, series_id, title, tags, description, created_at)
                 VALUES
                   ('byte-1980', 'byte', 'Byte January 1980', 'computers', 'Microcomputer hardware review', 0),
                   ('apple-ug-1', 'apple-ug', 'Apple UG #1', 'computers', 'User group bulletin', 0),
                   ('astounding-1950', 'astounding', 'Astounding 1950', 'science fiction, short stories', 'Classic science fiction short story anthology', 0),
                   ('mystery-mag-1', 'mystery-mag', 'Mystery #1', 'general', 'Uncategorized issue', 0),
                   ('tiny-mag-1', 'tiny-mag', 'Tiny Tech #1', 'computers', 'Too few issues', 0),
                   ('tiny-uncat-1', 'tiny-uncat', 'Tiny Misc #1', 'general', 'Too few issues', 0),
                   ('diario-1990', 'diario', 'Diario Oficial 1990', 'official gazette', 'Daily official gazette', 0);",
            )
            .unwrap();

        let out_dir = base_dir.join("out");
        let manifest = export_catalog_release(
            &db,
            &subpacks_cfg,
            Some(out_dir.clone()),
            Some("https://example.com/releases"),
            None,
        )
        .unwrap();

        assert_eq!(manifest.schema_version, 2);
        assert_eq!(manifest.packs.len(), subpacks_cfg.subpacks.len());
        assert!(manifest.packs.iter().all(|p| p.id != "newspapers"));

        let computers_entry = manifest.packs.iter().find(|p| p.id == "computers").unwrap();
        assert_eq!(computers_entry.series_count, 2); // byte + apple-ug (tiny-mag excluded)
        assert_eq!(computers_entry.issue_count, 2);

        let newsletters_entry = manifest.packs.iter().find(|p| p.id == "newsletters").unwrap();
        assert_eq!(newsletters_entry.series_count, 1); // apple-ug overlaps!

        let uncat_entry = manifest.packs.iter().find(|p| p.id == "uncategorized").unwrap();
        assert_eq!(uncat_entry.series_count, 1); // mystery-mag only (tiny-uncat & diario excluded)

        let pulps_entry = manifest.packs.iter().find(|p| p.id == "pulps").unwrap();
        assert_eq!(pulps_entry.issue_count, 1);
        assert_eq!(pulps_entry.series_count, 1);
        assert_eq!(
            pulps_entry.url,
            "https://example.com/releases/catalog-pulps.db.gz"
        );

        // Decompress pulps pack, verify SHA-256, sync_state pack meta, and FTS5 queries.
        let pulps_gz = out_dir.join(&pulps_entry.file_name);
        let gz_bytes = fs::read(&pulps_gz).unwrap();
        let actual_sha = hex::encode(Sha256::digest(&gz_bytes));
        assert_eq!(actual_sha, pulps_entry.sha256);

        let pulps_db_path = out_dir.join("pulps-check.db");
        {
            let mut dec = GzDecoder::new(&gz_bytes[..]);
            let mut out = File::create(&pulps_db_path).unwrap();
            std::io::copy(&mut dec, &mut out).unwrap();
        }
        let pconn = Connection::open(&pulps_db_path).unwrap();
        let pack_id: String = pconn
            .query_row(
                "SELECT value FROM sync_state WHERE key = ?",
                [SYNC_KEY_PACK_ID],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pack_id, "pulps");

        let series_match: String = pconn
            .query_row(
                "SELECT s.id FROM series_fts f JOIN series s ON s.rowid = f.rowid WHERE series_fts MATCH 'science fiction'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(series_match, "astounding");

        let issue_match: String = pconn
            .query_row(
                "SELECT i.identifier FROM issues_fts f JOIN issues i ON i.rowid = f.rowid WHERE issues_fts MATCH 'science fiction short story'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(issue_match, "astounding-1950");

        // Verify staging DB has NO FTS5 tables.
        let staging_fts_cnt: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('series_fts', 'issues_fts')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(staging_fts_cnt, 0);
        assert!(out_dir.join("catalog-staging.db.gz").exists());

        drop(pconn);
        drop(db);
        let _ = fs::remove_dir_all(&base_dir);
    }
}
