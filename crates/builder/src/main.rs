mod catalog_db;
mod classify;
mod export;
mod packs_config;
mod parser;
mod scrape;
mod subpacks_config;
mod unpack;

use archive_core::packs::validate_pack_id;
use archive_core::paths::AppPaths;
use catalog_db::{CatalogDb, AUTO_MERGE_MIN_SCORE};
use export::export_catalog_release;
use packs_config::PacksConfig;
use scrape::{run_scrape, ScrapeMode};
use std::path::PathBuf;
use subpacks_config::SubpacksConfig;
use unpack::{run_unpack_packs, UnpackOptions};

fn print_status(db: &CatalogDb) {
    let (issues, series) = db.get_catalog_counts().unwrap_or((0, 0));
    let (checked_packs, remaining_pack_candidates) = db.get_unpack_counts().unwrap_or((0, 0));
    let (_, _, total_bytes) = db.get_db_size_bytes();
    let version = db.get_sync_state("catalog_version").ok().flatten();
    let last_full = db.get_sync_state("last_full_sync_date").ok().flatten();
    let mb = ((total_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
    let out = serde_json::json!({
        "dbPath": db.db_path.display().to_string(),
        "version": version,
        "lastFullSyncDate": last_full,
        "issues": issues,
        "series": series,
        "checkedPacks": checked_packs,
        "remainingPackCandidates": remaining_pack_candidates,
        "dbSizeMB": mb,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(|s| s.as_str()).unwrap_or("status");

    let paths = AppPaths::resolve();
    if let Err(e) = paths.ensure_dirs() {
        eprintln!("Failed to initialize data directory: {e}");
        std::process::exit(1);
    }

    let packs_cfg = match PacksConfig::load_default() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    let pack_flag = args
        .iter()
        .find_map(|a| a.strip_prefix("--pack="))
        .map(|s| s.to_string());
    if let Some(ref pid) = pack_flag {
        if let Err(e) = validate_pack_id(pid) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }

    let db_override = args
        .iter()
        .find_map(|a| a.strip_prefix("--db="))
        .map(PathBuf::from);
    let target_db_path = if let Some(p) = db_override {
        p
    } else if let Some(ref pid) = pack_flag {
        paths.data_dir.join(format!("catalog-staging-{pid}.db"))
    } else {
        paths.staging_db_path()
    };

    let mut db = match CatalogDb::open_at(paths, target_db_path.clone()) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Failed to open {}: {e}", target_db_path.display());
            std::process::exit(1);
        }
    };

    match command {
        "status" => print_status(&db),
        "sync" => {
            let force_full = args.iter().any(|a| a == "--full");
            let reset_cursor = args.iter().any(|a| a == "--reset");
            let max_minutes = args
                .iter()
                .find_map(|a| a.strip_prefix("--max-minutes="))
                .and_then(|s| s.parse::<u64>().ok());
            let concurrency = args
                .iter()
                .find_map(|a| a.strip_prefix("--concurrency="))
                .and_then(|s| s.parse::<usize>().ok());

            let has_full = db
                .get_sync_state("last_full_sync_date")
                .ok()
                .flatten()
                .is_some_and(|s| !s.is_empty());
            let mode = if force_full || !has_full {
                ScrapeMode::Full
            } else {
                ScrapeMode::Incremental
            };
            if let Err(e) = run_scrape(
                &mut db,
                &packs_cfg,
                mode,
                reset_cursor,
                pack_flag.as_deref(),
                max_minutes,
                concurrency,
            )
            .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "backfill" => {
            if let Err(e) = run_scrape(
                &mut db,
                &packs_cfg,
                ScrapeMode::Backfill,
                false,
                pack_flag.as_deref(),
                None,
                None,
            )
            .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "reclassify" => match db.reclassify_all_series(&packs_cfg) {
            Ok(summary) => {
                println!("{}", serde_json::to_string_pretty(&summary).unwrap());
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        "classify-audit" => {
            let series_filter = args
                .iter()
                .find_map(|a| a.strip_prefix("--series="));
            let audit_pack = args
                .iter()
                .find_map(|a| a.strip_prefix("--pack="));
            let borderline_only = args.iter().any(|a| a == "--borderline");
            let margin = args
                .iter()
                .find_map(|a| a.strip_prefix("--margin="))
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(2.0);
            let limit = args
                .iter()
                .find_map(|a| a.strip_prefix("--limit="))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(25);
            match db.audit_classifications(
                &packs_cfg,
                series_filter,
                audit_pack,
                borderline_only,
                margin,
                limit,
            ) {
                Ok(report) => {
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "merge-report" => {
            let min_score = args
                .iter()
                .find_map(|a| a.strip_prefix("--min-score="))
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(AUTO_MERGE_MIN_SCORE);
            let limit = args
                .iter()
                .find_map(|a| a.strip_prefix("--limit="))
                .and_then(|s| s.parse::<usize>().ok());
            match db.propose_straggler_merges(min_score) {
                Ok(mut proposals) => {
                    let total = proposals.len();
                    if let Some(lim) = limit {
                        proposals.truncate(lim);
                    }
                    let out = serde_json::json!({
                        "minScore": min_score,
                        "totalProposed": total,
                        "shown": proposals.len(),
                        "merges": proposals,
                    });
                    println!("{}", serde_json::to_string_pretty(&out).unwrap());
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "reorganize" => {
            println!("Re-organizing {}...", db.db_path.display());
            match db.reorganize_catalog(&packs_cfg) {
                Ok((reorganized, series_count)) => {
                    let (_, _, total_bytes) = db.compact_database().unwrap_or((0, 0, 0));
                    let mb = ((total_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
                    println!(
                        "{{ reorganizedIssues: {}, seriesCount: {}, dbSizeMB: {} }}",
                        reorganized, series_count, mb
                    );
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        "compact" => match db.compact_database() {
            Ok((db_bytes, wal_bytes, total_bytes)) => {
                let mb = ((total_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
                println!(
                    "{{ dbSizeMB: {}, dbBytes: {}, walBytes: {}, totalBytes: {} }}",
                    mb, db_bytes, wal_bytes, total_bytes
                );
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        "export" => {
            let subpacks_cfg = match SubpacksConfig::load_default() {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            let base_url = args
                .iter()
                .find_map(|a| a.strip_prefix("--base-url="))
                .map(|s| s.to_string());
            if let Err(e) = export_catalog_release(
                &db,
                &subpacks_cfg,
                None,
                base_url.as_deref(),
                pack_flag.as_deref(),
            ) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "unpack" => {
            let id = args
                .iter()
                .find_map(|a| a.strip_prefix("--id="))
                .map(|s| s.to_string());
            let limit = args
                .iter()
                .find_map(|a| a.strip_prefix("--limit="))
                .and_then(|s| s.parse::<usize>().ok());
            let concurrency = args
                .iter()
                .find_map(|a| a.strip_prefix("--concurrency="))
                .and_then(|s| s.parse::<usize>().ok());
            let max_minutes = args
                .iter()
                .find_map(|a| a.strip_prefix("--max-minutes="))
                .and_then(|s| s.parse::<u64>().ok());
            let force = args.iter().any(|a| a == "--force");

            if let Err(e) = run_unpack_packs(
                &mut db,
                UnpackOptions {
                    id,
                    limit,
                    force,
                    concurrency,
                    max_minutes,
                },
            )
            .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "Unknown command \"{command}\". Available: status | sync [--full] [--reset] [--max-minutes=N] [--pack=ID] | backfill [--pack=ID] | reclassify [--db=PATH] | classify-audit [--series=ID] [--pack=ID] [--borderline] [--margin=F] [--limit=N] [--db=PATH] | merge-report [--min-score=N] [--limit=N] [--db=PATH] | unpack [--id=ID] [--limit=N] [--concurrency=N] [--max-minutes=N] [--force] | reorganize [--db=PATH] | compact [--db=PATH] | export [--base-url=URL] [--pack=ID] [--db=PATH]"
            );
            std::process::exit(1);
        }
    }
}
