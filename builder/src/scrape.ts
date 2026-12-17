import {
  applySeriesMetadataBatch,
  compactDatabase,
  getCatalogCounts,
  getSyncState,
  refreshAllSeriesStats,
  reorganizeCatalog,
  setSyncState,
  upsertIssues,
} from './catalogDb.js';
import { parseIAItem } from './parser.js';
import { fetchWithRetry, sleep } from './rateLimit.js';
import type { RawIAItem } from './types.js';
import { runUnpackPacks } from './unpack.js';

const USER_AGENT = 'ArchiveReaderBuilder/1.0 (https://localhost; catalog builder)';

function todayIsoDate(): string {
  return new Date().toISOString().slice(0, 10);
}

function daysAgoIsoDate(days: number): string {
  return new Date(Date.now() - days * 86_400_000).toISOString().slice(0, 10);
}

export async function runScrape(opts: {
  mode: 'incremental' | 'full' | 'backfill';
  resetCursor?: boolean;
}): Promise<void> {
  const mode = opts.mode;
  if (opts.resetCursor) {
    setSyncState('scrape_cursor', '');
    setSyncState('scrape_imported', '0');
  }

  const today = todayIsoDate();
  let totalImported = mode === 'full' ? Number(getSyncState('scrape_imported') ?? '0') : 0;
  let cursor = mode === 'full' ? getSyncState('scrape_cursor') : null;
  let importedThisRun = 0;

  const sinceDate = getSyncState('last_full_sync_date') || daysAgoIsoDate(7);
  const query =
    mode === 'incremental'
      ? `collection:magazine_rack AND NOT mediatype:collection AND indexdate:[${sinceDate} TO *]`
      : 'collection:magazine_rack AND NOT mediatype:collection';

  const fields =
    mode === 'backfill'
      ? 'identifier,title,collection,subject,language,publisher'
      : 'identifier,title,date,collection,downloads,access-restricted-item,subject,language,publisher';

  console.log(`[builder] Starting ${mode} scrape...`);

  while (true) {
    const params = new URLSearchParams({ q: query, fields, count: '10000' });
    if (cursor) params.set('cursor', cursor);

    const url = `https://archive.org/services/search/v1/scrape?${params.toString()}`;
    const res = await fetchWithRetry(url, {
      headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
      signal: AbortSignal.timeout(60_000),
    });
    if (!res.ok) {
      throw new Error(`IA Scrape API HTTP ${res.status}`);
    }

    const data = (await res.json()) as {
      items?: RawIAItem[];
      cursor?: string;
      total?: number;
    };

    const items = data.items ?? [];
    if (items.length === 0) {
      if (mode === 'full') {
        setSyncState('scrape_cursor', '');
        setSyncState('last_full_sync_date', today);
      } else if (mode === 'incremental') {
        setSyncState('last_full_sync_date', today);
      }
      break;
    }

    const parsed = items.map(parseIAItem);
    if (mode === 'backfill') {
      applySeriesMetadataBatch(
        parsed.map((p) => ({
          seriesSlug: p.seriesSlug,
          topics: p.topics,
          language: p.language,
          publisher: p.publisher,
        }))
      );
    } else {
      upsertIssues(parsed);
    }

    importedThisRun += parsed.length;
    totalImported += parsed.length;
    cursor = data.cursor ?? null;

    if (mode === 'full') {
      setSyncState('scrape_imported', String(totalImported));
      setSyncState('scrape_cursor', cursor ?? '');
    }
    setSyncState('scrape_last_at', String(Date.now()));

    console.log(
      `[builder] ${mode}: +${parsed.length} items (run total: ${importedThisRun.toLocaleString()}, remaining est: ${data.total?.toLocaleString() ?? '?'})`
    );

    if (!cursor) {
      if (mode === 'full' || mode === 'incremental') {
        setSyncState('last_full_sync_date', today);
      }
      break;
    }

    await sleep(1500);
  }

  if (mode !== 'backfill') {
    const unpackRes = await runUnpackPacks();
    if (importedThisRun > 0 || unpackRes.unpackedPacks > 0) {
      console.log('[builder] Re-organizing & refreshing FTS5 index...');
      reorganizeCatalog();
      console.log('[builder] Compacting catalog.db...');
      const size = compactDatabase();
      const counts = getCatalogCounts();
      console.log(
        `[builder] Done: ${counts.issueCount.toLocaleString()} issues across ${counts.seriesCount.toLocaleString()} magazines (${(
          size.totalBytes /
          (1024 * 1024)
        ).toFixed(1)} MB)`
      );
    } else {
      console.log('[builder] No new items or packs found.');
    }
  } else if (importedThisRun > 0) {
    console.log('[builder] Refreshing series stats & FTS5 index...');
    refreshAllSeriesStats();
    console.log('[builder] Compacting catalog.db...');
    const size = compactDatabase();
    const counts = getCatalogCounts();
    console.log(
      `[builder] Done: ${counts.issueCount.toLocaleString()} issues across ${counts.seriesCount.toLocaleString()} magazines (${(
        size.totalBytes /
        (1024 * 1024)
      ).toFixed(1)} MB)`
    );
  } else {
    console.log('[builder] No new items found.');
  }
}
