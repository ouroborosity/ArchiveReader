import { DatabaseSync } from 'node:sqlite';
import fs from 'node:fs';
import path from 'node:path';
import { parseIAItem } from './parser.js';
import type { IssueRow, ParsedIssue } from './types.js';

const ROOT_DIR = path.resolve(import.meta.dirname, '..', '..');
export const DATA_DIR = path.join(ROOT_DIR, 'data');
export const RELEASES_DIR = path.join(DATA_DIR, 'releases');
export const CATALOG_DB_PATH = path.join(DATA_DIR, 'catalog.db');
export const LEGACY_DB_PATH = path.join(DATA_DIR, 'archive.db');

fs.mkdirSync(DATA_DIR, { recursive: true });
fs.mkdirSync(RELEASES_DIR, { recursive: true });

export function migrateFromLegacyArchiveDb(): boolean {
  if (fs.existsSync(CATALOG_DB_PATH) || !fs.existsSync(LEGACY_DB_PATH)) {
    return false;
  }

  // Checkpoint legacy WAL first if possible
  try {
    const legacy = new DatabaseSync(LEGACY_DB_PATH);
    legacy.exec('PRAGMA wal_checkpoint(TRUNCATE);');
    legacy.close();
  } catch {
    // ignore if readonly or locked
  }

  fs.copyFileSync(LEGACY_DB_PATH, CATALOG_DB_PATH);
  const migrated = new DatabaseSync(CATALOG_DB_PATH);
  migrated.exec(`
    PRAGMA journal_mode = WAL;
    PRAGMA busy_timeout = 10000;
    DROP TABLE IF EXISTS reading_progress;
  `);
  migrated.close();
  return true;
}

migrateFromLegacyArchiveDb();

export const db = new DatabaseSync(CATALOG_DB_PATH);

db.exec(`
  PRAGMA journal_mode = WAL;
  PRAGMA synchronous = NORMAL;
  PRAGMA busy_timeout = 10000;
  PRAGMA foreign_keys = ON;

  CREATE TABLE IF NOT EXISTS series (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    sort_name TEXT NOT NULL,
    ia_collection TEXT,
    description TEXT,
    cover_identifier TEXT,
    issue_count INTEGER NOT NULL DEFAULT 0,
    first_year INTEGER,
    last_year INTEGER,
    cadence TEXT NOT NULL DEFAULT 'auto',
    timeline_mode TEXT NOT NULL DEFAULT 'auto',
    wiki_title TEXT,
    wiki_summary TEXT,
    wiki_url TEXT,
    wiki_thumbnail TEXT,
    wiki_wikidata_id TEXT,
    wiki_facts_json TEXT,
    wiki_status TEXT NOT NULL DEFAULT 'pending',
    wiki_fetched_at INTEGER,
    topics TEXT,
    country TEXT,
    language TEXT,
    publisher TEXT,
    total_downloads INTEGER NOT NULL DEFAULT 0,
    open_issue_count INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
  );

  CREATE VIRTUAL TABLE IF NOT EXISTS series_fts USING fts5(
    series_id UNINDEXED,
    name,
    description,
    tokenize='unicode61'
  );

  CREATE TABLE IF NOT EXISTS issues (
    identifier TEXT PRIMARY KEY,
    series_id TEXT NOT NULL,
    title TEXT NOT NULL,
    raw_date TEXT,
    pub_year INTEGER,
    pub_month INTEGER,
    pub_month_end INTEGER,
    pub_day INTEGER,
    volume INTEGER,
    issue_number INTEGER,
    issue_number_end INTEGER,
    is_special INTEGER NOT NULL DEFAULT 0,
    special_label TEXT,
    downloads INTEGER NOT NULL DEFAULT 0,
    access_restricted INTEGER NOT NULL DEFAULT 0,
    collections_json TEXT NOT NULL DEFAULT '[]',
    user_override INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (series_id) REFERENCES series(id) ON DELETE CASCADE
  );

  CREATE INDEX IF NOT EXISTS idx_issues_date ON issues(series_id, pub_year, pub_month);

  CREATE TABLE IF NOT EXISTS sync_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
  );

  CREATE TABLE IF NOT EXISTS series_aliases (
    alias_slug TEXT PRIMARY KEY,
    target_series_id TEXT NOT NULL,
    created_at INTEGER NOT NULL
  );

  CREATE TABLE IF NOT EXISTS unpacked_packs (
    identifier TEXT PRIMARY KEY,
    subfile_count INTEGER NOT NULL DEFAULT 0,
    checked_at INTEGER NOT NULL
  );
`);

export function toSortName(name: string): string {
  return name.replace(/^(the|a|an)\s+/i, '').trim().toLowerCase();
}

export function getSyncState(key: string): string | null {
  const row = db.prepare('SELECT value FROM sync_state WHERE key = ?').get(key) as
    | { value: string }
    | undefined;
  return row ? row.value : null;
}

export function setSyncState(key: string, value: string): void {
  db.prepare(
    `INSERT INTO sync_state (key, value) VALUES (?, ?)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value`
  ).run(key, value);
}

export function getCatalogCounts(): { issueCount: number; seriesCount: number } {
  const iss = db.prepare('SELECT COUNT(*) as cnt FROM issues').get() as { cnt: number };
  const ser = db.prepare('SELECT COUNT(*) as cnt FROM series WHERE issue_count > 0').get() as { cnt: number };
  return {
    issueCount: iss?.cnt ?? 0,
    seriesCount: ser?.cnt ?? 0,
  };
}

export function getDbSizeBytes(): { dbBytes: number; walBytes: number; totalBytes: number } {
  const dbBytes = fs.existsSync(CATALOG_DB_PATH) ? fs.statSync(CATALOG_DB_PATH).size : 0;
  const walPath = `${CATALOG_DB_PATH}-wal`;
  const walBytes = fs.existsSync(walPath) ? fs.statSync(walPath).size : 0;
  return { dbBytes, walBytes, totalBytes: dbBytes + walBytes };
}

export function applySeriesMetadataBatch(
  updates: Array<{
    seriesSlug: string;
    topics: string[];
    language: string | null;
    publisher: string | null;
  }>
): number {
  if (updates.length === 0) return 0;

  const aliasRows = db.prepare('SELECT alias_slug, target_series_id FROM series_aliases').all() as Array<{
    alias_slug: string;
    target_series_id: string;
  }>;
  const aliasMap = new Map(aliasRows.map((a) => [a.alias_slug, a.target_series_id]));

  const agg = new Map<
    string,
    { topics: Set<string>; language: string | null; publisher: string | null }
  >();
  for (const u of updates) {
    const targetId = aliasMap.get(u.seriesSlug) ?? u.seriesSlug;
    let entry = agg.get(targetId);
    if (!entry) {
      entry = { topics: new Set(), language: null, publisher: null };
      agg.set(targetId, entry);
    }
    for (const t of u.topics) {
      if (entry.topics.size < 5) entry.topics.add(t);
    }
    if (!entry.language && u.language) entry.language = u.language;
    if (!entry.publisher && u.publisher) entry.publisher = u.publisher;
  }

  const updateStmt = db.prepare(`
    UPDATE series SET
      topics = COALESCE(NULLIF(topics, ''), ?),
      language = COALESCE(NULLIF(language, ''), ?),
      publisher = COALESCE(NULLIF(publisher, ''), ?)
    WHERE id = ?
  `);

  let touched = 0;
  db.exec('BEGIN');
  try {
    for (const [id, meta] of agg.entries()) {
      const topicsStr = meta.topics.size > 0 ? Array.from(meta.topics).join(', ') : null;
      if (!topicsStr && !meta.language && !meta.publisher) continue;
      const info = updateStmt.run(topicsStr, meta.language, meta.publisher, id);
      touched += Number(info.changes ?? 0);
    }
    db.exec('COMMIT');
  } catch (err) {
    db.exec('ROLLBACK');
    throw err;
  }

  return touched;
}

export function upsertIssues(parsedItems: ParsedIssue[]): number {
  const now = Date.now();
  const aliasRows = db.prepare('SELECT alias_slug, target_series_id FROM series_aliases').all() as Array<{
    alias_slug: string;
    target_series_id: string;
  }>;
  const aliasMap = new Map(aliasRows.map((a) => [a.alias_slug, a.target_series_id]));

  const insertSeriesFast = db.prepare(
    `INSERT OR IGNORE INTO series (id, name, sort_name, ia_collection, updated_at)
     VALUES (?, ?, ?, ?, ?)`
  );
  const selectExisting = db.prepare('SELECT identifier, user_override FROM issues WHERE identifier = ?');
  const insertStmt = db.prepare(
    `INSERT INTO issues (
      identifier, series_id, title, raw_date, pub_year, pub_month, pub_month_end, pub_day,
      volume, issue_number, issue_number_end, is_special, special_label,
      downloads, access_restricted, collections_json, user_override, created_at
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)`
  );
  const updateAutoStmt = db.prepare(
    `UPDATE issues SET
      series_id = ?, title = ?, raw_date = ?, pub_year = ?, pub_month = ?, pub_month_end = ?, pub_day = ?,
      volume = ?, issue_number = ?, issue_number_end = ?, is_special = ?, special_label = ?,
      downloads = ?, access_restricted = ?, collections_json = ?
     WHERE identifier = ? AND user_override = 0`
  );
  const updateDownloadsOnlyStmt = db.prepare(
    `UPDATE issues SET downloads = ?, access_restricted = ? WHERE identifier = ?`
  );

  db.exec('BEGIN');
  try {
    for (const item of parsedItems) {
      const targetSeriesId = aliasMap.get(item.seriesSlug) ?? item.seriesSlug;
      insertSeriesFast.run(
        targetSeriesId,
        item.seriesName,
        toSortName(item.seriesName),
        item.iaCollection ?? null,
        now
      );

      const existing = selectExisting.get(item.identifier) as
        | { identifier: string; user_override: number }
        | undefined;
      const collectionsJson = item.iaCollection ? JSON.stringify([item.iaCollection]) : '[]';
      const restrictedInt = item.accessRestricted ? 1 : 0;
      const specialInt = item.isSpecial ? 1 : 0;

      if (!existing) {
        insertStmt.run(
          item.identifier,
          targetSeriesId,
          item.title,
          item.rawDate,
          item.pubYear,
          item.pubMonth,
          item.pubMonthEnd,
          item.pubDay,
          item.volume,
          item.issueNumber,
          item.issueNumberEnd,
          specialInt,
          item.specialLabel,
          item.downloads,
          restrictedInt,
          collectionsJson,
          now
        );
      } else if (existing.user_override === 1) {
        updateDownloadsOnlyStmt.run(item.downloads, restrictedInt, item.identifier);
      } else {
        updateAutoStmt.run(
          targetSeriesId,
          item.title,
          item.rawDate,
          item.pubYear,
          item.pubMonth,
          item.pubMonthEnd,
          item.pubDay,
          item.volume,
          item.issueNumber,
          item.issueNumberEnd,
          specialInt,
          item.specialLabel,
          item.downloads,
          restrictedInt,
          collectionsJson,
          item.identifier
        );
      }
    }
    db.exec('COMMIT');
  } catch (err) {
    db.exec('ROLLBACK');
    throw err;
  }

  applySeriesMetadataBatch(
    parsedItems.map((p) => ({
      seriesSlug: p.seriesSlug,
      topics: p.topics,
      language: p.language,
      publisher: p.publisher,
    }))
  );

  return parsedItems.length;
}

export function refreshAllSeriesStats(): void {
  const now = Date.now();
  db.exec('BEGIN');
  try {
    db.exec(`
      UPDATE series SET
        issue_count = 0,
        first_year = NULL,
        last_year = NULL,
        total_downloads = 0,
        open_issue_count = 0
    `);

    db.prepare(`
      UPDATE series SET
        issue_count = agg.cnt,
        first_year = agg.min_year,
        last_year = agg.max_year,
        total_downloads = agg.sum_dl,
        open_issue_count = agg.open_cnt,
        updated_at = ?
      FROM (
        SELECT
          series_id,
          COUNT(*) as cnt,
          MIN(CASE WHEN pub_year IS NOT NULL THEN pub_year END) as min_year,
          MAX(CASE WHEN pub_year IS NOT NULL THEN pub_year END) as max_year,
          COALESCE(SUM(downloads), 0) as sum_dl,
          COALESCE(SUM(CASE WHEN access_restricted = 0 THEN 1 ELSE 0 END), 0) as open_cnt
        FROM issues
        GROUP BY series_id
      ) agg
      WHERE series.id = agg.series_id
    `).run(now);

    db.exec(`
      UPDATE series SET
        cover_identifier = (
          SELECT i.identifier FROM issues i
          WHERE i.series_id = series.id
          ORDER BY i.access_restricted ASC, (i.pub_year IS NULL) ASC, i.downloads DESC
          LIMIT 1
        )
      WHERE issue_count > 0 AND cover_identifier IS NULL
    `);

    db.exec(`
      DELETE FROM series_fts;
      INSERT INTO series_fts (series_id, name, description)
      SELECT id, name, TRIM(COALESCE(description, '') || ' ' || COALESCE(topics, '') || ' ' || COALESCE(publisher, ''))
      FROM series WHERE issue_count > 0;
      INSERT INTO series_fts(series_fts) VALUES('optimize');
    `);

    db.exec('COMMIT');
  } catch (err) {
    db.exec('ROLLBACK');
    throw err;
  }
}

const STRAGGLER_SUFFIX_RE =
  /^(?:[vn]\d+.*|no?\d+.*|iss\d+.*|pt\d+|part-?\d+|vol-?\d+.*|book-?\d+|\d{1,4}(?:-\d{1,4})?|rev\d+|scan|ocr|uk|us|usa)$/;

export function foldObviousStragglers(): number {
  const majorRows = db
    .prepare('SELECT id FROM series WHERE issue_count >= 5')
    .all() as Array<{ id: string }>;
  const majorSet = new Set(majorRows.map((r) => r.id));
  if (majorSet.size === 0) return 0;

  const smallRows = db
    .prepare('SELECT id FROM series WHERE issue_count BETWEEN 1 AND 2')
    .all() as Array<{ id: string }>;

  const moves: Array<{ from: string; to: string }> = [];
  for (const row of smallRows) {
    const id = row.id;
    const parts = id.split('-');
    if (parts.length < 2) continue;

    for (let cut = parts.length - 1; cut >= 1; cut--) {
      const prefix = parts.slice(0, cut).join('-');
      if (!majorSet.has(prefix)) continue;
      const suffix = parts.slice(cut).join('-');
      if (STRAGGLER_SUFFIX_RE.test(suffix)) {
        moves.push({ from: id, to: prefix });
        break;
      }
    }
  }

  if (moves.length === 0) return 0;

  const moveStmt = db.prepare('UPDATE issues SET series_id = ? WHERE series_id = ?');
  db.exec('BEGIN');
  try {
    for (const m of moves) {
      moveStmt.run(m.to, m.from);
    }
    db.exec('COMMIT');
  } catch (err) {
    db.exec('ROLLBACK');
    throw err;
  }

  refreshAllSeriesStats();
  return moves.length;
}

export function reorganizeCatalog(): { reorganizedIssues: number; seriesCount: number } {
  const rows = db
    .prepare('SELECT * FROM issues WHERE user_override = 0')
    .all() as unknown as IssueRow[];

  const parsed = rows.map((r) =>
    parseIAItem({
      identifier: r.identifier,
      title: r.title,
      date: r.raw_date ?? undefined,
      collection: JSON.parse(r.collections_json || '[]') as string[],
      downloads: r.downloads,
      'access-restricted-item': r.access_restricted === 1 ? 'true' : 'false',
    })
  );

  if (parsed.length > 0) {
    upsertIssues(parsed);
  }
  refreshAllSeriesStats();
  foldObviousStragglers();
  db.exec('DELETE FROM series WHERE issue_count = 0;');

  const countRow = db.prepare('SELECT COUNT(*) as cnt FROM series').get() as { cnt: number };
  return {
    reorganizedIssues: parsed.length,
    seriesCount: countRow?.cnt ?? 0,
  };
}

export function compactDatabase(): { dbBytes: number; walBytes: number; totalBytes: number } {
  db.exec(`
    UPDATE issues SET collections_json = '[]' WHERE LENGTH(collections_json) > 2;
    DROP INDEX IF EXISTS idx_issues_series;
    INSERT INTO series_fts(series_fts) VALUES('optimize');
    VACUUM;
    PRAGMA wal_checkpoint(TRUNCATE);
  `);
  return getDbSizeBytes();
}

export function isPackChecked(identifier: string): boolean {
  const row = db
    .prepare('SELECT identifier FROM unpacked_packs WHERE identifier = ?')
    .get(identifier) as { identifier: string } | undefined;
  return Boolean(row);
}

export function markPackChecked(identifier: string, subfileCount: number): void {
  db.prepare(
    `INSERT INTO unpacked_packs (identifier, subfile_count, checked_at)
     VALUES (?, ?, ?)
     ON CONFLICT(identifier) DO UPDATE SET
       subfile_count = excluded.subfile_count,
       checked_at = excluded.checked_at`
  ).run(identifier, subfileCount, Date.now());
}

export function markPacksCheckedBatch(
  entries: Array<{ identifier: string; subfileCount: number }>
): void {
  if (entries.length === 0) return;
  const now = Date.now();
  const stmt = db.prepare(
    `INSERT INTO unpacked_packs (identifier, subfile_count, checked_at)
     VALUES (?, ?, ?)
     ON CONFLICT(identifier) DO UPDATE SET
       subfile_count = excluded.subfile_count,
       checked_at = excluded.checked_at`
  );
  db.exec('BEGIN');
  try {
    for (const e of entries) {
      stmt.run(e.identifier, e.subfileCount, now);
    }
    db.exec('COMMIT');
  } catch (err) {
    db.exec('ROLLBACK');
    throw err;
  }
}

export function deleteIssueById(identifier: string): void {
  db.prepare('DELETE FROM issues WHERE identifier = ?').run(identifier);
}

export interface PackCandidateRow {
  identifier: string;
  series_id: string;
  title: string;
  downloads: number;
  access_restricted: number;
  collections_json: string;
}

export function getPackCandidates(opts: {
  id?: string;
  limit?: number;
  force?: boolean;
} = {}): PackCandidateRow[] {
  if (opts.id) {
    const row = db
      .prepare(
        `SELECT identifier, series_id, title, downloads, access_restricted, collections_json
         FROM issues WHERE identifier = ?`
      )
      .get(opts.id) as PackCandidateRow | undefined;
    return row ? [row] : [];
  }

  const checkedClause = opts.force
    ? ''
    : 'AND i.identifier NOT IN (SELECT identifier FROM unpacked_packs)';
  const limitClause =
    opts.limit && Number.isFinite(opts.limit) && opts.limit > 0
      ? `LIMIT ${Math.floor(opts.limit)}`
      : '';

  return db
    .prepare(
      `SELECT i.identifier, i.series_id, i.title, i.downloads, i.access_restricted, i.collections_json
       FROM issues i
       LEFT JOIN series s ON s.id = i.series_id
       WHERE i.identifier NOT LIKE '%/%'
         AND (
           i.collections_json LIKE '%magazine_packs%'
           OR (s.ia_collection = 'magazine_packs' AND (i.pub_month IS NULL OR s.issue_count <= 5))
           OR lower(i.title) LIKE '%collection%'
           OR lower(i.title) LIKE '%archive%'
           OR lower(i.title) LIKE '%pack%'
           OR lower(i.title) LIKE '%complete%'
           OR lower(i.title) LIKE '%bundle%'
         )
         ${checkedClause}
       ORDER BY i.downloads DESC
       ${limitClause}`
    )
    .all() as unknown as PackCandidateRow[];
}
