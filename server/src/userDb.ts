import { DatabaseSync } from 'node:sqlite';
import fs from 'node:fs';
import { LEGACY_DB_PATH, USER_DB_PATH } from './paths.js';
import type { Cadence, ReadingProgressRow, TimelineMode, WikiFacts, WikiStatus } from './types.js';

export const userDb = new DatabaseSync(USER_DB_PATH);

userDb.exec(`
  PRAGMA journal_mode = WAL;
  PRAGMA busy_timeout = 10000;

  CREATE TABLE IF NOT EXISTS reading_progress (
    identifier TEXT PRIMARY KEY,
    current_page INTEGER NOT NULL DEFAULT 0,
    total_pages INTEGER NOT NULL DEFAULT 0,
    bookmarks_json TEXT NOT NULL DEFAULT '[]',
    last_read_at INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS user_series_prefs (
    series_id TEXT PRIMARY KEY,
    name TEXT,
    cadence TEXT,
    timeline_mode TEXT,
    wiki_title TEXT,
    wiki_summary TEXT,
    wiki_url TEXT,
    wiki_thumbnail TEXT,
    wiki_wikidata_id TEXT,
    wiki_facts_json TEXT,
    wiki_status TEXT,
    topics TEXT,
    country TEXT,
    language TEXT,
    updated_at INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS user_issue_overrides (
    identifier TEXT PRIMARY KEY,
    pub_year INTEGER,
    pub_month INTEGER,
    pub_month_end INTEGER,
    volume INTEGER,
    issue_number INTEGER,
    is_special INTEGER,
    special_label TEXT,
    updated_at INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS user_series_merges (
    source_series_id TEXT PRIMARY KEY,
    target_series_id TEXT NOT NULL,
    created_at INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
  );
`);

// One-time migration of reading_progress from legacy archive.db if user.db is empty
(function migrateLegacyReadingProgress() {
  if (!fs.existsSync(LEGACY_DB_PATH)) return;
  const countRow = userDb.prepare('SELECT COUNT(*) as cnt FROM reading_progress').get() as { cnt: number };
  if ((countRow?.cnt ?? 0) > 0) return;

  try {
    const legacy = new DatabaseSync(LEGACY_DB_PATH, { readOnly: true });
    const rows = legacy
      .prepare('SELECT identifier, current_page, total_pages, bookmarks_json, last_read_at FROM reading_progress')
      .all() as unknown as ReadingProgressRow[];
    legacy.close();

    if (rows.length > 0) {
      const stmt = userDb.prepare(
        `INSERT OR IGNORE INTO reading_progress (identifier, current_page, total_pages, bookmarks_json, last_read_at)
         VALUES (?, ?, ?, ?, ?)`
      );
      userDb.exec('BEGIN');
      try {
        for (const r of rows) {
          stmt.run(r.identifier, r.current_page, r.total_pages, r.bookmarks_json, r.last_read_at);
        }
        userDb.exec('COMMIT');
      } catch {
        userDb.exec('ROLLBACK');
      }
    }
  } catch {
    // ignore if legacy DB has no reading_progress table
  }
})();

export interface UserSeriesPrefRow {
  series_id: string;
  name: string | null;
  cadence: Cadence | null;
  timeline_mode: TimelineMode | null;
  wiki_title: string | null;
  wiki_summary: string | null;
  wiki_url: string | null;
  wiki_thumbnail: string | null;
  wiki_wikidata_id: string | null;
  wiki_facts_json: string | null;
  wiki_status: WikiStatus | null;
  topics: string | null;
  country: string | null;
  language: string | null;
  updated_at: number;
}

export interface UserIssueOverrideRow {
  identifier: string;
  pub_year: number | null;
  pub_month: number | null;
  pub_month_end: number | null;
  volume: number | null;
  issue_number: number | null;
  is_special: number | null;
  special_label: string | null;
  updated_at: number;
}

export function getAppSetting(key: string): string | null {
  const row = userDb.prepare('SELECT value FROM app_settings WHERE key = ?').get(key) as
    | { value: string }
    | undefined;
  return row ? row.value : null;
}

export function setAppSetting(key: string, value: string): void {
  userDb.prepare(
    `INSERT INTO app_settings (key, value) VALUES (?, ?)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value`
  ).run(key, value);
}

export function getReadingProgress(identifier: string): ReadingProgressRow | undefined {
  const row = userDb
    .prepare('SELECT * FROM reading_progress WHERE identifier = ?')
    .get(identifier) as ReadingProgressRow | undefined;
  return row ? { ...row } : undefined;
}

export function getProgressMapForIdentifiers(
  identifiers: string[]
): Record<string, { currentPage: number; totalPages: number }> {
  const map: Record<string, { currentPage: number; totalPages: number }> = {};
  if (identifiers.length === 0) return map;

  const rows = userDb
    .prepare('SELECT identifier, current_page, total_pages FROM reading_progress')
    .all() as Array<{ identifier: string; current_page: number; total_pages: number }>;

  const wanted = new Set(identifiers);
  for (const r of rows) {
    if (wanted.has(r.identifier)) {
      map[r.identifier] = { currentPage: r.current_page, totalPages: r.total_pages };
    }
  }
  return map;
}

export function saveReadingProgress(
  identifier: string,
  currentPage: number,
  totalPages: number,
  bookmarks?: number[]
): ReadingProgressRow {
  const existing = getReadingProgress(identifier);
  const bookmarksJson = bookmarks ? JSON.stringify(bookmarks) : existing?.bookmarks_json ?? '[]';
  const now = Date.now();

  userDb.prepare(
    `INSERT INTO reading_progress (identifier, current_page, total_pages, bookmarks_json, last_read_at)
     VALUES (?, ?, ?, ?, ?)
     ON CONFLICT(identifier) DO UPDATE SET
       current_page = excluded.current_page,
       total_pages = CASE WHEN excluded.total_pages > 0 THEN excluded.total_pages ELSE reading_progress.total_pages END,
       bookmarks_json = excluded.bookmarks_json,
       last_read_at = excluded.last_read_at`
  ).run(identifier, currentPage, totalPages, bookmarksJson, now);

  return getReadingProgress(identifier)!;
}

export function getRecentReadingRows(limit?: number): ReadingProgressRow[] {
  const rows =
    limit !== undefined && limit > 0
      ? (userDb
          .prepare('SELECT * FROM reading_progress ORDER BY last_read_at DESC LIMIT ?')
          .all(limit) as unknown as ReadingProgressRow[])
      : (userDb
          .prepare('SELECT * FROM reading_progress ORDER BY last_read_at DESC')
          .all() as unknown as ReadingProgressRow[]);
  return rows.map((r) => ({ ...r }));
}

export function getReadingHistoryCount(): number {
  const row = userDb
    .prepare('SELECT COUNT(*) as cnt FROM reading_progress')
    .get() as { cnt: number };
  return row?.cnt ?? 0;
}

export function deleteReadingProgress(identifier: string): boolean {
  const res = userDb
    .prepare('DELETE FROM reading_progress WHERE identifier = ?')
    .run(identifier);
  return Number(res.changes) > 0;
}

export function clearReadingHistory(): number {
  const res = userDb.prepare('DELETE FROM reading_progress').run();
  return Number(res.changes);
}

export function getUserSeriesPref(seriesId: string): UserSeriesPrefRow | undefined {
  const row = userDb
    .prepare('SELECT * FROM user_series_prefs WHERE series_id = ?')
    .get(seriesId) as UserSeriesPrefRow | undefined;
  return row ? { ...row } : undefined;
}

export function saveUserSeriesSettings(
  seriesId: string,
  patch: { name?: string; cadence?: Cadence; timeline_mode?: TimelineMode }
): void {
  const now = Date.now();
  userDb.prepare(
    `INSERT INTO user_series_prefs (series_id, name, cadence, timeline_mode, updated_at)
     VALUES (?, ?, ?, ?, ?)
     ON CONFLICT(series_id) DO UPDATE SET
       name = COALESCE(excluded.name, user_series_prefs.name),
       cadence = COALESCE(excluded.cadence, user_series_prefs.cadence),
       timeline_mode = COALESCE(excluded.timeline_mode, user_series_prefs.timeline_mode),
       updated_at = excluded.updated_at`
  ).run(seriesId, patch.name?.trim() || null, patch.cadence ?? null, patch.timeline_mode ?? null, now);
}

export function saveUserSeriesWiki(
  seriesId: string,
  data: {
    status: WikiStatus;
    title?: string | null;
    summary?: string | null;
    url?: string | null;
    thumbnail?: string | null;
    wikidataId?: string | null;
    facts?: WikiFacts | null;
  }
): void {
  const now = Date.now();
  const topics = data.facts?.genre?.length ? data.facts.genre.join(', ') : null;
  const country = data.facts?.country?.length ? data.facts.country.join(', ') : null;
  const language = data.facts?.language || null;

  userDb.prepare(
    `INSERT INTO user_series_prefs (
      series_id, wiki_status, wiki_title, wiki_summary, wiki_url, wiki_thumbnail,
      wiki_wikidata_id, wiki_facts_json, topics, country, language, updated_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(series_id) DO UPDATE SET
      wiki_status = excluded.wiki_status,
      wiki_title = excluded.wiki_title,
      wiki_summary = excluded.wiki_summary,
      wiki_url = excluded.wiki_url,
      wiki_thumbnail = excluded.wiki_thumbnail,
      wiki_wikidata_id = excluded.wiki_wikidata_id,
      wiki_facts_json = excluded.wiki_facts_json,
      topics = COALESCE(excluded.topics, user_series_prefs.topics),
      country = COALESCE(excluded.country, user_series_prefs.country),
      language = COALESCE(excluded.language, user_series_prefs.language),
      updated_at = excluded.updated_at`
  ).run(
    seriesId,
    data.status,
    data.title ?? null,
    data.summary ?? null,
    data.url ?? null,
    data.thumbnail ?? null,
    data.wikidataId ?? null,
    data.facts ? JSON.stringify(data.facts) : null,
    topics,
    country,
    language,
    now
  );
}

export function getUserIssueOverride(identifier: string): UserIssueOverrideRow | undefined {
  const row = userDb
    .prepare('SELECT * FROM user_issue_overrides WHERE identifier = ?')
    .get(identifier) as UserIssueOverrideRow | undefined;
  return row ? { ...row } : undefined;
}

export function getUserIssueOverridesMap(identifiers: string[]): Map<string, UserIssueOverrideRow> {
  const map = new Map<string, UserIssueOverrideRow>();
  if (identifiers.length === 0) return map;
  const wanted = new Set(identifiers);
  const rows = userDb.prepare('SELECT * FROM user_issue_overrides').all() as unknown as UserIssueOverrideRow[];
  for (const r of rows) {
    if (wanted.has(r.identifier)) {
      map.set(r.identifier, { ...r });
    }
  }
  return map;
}

export function saveUserIssueOverride(
  identifier: string,
  patch: {
    pub_year?: number | null;
    pub_month?: number | null;
    pub_month_end?: number | null;
    volume?: number | null;
    issue_number?: number | null;
    is_special?: boolean;
    special_label?: string | null;
  }
): void {
  const existing = getUserIssueOverride(identifier);
  userDb.prepare(
    `INSERT INTO user_issue_overrides (
      identifier, pub_year, pub_month, pub_month_end, volume, issue_number, is_special, special_label, updated_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(identifier) DO UPDATE SET
      pub_year = excluded.pub_year,
      pub_month = excluded.pub_month,
      pub_month_end = excluded.pub_month_end,
      volume = excluded.volume,
      issue_number = excluded.issue_number,
      is_special = excluded.is_special,
      special_label = excluded.special_label,
      updated_at = excluded.updated_at`
  ).run(
    identifier,
    patch.pub_year !== undefined ? patch.pub_year : existing?.pub_year ?? null,
    patch.pub_month !== undefined ? patch.pub_month : existing?.pub_month ?? null,
    patch.pub_month_end !== undefined ? patch.pub_month_end : existing?.pub_month_end ?? null,
    patch.volume !== undefined ? patch.volume : existing?.volume ?? null,
    patch.issue_number !== undefined ? patch.issue_number : existing?.issue_number ?? null,
    patch.is_special !== undefined ? (patch.is_special ? 1 : 0) : existing?.is_special ?? null,
    patch.special_label !== undefined ? patch.special_label : existing?.special_label ?? null,
    Date.now()
  );
}

export function getMergedSourceIdsSet(): Set<string> {
  const rows = userDb.prepare('SELECT source_series_id FROM user_series_merges').all() as Array<{
    source_series_id: string;
  }>;
  return new Set(rows.map((r) => r.source_series_id));
}

export function getSourcesMergedInto(targetSeriesId: string): string[] {
  const rows = userDb
    .prepare('SELECT source_series_id FROM user_series_merges WHERE target_series_id = ?')
    .all(targetSeriesId) as Array<{ source_series_id: string }>;
  return rows.map((r) => r.source_series_id);
}

export function saveUserSeriesMerge(targetSeriesId: string, sourceSeriesIds: string[]): void {
  const valid = sourceSeriesIds.filter((s) => s && s !== targetSeriesId);
  if (valid.length === 0) return;
  const now = Date.now();
  const insertStmt = userDb.prepare(
    `INSERT INTO user_series_merges (source_series_id, target_series_id, created_at)
     VALUES (?, ?, ?)
     ON CONFLICT(source_series_id) DO UPDATE SET target_series_id = excluded.target_series_id`
  );
  const repointStmt = userDb.prepare(
    'UPDATE user_series_merges SET target_series_id = ? WHERE target_series_id = ?'
  );

  userDb.exec('BEGIN');
  try {
    for (const src of valid) {
      insertStmt.run(src, targetSeriesId, now);
      repointStmt.run(targetSeriesId, src);
    }
    userDb.exec('COMMIT');
  } catch (err) {
    userDb.exec('ROLLBACK');
    throw err;
  }
}
