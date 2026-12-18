import { DatabaseSync } from 'node:sqlite';
import fs from 'node:fs';
import { CATALOG_DB_PATH, LEGACY_DB_PATH } from './paths.js';
import { normalizeLanguage } from './services/language.js';
import type { IssueRow, SeriesRow } from './types.js';
import {
  getMergedSourceIdsSet,
  getSourcesMergedInto,
  getUserIssueOverridesMap,
  getUserSeriesPref,
} from './userDb.js';

let catalogDb: DatabaseSync | null = null;
let languageReverseMap: Map<string, string[]> | null = null;

function ensureCatalogFile(): void {
  if (!fs.existsSync(CATALOG_DB_PATH) && fs.existsSync(LEGACY_DB_PATH)) {
    try {
      const legacy = new DatabaseSync(LEGACY_DB_PATH);
      legacy.exec('PRAGMA wal_checkpoint(TRUNCATE);');
      legacy.close();
    } catch {
      // ignore
    }
    fs.copyFileSync(LEGACY_DB_PATH, CATALOG_DB_PATH);
  }
}

export function getCatalogDb(): DatabaseSync | null {
  if (catalogDb) return catalogDb;
  ensureCatalogFile();
  if (!fs.existsSync(CATALOG_DB_PATH)) return null;
  catalogDb = new DatabaseSync(CATALOG_DB_PATH, { readOnly: true });
  catalogDb.exec('PRAGMA busy_timeout = 10000;');
  return catalogDb;
}

export function closeCatalogDb(): void {
  languageReverseMap = null;
  if (catalogDb) {
    try {
      catalogDb.close();
    } catch {
      // ignore
    }
    catalogDb = null;
  }
}

export function reloadCatalogDb(): DatabaseSync | null {
  closeCatalogDb();
  return getCatalogDb();
}

export function getCatalogInfo(): {
  available: boolean;
  version: string | null;
  builtAt: number | null;
  lastFullSyncDate: string | null;
  issueCount: number;
  seriesCount: number;
  seriesCountOver5: number;
  dbSizeBytes: number;
} {
  const db = getCatalogDb();
  const dbSizeBytes = fs.existsSync(CATALOG_DB_PATH) ? fs.statSync(CATALOG_DB_PATH).size : 0;
  if (!db) {
    return {
      available: false,
      version: null,
      builtAt: null,
      lastFullSyncDate: null,
      issueCount: 0,
      seriesCount: 0,
      seriesCountOver5: 0,
      dbSizeBytes: 0,
    };
  }

  const getMeta = (key: string): string | null => {
    try {
      const row = db.prepare('SELECT value FROM sync_state WHERE key = ?').get(key) as
        | { value: string }
        | undefined;
      return row ? row.value : null;
    } catch {
      return null;
    }
  };

  const iss = db.prepare('SELECT COUNT(*) as cnt FROM issues').get() as { cnt: number };
  const ser = db.prepare('SELECT COUNT(*) as cnt FROM series WHERE issue_count > 0').get() as {
    cnt: number;
  };
  const serOver5 = db.prepare('SELECT COUNT(*) as cnt FROM series WHERE issue_count > 5').get() as {
    cnt: number;
  };
  const builtAtRaw = getMeta('catalog_built_at') ?? getMeta('scrape_last_at');

  return {
    available: true,
    version: getMeta('catalog_version'),
    builtAt: builtAtRaw ? Number(builtAtRaw) : null,
    lastFullSyncDate: getMeta('last_full_sync_date'),
    issueCount: iss?.cnt ?? 0,
    seriesCount: ser?.cnt ?? 0,
    seriesCountOver5: serOver5?.cnt ?? 0,
    dbSizeBytes,
  };
}

function overlaySeriesPref(row: SeriesRow): SeriesRow {
  const pref = getUserSeriesPref(row.id);
  if (!pref) return { ...row };
  return {
    ...row,
    name: pref.name ?? row.name,
    cadence: pref.cadence ?? row.cadence,
    timeline_mode: pref.timeline_mode ?? row.timeline_mode,
    wiki_status: pref.wiki_status ?? row.wiki_status,
    wiki_title: pref.wiki_title ?? row.wiki_title,
    wiki_summary: pref.wiki_summary ?? row.wiki_summary,
    wiki_url: pref.wiki_url ?? row.wiki_url,
    wiki_thumbnail: pref.wiki_thumbnail ?? row.wiki_thumbnail,
    wiki_wikidata_id: pref.wiki_wikidata_id ?? row.wiki_wikidata_id,
    wiki_facts_json: pref.wiki_facts_json ?? row.wiki_facts_json,
    topics: pref.topics ?? row.topics,
    country: pref.country ?? row.country,
    language: pref.language ?? row.language,
  };
}

export function getSeriesById(id: string): SeriesRow | undefined {
  const db = getCatalogDb();
  if (!db) return undefined;
  const row = db.prepare('SELECT * FROM series WHERE id = ?').get(id) as SeriesRow | undefined;
  return row ? overlaySeriesPref(row) : undefined;
}

export function getIssuesForSeries(seriesId: string): IssueRow[] {
  const db = getCatalogDb();
  if (!db) return [];
  const mergedSources = getSourcesMergedInto(seriesId);
  const allSeriesIds = [seriesId, ...mergedSources];
  const placeholders = allSeriesIds.map(() => '?').join(', ');

  const rows = db
    .prepare(
      `SELECT * FROM issues
       WHERE series_id IN (${placeholders})
       ORDER BY COALESCE(pub_year, 9999) ASC, COALESCE(pub_month, 99) ASC, COALESCE(issue_number, 999999) ASC, downloads DESC`
    )
    .all(...allSeriesIds) as unknown as IssueRow[];

  const overrides = getUserIssueOverridesMap(rows.map((r) => r.identifier));
  return rows.map((r) => {
    const ov = overrides.get(r.identifier);
    if (!ov) return { ...r };
    return {
      ...r,
      pub_year: ov.pub_year !== null ? ov.pub_year : r.pub_year,
      pub_month: ov.pub_month !== null ? ov.pub_month : r.pub_month,
      pub_month_end: ov.pub_month_end !== null ? ov.pub_month_end : r.pub_month_end,
      volume: ov.volume !== null ? ov.volume : r.volume,
      issue_number: ov.issue_number !== null ? ov.issue_number : r.issue_number,
      is_special: ov.is_special !== null ? ov.is_special : r.is_special,
      special_label: ov.special_label !== null ? ov.special_label : r.special_label,
    };
  });
}

export function getIssueById(identifier: string): IssueRow | undefined {
  const db = getCatalogDb();
  if (!db) return undefined;
  const row = db.prepare('SELECT * FROM issues WHERE identifier = ?').get(identifier) as
    | IssueRow
    | undefined;
  return row ? { ...row } : undefined;
}

export interface SeriesSearchFilters {
  decade?: string;
  minIssues?: number;
  topic?: string;
  country?: string;
  language?: string;
  publisher?: string;
  openOnly?: boolean;
}

export function searchSeriesLocal(
  query: string,
  sort: 'popular' | 'name' | 'issues' | 'year' = 'popular',
  filters: SeriesSearchFilters = {}
): SeriesRow[] {
  const db = getCatalogDb();
  if (!db) return [];

  const trimmed = query.trim();
  const orderBy =
    sort === 'name'
      ? 's.sort_name ASC'
      : sort === 'year'
      ? 'COALESCE(s.first_year, 9999) ASC, s.sort_name ASC'
      : sort === 'issues'
      ? 's.issue_count DESC, s.sort_name ASC'
      : 's.total_downloads DESC, s.issue_count DESC';

  const whereClauses: string[] = ['s.issue_count > 0'];
  const params: Array<string | number> = [];

  if (filters.openOnly) {
    whereClauses.push('s.open_issue_count > 0');
  }
  if (filters.minIssues && filters.minIssues > 1) {
    whereClauses.push('s.issue_count >= ?');
    params.push(filters.minIssues);
  }
  if (filters.decade) {
    if (filters.decade === 'pre1950') {
      whereClauses.push('s.first_year IS NOT NULL AND s.first_year < 1950');
    } else if (filters.decade === '2020') {
      whereClauses.push('COALESCE(s.last_year, s.first_year) >= 2020');
    } else {
      const dec = Number(filters.decade);
      if (!Number.isNaN(dec)) {
        whereClauses.push(
          's.first_year IS NOT NULL AND s.first_year <= ? AND COALESCE(s.last_year, s.first_year) >= ?'
        );
        params.push(dec + 9, dec);
      }
    }
  }
  if (filters.topic) {
    whereClauses.push(
      "(LOWER(COALESCE(s.topics, '')) LIKE ? OR LOWER(COALESCE(s.description, '')) LIKE ?)"
    );
    const pat = `%${filters.topic.toLowerCase()}%`;
    params.push(pat, pat);
  }
  if (filters.country) {
    whereClauses.push("LOWER(COALESCE(s.country, '')) LIKE ?");
    params.push(`%${filters.country.toLowerCase()}%`);
  }
  if (filters.language) {
    const normLang = normalizeLanguage(filters.language) ?? filters.language.trim();
    const rawValues = getLanguageReverseMap(db).get(normLang.toLowerCase());
    if (rawValues && rawValues.length > 0) {
      const placeholders = rawValues.map(() => '?').join(', ');
      whereClauses.push(`s.language IN (${placeholders})`);
      params.push(...rawValues);
    } else {
      whereClauses.push("LOWER(COALESCE(s.language, '')) LIKE ?");
      params.push(`%${filters.language.toLowerCase()}%`);
    }
  }
  if (filters.publisher) {
    whereClauses.push("LOWER(COALESCE(s.publisher, '')) LIKE ?");
    params.push(`%${filters.publisher.toLowerCase()}%`);
  }

  const whereSql = whereClauses.join(' AND ');
  const mergedAway = getMergedSourceIdsSet();

  let rows: SeriesRow[];
  if (!trimmed) {
    rows = db
      .prepare(`SELECT * FROM series s WHERE ${whereSql} ORDER BY ${orderBy} LIMIT 220`)
      .all(...params) as unknown as SeriesRow[];
  } else {
    const tokens = trimmed
      .replace(/[^\p{L}\p{N}\s]/gu, ' ')
      .split(/\s+/)
      .filter(Boolean)
      .map((t) => `${t}*`)
      .join(' ');

    if (!tokens) {
      rows = db
        .prepare(`SELECT * FROM series s WHERE ${whereSql} AND s.name LIKE ? ORDER BY ${orderBy} LIMIT 120`)
        .all(...params, `%${trimmed}%`) as unknown as SeriesRow[];
    } else {
      try {
        rows = db
          .prepare(
            `SELECT s.* FROM series s
             JOIN series_fts f ON s.id = f.series_id
             WHERE series_fts MATCH ? AND ${whereSql}
             ORDER BY ${orderBy}
             LIMIT 120`
          )
          .all(tokens, ...params) as unknown as SeriesRow[];
      } catch {
        rows = db
          .prepare(`SELECT * FROM series s WHERE ${whereSql} AND s.name LIKE ? ORDER BY ${orderBy} LIMIT 120`)
          .all(...params, `%${trimmed}%`) as unknown as SeriesRow[];
      }
    }
  }

  return rows.filter((r) => !mergedAway.has(r.id)).map(overlaySeriesPref);
}

function getLanguageReverseMap(db: DatabaseSync): Map<string, string[]> {
  if (languageReverseMap) return languageReverseMap;
  const map = new Map<string, string[]>();
  const rows = db
    .prepare(
      "SELECT DISTINCT language as val FROM series WHERE language IS NOT NULL AND language != '' AND issue_count > 0"
    )
    .all() as Array<{ val: string }>;

  for (const r of rows) {
    const seenForRow = new Set<string>();
    for (const part of r.val.split(',')) {
      const norm = normalizeLanguage(part);
      if (!norm) continue;
      const key = norm.toLowerCase();
      if (seenForRow.has(key)) continue;
      seenForRow.add(key);
      const list = map.get(key) ?? [];
      list.push(r.val);
      map.set(key, list);
    }
  }
  languageReverseMap = map;
  return map;
}

export function getAvailableFilters(): {
  topics: string[];
  countries: string[];
  languages: string[];
  publishers: string[];
} {
  const db = getCatalogDb();
  if (!db) {
    return { topics: [], countries: [], languages: [], publishers: [] };
  }

  const countFacets = (col: 'topics' | 'country' | 'publisher'): string[] => {
    const rows = db
      .prepare(`SELECT ${col} as val FROM series WHERE ${col} IS NOT NULL AND ${col} != '' AND issue_count > 0`)
      .all() as Array<{ val: string }>;
    const freq = new Map<string, number>();
    for (const r of rows) {
      for (const part of r.val.split(',')) {
        const clean = part.trim();
        if (clean.length >= 2) {
          freq.set(clean, (freq.get(clean) ?? 0) + 1);
        }
      }
    }
    return Array.from(freq.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 30)
      .map((e) => e[0]);
  };

  const countNormalizedLanguages = (): string[] => {
    const rows = db
      .prepare(
        "SELECT language as val FROM series WHERE language IS NOT NULL AND language != '' AND issue_count > 0"
      )
      .all() as Array<{ val: string }>;
    const freq = new Map<string, number>();
    for (const r of rows) {
      const seenInSeries = new Set<string>();
      for (const part of r.val.split(',')) {
        const norm = normalizeLanguage(part);
        if (!norm || seenInSeries.has(norm)) continue;
        seenInSeries.add(norm);
        freq.set(norm, (freq.get(norm) ?? 0) + 1);
      }
    }
    return Array.from(freq.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 30)
      .map((e) => e[0]);
  };

  return {
    topics: countFacets('topics'),
    countries: countFacets('country'),
    languages: countNormalizedLanguages(),
    publishers: countFacets('publisher'),
  };
}

export function findMergeCandidates(seriesId: string): SeriesRow[] {
  const db = getCatalogDb();
  if (!db) return [];
  const current = getSeriesById(seriesId);
  if (!current) return [];

  const mergedAway = getMergedSourceIdsSet();
  const seen = new Set<string>([seriesId]);
  const results: SeriesRow[] = [];

  const prefixRows = db
    .prepare(
      `SELECT * FROM series
       WHERE id != ? AND issue_count > 0
         AND (id LIKE ? OR ? LIKE id || '-%')
       ORDER BY issue_count DESC
       LIMIT 16`
    )
    .all(seriesId, `${seriesId}-%`, seriesId) as unknown as SeriesRow[];

  for (const r of prefixRows) {
    if (!seen.has(r.id) && !mergedAway.has(r.id)) {
      seen.add(r.id);
      results.push({ ...r });
    }
  }

  const words = current.name
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .split(/\s+/)
    .filter((w) => w.length >= 3 && !/^(the|and|for|magazine)$/i.test(w))
    .slice(0, 2);

  if (words.length > 0 && results.length < 12) {
    const ftsQuery = words.map((w) => `${w}*`).join(' AND ');
    try {
      const ftsRows = db
        .prepare(
          `SELECT s.* FROM series s
           JOIN series_fts f ON s.id = f.series_id
           WHERE series_fts MATCH ? AND s.id != ? AND s.issue_count > 0
           ORDER BY s.issue_count DESC
           LIMIT 16`
        )
        .all(ftsQuery, seriesId) as unknown as SeriesRow[];

      for (const r of ftsRows) {
        if (!seen.has(r.id) && !mergedAway.has(r.id) && results.length < 12) {
          seen.add(r.id);
          results.push({ ...r });
        }
      }
    } catch {
      // ignore
    }
  }

  return results.sort((a, b) => b.issue_count - a.issue_count).slice(0, 12);
}

export function getFeaturedSeriesMap(): Map<
  string,
  { issueCount: number; coverIdentifier: string | null }
> {
  const db = getCatalogDb();
  const map = new Map<string, { issueCount: number; coverIdentifier: string | null }>();
  if (!db) return map;

  const rows = db
    .prepare('SELECT id, issue_count, cover_identifier FROM series WHERE issue_count > 0')
    .all() as Array<{ id: string; issue_count: number; cover_identifier: string | null }>;
  for (const r of rows) {
    map.set(r.id, { issueCount: r.issue_count, coverIdentifier: r.cover_identifier });
  }
  return map;
}
