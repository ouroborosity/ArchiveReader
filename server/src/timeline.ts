import type { IssueRow, SeriesRow, WikiFacts } from './types.js';

const MONTH_ABBR = [
  '',
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
];

export type EffectiveCadence =
  | 'daily'
  | 'weekly'
  | 'biweekly'
  | 'monthly'
  | 'bimonthly'
  | 'quarterly'
  | 'annual'
  | 'sequential';

export type CalendarSlot =
  | {
      status: 'available';
      slotIndex: number;
      month: number;
      monthEnd: number | null;
      label: string;
      primary: IssueRow;
      scans: IssueRow[];
    }
  | {
      status: 'covered';
      slotIndex: number;
      month: number;
      label: string;
      coveredByMonth: number;
    }
  | {
      status: 'missing';
      slotIndex: number;
      month: number;
      year: number;
      label: string;
    };

export interface StackedIssue {
  primary: IssueRow;
  scans: IssueRow[];
}

export type DailyDayCell =
  | { day: number; status: 'available'; primary: IssueRow; scans: IssueRow[] }
  | { day: number; status: 'missing' };

export interface DailyMonthGrid {
  month: number;
  label: string;
  daysInMonth: number;
  availableCount: number;
  days: DailyDayCell[];
}

export type TimelineYearSection =
  | {
      type: 'year';
      year: number;
      availableCount: number;
      expectedCount: number;
      slots: CalendarSlot[];
      dailyMonths?: DailyMonthGrid[];
      specials: IssueRow[];
      undatedInYear: StackedIssue[];
    }
  | {
      type: 'missing_year';
      year: number;
    };

export type SequentialSlot =
  | {
      type: 'available';
      issueNumber: number;
      primary: IssueRow;
      scans: IssueRow[];
    }
  | {
      type: 'missing_issue';
      issueNumber: number;
    }
  | {
      type: 'missing_range';
      from: number;
      to: number;
      count: number;
    };

export interface CoveragePoint {
  year: number;
  available: number;
  expected: number;
  ratio: number;
}

export interface SeriesTimeline {
  effectiveMode: 'calendar' | 'sequential';
  effectiveCadence: EffectiveCadence;
  totalIssues: number;
  visibleIssues: number;
  restrictedCount: number;
  years: TimelineYearSection[];
  sequentialSlots: SequentialSlot[];
  coverage: CoveragePoint[];
  unmatched: IssueRow[];
}

function detectCadence(series: SeriesRow, issues: IssueRow[]): EffectiveCadence {
  if (series.cadence !== 'auto') {
    return series.cadence;
  }

  // Check Wikidata frequency hint if available
  if (series.wiki_facts_json) {
    try {
      const facts = JSON.parse(series.wiki_facts_json) as WikiFacts;
      const freq = (facts.frequency ?? '').toLowerCase();
      if (freq.includes('daily')) return 'daily';
      if (freq.includes('biweekly') || freq.includes('fortnightly')) return 'biweekly';
      if (freq.includes('weekly')) return 'weekly';
      if (freq.includes('bimonthly') || freq.includes('bi-monthly')) return 'bimonthly';
      if (freq.includes('quarterly')) return 'quarterly';
      if (freq.includes('annual') || freq.includes('yearly')) return 'annual';
      if (freq.includes('monthly')) return 'monthly';
    } catch {
      // ignore invalid JSON
    }
  }

  const datedIssues = issues.filter((i) => i.pub_year !== null && i.pub_month !== null && !i.is_special);
  const yearOnlyIssues = issues.filter((i) => i.pub_year !== null && !i.is_special);
  const numberedIssues = issues.filter((i) => i.issue_number !== null && !i.is_special);

  if (datedIssues.length === 0 && yearOnlyIssues.length === 0 && numberedIssues.length > 0) {
    return 'sequential';
  }

  // Check distinct days per (year, month) for daily/weekly/biweekly detection
  if (datedIssues.length >= 4) {
    const daysByYearMonth = new Map<string, Set<number>>();
    const monthsByYear = new Map<number, Set<number>>();
    const issuesByYear = new Map<number, number>();
    let combinedCount = 0;

    for (const issue of datedIssues) {
      if (issue.pub_year === null || issue.pub_month === null) continue;
      issuesByYear.set(issue.pub_year, (issuesByYear.get(issue.pub_year) ?? 0) + 1);

      const mSet = monthsByYear.get(issue.pub_year) ?? new Set<number>();
      mSet.add(issue.pub_month);
      monthsByYear.set(issue.pub_year, mSet);

      if (issue.pub_day !== null) {
        const ymKey = `${issue.pub_year}-${issue.pub_month}`;
        const dSet = daysByYearMonth.get(ymKey) ?? new Set<number>();
        dSet.add(issue.pub_day);
        daysByYearMonth.set(ymKey, dSet);
      }

      if (issue.pub_month_end && issue.pub_month_end > issue.pub_month) {
        combinedCount++;
      }
    }

    if (daysByYearMonth.size > 0) {
      const dayCounts = Array.from(daysByYearMonth.values()).map((s) => s.size).sort((a, b) => a - b);
      const maxDays = dayCounts[dayCounts.length - 1];
      const medianDays = dayCounts[Math.floor(dayCounts.length / 2)];
      if (maxDays >= 12 || medianDays >= 10) return 'daily';
      if (maxDays >= 4 || medianDays >= 3) return 'weekly';

      const avgPerYear =
        Array.from(issuesByYear.values()).reduce((a, b) => a + b, 0) / Math.max(1, issuesByYear.size);
      if (maxDays >= 2 && avgPerYear >= 16) return 'biweekly';
    }

    if (monthsByYear.size > 0) {
      const maxMonthsInYear = Math.max(...Array.from(monthsByYear.values()).map((s) => s.size));
      if (combinedCount > datedIssues.length * 0.4 && maxMonthsInYear <= 6) {
        return 'bimonthly';
      }
      if (maxMonthsInYear <= 4 && datedIssues.length >= 6) {
        return 'quarterly';
      }
    }
  }

  // Annual detection: >= 3 distinct years, at most 1 issue per year, and no monthly dates
  if (datedIssues.length === 0 && yearOnlyIssues.length >= 3) {
    const byYear = new Map<number, number>();
    for (const iss of yearOnlyIssues) {
      if (iss.pub_year !== null) {
        byYear.set(iss.pub_year, (byYear.get(iss.pub_year) ?? 0) + 1);
      }
    }
    const maxPerYear = Math.max(...Array.from(byYear.values()));
    if (byYear.size >= 3 && maxPerYear === 1) {
      return 'annual';
    }
  }

  if (datedIssues.length === 0 && numberedIssues.length > 0) {
    return 'sequential';
  }

  return 'monthly';
}

function detectMode(
  series: SeriesRow,
  effectiveCadence: EffectiveCadence,
  issues: IssueRow[]
): 'calendar' | 'sequential' {
  if (series.timeline_mode !== 'auto') {
    return series.timeline_mode;
  }
  if (effectiveCadence === 'sequential') return 'sequential';

  const datedCount = issues.filter((i) => i.pub_year !== null && (i.pub_month !== null || effectiveCadence === 'annual')).length;
  const numberedCount = issues.filter((i) => i.issue_number !== null).length;

  if (datedCount === 0 && numberedCount > 0) {
    return 'sequential';
  }
  return 'calendar';
}

function pickPrimaryAndScans(group: IssueRow[]): { primary: IssueRow; scans: IssueRow[] } {
  const sorted = [...group].sort((a, b) => {
    if (a.access_restricted !== b.access_restricted) {
      return a.access_restricted - b.access_restricted;
    }
    return b.downloads - a.downloads;
  });
  return { primary: sorted[0], scans: sorted };
}

function stackUndatedIssues(rawUndated: IssueRow[]): StackedIssue[] {
  const groups = new Map<string, IssueRow[]>();
  const result: StackedIssue[] = [];
  for (const iss of rawUndated) {
    if (iss.volume !== null || iss.issue_number !== null) {
      const key = `${iss.volume ?? 'x'}-${iss.issue_number ?? 'x'}`;
      const arr = groups.get(key) ?? [];
      arr.push(iss);
      groups.set(key, arr);
    } else {
      result.push({ primary: iss, scans: [iss] });
    }
  }
  for (const group of groups.values()) {
    result.push(pickPrimaryAndScans(group));
  }
  return result;
}

function getDayOfYear(year: number, month: number, day: number): number {
  const start = Date.UTC(year, 0, 1);
  const target = Date.UTC(year, month - 1, day);
  return Math.floor((target - start) / 86_400_000) + 1;
}

function isLeapYear(year: number): boolean {
  return (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
}

export function buildSeriesTimeline(
  series: SeriesRow,
  allIssues: IssueRow[],
  options: { hideRestricted?: boolean } = {}
): SeriesTimeline {
  const restrictedCount = allIssues.filter((i) => i.access_restricted === 1).length;
  const visible = options.hideRestricted
    ? allIssues.filter((i) => i.access_restricted === 0)
    : allIssues;

  const effectiveCadence = detectCadence(series, visible);
  const effectiveMode = detectMode(series, effectiveCadence, visible);

  if (effectiveMode === 'sequential') {
    return buildSequentialTimeline(series, visible, allIssues.length, restrictedCount, effectiveCadence);
  }

  return buildCalendarTimeline(visible, allIssues.length, restrictedCount, effectiveCadence);
}

function buildCalendarTimeline(
  issues: IssueRow[],
  totalIssues: number,
  restrictedCount: number,
  effectiveCadence: EffectiveCadence
): SeriesTimeline {
  const issuesWithYear = issues.filter((i) => i.pub_year !== null);
  const unmatched = issues.filter((i) => i.pub_year === null);

  if (issuesWithYear.length === 0) {
    return {
      effectiveMode: 'calendar',
      effectiveCadence,
      totalIssues,
      visibleIssues: issues.length,
      restrictedCount,
      years: [],
      sequentialSlots: [],
      coverage: [],
      unmatched,
    };
  }

  const yearsSet = new Set(issuesWithYear.map((i) => i.pub_year!));
  const minYear = Math.min(...yearsSet);
  const maxYear = Math.max(...yearsSet);

  const byYear = new Map<number, IssueRow[]>();
  for (const issue of issuesWithYear) {
    const arr = byYear.get(issue.pub_year!) ?? [];
    arr.push(issue);
    byYear.set(issue.pub_year!, arr);
  }

  const years: TimelineYearSection[] = [];
  const coverage: CoveragePoint[] = [];

  for (let year = minYear; year <= maxYear; year++) {
    const yearIssues = byYear.get(year);
    const defaultExpected =
      effectiveCadence === 'daily'
        ? isLeapYear(year)
          ? 366
          : 365
        : effectiveCadence === 'weekly'
        ? 52
        : effectiveCadence === 'biweekly'
        ? 26
        : effectiveCadence === 'bimonthly'
        ? 6
        : effectiveCadence === 'quarterly'
        ? 4
        : effectiveCadence === 'annual'
        ? 1
        : 12;

    if (!yearIssues || yearIssues.length === 0) {
      years.push({ type: 'missing_year', year });
      coverage.push({ year, available: 0, expected: defaultExpected, ratio: 0 });
      continue;
    }

    const specials = yearIssues.filter((i) => i.is_special === 1);

    // 1. Annual: 1 slot per year
    if (effectiveCadence === 'annual') {
      const regular = yearIssues.filter((i) => i.is_special === 0);
      const slots: CalendarSlot[] = [];
      if (regular.length > 0) {
        const { primary, scans } = pickPrimaryAndScans(regular);
        slots.push({
          status: 'available',
          slotIndex: 0,
          month: primary.pub_month ?? 1,
          monthEnd: null,
          label: String(year),
          primary,
          scans,
        });
      } else {
        slots.push({ status: 'missing', slotIndex: 0, month: 1, year, label: String(year) });
      }
      const avail = regular.length > 0 ? 1 : 0;
      years.push({
        type: 'year',
        year,
        availableCount: avail,
        expectedCount: 1,
        slots,
        specials,
        undatedInYear: [],
      });
      coverage.push({ year, available: avail, expected: 1, ratio: avail });
      continue;
    }

    // 2. Daily: 12 month mini-calendars per year
    if (effectiveCadence === 'daily') {
      const withDay = yearIssues.filter((i) => i.is_special === 0 && i.pub_month !== null && i.pub_day !== null);
      const withoutDay = yearIssues.filter((i) => i.is_special === 0 && (i.pub_month === null || i.pub_day === null));

      const byMonthDay = new Map<string, IssueRow[]>();
      for (const iss of withDay) {
        const key = `${iss.pub_month}-${iss.pub_day}`;
        const arr = byMonthDay.get(key) ?? [];
        arr.push(iss);
        byMonthDay.set(key, arr);
      }

      const dailyMonths: DailyMonthGrid[] = [];
      let availableCount = 0;

      for (let month = 1; month <= 12; month++) {
        const daysInMonth = new Date(year, month, 0).getDate();
        const days: DailyDayCell[] = [];
        let monthAvail = 0;

        for (let day = 1; day <= daysInMonth; day++) {
          const group = byMonthDay.get(`${month}-${day}`);
          if (group && group.length > 0) {
            const { primary, scans } = pickPrimaryAndScans(group);
            days.push({ day, status: 'available', primary, scans });
            monthAvail++;
            availableCount++;
          } else {
            days.push({ day, status: 'missing' });
          }
        }

        dailyMonths.push({
          month,
          label: `${MONTH_ABBR[month]} ${year}`,
          daysInMonth,
          availableCount: monthAvail,
          days,
        });
      }

      years.push({
        type: 'year',
        year,
        availableCount,
        expectedCount: defaultExpected,
        slots: [],
        dailyMonths,
        specials,
        undatedInYear: stackUndatedIssues(withoutDay),
      });
      coverage.push({
        year,
        available: availableCount,
        expected: defaultExpected,
        ratio: Math.min(1, availableCount / defaultExpected),
      });
      continue;
    }

    // 3. Weekly (52 slots/yr) or Biweekly (26 slots/yr)
    if (effectiveCadence === 'weekly' || effectiveCadence === 'biweekly') {
      const totalSlots = effectiveCadence === 'weekly' ? 52 : 26;
      const daysPerSlot = effectiveCadence === 'weekly' ? 7 : 14;
      const undatedInYear = stackUndatedIssues(
        yearIssues.filter((i) => i.is_special === 0 && i.pub_month === null)
      );
      const dated = yearIssues.filter((i) => i.is_special === 0 && i.pub_month !== null);

      const slotGroups = new Map<number, IssueRow[]>();
      for (const iss of dated) {
        const day = iss.pub_day ?? 1;
        const doy = getDayOfYear(year, iss.pub_month!, day);
        const slotIdx = Math.min(totalSlots - 1, Math.floor((doy - 1) / daysPerSlot));
        const arr = slotGroups.get(slotIdx) ?? [];
        arr.push(iss);
        slotGroups.set(slotIdx, arr);
      }

      const slots: CalendarSlot[] = [];
      let availableCount = 0;

      for (let idx = 0; idx < totalSlots; idx++) {
        const approxDate = new Date(Date.UTC(year, 0, 1 + idx * daysPerSlot));
        const approxMonth = approxDate.getUTCMonth() + 1;
        const approxDay = approxDate.getUTCDate();
        const label =
          effectiveCadence === 'weekly'
            ? `W${String(idx + 1).padStart(2, '0')} (${MONTH_ABBR[approxMonth]} ${approxDay})`
            : `${MONTH_ABBR[approxMonth]} ${approxDay}`;

        const group = slotGroups.get(idx);
        if (group && group.length > 0) {
          const { primary, scans } = pickPrimaryAndScans(group);
          availableCount++;
          const exactLabel =
            primary.pub_month && primary.pub_day
              ? `${MONTH_ABBR[primary.pub_month]} ${primary.pub_day}, ${year}`
              : label;
          slots.push({
            status: 'available',
            slotIndex: idx,
            month: primary.pub_month ?? approxMonth,
            monthEnd: null,
            label: exactLabel,
            primary,
            scans,
          });
        } else {
          slots.push({
            status: 'missing',
            slotIndex: idx,
            month: approxMonth,
            year,
            label,
          });
        }
      }

      years.push({
        type: 'year',
        year,
        availableCount,
        expectedCount: totalSlots,
        slots,
        specials,
        undatedInYear,
      });
      coverage.push({
        year,
        available: availableCount,
        expected: totalSlots,
        ratio: Math.min(1, availableCount / totalSlots),
      });
      continue;
    }

    // 4. Monthly (12), Bimonthly (6), Quarterly (4)
    const step = effectiveCadence === 'bimonthly' ? 2 : effectiveCadence === 'quarterly' ? 3 : 1;
    const expectedPerYear = Math.floor(12 / step);

    const undatedInYear = stackUndatedIssues(
      yearIssues.filter((i) => i.is_special === 0 && i.pub_month === null)
    );
    const monthlyIssues = yearIssues.filter((i) => i.is_special === 0 && i.pub_month !== null);

    const slotGroups = new Map<number, IssueRow[]>();
    for (const issue of monthlyIssues) {
      const m = issue.pub_month!;
      const slotMonth = step === 1 ? m : Math.floor((m - 1) / step) * step + 1;
      const arr = slotGroups.get(slotMonth) ?? [];
      arr.push(issue);
      slotGroups.set(slotMonth, arr);
    }

    const slots: CalendarSlot[] = [];
    const coveredBy = new Map<number, number>();
    let availableSlotsCount = 0;

    for (let slotIndex = 0; slotIndex < expectedPerYear; slotIndex++) {
      const month = slotIndex * step + 1;
      const endMonth = step > 1 ? month + step - 1 : null;
      const baseLabel =
        step === 1
          ? `${MONTH_ABBR[month]} ${year}`
          : step === 2
          ? `${MONTH_ABBR[month]}/${MONTH_ABBR[month + 1]} ${year}`
          : `Q${slotIndex + 1} ${year}`;

      const group = slotGroups.get(month);
      if (group && group.length > 0) {
        const { primary, scans } = pickPrimaryAndScans(group);
        availableSlotsCount++;

        if (step === 1 && primary.pub_month_end && primary.pub_month_end > month) {
          for (let cm = month + 1; cm <= Math.min(12, primary.pub_month_end); cm++) {
            coveredBy.set(cm, month);
          }
        }

        const issueLabel =
          primary.pub_month_end && primary.pub_month_end > month
            ? `${MONTH_ABBR[month]}/${MONTH_ABBR[primary.pub_month_end]} ${year}`
            : baseLabel;

        slots.push({
          status: 'available',
          slotIndex,
          month,
          monthEnd: primary.pub_month_end ?? endMonth,
          label: issueLabel,
          primary,
          scans,
        });
      } else if (coveredBy.has(month)) {
        availableSlotsCount++;
        slots.push({
          status: 'covered',
          slotIndex,
          month,
          label: baseLabel,
          coveredByMonth: coveredBy.get(month)!,
        });
      } else {
        slots.push({
          status: 'missing',
          slotIndex,
          month,
          year,
          label: baseLabel,
        });
      }
    }

    years.push({
      type: 'year',
      year,
      availableCount: availableSlotsCount,
      expectedCount: expectedPerYear,
      slots,
      specials,
      undatedInYear,
    });

    coverage.push({
      year,
      available: availableSlotsCount,
      expected: expectedPerYear,
      ratio: Math.min(1, availableSlotsCount / expectedPerYear),
    });
  }

  return {
    effectiveMode: 'calendar',
    effectiveCadence,
    totalIssues,
    visibleIssues: issues.length,
    restrictedCount,
    years,
    sequentialSlots: [],
    coverage,
    unmatched,
  };
}

function buildSequentialTimeline(
  _series: SeriesRow,
  issues: IssueRow[],
  totalIssues: number,
  restrictedCount: number,
  effectiveCadence: EffectiveCadence
): SeriesTimeline {
  const numbered = issues.filter((i) => i.issue_number !== null && i.issue_number > 0 && i.issue_number <= 5000);
  const unmatched = issues.filter((i) => i.issue_number === null || i.issue_number <= 0 || i.issue_number > 5000);

  if (numbered.length === 0) {
    return {
      effectiveMode: 'sequential',
      effectiveCadence: 'sequential',
      totalIssues,
      visibleIssues: issues.length,
      restrictedCount,
      years: [],
      sequentialSlots: [],
      coverage: [],
      unmatched,
    };
  }

  const byNumber = new Map<number, IssueRow[]>();
  for (const issue of numbered) {
    const n = issue.issue_number!;
    const arr = byNumber.get(n) ?? [];
    arr.push(issue);
    byNumber.set(n, arr);
  }

  const minNum = Math.min(...byNumber.keys());
  const maxNum = Math.max(...byNumber.keys());

  const sequentialSlots: SequentialSlot[] = [];
  let n = minNum;
  while (n <= maxNum) {
    const group = byNumber.get(n);
    if (group && group.length > 0) {
      const { primary, scans } = pickPrimaryAndScans(group);
      sequentialSlots.push({
        type: 'available',
        issueNumber: n,
        primary,
        scans,
      });
      n++;
    } else {
      const start = n;
      while (n <= maxNum && !byNumber.has(n)) {
        n++;
      }
      const end = n - 1;
      const count = end - start + 1;
      if (count <= 3) {
        for (let m = start; m <= end; m++) {
          sequentialSlots.push({ type: 'missing_issue', issueNumber: m });
        }
      } else {
        sequentialSlots.push({ type: 'missing_range', from: start, to: end, count });
      }
    }
  }

  return {
    effectiveMode: 'sequential',
    effectiveCadence,
    totalIssues,
    visibleIssues: issues.length,
    restrictedCount,
    years: [],
    sequentialSlots,
    coverage: [],
    unmatched,
  };
}
