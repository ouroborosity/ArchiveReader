use crate::catalog_db::CatalogDb;
use crate::parser::parse_ia_item;
use archive_core::rate_limit::{fetch_with_retry, RetryOptions};
use archive_core::types::RawIAItem;
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, LazyLock,
};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const USER_AGENT: &str = concat!(
    "ArchiveReaderBuilder/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ouroborosity/ArchiveReader; catalog builder)"
);

static JP2_ZIP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)_jp2\.zip$").unwrap());
static YEAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(18\d{2}|19\d{2}|20\d{2})\b").unwrap());
static MULTI_SPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

#[derive(Debug, Clone, Deserialize)]
pub struct IAFileEntry {
    pub name: Option<String>,
    pub format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedSubBook {
    pub sub_prefix: String,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct UnpackOptions {
    pub id: Option<String>,
    pub limit: Option<usize>,
    pub force: bool,
    pub concurrency: Option<usize>,
    pub max_minutes: Option<u64>,
}

#[derive(Debug)]
pub struct UnpackSummary {
    pub checked: usize,
    pub unpacked_packs: usize,
    pub added_issues: usize,
    pub stopped_early: bool,
}

pub fn extract_sub_books_from_files(files: &[IAFileEntry]) -> Vec<ExtractedSubBook> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();

    for file in files {
        let Some(ref name) = file.name else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let is_jp2_zip = JP2_ZIP_RE.is_match(name)
            || file.format.as_deref() == Some("Single Page Processed JP2 ZIP");
        if !is_jp2_zip {
            continue;
        }

        let sub_prefix = JP2_ZIP_RE.replace(name, "").to_string();
        if sub_prefix.is_empty() || !seen.insert(sub_prefix.clone()) {
            continue;
        }

        let parts: Vec<&str> = sub_prefix.split('/').collect();
        let base_name = parts.last().copied().unwrap_or(&sub_prefix);
        let parent_path = if parts.len() > 1 {
            parts[..parts.len() - 1].join(" ")
        } else {
            String::new()
        };

        let year_match = YEAR_RE
            .captures(&parent_path)
            .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));

        let replaced = base_name.replace('_', " ");
        let mut clean_title = MULTI_SPACE_RE
            .replace_all(&replaced, " ")
            .trim()
            .to_string();
        if let Some(year) = year_match {
            if !YEAR_RE.is_match(&clean_title) {
                clean_title = format!("{clean_title} {year}");
            }
        }

        results.push(ExtractedSubBook {
            sub_prefix,
            title: clean_title,
        });
    }

    results
}

#[derive(Deserialize)]
struct IAFilesResponse {
    result: Option<Vec<IAFileEntry>>,
}

pub async fn run_unpack_packs(
    db: &mut CatalogDb,
    opts: UnpackOptions,
) -> Result<UnpackSummary, String> {
    let concurrency = opts.concurrency.unwrap_or(12).clamp(1, 40);
    let max_minutes = opts.max_minutes.unwrap_or(120);
    let effective_limit = opts.limit.or_else(|| {
        if opts.id.is_none() && max_minutes > 0 {
            // Avoid loading hundreds of thousands of candidate rows into RAM while giving the timer headroom.
            let per_minute = concurrency.saturating_mul(25);
            Some(
                (max_minutes as usize)
                    .saturating_mul(per_minute)
                    .clamp(1_000, 60_000),
            )
        } else {
            None
        }
    });
    let candidates = db
        .get_pack_candidates(opts.id.as_deref(), effective_limit, opts.force)
        .map_err(|e| e.to_string())?;

    if candidates.is_empty() {
        println!("No pack candidates to unpack.");
        return Ok(UnpackSummary {
            checked: 0,
            unpacked_packs: 0,
            added_issues: 0,
            stopped_early: false,
        });
    }

    let started_at = Instant::now();
    let deadline = if max_minutes > 0 {
        Some(started_at + Duration::from_secs(max_minutes * 60))
    } else {
        None
    };

    let max_minutes_label = if max_minutes > 0 {
        max_minutes.to_string()
    } else {
        "unlimited".to_string()
    };
    if opts.id.is_none() && effective_limit.is_some() && !opts.force {
        if let Ok((_, total_remaining)) = db.get_unpack_counts() {
            println!(
                "Checking {} of {} remaining pack candidate(s) (concurrency={}, maxMinutes={})...",
                candidates.len(),
                total_remaining,
                concurrency,
                max_minutes_label
            );
        } else {
            println!(
                "Checking {} pack candidate(s) (concurrency={}, maxMinutes={})...",
                candidates.len(),
                concurrency,
                max_minutes_label
            );
        }
    } else {
        println!(
            "Checking {} pack candidate(s) (concurrency={}, maxMinutes={})...",
            candidates.len(),
            concurrency,
            max_minutes_label
        );
    }

    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(concurrency)
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .build()
        .map_err(|e| e.to_string())?;

    let candidates = Arc::new(candidates);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let checked = Arc::new(AtomicUsize::new(0));
    let unpacked_packs = Arc::new(AtomicUsize::new(0));
    let added_issues = Arc::new(AtomicUsize::new(0));
    let stopped_early = Arc::new(AtomicBool::new(false));
    let single_id = opts.id.is_some();

    enum UnpackEvent {
        Checked(String, i64),
        Unpacked {
            identifier: String,
            sub_count: i64,
            parsed_sub_issues: Vec<archive_core::types::ParsedIssue>,
        },
    }

    // Bound channel capacity so HTTP workers apply backpressure if SQLite writes lag.
    let (tx, mut rx) = mpsc::channel::<UnpackEvent>(64);

    let mut handles = Vec::with_capacity(concurrency);
    for _ in 0..concurrency {
        let client = client.clone();
        let candidates = Arc::clone(&candidates);
        let next_idx = Arc::clone(&next_idx);
        let checked = Arc::clone(&checked);
        let unpacked_packs = Arc::clone(&unpacked_packs);
        let added_issues = Arc::clone(&added_issues);
        let stopped_early = Arc::clone(&stopped_early);
        let tx = tx.clone();

        handles.push(tokio::spawn(async move {
            loop {
                if let Some(dl) = deadline {
                    if Instant::now() >= dl {
                        stopped_early.store(true, Ordering::Relaxed);
                        break;
                    }
                }

                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= candidates.len() {
                    break;
                }
                let candidate = &candidates[idx];

                let url = format!(
                    "https://archive.org/metadata/{}/files",
                    urlencoding::encode(&candidate.identifier)
                );

                let res = match fetch_with_retry(
                    &client,
                    &url,
                    |c, u| {
                        c.get(u)
                            .header("User-Agent", USER_AGENT)
                            .header("Accept", "application/json")
                    },
                    RetryOptions {
                        timeout_ms: Some(20_000),
                        ..Default::default()
                    },
                )
                .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("[unpack] {} failed: {e}", candidate.identifier);
                        continue;
                    }
                };

                if res.status() == reqwest::StatusCode::NOT_FOUND
                    || res.status() == reqwest::StatusCode::GONE
                {
                    eprintln!(
                        "[unpack] {}: HTTP {} (marking permanently unavailable)",
                        candidate.identifier,
                        res.status()
                    );
                    checked.fetch_add(1, Ordering::Relaxed);
                    let _ = tx
                        .send(UnpackEvent::Checked(candidate.identifier.clone(), -1))
                        .await;
                    continue;
                }
                if !res.status().is_success() {
                    eprintln!("[unpack] {}: HTTP {}", candidate.identifier, res.status());
                    continue;
                }

                let json: IAFilesResponse = match res.json().await {
                    Ok(j) => j,
                    Err(e) => {
                        eprintln!("[unpack] {} JSON parse failed: {e}", candidate.identifier);
                        continue;
                    }
                };

                let sub_books = extract_sub_books_from_files(&json.result.unwrap_or_default());
                let cur_checked = checked.fetch_add(1, Ordering::Relaxed) + 1;

                if sub_books.len() < 2 {
                    let _ = tx
                        .send(UnpackEvent::Checked(
                            candidate.identifier.clone(),
                            sub_books.len() as i64,
                        ))
                        .await;
                } else {
                    let collections: Vec<String> =
                        serde_json::from_str::<Vec<String>>(&candidate.collections_json)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|c| c != "magazine_packs")
                            .collect();

                    let per_issue_dl =
                        (candidate.downloads as f64 / sub_books.len() as f64).round() as i64;
                    let per_issue_dl = per_issue_dl.max(1);
                    let parent_date = candidate
                        .raw_date
                        .clone()
                        .map(serde_json::Value::String);
                    let parent_subject = candidate.tags.as_deref().map(|t| {
                        serde_json::Value::String(
                            t.split(',').map(str::trim).collect::<Vec<_>>().join("; "),
                        )
                    });
                    let parent_desc = candidate
                        .description
                        .clone()
                        .map(serde_json::Value::String);

                    let parsed_sub_issues: Vec<_> = sub_books
                        .iter()
                        .map(|sb| {
                            let raw = RawIAItem {
                                identifier: format!("{}/{}", candidate.identifier, sb.sub_prefix),
                                title: Some(serde_json::Value::String(sb.title.clone())),
                                date: parent_date.clone(),
                                collection: Some(serde_json::json!(collections)),
                                downloads: Some(serde_json::Value::Number(per_issue_dl.into())),
                                access_restricted_item: Some(serde_json::Value::String(
                                    if candidate.access_restricted == 1 {
                                        "true".to_string()
                                    } else {
                                        "false".to_string()
                                    },
                                )),
                                subject: parent_subject.clone(),
                                description: parent_desc.clone(),
                                ..Default::default()
                            };
                            let mut parsed = parse_ia_item(&raw);
                            if parsed.raw_date.is_none() {
                                parsed.raw_date = candidate.raw_date.clone();
                            }
                            if parsed.description.is_none() {
                                parsed.description = candidate.description.clone();
                            }
                            parsed
                        })
                        .collect();

                    let _ = tx
                        .send(UnpackEvent::Unpacked {
                            identifier: candidate.identifier.clone(),
                            sub_count: sub_books.len() as i64,
                            parsed_sub_issues,
                        })
                        .await;
                }

                if cur_checked.is_multiple_of(200) {
                    let elapsed_min = started_at.elapsed().as_secs_f64() / 60.0;
                    println!(
                        "[unpack] progress: {}/{} checked, {} packs unpacked (+{} issues), elapsed {:.1}m",
                        cur_checked,
                        candidates.len(),
                        unpacked_packs.load(Ordering::Relaxed),
                        added_issues.load(Ordering::Relaxed),
                        elapsed_min
                    );
                }
            }
        }));
    }
    drop(tx);

    let mut pending_checked: Vec<(String, i64)> = Vec::new();
    let mut processed_since_checkpoint: usize = 0;
    while let Some(ev) = rx.recv().await {
        match ev {
            UnpackEvent::Checked(id, count) => {
                pending_checked.push((id, count));
                if pending_checked.len() >= 50 {
                    db.mark_packs_checked_batch(&pending_checked)
                        .map_err(|e| e.to_string())?;
                    pending_checked.clear();
                }
            }
            UnpackEvent::Unpacked {
                identifier,
                sub_count,
                parsed_sub_issues,
            } => match db.apply_unpacked_pack(&identifier, sub_count, &parsed_sub_issues) {
                Ok(issue_len) => {
                    let cur_unpacked = unpacked_packs.fetch_add(1, Ordering::Relaxed) + 1;
                    added_issues.fetch_add(issue_len, Ordering::Relaxed);
                    if cur_unpacked.is_multiple_of(25) || single_id {
                        println!("[unpack] {}: unpacked {} issues", identifier, issue_len);
                    }
                }
                Err(e) => {
                    eprintln!(
                            "[unpack] failed atomic unpack for {identifier}: {e}; parent pack preserved"
                        );
                }
            },
        }
        processed_since_checkpoint += 1;
        if processed_since_checkpoint >= 200 {
            let _ = db.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
            processed_since_checkpoint = 0;
        }
    }

    for h in handles {
        let _ = h.await;
    }

    if !pending_checked.is_empty() {
        db.mark_packs_checked_batch(&pending_checked)
            .map_err(|e| e.to_string())?;
    }
    let final_unpacked = unpacked_packs.load(Ordering::Relaxed);
    if final_unpacked > 0 {
        db.refresh_all_series_stats().map_err(|e| e.to_string())?;
    }

    let summary = UnpackSummary {
        checked: checked.load(Ordering::Relaxed),
        unpacked_packs: final_unpacked,
        added_issues: added_issues.load(Ordering::Relaxed),
        stopped_early: stopped_early.load(Ordering::Relaxed),
    };
    println!(
        "{{ checked: {}, unpackedPacks: {}, addedIssues: {}, stoppedEarly: {} }}",
        summary.checked, summary.unpacked_packs, summary.added_issues, summary.stopped_early
    );
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_deduplicated_sub_books_and_cleans_titles() {
        let files = vec![
            IAFileEntry {
                name: Some("OMNI197908_meta.xml".into()),
                format: Some("Metadata".into()),
            },
            IAFileEntry {
                name: Some("Best_of_OMNI_1_1980_jp2.zip".into()),
                format: Some("Single Page Processed JP2 ZIP".into()),
            },
            IAFileEntry {
                name: Some("Best_of_OMNI_1_1980.pdf".into()),
                format: Some("Text PDF".into()),
            },
            IAFileEntry {
                name: Some("OMNI_1979_08_jp2.zip".into()),
                format: Some("Single Page Processed JP2 ZIP".into()),
            },
            IAFileEntry {
                name: Some("OMNI_1979_08_jp2.zip".into()),
                format: Some("Single Page Processed JP2 ZIP".into()),
            },
            IAFileEntry {
                name: Some("1980/OMNI_Jan_jp2.zip".into()),
                format: None,
            },
        ];

        let extracted = extract_sub_books_from_files(&files);
        assert_eq!(
            extracted,
            vec![
                ExtractedSubBook {
                    sub_prefix: "Best_of_OMNI_1_1980".into(),
                    title: "Best of OMNI 1 1980".into(),
                },
                ExtractedSubBook {
                    sub_prefix: "OMNI_1979_08".into(),
                    title: "OMNI 1979 08".into(),
                },
                ExtractedSubBook {
                    sub_prefix: "1980/OMNI_Jan".into(),
                    title: "OMNI Jan 1980".into(),
                },
            ]
        );
    }

    #[test]
    fn unpacked_sub_books_parse_into_proper_series_and_dates() {
        let parsed = parse_ia_item(&RawIAItem {
            identifier: "OMNI197908/OMNI_1979_08".into(),
            title: Some(json!("OMNI 1979 08")),
            collection: Some(json!([])),
            downloads: Some(json!(100)),
            ..Default::default()
        });

        assert_eq!(parsed.series_slug, "omni");
        assert_eq!(parsed.series_name, "OMNI");
        assert_eq!(parsed.pub_year, Some(1979));
        assert_eq!(parsed.pub_month, Some(8));
    }

    #[test]
    fn apply_unpacked_pack_is_atomic_and_replaces_parent() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_atomic_unpack_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = archive_core::paths::AppPaths::from_data_dir(base_dir.clone());
        let mut db = CatalogDb::open(paths).unwrap();

        let parent = parse_ia_item(&RawIAItem {
            identifier: "omni-pack".into(),
            title: Some(json!("OMNI Pack")),
            collection: Some(json!(["magazine_packs"])),
            downloads: Some(json!(200)),
            ..Default::default()
        });
        db.upsert_issues(&[parent]).unwrap();

        let sub1 = parse_ia_item(&RawIAItem {
            identifier: "omni-pack/sub_1".into(),
            title: Some(json!("OMNI 1979 08")),
            ..Default::default()
        });
        let sub2 = parse_ia_item(&RawIAItem {
            identifier: "omni-pack/sub_2".into(),
            title: Some(json!("OMNI 1979 09")),
            ..Default::default()
        });
        db.apply_unpacked_pack("omni-pack", 2, &[sub1, sub2])
            .unwrap();

        let parent_exists: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM issues WHERE identifier = 'omni-pack'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(parent_exists, 0);

        let sub_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM issues WHERE identifier LIKE 'omni-pack/%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sub_count, 2);

        let checked_subfile: i64 = db
            .conn
            .query_row(
                "SELECT subfile_count FROM unpacked_packs WHERE identifier = 'omni-pack'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(checked_subfile, 2);

        drop(db);
        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
