mod catalog_db;
mod export;
mod parser;
mod scrape;
mod unpack;

use archive_core::paths::AppPaths;
use catalog_db::{migrate_from_legacy_archive_db, CatalogDb};
use export::export_catalog_release;
use scrape::{run_scrape, ScrapeMode};
use unpack::{run_unpack_packs, UnpackOptions};

fn print_status(db: &CatalogDb) {
    let (issues, magazines) = db.get_catalog_counts().unwrap_or((0, 0));
    let (_, _, total_bytes) = db.get_db_size_bytes();
    let version = db.get_sync_state("catalog_version").ok().flatten();
    let last_full = db.get_sync_state("last_full_sync_date").ok().flatten();
    let mb = ((total_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0;
    let out = serde_json::json!({
        "version": version,
        "lastFullSyncDate": last_full,
        "issues": issues,
        "magazines": magazines,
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

    if command == "migrate" {
        match migrate_from_legacy_archive_db(&paths) {
            Ok(migrated) => {
                println!(
                    "{}",
                    if migrated {
                        "Migrated data/archive.db -> data/catalog.db"
                    } else {
                        "catalog.db already present"
                    }
                );
                let db = CatalogDb::open(paths).expect("Failed to open catalog.db");
                print_status(&db);
                return;
            }
            Err(e) => {
                eprintln!("Migration failed: {e}");
                std::process::exit(1);
            }
        }
    }

    let mut db = match CatalogDb::open(paths) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Failed to open catalog.db: {e}");
            std::process::exit(1);
        }
    };

    match command {
        "status" => print_status(&db),
        "sync" => {
            let force_full = args.iter().any(|a| a == "--full");
            let reset_cursor = args.iter().any(|a| a == "--reset");
            let has_full = db
                .get_sync_state("last_full_sync_date")
                .ok()
                .flatten()
                .is_some_and(|s| !s.is_empty())
                && db
                    .get_sync_state("scrape_cursor")
                    .ok()
                    .flatten()
                    .is_none_or(|s| s.is_empty());
            let mode = if force_full || !has_full {
                ScrapeMode::Full
            } else {
                ScrapeMode::Incremental
            };
            if let Err(e) = run_scrape(&mut db, mode, reset_cursor).await {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "backfill" => {
            if let Err(e) = run_scrape(&mut db, ScrapeMode::Backfill, false).await {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "reorganize" => {
            println!("Re-organizing catalog.db...");
            match db.reorganize_catalog() {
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
            let base_url = args
                .iter()
                .find_map(|a| a.strip_prefix("--base-url="))
                .map(|s| s.to_string());
            if let Err(e) = export_catalog_release(&db, None, base_url.as_deref()) {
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
                "Unknown command \"{command}\". Available: status | migrate | sync [--full] [--reset] | backfill | unpack [--id=ID] [--limit=N] [--concurrency=N] [--max-minutes=N] [--force] | reorganize | compact | export [--base-url=URL]"
            );
            std::process::exit(1);
        }
    }
}
