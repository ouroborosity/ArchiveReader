use archive_core::types::{IssueRow, SeriesRow, WikiFacts};
use chrono::{Datelike, NaiveDate};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

const MONTH_ABBR: [&str; 13] = [
    "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectiveCadence {
    Daily,
    Weekly,
    Biweekly,
    Monthly,
    Bimonthly,
    Quarterly,
    Annual,
    Sequential,
}

impl EffectiveCadence {
    fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "biweekly" => Some(Self::Biweekly),
            "monthly" => Some(Self::Monthly),
            "bimonthly" => Some(Self::Bimonthly),
            "quarterly" => Some(Self::Quarterly),
            "annual" => Some(Self::Annual),
            "sequential" => Some(Self::Sequential),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum CalendarSlot {
    #[serde(rename = "available", rename_all = "camelCase")]
    Available {
        slot_index: usize,
        month: i64,
        month_end: Option<i64>,
        label: String,
        primary: IssueRow,
        scans: Vec<IssueRow>,
    },
    #[serde(rename = "covered", rename_all = "camelCase")]
    Covered {
        slot_index: usize,
        month: i64,
        label: String,
        covered_by_month: i64,
    },
    #[serde(rename = "missing", rename_all = "camelCase")]
    Missing {
        slot_index: usize,
        month: i64,
        year: i64,
        label: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct StackedIssue {
    pub primary: IssueRow,
    pub scans: Vec<IssueRow>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum DailyDayCell {
    #[serde(rename = "available")]
    Available {
        day: u32,
        primary: IssueRow,
        scans: Vec<IssueRow>,
    },
    #[serde(rename = "missing")]
    Missing { day: u32 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyMonthGrid {
    pub month: u32,
    pub label: String,
    pub days_in_month: u32,
    pub available_count: usize,
    pub days: Vec<DailyDayCell>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum TimelineYearSection {
    #[serde(rename = "year", rename_all = "camelCase")]
    Year {
        year: i64,
        available_count: usize,
        expected_count: usize,
        slots: Vec<CalendarSlot>,
        #[serde(skip_serializing_if = "Option::is_none")]
        daily_months: Option<Vec<DailyMonthGrid>>,
        specials: Vec<IssueRow>,
        undated_in_year: Vec<StackedIssue>,
    },
    #[serde(rename = "missing_year")]
    MissingYear { year: i64 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum SequentialSlot {
    #[serde(rename = "available", rename_all = "camelCase")]
    Available {
        issue_number: i64,
        primary: IssueRow,
        scans: Vec<IssueRow>,
    },
    #[serde(rename = "missing_issue", rename_all = "camelCase")]
    MissingIssue { issue_number: i64 },
    #[serde(rename = "missing_range", rename_all = "camelCase")]
    MissingRange { from: i64, to: i64, count: i64 },
}

#[derive(Debug, Clone, Serialize)]
pub struct CoveragePoint {
    pub year: i64,
    pub available: usize,
    pub expected: usize,
    pub ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesTimeline {
    pub effective_mode: String,
    pub effective_cadence: EffectiveCadence,
    pub total_issues: usize,
    pub visible_issues: usize,
    pub restricted_count: usize,
    pub years: Vec<TimelineYearSection>,
    pub sequential_slots: Vec<SequentialSlot>,
    pub coverage: Vec<CoveragePoint>,
    pub unmatched: Vec<IssueRow>,
}

fn detect_cadence(series: &SeriesRow, issues: &[IssueRow]) -> EffectiveCadence {
    if series.cadence != "auto" {
        if let Some(c) = EffectiveCadence::from_str_opt(&series.cadence) {
            return c;
        }
    }

    if let Some(ref json) = series.wiki_facts_json {
        if let Ok(facts) = serde_json::from_str::<WikiFacts>(json) {
            let freq = facts.frequency.unwrap_or_default().to_lowercase();
            if freq.contains("daily") {
                return EffectiveCadence::Daily;
            }
            if freq.contains("biweekly") || freq.contains("fortnightly") {
                return EffectiveCadence::Biweekly;
            }
            if freq.contains("weekly") {
                return EffectiveCadence::Weekly;
            }
            if freq.contains("bimonthly") || freq.contains("bi-monthly") {
                return EffectiveCadence::Bimonthly;
            }
            if freq.contains("quarterly") {
                return EffectiveCadence::Quarterly;
            }
            if freq.contains("annual") || freq.contains("yearly") {
                return EffectiveCadence::Annual;
            }
            if freq.contains("monthly") {
                return EffectiveCadence::Monthly;
            }
        }
    }

    let dated_issues: Vec<&IssueRow> = issues
        .iter()
        .filter(|i| i.pub_year.is_some() && i.pub_month.is_some() && i.is_special == 0)
        .collect();
    let year_only_issues: Vec<&IssueRow> = issues
        .iter()
        .filter(|i| i.pub_year.is_some() && i.is_special == 0)
        .collect();
    let numbered_count = issues
        .iter()
        .filter(|i| i.issue_number.is_some() && i.is_special == 0)
        .count();

    if dated_issues.is_empty() && year_only_issues.is_empty() && numbered_count > 0 {
        return EffectiveCadence::Sequential;
    }

    if dated_issues.len() >= 4 {
        let mut days_by_ym: HashMap<(i64, i64), HashSet<i64>> = HashMap::new();
        let mut months_by_year: HashMap<i64, HashSet<i64>> = HashMap::new();
        let mut issues_by_year: HashMap<i64, usize> = HashMap::new();
        let mut combined_count = 0usize;

        for issue in &dated_issues {
            let (Some(y), Some(m)) = (issue.pub_year, issue.pub_month) else {
                continue;
            };
            *issues_by_year.entry(y).or_insert(0) += 1;
            months_by_year.entry(y).or_default().insert(m);
            if let Some(d) = issue.pub_day {
                days_by_ym.entry((y, m)).or_default().insert(d);
            }
            if let Some(end) = issue.pub_month_end {
                if end > m {
                    combined_count += 1;
                }
            }
        }

        if !days_by_ym.is_empty() {
            let mut day_counts: Vec<usize> = days_by_ym.values().map(|s| s.len()).collect();
            day_counts.sort_unstable();
            let max_days = *day_counts.last().unwrap();
            let median_days = day_counts[day_counts.len() / 2];
            if max_days >= 12 || median_days >= 10 {
                return EffectiveCadence::Daily;
            }
            if max_days >= 4 || median_days >= 3 {
                return EffectiveCadence::Weekly;
            }
            let total_in_years: usize = issues_by_year.values().sum();
            let avg_per_year = total_in_years as f64 / issues_by_year.len().max(1) as f64;
            if max_days >= 2 && avg_per_year >= 16.0 {
                return EffectiveCadence::Biweekly;
            }
        }

        if !months_by_year.is_empty() {
            let max_months_in_year = months_by_year.values().map(|s| s.len()).max().unwrap_or(0);
            if (combined_count as f64) > (dated_issues.len() as f64) * 0.4
                && max_months_in_year <= 6
            {
                return EffectiveCadence::Bimonthly;
            }
            if max_months_in_year <= 4 && dated_issues.len() >= 6 {
                return EffectiveCadence::Quarterly;
            }
        }
    }

    if dated_issues.is_empty() && year_only_issues.len() >= 3 {
        let mut by_year: HashMap<i64, usize> = HashMap::new();
        for iss in &year_only_issues {
            if let Some(y) = iss.pub_year {
                *by_year.entry(y).or_insert(0) += 1;
            }
        }
        let max_per_year = by_year.values().copied().max().unwrap_or(0);
        if by_year.len() >= 3 && max_per_year == 1 {
            return EffectiveCadence::Annual;
        }
    }

    if dated_issues.is_empty() && numbered_count > 0 {
        return EffectiveCadence::Sequential;
    }

    EffectiveCadence::Monthly
}

fn detect_mode(
    series: &SeriesRow,
    effective_cadence: EffectiveCadence,
    issues: &[IssueRow],
) -> &'static str {
    if series.timeline_mode == "calendar" {
        return "calendar";
    }
    if series.timeline_mode == "sequential" {
        return "sequential";
    }
    if effective_cadence == EffectiveCadence::Sequential {
        return "sequential";
    }
    let dated_count = issues
        .iter()
        .filter(|i| {
            i.pub_year.is_some()
                && (i.pub_month.is_some() || effective_cadence == EffectiveCadence::Annual)
        })
        .count();
    let numbered_count = issues.iter().filter(|i| i.issue_number.is_some()).count();
    if dated_count == 0 && numbered_count > 0 {
        return "sequential";
    }
    "calendar"
}

fn pick_primary_and_scans(mut group: Vec<IssueRow>) -> (IssueRow, Vec<IssueRow>) {
    group.sort_by(|a, b| {
        a.access_restricted
            .cmp(&b.access_restricted)
            .then_with(|| b.downloads.cmp(&a.downloads))
    });
    let primary = group[0].clone();
    (primary, group)
}

fn stack_undated_issues(raw_undated: Vec<IssueRow>) -> Vec<StackedIssue> {
    let mut groups: HashMap<(Option<i64>, Option<i64>), Vec<IssueRow>> = HashMap::new();
    let mut group_order: Vec<(Option<i64>, Option<i64>)> = Vec::new();
    let mut result: Vec<StackedIssue> = Vec::new();

    for iss in raw_undated {
        if iss.volume.is_some() || iss.issue_number.is_some() {
            let key = (iss.volume, iss.issue_number);
            if !groups.contains_key(&key) {
                group_order.push(key);
            }
            groups.entry(key).or_default().push(iss);
        } else {
            let scans = vec![iss.clone()];
            result.push(StackedIssue {
                primary: iss,
                scans,
            });
        }
    }

    for key in group_order {
        if let Some(g) = groups.remove(&key) {
            let (primary, scans) = pick_primary_and_scans(g);
            result.push(StackedIssue { primary, scans });
        }
    }

    result
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn get_day_of_year(year: i64, month: u32, day: u32) -> u32 {
    let clamped_day = day.clamp(1, days_in_month(year, month));
    NaiveDate::from_ymd_opt(year as i32, month, clamped_day)
        .map(|d| d.ordinal())
        .unwrap_or(1)
}

pub fn build_series_timeline(
    series: &SeriesRow,
    all_issues: &[IssueRow],
    hide_restricted: bool,
) -> SeriesTimeline {
    let restricted_count = all_issues
        .iter()
        .filter(|i| i.access_restricted == 1)
        .count();
    let visible: Vec<IssueRow> = if hide_restricted {
        all_issues
            .iter()
            .filter(|i| i.access_restricted == 0)
            .cloned()
            .collect()
    } else {
        all_issues.to_vec()
    };

    let effective_cadence = detect_cadence(series, &visible);
    let effective_mode = detect_mode(series, effective_cadence, &visible);

    if effective_mode == "sequential" {
        return build_sequential_timeline(
            &visible,
            all_issues.len(),
            restricted_count,
            effective_cadence,
        );
    }

    build_calendar_timeline(
        &visible,
        all_issues.len(),
        restricted_count,
        effective_cadence,
    )
}

fn build_calendar_timeline(
    issues: &[IssueRow],
    total_issues: usize,
    restricted_count: usize,
    effective_cadence: EffectiveCadence,
) -> SeriesTimeline {
    const MIN_VALID_YEAR: i64 = 1700;
    const MAX_VALID_YEAR: i64 = 2100;
    const MAX_YEAR_SPAN: i64 = 200;

    let mut issues_with_year: Vec<IssueRow> = Vec::new();
    let mut unmatched: Vec<IssueRow> = Vec::new();
    for issue in issues {
        match issue.pub_year {
            Some(y) if (MIN_VALID_YEAR..=MAX_VALID_YEAR).contains(&y) => {
                issues_with_year.push(issue.clone());
            }
            _ => unmatched.push(issue.clone()),
        }
    }

    if issues_with_year.is_empty() {
        return SeriesTimeline {
            effective_mode: "calendar".to_string(),
            effective_cadence,
            total_issues,
            visible_issues: issues.len(),
            restricted_count,
            years: Vec::new(),
            sequential_slots: Vec::new(),
            coverage: Vec::new(),
            unmatched,
        };
    }

    let min_year = issues_with_year
        .iter()
        .filter_map(|i| i.pub_year)
        .min()
        .unwrap();
    let max_year = issues_with_year
        .iter()
        .filter_map(|i| i.pub_year)
        .max()
        .unwrap()
        .min(min_year + MAX_YEAR_SPAN);

    let mut by_year: HashMap<i64, Vec<IssueRow>> = HashMap::new();
    for issue in issues_with_year {
        if let Some(y) = issue.pub_year {
            by_year.entry(y).or_default().push(issue);
        }
    }

    let mut years = Vec::new();
    let mut coverage = Vec::new();

    for year in min_year..=max_year {
        let default_expected: usize = match effective_cadence {
            EffectiveCadence::Daily => {
                if is_leap_year(year) {
                    366
                } else {
                    365
                }
            }
            EffectiveCadence::Weekly => 52,
            EffectiveCadence::Biweekly => 26,
            EffectiveCadence::Bimonthly => 6,
            EffectiveCadence::Quarterly => 4,
            EffectiveCadence::Annual => 1,
            _ => 12,
        };

        let Some(year_issues) = by_year.remove(&year) else {
            years.push(TimelineYearSection::MissingYear { year });
            coverage.push(CoveragePoint {
                year,
                available: 0,
                expected: default_expected,
                ratio: 0.0,
            });
            continue;
        };

        let specials: Vec<IssueRow> = year_issues
            .iter()
            .filter(|i| i.is_special == 1)
            .cloned()
            .collect();

        if effective_cadence == EffectiveCadence::Annual {
            let regular: Vec<IssueRow> = year_issues
                .into_iter()
                .filter(|i| i.is_special == 0)
                .collect();
            let avail = if regular.is_empty() { 0 } else { 1 };
            let slots = if !regular.is_empty() {
                let (primary, scans) = pick_primary_and_scans(regular);
                vec![CalendarSlot::Available {
                    slot_index: 0,
                    month: primary.pub_month.unwrap_or(1),
                    month_end: None,
                    label: year.to_string(),
                    primary,
                    scans,
                }]
            } else {
                vec![CalendarSlot::Missing {
                    slot_index: 0,
                    month: 1,
                    year,
                    label: year.to_string(),
                }]
            };
            years.push(TimelineYearSection::Year {
                year,
                available_count: avail,
                expected_count: 1,
                slots,
                daily_months: None,
                specials,
                undated_in_year: Vec::new(),
            });
            coverage.push(CoveragePoint {
                year,
                available: avail,
                expected: 1,
                ratio: avail as f64,
            });
            continue;
        }

        if effective_cadence == EffectiveCadence::Daily {
            let mut by_month_day: HashMap<(u32, u32), Vec<IssueRow>> = HashMap::new();
            let mut without_day = Vec::new();
            for iss in year_issues.into_iter().filter(|i| i.is_special == 0) {
                match (iss.pub_month, iss.pub_day) {
                    (Some(m), Some(d))
                        if (1..=12).contains(&m)
                            && (1..=days_in_month(year, m as u32) as i64).contains(&d) =>
                    {
                        by_month_day
                            .entry((m as u32, d as u32))
                            .or_default()
                            .push(iss);
                    }
                    _ => without_day.push(iss),
                }
            }

            let mut daily_months = Vec::with_capacity(12);
            let mut available_count = 0;

            for month in 1..=12u32 {
                let dim = days_in_month(year, month);
                let mut days = Vec::with_capacity(dim as usize);
                let mut month_avail = 0;

                for day in 1..=dim {
                    if let Some(group) = by_month_day.remove(&(month, day)) {
                        let (primary, scans) = pick_primary_and_scans(group);
                        days.push(DailyDayCell::Available {
                            day,
                            primary,
                            scans,
                        });
                        month_avail += 1;
                        available_count += 1;
                    } else {
                        days.push(DailyDayCell::Missing { day });
                    }
                }

                daily_months.push(DailyMonthGrid {
                    month,
                    label: format!("{} {}", MONTH_ABBR[month as usize], year),
                    days_in_month: dim,
                    available_count: month_avail,
                    days,
                });
            }

            years.push(TimelineYearSection::Year {
                year,
                available_count,
                expected_count: default_expected,
                slots: Vec::new(),
                daily_months: Some(daily_months),
                specials,
                undated_in_year: stack_undated_issues(without_day),
            });
            coverage.push(CoveragePoint {
                year,
                available: available_count,
                expected: default_expected,
                ratio: (available_count as f64 / default_expected as f64).min(1.0),
            });
            continue;
        }

        if effective_cadence == EffectiveCadence::Weekly
            || effective_cadence == EffectiveCadence::Biweekly
        {
            let total_slots: usize = if effective_cadence == EffectiveCadence::Weekly {
                52
            } else {
                26
            };
            let days_per_slot: u32 = if effective_cadence == EffectiveCadence::Weekly {
                7
            } else {
                14
            };
            let mut undated_raw = Vec::new();
            let mut slot_groups: HashMap<usize, Vec<IssueRow>> = HashMap::new();

            for iss in year_issues.into_iter().filter(|i| i.is_special == 0) {
                if let Some(m) = iss.pub_month.filter(|&m| (1..=12).contains(&m)) {
                    let day = iss.pub_day.unwrap_or(1).clamp(1, 31) as u32;
                    let doy = get_day_of_year(year, m as u32, day);
                    let slot_idx =
                        ((doy.saturating_sub(1) / days_per_slot) as usize).min(total_slots - 1);
                    slot_groups.entry(slot_idx).or_default().push(iss);
                } else {
                    undated_raw.push(iss);
                }
            }

            let mut slots = Vec::with_capacity(total_slots);
            let mut available_count = 0;
            let jan1_opt = NaiveDate::from_ymd_opt(year as i32, 1, 1);

            for idx in 0..total_slots {
                let Some(jan1) = jan1_opt else {
                    continue;
                };
                let approx = jan1 + chrono::Duration::days((idx as i64) * (days_per_slot as i64));
                let approx_month = approx.month() as i64;
                let approx_day = approx.day();
                let m_abbr = MONTH_ABBR.get(approx_month as usize).copied().unwrap_or("");
                let label = if effective_cadence == EffectiveCadence::Weekly {
                    format!("W{:02} ({} {})", idx + 1, m_abbr, approx_day)
                } else {
                    format!("{} {}", m_abbr, approx_day)
                };

                if let Some(group) = slot_groups.remove(&idx) {
                    let (primary, scans) = pick_primary_and_scans(group);
                    available_count += 1;
                    let exact_label = match (primary.pub_month, primary.pub_day) {
                        (Some(pm), Some(pd)) if (1..=12).contains(&pm) => {
                            format!("{} {}, {}", MONTH_ABBR[pm as usize], pd, year)
                        }
                        _ => label,
                    };
                    slots.push(CalendarSlot::Available {
                        slot_index: idx,
                        month: primary.pub_month.unwrap_or(approx_month),
                        month_end: None,
                        label: exact_label,
                        primary,
                        scans,
                    });
                } else {
                    slots.push(CalendarSlot::Missing {
                        slot_index: idx,
                        month: approx_month,
                        year,
                        label,
                    });
                }
            }

            years.push(TimelineYearSection::Year {
                year,
                available_count,
                expected_count: total_slots,
                slots,
                daily_months: None,
                specials,
                undated_in_year: stack_undated_issues(undated_raw),
            });
            coverage.push(CoveragePoint {
                year,
                available: available_count,
                expected: total_slots,
                ratio: (available_count as f64 / total_slots as f64).min(1.0),
            });
            continue;
        }

        // Monthly (12), Bimonthly (6), Quarterly (4)
        let step: i64 = match effective_cadence {
            EffectiveCadence::Bimonthly => 2,
            EffectiveCadence::Quarterly => 3,
            _ => 1,
        };
        let expected_per_year = (12 / step) as usize;

        let mut undated_raw = Vec::new();
        let mut slot_groups: HashMap<i64, Vec<IssueRow>> = HashMap::new();

        for iss in year_issues.into_iter().filter(|i| i.is_special == 0) {
            if let Some(m) = iss.pub_month.filter(|&m| (1..=12).contains(&m)) {
                let slot_month = if step == 1 {
                    m
                } else {
                    ((m - 1) / step) * step + 1
                };
                slot_groups.entry(slot_month).or_default().push(iss);
            } else {
                undated_raw.push(iss);
            }
        }

        let mut slots = Vec::with_capacity(expected_per_year);
        let mut covered_by: HashMap<i64, i64> = HashMap::new();
        let mut available_slots_count = 0;

        for slot_index in 0..expected_per_year {
            let month = (slot_index as i64) * step + 1;
            let end_month = if step > 1 {
                Some(month + step - 1)
            } else {
                None
            };
            let base_label = if step == 1 {
                format!("{} {}", MONTH_ABBR[month as usize], year)
            } else if step == 2 {
                format!(
                    "{}/{} {}",
                    MONTH_ABBR[month as usize],
                    MONTH_ABBR[(month + 1) as usize],
                    year
                )
            } else {
                format!("Q{} {}", slot_index + 1, year)
            };

            if let Some(group) = slot_groups.remove(&month) {
                let (primary, scans) = pick_primary_and_scans(group);
                available_slots_count += 1;

                if step == 1 {
                    if let Some(pme) = primary.pub_month_end {
                        if pme > month {
                            for cm in (month + 1)..=pme.min(12) {
                                covered_by.insert(cm, month);
                            }
                        }
                    }
                }

                let start_month = primary
                    .pub_month
                    .filter(|&m| (1..=12).contains(&m))
                    .unwrap_or(month);
                let issue_label = match primary.pub_month_end {
                    Some(pme) if pme > start_month && (1..=12).contains(&pme) => {
                        format!(
                            "{}/{} {}",
                            MONTH_ABBR[start_month as usize], MONTH_ABBR[pme as usize], year
                        )
                    }
                    _ => base_label,
                };

                slots.push(CalendarSlot::Available {
                    slot_index,
                    month,
                    month_end: primary.pub_month_end.or(end_month),
                    label: issue_label,
                    primary,
                    scans,
                });
            } else if let Some(&cov_month) = covered_by.get(&month) {
                available_slots_count += 1;
                slots.push(CalendarSlot::Covered {
                    slot_index,
                    month,
                    label: base_label,
                    covered_by_month: cov_month,
                });
            } else {
                slots.push(CalendarSlot::Missing {
                    slot_index,
                    month,
                    year,
                    label: base_label,
                });
            }
        }

        years.push(TimelineYearSection::Year {
            year,
            available_count: available_slots_count,
            expected_count: expected_per_year,
            slots,
            daily_months: None,
            specials,
            undated_in_year: stack_undated_issues(undated_raw),
        });
        coverage.push(CoveragePoint {
            year,
            available: available_slots_count,
            expected: expected_per_year,
            ratio: (available_slots_count as f64 / expected_per_year as f64).min(1.0),
        });
    }

    SeriesTimeline {
        effective_mode: "calendar".to_string(),
        effective_cadence,
        total_issues,
        visible_issues: issues.len(),
        restricted_count,
        years,
        sequential_slots: Vec::new(),
        coverage,
        unmatched,
    }
}

fn build_sequential_timeline(
    issues: &[IssueRow],
    total_issues: usize,
    restricted_count: usize,
    effective_cadence: EffectiveCadence,
) -> SeriesTimeline {
    let numbered: Vec<IssueRow> = issues
        .iter()
        .filter(|i| i.issue_number.is_some_and(|n| n > 0 && n <= 5000))
        .cloned()
        .collect();
    let unmatched: Vec<IssueRow> = issues
        .iter()
        .filter(|i| !i.issue_number.is_some_and(|n| n > 0 && n <= 5000))
        .cloned()
        .collect();

    if numbered.is_empty() {
        return SeriesTimeline {
            effective_mode: "sequential".to_string(),
            effective_cadence: EffectiveCadence::Sequential,
            total_issues,
            visible_issues: issues.len(),
            restricted_count,
            years: Vec::new(),
            sequential_slots: Vec::new(),
            coverage: Vec::new(),
            unmatched,
        };
    }

    let mut by_number: HashMap<i64, Vec<IssueRow>> = HashMap::new();
    for iss in numbered {
        if let Some(n) = iss.issue_number {
            by_number.entry(n).or_default().push(iss);
        }
    }

    let min_num = *by_number.keys().min().unwrap();
    let max_num = *by_number.keys().max().unwrap();

    let mut sequential_slots = Vec::new();
    let mut n = min_num;
    while n <= max_num {
        if let Some(group) = by_number.remove(&n) {
            let (primary, scans) = pick_primary_and_scans(group);
            sequential_slots.push(SequentialSlot::Available {
                issue_number: n,
                primary,
                scans,
            });
            n += 1;
        } else {
            let start = n;
            while n <= max_num && !by_number.contains_key(&n) {
                n += 1;
            }
            let end = n - 1;
            let count = end - start + 1;
            if count <= 3 {
                for m in start..=end {
                    sequential_slots.push(SequentialSlot::MissingIssue { issue_number: m });
                }
            } else {
                sequential_slots.push(SequentialSlot::MissingRange {
                    from: start,
                    to: end,
                    count,
                });
            }
        }
    }

    SeriesTimeline {
        effective_mode: "sequential".to_string(),
        effective_cadence,
        total_issues,
        visible_issues: issues.len(),
        restricted_count,
        years: Vec::new(),
        sequential_slots,
        coverage: Vec::new(),
        unmatched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_series(cadence: &str, timeline_mode: &str) -> SeriesRow {
        SeriesRow {
            id: "test-mag".into(),
            name: "Test Magazine".into(),
            sort_name: "test magazine".into(),
            ia_collection: Some("test-mag".into()),
            description: None,
            cover_identifier: None,
            issue_count: 0,
            first_year: None,
            last_year: None,
            cadence: cadence.into(),
            timeline_mode: timeline_mode.into(),
            wiki_title: None,
            wiki_summary: None,
            wiki_url: None,
            wiki_thumbnail: None,
            wiki_wikidata_id: None,
            wiki_facts_json: None,
            wiki_status: "pending".into(),
            wiki_fetched_at: None,
            content_type: None,
            categories: None,
            tags: None,
            country: None,
            language: None,
            publisher: None,
            total_downloads: 0,
            open_issue_count: 0,
            updated_at: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_issue(
        identifier: &str,
        pub_year: Option<i64>,
        pub_month: Option<i64>,
        pub_month_end: Option<i64>,
        pub_day: Option<i64>,
        volume: Option<i64>,
        issue_number: Option<i64>,
        downloads: i64,
    ) -> IssueRow {
        IssueRow {
            identifier: identifier.into(),
            series_id: "test-mag".into(),
            title: "Test Issue".into(),
            raw_date: None,
            pub_year,
            pub_month,
            pub_month_end,
            pub_day,
            volume,
            issue_number,
            issue_number_end: None,
            is_special: 0,
            special_label: None,
            downloads,
            access_restricted: 0,
            collections_json: "[]".into(),
            user_override: 0,
            tags: None,
            description: None,
            created_at: 0,
        }
    }

    #[test]
    fn builds_monthly_grid_with_missing_covered_and_stacking() {
        let series = make_series("monthly", "calendar");
        let issues = vec![
            make_issue(
                "jan-84-low",
                Some(1984),
                Some(1),
                None,
                None,
                None,
                None,
                50,
            ),
            make_issue(
                "jan-84-high",
                Some(1984),
                Some(1),
                None,
                None,
                None,
                None,
                500,
            ),
            make_issue(
                "jul-aug-84",
                Some(1984),
                Some(7),
                Some(8),
                None,
                None,
                None,
                100,
            ),
            make_issue("mar-86", Some(1986), Some(3), None, None, None, None, 200),
            make_issue("undated", None, None, None, None, None, None, 10),
        ];

        let tl = build_series_timeline(&series, &issues, false);
        assert_eq!(tl.effective_mode, "calendar");
        assert_eq!(tl.years.len(), 3);
        assert_eq!(tl.unmatched.len(), 1);

        match &tl.years[0] {
            TimelineYearSection::Year {
                slots,
                available_count,
                ..
            } => {
                assert_eq!(slots.len(), 12);
                match &slots[0] {
                    CalendarSlot::Available { primary, scans, .. } => {
                        assert_eq!(primary.identifier, "jan-84-high");
                        assert_eq!(scans.len(), 2);
                    }
                    _ => panic!("expected slot 0 available"),
                }
                assert!(matches!(slots[1], CalendarSlot::Missing { .. }));
                assert!(matches!(slots[6], CalendarSlot::Available { .. }));
                assert!(matches!(slots[7], CalendarSlot::Covered { .. }));
                assert_eq!(*available_count, 3);
            }
            _ => panic!("expected 1984 year section"),
        }

        assert!(matches!(
            tl.years[1],
            TimelineYearSection::MissingYear { year: 1985 }
        ));
    }

    #[test]
    fn builds_sequential_timeline_and_collapses_runs_over_3() {
        let series = make_series("sequential", "sequential");
        let issues = vec![
            make_issue("iss-1", None, None, None, None, None, Some(1), 10),
            make_issue("iss-3", None, None, None, None, None, Some(3), 10),
            make_issue("iss-10", None, None, None, None, None, Some(10), 10),
        ];

        let tl = build_series_timeline(&series, &issues, false);
        assert_eq!(tl.effective_mode, "sequential");
        assert_eq!(tl.sequential_slots.len(), 5);
        assert!(matches!(
            tl.sequential_slots[0],
            SequentialSlot::Available { .. }
        ));
        assert!(matches!(
            tl.sequential_slots[1],
            SequentialSlot::MissingIssue { issue_number: 2 }
        ));
        assert!(matches!(
            tl.sequential_slots[2],
            SequentialSlot::Available { .. }
        ));
        assert!(matches!(
            tl.sequential_slots[3],
            SequentialSlot::MissingRange {
                from: 4,
                to: 9,
                count: 6
            }
        ));
        assert!(matches!(
            tl.sequential_slots[4],
            SequentialSlot::Available { .. }
        ));
    }

    #[test]
    fn stacks_duplicate_volume_issue_scans_in_undated_in_year() {
        let series = make_series("monthly", "calendar");
        let issues = vec![
            make_issue(
                "scan-a",
                Some(1963),
                None,
                None,
                None,
                Some(12),
                Some(1),
                10,
            ),
            make_issue(
                "scan-b",
                Some(1963),
                None,
                None,
                None,
                Some(12),
                Some(1),
                200,
            ),
            make_issue(
                "scan-c",
                Some(1963),
                None,
                None,
                None,
                Some(12),
                Some(2),
                50,
            ),
        ];

        let tl = build_series_timeline(&series, &issues, false);
        match &tl.years[0] {
            TimelineYearSection::Year {
                undated_in_year, ..
            } => {
                assert_eq!(undated_in_year.len(), 2);
                assert_eq!(undated_in_year[0].primary.identifier, "scan-b");
                assert_eq!(undated_in_year[0].scans.len(), 2);
            }
            _ => panic!("expected year 1963"),
        }
    }

    #[test]
    fn auto_detects_daily_cadence_and_builds_12_daily_months() {
        let series = make_series("auto", "auto");
        let issues: Vec<IssueRow> = (1..=14)
            .map(|d| {
                make_issue(
                    &format!("daily-{d}"),
                    Some(1905),
                    Some(11),
                    None,
                    Some(d),
                    None,
                    None,
                    10,
                )
            })
            .collect();

        let tl = build_series_timeline(&series, &issues, false);
        assert_eq!(tl.effective_cadence, EffectiveCadence::Daily);
        assert_eq!(tl.effective_mode, "calendar");
        match &tl.years[0] {
            TimelineYearSection::Year { daily_months, .. } => {
                let dm = daily_months.as_ref().unwrap();
                assert_eq!(dm.len(), 12);
                let nov = &dm[10];
                assert_eq!(nov.days_in_month, 30);
                assert_eq!(nov.available_count, 14);
                assert!(matches!(nov.days[0], DailyDayCell::Available { .. }));
                assert!(matches!(nov.days[29], DailyDayCell::Missing { .. }));
            }
            _ => panic!("expected 1905"),
        }
    }

    #[test]
    fn supports_weekly_and_annual_cadences() {
        let weekly = make_series("weekly", "calendar");
        let w_tl = build_series_timeline(
            &weekly,
            &[
                make_issue("w1", Some(1990), Some(1), None, Some(2), None, None, 10),
                make_issue("w2", Some(1990), Some(1), None, Some(9), None, None, 10),
            ],
            false,
        );
        assert_eq!(w_tl.effective_cadence, EffectiveCadence::Weekly);
        match &w_tl.years[0] {
            TimelineYearSection::Year { slots, .. } => {
                assert_eq!(slots.len(), 52);
                assert!(matches!(slots[0], CalendarSlot::Available { .. }));
                assert!(matches!(slots[1], CalendarSlot::Available { .. }));
            }
            _ => panic!("expected 1990"),
        }

        let annual = make_series("auto", "auto");
        let a_tl = build_series_timeline(
            &annual,
            &[
                make_issue("a1", Some(1980), None, None, None, None, None, 10),
                make_issue("a2", Some(1981), None, None, None, None, None, 10),
                make_issue("a3", Some(1982), None, None, None, None, None, 10),
            ],
            false,
        );
        assert_eq!(a_tl.effective_cadence, EffectiveCadence::Annual);
        match &a_tl.years[0] {
            TimelineYearSection::Year { slots, .. } => {
                assert_eq!(slots.len(), 1);
                assert!(matches!(slots[0], CalendarSlot::Available { .. }));
            }
            _ => panic!("expected 1980"),
        }
    }

    #[test]
    fn clamps_extreme_years_and_routes_invalid_daily_dates_to_undated() {
        let s = make_series("daily", "calendar");
        let tl = build_series_timeline(
            &s,
            &[
                make_issue(
                    "bad-year",
                    Some(999_999),
                    Some(1),
                    None,
                    Some(1),
                    None,
                    None,
                    10,
                ),
                make_issue(
                    "feb-30",
                    Some(1990),
                    Some(2),
                    None,
                    Some(30),
                    None,
                    None,
                    10,
                ),
                make_issue("valid", Some(1990), Some(2), None, Some(14), None, None, 10),
            ],
            false,
        );
        assert_eq!(tl.unmatched.len(), 1);
        assert_eq!(tl.unmatched[0].identifier, "bad-year");
        assert_eq!(tl.years.len(), 1);
        match &tl.years[0] {
            TimelineYearSection::Year {
                available_count,
                undated_in_year,
                ..
            } => {
                assert_eq!(*available_count, 1);
                assert_eq!(undated_in_year.len(), 1);
                assert_eq!(undated_in_year[0].primary.identifier, "feb-30");
            }
            _ => panic!("expected 1990"),
        }
    }
}
