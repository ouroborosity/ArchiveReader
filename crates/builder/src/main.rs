mod catalog_db;
mod classify;
mod export;
mod packs_config;
mod parser;
mod scrape;
mod subpacks_config;
mod triage;
mod unpack;

use archive_core::packs::validate_pack_id;
use archive_core::paths::AppPaths;
use catalog_db::{CatalogDb, AUTO_MERGE_MIN_SCORE};
use clap::{Parser, Subcommand};
use export::export_catalog_release;
use packs_config::PacksConfig;
use scrape::{run_scrape, ScrapeMode};
use std::path::PathBuf;
use subpacks_config::SubpacksConfig;
use unpack::{run_unpack_packs, UnpackOptions};

#[derive(Debug, Parser)]
#[command(
    name = "archive-builder",
    version,
    about = "Catalog scraper, unpacker, classifier, and exporter for ArchiveReader"
)]
struct Cli {
    /// Override path to the staging SQLite database (defaults to data/catalog-staging.db)
    #[arg(long, global = true, value_name = "PATH")]
    db: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print status and counts for the staging database
    Status,
    /// Scrape Internet Archive collections, unpack packs, and reorganize
    Sync {
        /// Force a full scrape instead of incremental
        #[arg(long)]
        full: bool,
        /// Reset scrape cursors before starting
        #[arg(long)]
        reset: bool,
        /// Limit unpack duration in minutes (0 = unlimited)
        #[arg(long, value_name = "N")]
        max_minutes: Option<u64>,
        /// Unpack concurrency level (1-40)
        #[arg(long, value_name = "N")]
        concurrency: Option<usize>,
        /// Restrict scrape to a single pack's source collections from packs.toml
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
        /// Skip compacting the staging database at the end of sync
        #[arg(long)]
        no_compact: bool,
    },
    /// Unpack multi-issue magazine_packs items into sub-issues
    Unpack {
        /// Unpack a single item identifier
        #[arg(long, value_name = "ID")]
        id: Option<String>,
        /// Maximum number of candidate packs to check
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        /// Unpack concurrency level (1-40)
        #[arg(long, value_name = "N")]
        concurrency: Option<usize>,
        /// Time budget in minutes (0 = unlimited)
        #[arg(long, value_name = "N")]
        max_minutes: Option<u64>,
        /// Re-check previously checked pack identifiers
        #[arg(long)]
        force: bool,
    },
    /// Backfill tags, descriptions, languages, and publishers without resetting dates
    Backfill {
        /// Restrict backfill to a single pack's source collections from packs.toml
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
    },
    /// Re-parse titles/dates, classify series, and fold obvious stragglers
    Reorganize,
    /// Reclassify all series into packs and categories
    Reclassify,
    /// Audit classification scores and transitions without modifying the database
    ClassifyAudit {
        /// Audit a single series ID
        #[arg(long, value_name = "ID")]
        series: Option<String>,
        /// Filter report to series entering or leaving this pack ID
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
        /// Only show borderline series where the margin to runner-up <= --margin
        #[arg(long)]
        borderline: bool,
        /// Score margin threshold for --borderline
        #[arg(long, default_value_t = 2.0, value_name = "F")]
        margin: f64,
        /// Maximum number of entries to print
        #[arg(long, default_value_t = 25, value_name = "N")]
        limit: usize,
    },
    /// Diagnose reported misclassified series with full pack/category hit breakdowns
    TriageReports {
        /// Path to a JSONL or JSON array of sorting reports (defaults to data/sorting-reports.jsonl)
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
        /// Explicit series IDs to inspect (may be passed multiple times)
        #[arg(long, value_name = "ID")]
        series: Vec<String>,
    },
    /// Preview whole-catalog subpack additions/removals against stored staging classifications
    ClassifyDiff {
        /// Filter changes to series entering or leaving this subpack ID
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
        /// Maximum number of changed series to print
        #[arg(long, default_value_t = 40, value_name = "N")]
        limit: usize,
    },
    /// Verify golden classification regression cases against the staging database
    VerifyGolden {
        /// Optional custom path to a golden TOML file (defaults to crates/builder/classification_golden.toml)
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
    },
    /// Report candidate straggler series merges above a minimum score
    MergeReport {
        /// Minimum score threshold for proposed merges
        #[arg(long, default_value_t = AUTO_MERGE_MIN_SCORE, value_name = "N")]
        min_score: i32,
        /// Maximum number of proposals to print
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Drop FTS tables and VACUUM the staging database
    Compact,
    /// Export standalone gzipped catalog pack DBs and catalog-manifest.json
    Export {
        /// Base URL prefix for pack download URLs in catalog-manifest.json
        #[arg(long, value_name = "URL")]
        base_url: Option<String>,
        /// Export only a single sub-pack ID from subpacks.toml (merges into existing manifest if present)
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
    },
}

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

fn validate_optional_pack(pack: &Option<String>) -> Result<(), String> {
    if let Some(ref pid) = pack {
        validate_pack_id(pid)?;
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Status);

    let pack_to_validate = match &command {
        Command::Sync { pack, .. }
        | Command::Backfill { pack }
        | Command::ClassifyAudit { pack, .. }
        | Command::ClassifyDiff { pack, .. }
        | Command::Export { pack, .. } => pack.clone(),
        _ => None,
    };
    if let Err(e) = validate_optional_pack(&pack_to_validate) {
        eprintln!("{e}");
        std::process::exit(1);
    }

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

    // Always default to staging DB unless --db is explicitly provided.
    let target_db_path = cli.db.unwrap_or_else(|| paths.staging_db_path());

    let mut db = match CatalogDb::open_at(paths, target_db_path.clone()) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Failed to open {}: {e}", target_db_path.display());
            std::process::exit(1);
        }
    };

    match command {
        Command::Status => print_status(&db),
        Command::Sync {
            full,
            reset,
            max_minutes,
            concurrency,
            pack,
            no_compact,
        } => {
            let has_full = db
                .get_sync_state("last_full_sync_date")
                .ok()
                .flatten()
                .is_some_and(|s| !s.is_empty());
            let mode = if full || !has_full {
                ScrapeMode::Full
            } else {
                ScrapeMode::Incremental
            };
            if let Err(e) = run_scrape(
                &mut db,
                &packs_cfg,
                mode,
                reset,
                pack.as_deref(),
                max_minutes,
                concurrency,
                no_compact,
            )
            .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Command::Backfill { pack } => {
            if let Err(e) = run_scrape(
                &mut db,
                &packs_cfg,
                ScrapeMode::Backfill,
                false,
                pack.as_deref(),
                None,
                None,
                false,
            )
            .await
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Command::Reclassify => match db.reclassify_all_series(&packs_cfg) {
            Ok(summary) => {
                println!("{}", serde_json::to_string_pretty(&summary).unwrap());
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        Command::ClassifyAudit {
            series,
            pack,
            borderline,
            margin,
            limit,
        } => match db.audit_classifications(
            &packs_cfg,
            series.as_deref(),
            pack.as_deref(),
            borderline,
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
        },
        Command::TriageReports { file, series } => {
            let subpacks_cfg = match SubpacksConfig::load_default() {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            match triage::triage_reports(&db, &packs_cfg, &subpacks_cfg, file.as_deref(), &series) {
                Ok(report) => {
                    println!("{}", serde_json::to_string_pretty(&report).unwrap());
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        Command::ClassifyDiff { pack, limit } => {
            let subpacks_cfg = match SubpacksConfig::load_default() {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            match triage::classify_diff(&db, &packs_cfg, &subpacks_cfg, pack.as_deref(), limit) {
                Ok(diff) => {
                    println!("{}", serde_json::to_string_pretty(&diff).unwrap());
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        Command::VerifyGolden { file } => {
            let subpacks_cfg = match SubpacksConfig::load_default() {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            match triage::verify_golden(&db, &packs_cfg, &subpacks_cfg, file.as_deref()) {
                Ok(out) => {
                    println!("{}", serde_json::to_string_pretty(&out).unwrap());
                    if out.failed > 0 || out.missing > 0 {
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        Command::MergeReport { min_score, limit } => match db.propose_straggler_merges(min_score) {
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
        },
        Command::Reorganize => {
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
        Command::Compact => match db.compact_database() {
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
        Command::Export { base_url, pack } => {
            let subpacks_cfg = match SubpacksConfig::load_default() {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            if let Err(e) = export_catalog_release(
                &db,
                &subpacks_cfg,
                None,
                base_url.as_deref(),
                pack.as_deref(),
            ) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Command::Unpack {
            id,
            limit,
            concurrency,
            max_minutes,
            force,
        } => {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_parses_subcommands_and_global_db() {
        let cli = Cli::try_parse_from(["archive-builder"]).unwrap();
        assert!(cli.command.is_none());
        assert!(cli.db.is_none());

        let cli = Cli::try_parse_from([
            "archive-builder",
            "--db",
            "custom.db",
            "sync",
            "--full",
            "--reset",
            "--no-compact",
            "--max-minutes=30",
            "--concurrency=8",
            "--pack=magazines",
        ])
        .unwrap();
        assert_eq!(cli.db, Some(PathBuf::from("custom.db")));
        match cli.command {
            Some(Command::Sync {
                full,
                reset,
                no_compact,
                max_minutes,
                concurrency,
                pack,
            }) => {
                assert!(full);
                assert!(reset);
                assert!(no_compact);
                assert_eq!(max_minutes, Some(30));
                assert_eq!(concurrency, Some(8));
                assert_eq!(pack.as_deref(), Some("magazines"));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let cli = Cli::try_parse_from([
            "archive-builder",
            "classify-audit",
            "--pack=pulps",
            "--borderline",
            "--margin=1.5",
            "--limit=10",
        ])
        .unwrap();
        assert!(cli.db.is_none());
        match cli.command {
            Some(Command::ClassifyAudit {
                pack,
                borderline,
                margin,
                limit,
                ..
            }) => {
                assert_eq!(pack.as_deref(), Some("pulps"));
                assert!(borderline);
                assert!((margin - 1.5).abs() < f64::EPSILON);
                assert_eq!(limit, 10);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        assert!(Cli::try_parse_from(["archive-builder", "unknown-cmd"]).is_err());
    }
}
