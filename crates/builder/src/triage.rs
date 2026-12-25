use crate::catalog_db::CatalogDb;
use crate::classify::{
    classify_series_full_compiled, CategoryScoreBreakdown, CompiledPacksConfig, PackScoreBreakdown,
};
use crate::packs_config::PacksConfig;
use crate::subpacks_config::{parse_series_categories, SeriesMatchRow, SubpacksConfig};
use rusqlite::{params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

const DEFAULT_GOLDEN_TOML: &str = include_str!("../classification_golden.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingSortingReport {
    pub series_id: String,
    #[serde(default)]
    pub series_name: Option<String>,
    #[serde(default)]
    pub reported_from_pack: Option<String>,
    #[serde(default)]
    pub suggested_pack: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregatedReportInfo {
    pub report_count: usize,
    pub reported_from_packs: BTreeMap<String, usize>,
    pub suggested_packs: BTreeMap<String, usize>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountItem {
    pub value: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesTriageDossier {
    pub series_id: String,
    pub series_name: String,
    pub found_in_db: bool,
    pub issue_count: usize,
    pub stored_content_type: Option<String>,
    pub stored_categories: Vec<String>,
    pub stored_subpacks: Vec<String>,
    pub proposed_content_type: Option<String>,
    pub proposed_categories: Vec<String>,
    pub proposed_subpacks: Vec<String>,
    pub pack_breakdowns: Vec<PackScoreBreakdown>,
    pub category_breakdowns: Vec<CategoryScoreBreakdown>,
    pub top_collections: Vec<CountItem>,
    pub top_tags: Vec<CountItem>,
    pub sample_titles: Vec<String>,
    pub sample_descriptions: Vec<String>,
    pub reports: AggregatedReportInfo,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TriageReportOutput {
    pub total_raw_reports: usize,
    pub unique_series: usize,
    pub dossiers: Vec<SeriesTriageDossier>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubpackDelta {
    pub added: usize,
    pub removed: usize,
    pub net: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyDiffEntry {
    pub series_id: String,
    pub series_name: String,
    pub issue_count: usize,
    pub old_content_type: String,
    pub new_content_type: String,
    pub old_categories: Vec<String>,
    pub new_categories: Vec<String>,
    pub added_subpacks: Vec<String>,
    pub removed_subpacks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyDiffOutput {
    pub total_series_checked: usize,
    pub series_with_content_type_changes: usize,
    pub series_with_subpack_changes: usize,
    pub subpack_deltas: BTreeMap<String, SubpackDelta>,
    pub total_matching: usize,
    pub shown: usize,
    pub changes: Vec<ClassifyDiffEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoldenFile {
    #[serde(default)]
    pub cases: Vec<GoldenCase>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GoldenCase {
    pub series_id: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub expected_content_type: Option<String>,
    #[serde(default)]
    pub expected_subpacks: Vec<String>,
    #[serde(default)]
    pub forbidden_subpacks: Vec<String>,
    #[serde(default)]
    pub expected_categories: Vec<String>,
    #[serde(default)]
    pub forbidden_categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoldenCaseResult {
    pub series_id: String,
    pub passed: bool,
    pub skipped_missing: bool,
    pub note: Option<String>,
    pub actual_content_type: Option<String>,
    pub actual_categories: Vec<String>,
    pub actual_subpacks: Vec<String>,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoldenVerifyOutput {
    pub total_cases: usize,
    pub passed: usize,
    pub failed: usize,
    pub missing: usize,
    pub results: Vec<GoldenCaseResult>,
}

pub fn load_reports_from_file(path: &Path) -> Result<Vec<IncomingSortingReport>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read reports file {}: {e}", path.display()))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        return serde_json::from_str::<Vec<IncomingSortingReport>>(trimmed)
            .map_err(|e| format!("Failed to parse JSON array in {}: {e}", path.display()));
    }
    let mut out = Vec::new();
    for (idx, line) in trimmed.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let item = serde_json::from_str::<IncomingSortingReport>(l).map_err(|e| {
            format!(
                "Failed to parse JSONL line {} in {}: {e}",
                idx + 1,
                path.display()
            )
        })?;
        out.push(item);
    }
    Ok(out)
}

struct StoredSeriesMeta {
    content_type: String,
    categories: Vec<String>,
    issue_count: i64,
}

fn load_stored_series_meta(
    db: &CatalogDb,
    series_ids: &[String],
) -> Result<HashMap<String, StoredSeriesMeta>, String> {
    let mut out = HashMap::new();
    for chunk in series_ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, COALESCE(content_type, 'magazines'), categories, issue_count
             FROM series WHERE id IN ({placeholders})"
        );
        let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
        let qparams: Vec<Value> = chunk.iter().cloned().map(Value::from).collect();
        let rows = stmt
            .query_map(params_from_iter(qparams), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, ct, cats_raw, ic) = row.map_err(|e| e.to_string())?;
            out.insert(
                id,
                StoredSeriesMeta {
                    content_type: ct,
                    categories: parse_series_categories(cats_raw.as_deref()),
                    issue_count: ic,
                },
            );
        }
    }
    Ok(out)
}

pub fn triage_reports(
    db: &CatalogDb,
    packs_cfg: &PacksConfig,
    subpacks_cfg: &SubpacksConfig,
    report_file: Option<&Path>,
    explicit_series: &[String],
) -> Result<TriageReportOutput, String> {
    let mut raw_reports: Vec<IncomingSortingReport> = Vec::new();

    if let Some(path) = report_file {
        raw_reports.extend(load_reports_from_file(path)?);
    } else if explicit_series.is_empty() {
        let default_path = db.paths.sorting_reports_jsonl_path();
        if default_path.exists() {
            raw_reports.extend(load_reports_from_file(&default_path)?);
        }
    }

    for sid in explicit_series {
        let trimmed = sid.trim();
        if !trimmed.is_empty() {
            raw_reports.push(IncomingSortingReport {
                series_id: trimmed.to_string(),
                series_name: None,
                reported_from_pack: None,
                suggested_pack: None,
                note: None,
            });
        }
    }

    let total_raw_reports = raw_reports.len();
    let mut grouped: BTreeMap<String, (Option<String>, AggregatedReportInfo)> = BTreeMap::new();
    for rep in raw_reports {
        let entry = grouped.entry(rep.series_id.clone()).or_insert_with(|| {
            (
                rep.series_name.clone(),
                AggregatedReportInfo {
                    report_count: 0,
                    reported_from_packs: BTreeMap::new(),
                    suggested_packs: BTreeMap::new(),
                    notes: Vec::new(),
                },
            )
        });
        if entry.0.is_none() && rep.series_name.is_some() {
            entry.0 = rep.series_name;
        }
        entry.1.report_count += 1;
        if let Some(from_pack) = rep.reported_from_pack.filter(|s| !s.trim().is_empty()) {
            *entry.1.reported_from_packs.entry(from_pack).or_insert(0) += 1;
        }
        if let Some(sugg) = rep.suggested_pack.filter(|s| !s.trim().is_empty()) {
            *entry.1.suggested_packs.entry(sugg).or_insert(0) += 1;
        }
        if let Some(note) = rep
            .note
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            if !entry.1.notes.contains(&note) {
                entry.1.notes.push(note);
            }
        }
    }

    let unique_ids: Vec<String> = grouped.keys().cloned().collect();
    let stored_meta = load_stored_series_meta(db, &unique_ids)?;
    let inputs = db
        .collect_classification_inputs_for_ids(&unique_ids)
        .map_err(|e| e.to_string())?;
    let compiled = CompiledPacksConfig::compile(packs_cfg);

    let mut dossiers = Vec::with_capacity(unique_ids.len());
    for (series_id, (hint_name, agg)) in grouped {
        let Some(input) = inputs.get(&series_id) else {
            dossiers.push(SeriesTriageDossier {
                series_id: series_id.clone(),
                series_name: hint_name.unwrap_or(series_id),
                found_in_db: false,
                issue_count: 0,
                stored_content_type: None,
                stored_categories: Vec::new(),
                stored_subpacks: Vec::new(),
                proposed_content_type: None,
                proposed_categories: Vec::new(),
                proposed_subpacks: Vec::new(),
                pack_breakdowns: Vec::new(),
                category_breakdowns: Vec::new(),
                top_collections: Vec::new(),
                top_tags: Vec::new(),
                sample_titles: Vec::new(),
                sample_descriptions: Vec::new(),
                reports: agg,
            });
            continue;
        };

        let (prop_ct, prop_cats, pack_breakdowns, category_breakdowns) =
            classify_series_full_compiled(input, &compiled);

        let prop_subpacks = subpacks_cfg.matching_subpack_ids(&SeriesMatchRow {
            id: &series_id,
            content_type: &prop_ct,
            issue_count: input.issue_count as i64,
            categories: &prop_cats,
        });

        let (stored_ct, stored_cats, stored_subpacks) = match stored_meta.get(&series_id) {
            Some(meta) => {
                let sps = subpacks_cfg.matching_subpack_ids(&SeriesMatchRow {
                    id: &series_id,
                    content_type: &meta.content_type,
                    issue_count: meta.issue_count,
                    categories: &meta.categories,
                });
                (
                    Some(meta.content_type.clone()),
                    meta.categories.clone(),
                    sps,
                )
            }
            None => (None, Vec::new(), Vec::new()),
        };

        let mut top_cols: Vec<CountItem> = input
            .collections
            .iter()
            .map(|(k, &v)| CountItem {
                value: k.clone(),
                count: v,
            })
            .collect();
        top_cols.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        top_cols.truncate(10);

        let mut top_tags: Vec<CountItem> = input
            .tags
            .iter()
            .map(|(k, &v)| CountItem {
                value: k.clone(),
                count: v,
            })
            .collect();
        top_tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        top_tags.truncate(15);

        let kept_packs: Vec<PackScoreBreakdown> = pack_breakdowns
            .into_iter()
            .filter(|b| b.total != 0.0 || b.pack_id == prop_ct)
            .collect();

        dossiers.push(SeriesTriageDossier {
            series_id,
            series_name: input.series_name.clone(),
            found_in_db: true,
            issue_count: input.issue_count,
            stored_content_type: stored_ct,
            stored_categories: stored_cats,
            stored_subpacks,
            proposed_content_type: Some(prop_ct),
            proposed_categories: prop_cats,
            proposed_subpacks: prop_subpacks,
            pack_breakdowns: kept_packs,
            category_breakdowns,
            top_collections: top_cols,
            top_tags,
            sample_titles: input.sample_titles.iter().take(6).cloned().collect(),
            sample_descriptions: input.sample_descriptions.iter().take(3).cloned().collect(),
            reports: agg,
        });
    }

    dossiers.sort_by(|a, b| {
        b.reports
            .report_count
            .cmp(&a.reports.report_count)
            .then_with(|| b.issue_count.cmp(&a.issue_count))
            .then_with(|| a.series_id.cmp(&b.series_id))
    });

    Ok(TriageReportOutput {
        total_raw_reports,
        unique_series: dossiers.len(),
        dossiers,
    })
}

pub fn classify_diff(
    db: &CatalogDb,
    packs_cfg: &PacksConfig,
    subpacks_cfg: &SubpacksConfig,
    pack_filter: Option<&str>,
    limit: usize,
) -> Result<ClassifyDiffOutput, String> {
    let stored: HashMap<String, (String, Vec<String>)> = {
        let mut stmt = db
            .conn
            .prepare(
                "SELECT id, COALESCE(content_type, 'magazines'), categories
                 FROM series WHERE issue_count > 0",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for row in rows {
            let (id, ct, cats) = row.map_err(|e| e.to_string())?;
            map.insert(id, (ct, parse_series_categories(cats.as_deref())));
        }
        map
    };

    let compiled = CompiledPacksConfig::compile(packs_cfg);
    let inputs = db
        .collect_classification_inputs(None)
        .map_err(|e| e.to_string())?;

    let mut total_series_checked = 0usize;
    let mut series_with_content_type_changes = 0usize;
    let mut series_with_subpack_changes = 0usize;
    let mut deltas: BTreeMap<String, SubpackDelta> = BTreeMap::new();
    let mut changes: Vec<ClassifyDiffEntry> = Vec::new();

    for (series_id, input) in inputs {
        total_series_checked += 1;
        let (old_ct, old_cats) = stored
            .get(&series_id)
            .cloned()
            .unwrap_or_else(|| ("magazines".to_string(), vec!["General".to_string()]));
        let (new_ct, new_cats, _, _) = classify_series_full_compiled(&input, &compiled);

        let old_subpacks: BTreeSet<String> = subpacks_cfg
            .matching_subpack_ids(&SeriesMatchRow {
                id: &series_id,
                content_type: &old_ct,
                issue_count: input.issue_count as i64,
                categories: &old_cats,
            })
            .into_iter()
            .collect();
        let new_subpacks: BTreeSet<String> = subpacks_cfg
            .matching_subpack_ids(&SeriesMatchRow {
                id: &series_id,
                content_type: &new_ct,
                issue_count: input.issue_count as i64,
                categories: &new_cats,
            })
            .into_iter()
            .collect();

        let added: Vec<String> = new_subpacks.difference(&old_subpacks).cloned().collect();
        let removed: Vec<String> = old_subpacks.difference(&new_subpacks).cloned().collect();

        if old_ct != new_ct {
            series_with_content_type_changes += 1;
        }
        if !added.is_empty() || !removed.is_empty() {
            series_with_subpack_changes += 1;
        } else {
            continue;
        }

        for sp in &added {
            let entry = deltas.entry(sp.clone()).or_insert(SubpackDelta {
                added: 0,
                removed: 0,
                net: 0,
            });
            entry.added += 1;
            entry.net += 1;
        }
        for sp in &removed {
            let entry = deltas.entry(sp.clone()).or_insert(SubpackDelta {
                added: 0,
                removed: 0,
                net: 0,
            });
            entry.removed += 1;
            entry.net -= 1;
        }

        if let Some(pf) = pack_filter {
            if !added.iter().any(|s| s == pf) && !removed.iter().any(|s| s == pf) {
                continue;
            }
        }

        changes.push(ClassifyDiffEntry {
            series_id,
            series_name: input.series_name,
            issue_count: input.issue_count,
            old_content_type: old_ct,
            new_content_type: new_ct,
            old_categories: old_cats,
            new_categories: new_cats,
            added_subpacks: added,
            removed_subpacks: removed,
        });
    }

    changes.sort_by(|a, b| {
        b.issue_count
            .cmp(&a.issue_count)
            .then_with(|| a.series_id.cmp(&b.series_id))
    });
    let total_matching = changes.len();
    changes.truncate(limit);

    Ok(ClassifyDiffOutput {
        total_series_checked,
        series_with_content_type_changes,
        series_with_subpack_changes,
        subpack_deltas: deltas,
        total_matching,
        shown: changes.len(),
        changes,
    })
}

pub fn load_golden_file(path: Option<&Path>) -> Result<GoldenFile, String> {
    let raw = match path {
        Some(p) => fs::read_to_string(p)
            .map_err(|e| format!("Failed to read golden file {}: {e}", p.display()))?,
        None => DEFAULT_GOLDEN_TOML.to_string(),
    };
    toml::from_str::<GoldenFile>(&raw).map_err(|e| format!("Failed to parse golden TOML: {e}"))
}

pub fn verify_golden(
    db: &CatalogDb,
    packs_cfg: &PacksConfig,
    subpacks_cfg: &SubpacksConfig,
    golden_path: Option<&Path>,
) -> Result<GoldenVerifyOutput, String> {
    let golden = load_golden_file(golden_path)?;
    let ids: Vec<String> = golden.cases.iter().map(|c| c.series_id.clone()).collect();
    let inputs = db
        .collect_classification_inputs_for_ids(&ids)
        .map_err(|e| e.to_string())?;
    let compiled = CompiledPacksConfig::compile(packs_cfg);

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut missing = 0usize;
    let mut results = Vec::with_capacity(golden.cases.len());

    for case in golden.cases {
        let Some(input) = inputs.get(&case.series_id) else {
            missing += 1;
            results.push(GoldenCaseResult {
                series_id: case.series_id,
                passed: false,
                skipped_missing: true,
                note: case.note,
                actual_content_type: None,
                actual_categories: Vec::new(),
                actual_subpacks: Vec::new(),
                failures: vec!["Series not found in staging database".to_string()],
            });
            continue;
        };

        let (ct, cats, _, _) = classify_series_full_compiled(input, &compiled);
        let actual_subpacks = subpacks_cfg.matching_subpack_ids(&SeriesMatchRow {
            id: &case.series_id,
            content_type: &ct,
            issue_count: input.issue_count as i64,
            categories: &cats,
        });

        let mut failures = Vec::new();
        if let Some(ref exp_ct) = case.expected_content_type {
            if !ct.eq_ignore_ascii_case(exp_ct) {
                failures.push(format!("expected content_type '{exp_ct}', got '{ct}'"));
            }
        }
        for exp_sp in &case.expected_subpacks {
            if !actual_subpacks.iter().any(|s| s == exp_sp) {
                failures.push(format!(
                    "expected subpack '{exp_sp}' missing (actual: {actual_subpacks:?})"
                ));
            }
        }
        for forb_sp in &case.forbidden_subpacks {
            if actual_subpacks.iter().any(|s| s == forb_sp) {
                failures.push(format!(
                    "forbidden subpack '{forb_sp}' matched (actual: {actual_subpacks:?}, categories: {cats:?})"
                ));
            }
        }
        for exp_cat in &case.expected_categories {
            if !cats.iter().any(|c| c.eq_ignore_ascii_case(exp_cat)) {
                failures.push(format!(
                    "expected category '{exp_cat}' missing (actual: {cats:?})"
                ));
            }
        }
        for forb_cat in &case.forbidden_categories {
            if cats.iter().any(|c| c.eq_ignore_ascii_case(forb_cat)) {
                failures.push(format!(
                    "forbidden category '{forb_cat}' matched (actual: {cats:?})"
                ));
            }
        }

        let is_pass = failures.is_empty();
        if is_pass {
            passed += 1;
        } else {
            failed += 1;
        }
        results.push(GoldenCaseResult {
            series_id: case.series_id,
            passed: is_pass,
            skipped_missing: false,
            note: case.note,
            actual_content_type: Some(ct),
            actual_categories: cats,
            actual_subpacks,
            failures,
        });
    }

    Ok(GoldenVerifyOutput {
        total_cases: results.len(),
        passed,
        failed,
        missing,
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use archive_core::paths::AppPaths;
    use rusqlite::params;
    use std::collections::HashSet;

    #[test]
    fn golden_file_parses_and_references_valid_pack_and_subpack_ids() {
        let packs_cfg = PacksConfig::load_default().unwrap();
        let subpacks_cfg = SubpacksConfig::load_default().unwrap();
        let golden = load_golden_file(None).unwrap();

        let valid_packs: HashSet<&str> = packs_cfg.packs.iter().map(|p| p.id.as_str()).collect();
        let valid_subpacks: HashSet<&str> = subpacks_cfg
            .subpacks
            .iter()
            .map(|p| p.id.as_str())
            .collect();

        for case in &golden.cases {
            assert!(!case.series_id.trim().is_empty());
            if let Some(ref ct) = case.expected_content_type {
                assert!(
                    valid_packs.contains(ct.as_str()),
                    "unknown expected_content_type '{ct}' in golden case '{}'",
                    case.series_id
                );
            }
            for sp in &case.expected_subpacks {
                assert!(
                    valid_subpacks.contains(sp.as_str()),
                    "unknown expected_subpack '{sp}' in golden case '{}'",
                    case.series_id
                );
            }
            for sp in &case.forbidden_subpacks {
                assert!(
                    valid_subpacks.contains(sp.as_str()),
                    "unknown forbidden_subpack '{sp}' in golden case '{}'",
                    case.series_id
                );
            }
        }
    }

    #[test]
    fn triage_and_diff_produce_category_hits_and_subpack_deltas() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_triage_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let db = CatalogDb::open(paths.clone()).unwrap();
        let packs_cfg = PacksConfig::load_default().unwrap();
        let subpacks_cfg = SubpacksConfig::load_default().unwrap();

        db.conn
            .execute(
                "INSERT INTO series (id, name, sort_name, content_type, categories, issue_count, updated_at)
                 VALUES ('byte', 'Byte Magazine', 'byte magazine', 'magazines', 'General', 5, 0)",
                [],
            )
            .unwrap();
        for i in 1..=5 {
            db.conn
                .execute(
                    "INSERT INTO issues (identifier, series_id, title, collections_json, tags, description, created_at)
                     VALUES (?, 'byte', ?, '[\"computermagazines\"]', 'computers, hardware', 'Microcomputer programming guide', 0)",
                    params![format!("byte-{i}"), format!("Byte Magazine Issue {i}")],
                )
                .unwrap();
        }

        let triage =
            triage_reports(&db, &packs_cfg, &subpacks_cfg, None, &["byte".to_string()]).unwrap();
        assert_eq!(triage.unique_series, 1);
        let dossier = &triage.dossiers[0];
        assert!(dossier.found_in_db);
        assert_eq!(dossier.proposed_content_type.as_deref(), Some("magazines"));
        assert!(dossier
            .proposed_subpacks
            .contains(&"tech-gaming".to_string()));
        assert!(!dossier.category_breakdowns.is_empty());
        assert!(!dossier.category_breakdowns[0].hits.is_empty());

        let diff = classify_diff(&db, &packs_cfg, &subpacks_cfg, None, 10).unwrap();
        assert_eq!(diff.series_with_subpack_changes, 1);
        assert_eq!(diff.changes[0].series_id, "byte");
        assert!(diff.changes[0]
            .added_subpacks
            .contains(&"tech-gaming".to_string()));
        assert!(diff.changes[0]
            .removed_subpacks
            .contains(&"newsstand".to_string()));

        drop(db);
        let _ = fs::remove_dir_all(&base_dir);
    }
}
