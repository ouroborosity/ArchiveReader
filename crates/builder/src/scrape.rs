use crate::catalog_db::{now_ms, CatalogDb, SeriesMetadataUpdate};
use crate::packs_config::PacksConfig;
use crate::parser::parse_ia_item;
use crate::unpack::{run_unpack_packs, UnpackOptions};
use archive_core::rate_limit::{fetch_with_retry, RetryOptions};
use archive_core::types::RawIAItem;
use chrono::{Duration as ChronoDuration, Utc};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Duration;

const USER_AGENT: &str = concat!(
    "ArchiveReaderBuilder/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ouroborosity/ArchiveReader; catalog builder)"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrapeMode {
    Incremental,
    Full,
    Backfill,
}

impl ScrapeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScrapeMode::Incremental => "incremental",
            ScrapeMode::Full => "full",
            ScrapeMode::Backfill => "backfill",
        }
    }
}

#[derive(Deserialize)]
struct IAScrapeResponse {
    items: Option<Vec<RawIAItem>>,
    cursor: Option<String>,
    total: Option<u64>,
}

fn today_iso_date() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

fn days_ago_iso_date(days: i64) -> String {
    (Utc::now() - ChronoDuration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

pub async fn run_scrape(
    db: &mut CatalogDb,
    packs_cfg: &PacksConfig,
    mode: ScrapeMode,
    reset_cursor: bool,
    pack_filter: Option<&str>,
    unpack_max_minutes: Option<u64>,
    unpack_concurrency: Option<usize>,
) -> Result<(), String> {
    let sources: Vec<String> = if let Some(pack_id) = pack_filter {
        let pack = packs_cfg
            .pack_by_id(pack_id)
            .ok_or_else(|| format!("Unknown pack '{pack_id}' in packs.toml"))?;
        if pack.collections.is_empty() {
            return Err(format!("Pack '{pack_id}' has no configured collections"));
        }
        pack.collections.clone()
    } else {
        packs_cfg.sources.collections.clone()
    };

    if sources.is_empty() {
        return Err("No source collections configured in packs.toml".to_string());
    }

    let today = today_iso_date();
    let track_for_prune = mode == ScrapeMode::Full && reset_cursor && pack_filter.is_none();
    let mut seen_root_ids: HashSet<String> = HashSet::new();
    let mut imported_this_run: usize = 0;
    let mut all_sources_completed = true;

    let fields = if mode == ScrapeMode::Backfill {
        "identifier,title,collection,subject,language,publisher,description"
    } else {
        "identifier,title,date,collection,downloads,access-restricted-item,subject,language,publisher,description"
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

    for source in &sources {
        let cursor_key = format!("scrape_cursor:{source}");
        let imported_key = format!("scrape_imported:{source}");
        let last_full_key = format!("last_full_sync_date:{source}");

        if reset_cursor {
            let _ = db.set_sync_state(&cursor_key, "");
            let _ = db.set_sync_state(&imported_key, "0");
        }

        let mut total_imported: usize = if mode == ScrapeMode::Full {
            db.get_sync_state(&imported_key)
                .ok()
                .flatten()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0)
        } else {
            0
        };
        let mut cursor: Option<String> = if mode == ScrapeMode::Full {
            db.get_sync_state(&cursor_key)
                .ok()
                .flatten()
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        let since_date = db
            .get_sync_state(&last_full_key)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                db.get_sync_state("last_full_sync_date")
                    .ok()
                    .flatten()
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| days_ago_iso_date(7));

        let query = if mode == ScrapeMode::Incremental {
            format!("collection:{source} AND mediatype:texts AND indexdate:[{since_date} TO *]")
        } else {
            format!("collection:{source} AND mediatype:texts")
        };

        println!(
            "[builder] Starting {} scrape for source '{}'...",
            mode.as_str(),
            source
        );

        let source_completed: bool;
        loop {
            let mut url = format!(
                "https://archive.org/services/search/v1/scrape?q={}&fields={}&count=10000",
                urlencoding::encode(&query),
                urlencoding::encode(fields)
            );
            if let Some(ref cur) = cursor {
                url.push_str("&cursor=");
                url.push_str(&urlencoding::encode(cur));
            }

            let res = fetch_with_retry(
                &client,
                &url,
                |c, u| {
                    c.get(u)
                        .header("User-Agent", USER_AGENT)
                        .header("Accept", "application/json")
                },
                RetryOptions {
                    timeout_ms: Some(60_000),
                    ..Default::default()
                },
            )
            .await?;

            if !res.status().is_success() {
                return Err(format!(
                    "IA Scrape API HTTP {} for source '{source}'",
                    res.status()
                ));
            }

            let data: IAScrapeResponse = res.json().await.map_err(|e| e.to_string())?;
            let items = data.items.unwrap_or_default();

            if items.is_empty() {
                if mode == ScrapeMode::Full {
                    let _ = db.set_sync_state(&cursor_key, "");
                    let _ = db.set_sync_state(&last_full_key, &today);
                } else if mode == ScrapeMode::Incremental {
                    let _ = db.set_sync_state(&last_full_key, &today);
                }
                source_completed = true;
                break;
            }

            if track_for_prune {
                for item in &items {
                    if !item.identifier.is_empty() {
                        seen_root_ids.insert(item.identifier.clone());
                    }
                }
            }

            let parsed: Vec<_> = items.iter().map(parse_ia_item).collect();
            if mode == ScrapeMode::Backfill {
                let meta: Vec<SeriesMetadataUpdate> = parsed
                    .iter()
                    .map(|p| SeriesMetadataUpdate {
                        series_slug: p.series_slug.clone(),
                        tags: p.tags.clone(),
                        language: p.language.clone(),
                        publisher: p.publisher.clone(),
                    })
                    .collect();
                db.apply_series_metadata_batch(&meta)
                    .map_err(|e| e.to_string())?;
                db.apply_issue_metadata_batch(&parsed)
                    .map_err(|e| e.to_string())?;
            } else {
                db.upsert_issues(&parsed).map_err(|e| e.to_string())?;
            }

            imported_this_run += parsed.len();
            total_imported += parsed.len();
            cursor = data.cursor.filter(|s| !s.is_empty());

            if mode == ScrapeMode::Full {
                let _ = db.set_sync_state(&imported_key, &total_imported.to_string());
                let _ = db.set_sync_state(&cursor_key, cursor.as_deref().unwrap_or(""));
            }
            let _ = db.set_sync_state("scrape_last_at", &now_ms().to_string());

            let rem_str = data
                .total
                .map(|t| t.to_string())
                .unwrap_or_else(|| "?".to_string());
            println!(
                "[builder] {} [{}]: +{} items (run total: {}, remaining est: {})",
                mode.as_str(),
                source,
                parsed.len(),
                imported_this_run,
                rem_str
            );

            if cursor.is_none() {
                if mode == ScrapeMode::Full || mode == ScrapeMode::Incremental {
                    let _ = db.set_sync_state(&cursor_key, "");
                    let _ = db.set_sync_state(&last_full_key, &today);
                }
                source_completed = true;
                break;
            }

            tokio::time::sleep(Duration::from_millis(1500)).await;
        }

        if !source_completed {
            all_sources_completed = false;
        }
    }

    if all_sources_completed && (mode == ScrapeMode::Full || mode == ScrapeMode::Incremental) {
        let _ = db.set_sync_state("last_full_sync_date", &today);
    }

    let mut pruned_issues = 0usize;
    if track_for_prune && all_sources_completed {
        let (existing_issues, _) = db.get_catalog_counts().unwrap_or((0, 0));
        if !seen_root_ids.is_empty() && (seen_root_ids.len() >= 1000 || existing_issues < 1000) {
            let (del_issues, del_packs) = db
                .prune_missing_root_identifiers(&seen_root_ids)
                .map_err(|e| e.to_string())?;
            pruned_issues = del_issues;
            if del_issues > 0 || del_packs > 0 {
                println!(
                    "[builder] Pruned {} removed issue(s) and {} stale pack record(s).",
                    del_issues, del_packs
                );
            }
        } else {
            eprintln!(
                "[builder] Warning: skipping prune (seen {} root items vs {} existing issues).",
                seen_root_ids.len(),
                existing_issues
            );
        }
    }

    if mode != ScrapeMode::Backfill {
        let unpack_res = run_unpack_packs(
            db,
            UnpackOptions {
                max_minutes: unpack_max_minutes,
                concurrency: unpack_concurrency,
                ..Default::default()
            },
        )
        .await?;
        if imported_this_run > 0 || unpack_res.unpacked_packs > 0 || pruned_issues > 0 {
            println!("[builder] Re-organizing, classifying & folding stragglers...");
            db.reorganize_catalog(packs_cfg)
                .map_err(|e| e.to_string())?;
            println!("[builder] Compacting staging DB...");
            let (_, _, total_bytes) = db.compact_database().map_err(|e| e.to_string())?;
            let (issue_count, series_count) = db.get_catalog_counts().map_err(|e| e.to_string())?;
            println!(
                "[builder] Done: {} issues across {} series ({:.1} MB)",
                issue_count,
                series_count,
                total_bytes as f64 / (1024.0 * 1024.0)
            );
        } else {
            println!("[builder] No new items or packs found.");
        }
    } else if imported_this_run > 0 {
        println!("[builder] Refreshing series stats & classifying...");
        db.refresh_all_series_stats().map_err(|e| e.to_string())?;
        db.reclassify_all_series(packs_cfg)
            .map_err(|e| e.to_string())?;
        println!("[builder] Compacting staging DB...");
        let (_, _, total_bytes) = db.compact_database().map_err(|e| e.to_string())?;
        let (issue_count, series_count) = db.get_catalog_counts().map_err(|e| e.to_string())?;
        println!(
            "[builder] Done: {} issues across {} series ({:.1} MB)",
            issue_count,
            series_count,
            total_bytes as f64 / (1024.0 * 1024.0)
        );
    } else {
        println!("[builder] No new items found.");
    }

    Ok(())
}
