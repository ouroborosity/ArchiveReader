import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { buildSeriesTimeline } from './timeline.js';
import type { IssueRow, SeriesRow } from './types.js';

function makeSeries(overrides: Partial<SeriesRow> = {}): SeriesRow {
  return {
    id: 'test-mag',
    name: 'Test Magazine',
    sort_name: 'test magazine',
    ia_collection: 'test-mag',
    description: null,
    cover_identifier: null,
    issue_count: 0,
    first_year: null,
    last_year: null,
    cadence: 'auto',
    timeline_mode: 'auto',
    wiki_title: null,
    wiki_summary: null,
    wiki_url: null,
    wiki_thumbnail: null,
    wiki_wikidata_id: null,
    wiki_facts_json: null,
    wiki_status: 'pending',
    wiki_fetched_at: null,
    topics: null,
    country: null,
    language: null,
    publisher: null,
    total_downloads: 0,
    open_issue_count: 0,
    updated_at: 0,
    ...overrides,
  };
}

function makeIssue(overrides: Partial<IssueRow>): IssueRow {
  return {
    identifier: 'id-' + Math.random().toString(36).slice(2),
    series_id: 'test-mag',
    title: 'Test Issue',
    raw_date: null,
    pub_year: null,
    pub_month: null,
    pub_month_end: null,
    pub_day: null,
    volume: null,
    issue_number: null,
    issue_number_end: null,
    is_special: 0,
    special_label: null,
    downloads: 10,
    access_restricted: 0,
    collections_json: '[]',
    user_override: 0,
    created_at: 0,
    ...overrides,
  };
}

describe('buildSeriesTimeline', () => {
  it('builds monthly 12-slot grid with missing months, combined-month coverage, missing years, and duplicate stacking', () => {
    const series = makeSeries({ cadence: 'monthly', timeline_mode: 'calendar' });
    const issues: IssueRow[] = [
      makeIssue({ identifier: 'jan-84-low', pub_year: 1984, pub_month: 1, downloads: 50 }),
      makeIssue({ identifier: 'jan-84-high', pub_year: 1984, pub_month: 1, downloads: 500 }),
      makeIssue({ identifier: 'jul-aug-84', pub_year: 1984, pub_month: 7, pub_month_end: 8, downloads: 100 }),
      // 1985 completely missing
      makeIssue({ identifier: 'mar-86', pub_year: 1986, pub_month: 3, downloads: 200 }),
      makeIssue({ identifier: 'undated', pub_year: null, pub_month: null }),
    ];

    const tl = buildSeriesTimeline(series, issues);
    assert.equal(tl.effectiveMode, 'calendar');
    assert.equal(tl.years.length, 3);
    assert.equal(tl.unmatched.length, 1);

    const y1984 = tl.years[0];
    assert.equal(y1984.type, 'year');
    if (y1984.type === 'year') {
      assert.equal(y1984.slots.length, 12);
      // Jan stacked with highest downloads primary
      assert.equal(y1984.slots[0].status, 'available');
      if (y1984.slots[0].status === 'available') {
        assert.equal(y1984.slots[0].primary.identifier, 'jan-84-high');
        assert.equal(y1984.slots[0].scans.length, 2);
      }
      // Feb missing
      assert.equal(y1984.slots[1].status, 'missing');
      // Jul available, Aug covered (not missing!)
      assert.equal(y1984.slots[6].status, 'available');
      assert.equal(y1984.slots[7].status, 'covered');
      assert.equal(y1984.availableCount, 3); // Jan + Jul + Aug covered
    }

    const y1985 = tl.years[1];
    assert.equal(y1985.type, 'missing_year');
  });

  it('builds sequential timeline and collapses missing runs > 3', () => {
    const series = makeSeries({ cadence: 'sequential', timeline_mode: 'sequential' });
    const issues: IssueRow[] = [
      makeIssue({ identifier: 'iss-1', issue_number: 1 }),
      makeIssue({ identifier: 'iss-3', issue_number: 3 }),
      makeIssue({ identifier: 'iss-10', issue_number: 10 }),
    ];

    const tl = buildSeriesTimeline(series, issues);
    assert.equal(tl.effectiveMode, 'sequential');
    assert.equal(tl.sequentialSlots.length, 5);
    assert.deepEqual(tl.sequentialSlots.map((s) => s.type), [
      'available',
      'missing_issue', // #2
      'available',
      'missing_range', // #4-#9 (6 issues)
      'available',
    ]);
  });

  it('stacks duplicate (volume, issue_number) scans in undatedInYear', () => {
    const series = makeSeries({ cadence: 'monthly', timeline_mode: 'calendar' });
    const issues: IssueRow[] = [
      makeIssue({ identifier: 'scan-a', pub_year: 1963, pub_month: null, volume: 12, issue_number: 1, downloads: 10 }),
      makeIssue({ identifier: 'scan-b', pub_year: 1963, pub_month: null, volume: 12, issue_number: 1, downloads: 200 }),
      makeIssue({ identifier: 'scan-c', pub_year: 1963, pub_month: null, volume: 12, issue_number: 2, downloads: 50 }),
    ];

    const tl = buildSeriesTimeline(series, issues);
    const y1963 = tl.years[0];
    assert.equal(y1963.type, 'year');
    if (y1963.type === 'year') {
      assert.equal(y1963.undatedInYear.length, 2);
      assert.equal(y1963.undatedInYear[0].primary.identifier, 'scan-b');
      assert.equal(y1963.undatedInYear[0].scans.length, 2);
    }
  });

  it('auto-detects daily cadence and builds 12 dailyMonths grids', () => {
    const series = makeSeries({ cadence: 'auto', timeline_mode: 'auto' });
    const issues: IssueRow[] = Array.from({ length: 14 }, (_, idx) =>
      makeIssue({
        identifier: `daily-${idx + 1}`,
        pub_year: 1905,
        pub_month: 11,
        pub_day: idx + 1,
      })
    );

    const tl = buildSeriesTimeline(series, issues);
    assert.equal(tl.effectiveCadence, 'daily');
    assert.equal(tl.effectiveMode, 'calendar');
    const y1905 = tl.years[0];
    assert.equal(y1905.type, 'year');
    if (y1905.type === 'year') {
      assert.equal(y1905.dailyMonths?.length, 12);
      const nov = y1905.dailyMonths?.[10];
      assert.equal(nov?.daysInMonth, 30);
      assert.equal(nov?.availableCount, 14);
      assert.equal(nov?.days[0].status, 'available');
      assert.equal(nov?.days[29].status, 'missing');
    }
  });

  it('supports weekly and annual cadences', () => {
    const weeklySeries = makeSeries({ cadence: 'weekly', timeline_mode: 'calendar' });
    const weeklyTl = buildSeriesTimeline(weeklySeries, [
      makeIssue({ identifier: 'w1', pub_year: 1990, pub_month: 1, pub_day: 2 }),
      makeIssue({ identifier: 'w2', pub_year: 1990, pub_month: 1, pub_day: 9 }),
    ]);
    assert.equal(weeklyTl.effectiveCadence, 'weekly');
    if (weeklyTl.years[0].type === 'year') {
      assert.equal(weeklyTl.years[0].slots.length, 52);
      assert.equal(weeklyTl.years[0].slots[0].status, 'available');
      assert.equal(weeklyTl.years[0].slots[1].status, 'available');
    }

    const annualSeries = makeSeries({ cadence: 'auto', timeline_mode: 'auto' });
    const annualTl = buildSeriesTimeline(annualSeries, [
      makeIssue({ identifier: 'a1', pub_year: 1980, pub_month: null }),
      makeIssue({ identifier: 'a2', pub_year: 1981, pub_month: null }),
      makeIssue({ identifier: 'a3', pub_year: 1982, pub_month: null }),
    ]);
    assert.equal(annualTl.effectiveCadence, 'annual');
    if (annualTl.years[0].type === 'year') {
      assert.equal(annualTl.years[0].slots.length, 1);
      assert.equal(annualTl.years[0].slots[0].status, 'available');
    }
  });
});
