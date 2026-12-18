import fs from 'node:fs';
import path from 'node:path';
import { serve } from '@hono/node-server';
import { serveStatic } from '@hono/node-server/serve-static';
import { Hono } from 'hono';
import {
  findMergeCandidates,
  getAvailableFilters,
  getCatalogInfo,
  getFeaturedSeriesMap,
  getIssueById,
  getIssuesForSeries,
  getSeriesById,
  searchSeriesLocal,
  type SeriesSearchFilters,
} from './catalogReader.js';
import {
  applyCatalogUpdate,
  checkForCatalogUpdate,
  getConfiguredManifestUrl,
} from './catalogUpdater.js';
import { FEATURED_MAGAZINES } from './featured.js';
import {
  clearCache,
  enforceCacheLimits,
  getCacheSettings,
  getCacheStats,
  saveCacheSettings,
} from './services/cache.js';
import { fetchCoverImage, fetchPageImage, getReaderManifest } from './services/iiif.js';
import {
  fetchMagazineGuide,
  fetchWikipediaByTitle,
  searchWikipediaCandidates,
} from './services/wikipedia.js';
import { buildSeriesTimeline } from './timeline.js';
import type { Cadence, TimelineMode } from './types.js';
import {
  clearReadingHistory,
  deleteReadingProgress,
  getProgressMapForIdentifiers,
  getReadingHistoryCount,
  getReadingProgress,
  getRecentReadingRows,
  saveReadingProgress,
  saveUserIssueOverride,
  saveUserSeriesMerge,
  saveUserSeriesSettings,
  saveUserSeriesWiki,
  setAppSetting,
} from './userDb.js';

const app = new Hono();

function decodeParam(val: string): string {
  try {
    return decodeURIComponent(val);
  } catch {
    return val;
  }
}

app.get('/api/health', (c) => {
  return c.json({ ok: true, time: Date.now() });
});

app.get('/api/featured', (c) => {
  const map = getFeaturedSeriesMap();
  const featured = FEATURED_MAGAZINES.map((f) => {
    const local = map.get(f.id);
    return {
      ...f,
      imported: Boolean(local && local.issueCount > 0),
      issueCount: local?.issueCount ?? 0,
      coverIdentifier: local?.coverIdentifier ?? null,
    };
  });
  return c.json({ featured });
});

function parseFiltersFromQuery(c: {
  req: { query: (k: string) => string | undefined };
}): SeriesSearchFilters {
  const minRaw = Number(c.req.query('minIssues') ?? '0');
  return {
    decade: c.req.query('decade') || undefined,
    minIssues: !Number.isNaN(minRaw) && minRaw > 1 ? minRaw : undefined,
    topic: c.req.query('topic') || undefined,
    country: c.req.query('country') || undefined,
    language: c.req.query('language') || undefined,
    publisher: c.req.query('publisher') || undefined,
    openOnly: c.req.query('openOnly') === '1',
  };
}

app.get('/api/filters', (c) => {
  return c.json(getAvailableFilters());
});

app.get('/api/series', (c) => {
  const q = c.req.query('q') ?? '';
  const sortParam = c.req.query('sort');
  const sort =
    sortParam === 'name' || sortParam === 'year' || sortParam === 'issues' ? sortParam : 'popular';
  const filters = parseFiltersFromQuery(c);
  const series = searchSeriesLocal(q, sort, filters);
  return c.json({ series });
});

app.get('/api/series/:id', (c) => {
  const id = c.req.param('id');
  const hideRestricted = c.req.query('hideRestricted') === '1';
  const series = getSeriesById(id);

  if (!series) {
    return c.json({ error: 'Magazine not found in catalog' }, 404);
  }

  const issues = getIssuesForSeries(series.id);
  const timeline = buildSeriesTimeline(series, issues, { hideRestricted });
  const progressMap = getProgressMapForIdentifiers(issues.map((i) => i.identifier));

  return c.json({
    series: {
      ...series,
      wikiFacts: series.wiki_facts_json ? JSON.parse(series.wiki_facts_json) : null,
    },
    timeline,
    progressMap,
  });
});

app.get('/api/series/:id/guide', async (c) => {
  const id = c.req.param('id');
  let series = getSeriesById(id);
  if (!series) {
    return c.json({ error: 'Series not found' }, 404);
  }

  if (series.wiki_status === 'pending') {
    try {
      const guide = await fetchMagazineGuide(series.name, {
        iaCollection: series.ia_collection,
        coverIdentifier: series.cover_identifier,
        issueCount: series.issue_count,
        firstYear: series.first_year,
        lastYear: series.last_year,
        cadence: series.cadence,
      });
      saveUserSeriesWiki(series.id, {
        status: 'matched',
        title: guide.title,
        summary: guide.summary,
        url: guide.url,
        thumbnail: guide.thumbnail,
        wikidataId: guide.wikidataId,
        facts: guide.facts,
      });
      series = getSeriesById(id) ?? series;
    } catch {
      // Leave pending on transient errors
    }
  }

  return c.json({
    series: {
      ...series,
      wikiFacts: series.wiki_facts_json ? JSON.parse(series.wiki_facts_json) : null,
    },
  });
});

app.patch('/api/series/:id', async (c) => {
  const id = c.req.param('id');
  const existing = getSeriesById(id);
  if (!existing) {
    return c.json({ error: 'Series not found' }, 404);
  }
  const body = (await c.req.json()) as {
    name?: string;
    cadence?: Cadence;
    timeline_mode?: TimelineMode;
  };
  saveUserSeriesSettings(id, body);
  const updated = getSeriesById(id)!;
  return c.json({ series: updated });
});

app.get('/api/series/:id/merge-candidates', (c) => {
  const id = c.req.param('id');
  const candidates = findMergeCandidates(id);
  return c.json({ candidates });
});

app.post('/api/series/:id/merge', async (c) => {
  const id = c.req.param('id');
  const target = getSeriesById(id);
  if (!target) {
    return c.json({ error: 'Target series not found' }, 404);
  }
  const body = (await c.req.json()) as { sourceIds?: string[] };
  const sourceIds = Array.isArray(body.sourceIds) ? body.sourceIds : [];
  saveUserSeriesMerge(id, sourceIds);
  return c.json({
    series: getSeriesById(id),
    mergedCount: sourceIds.length,
  });
});

app.get('/api/series/:id/wiki/search', async (c) => {
  const q = c.req.query('q') ?? '';
  if (!q.trim()) return c.json({ candidates: [] });
  const candidates = await searchWikipediaCandidates(q);
  return c.json({ candidates });
});

app.put('/api/series/:id/wiki', async (c) => {
  const id = c.req.param('id');
  const body = (await c.req.json()) as { action: 'assign' | 'unlink' | 'refresh'; title?: string };
  const series = getSeriesById(id);
  if (!series) return c.json({ error: 'Series not found' }, 404);

  if (body.action === 'unlink') {
    saveUserSeriesWiki(id, { status: 'unlinked' });
    return c.json({ series: getSeriesById(id) });
  }

  if (body.action === 'assign' && body.title) {
    const guide = await fetchWikipediaByTitle(body.title);
    if (!guide) return c.json({ error: 'Wikipedia article not found' }, 404);
    saveUserSeriesWiki(id, {
      status: 'matched',
      title: guide.title,
      summary: guide.summary,
      url: guide.url,
      thumbnail: guide.thumbnail,
      wikidataId: guide.wikidataId,
      facts: guide.facts,
    });
    const updated = getSeriesById(id)!;
    return c.json({
      series: {
        ...updated,
        wikiFacts: updated.wiki_facts_json ? JSON.parse(updated.wiki_facts_json) : null,
      },
    });
  }

  const guide = await fetchMagazineGuide(series.name, {
    iaCollection: series.ia_collection,
    coverIdentifier: series.cover_identifier,
    issueCount: series.issue_count,
    firstYear: series.first_year,
    lastYear: series.last_year,
    cadence: series.cadence,
  });
  saveUserSeriesWiki(id, {
    status: 'matched',
    title: guide.title,
    summary: guide.summary,
    url: guide.url,
    thumbnail: guide.thumbnail,
    wikidataId: guide.wikidataId,
    facts: guide.facts,
  });
  const updated = getSeriesById(id)!;
  return c.json({
    series: {
      ...updated,
      wikiFacts: updated.wiki_facts_json ? JSON.parse(updated.wiki_facts_json) : null,
    },
  });
});

app.patch('/api/issues/:identifier', async (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  const existing = getIssueById(identifier);
  if (!existing) return c.json({ error: 'Issue not found' }, 404);

  const body = (await c.req.json()) as {
    pub_year?: number | null;
    pub_month?: number | null;
    pub_month_end?: number | null;
    volume?: number | null;
    issue_number?: number | null;
    is_special?: boolean;
    special_label?: string | null;
  };
  saveUserIssueOverride(identifier, body);
  return c.json({ issue: { ...existing, ...body } });
});

// App settings & cache management
app.get('/api/settings', (c) => {
  return c.json({
    cache: getCacheSettings(),
    cacheStats: getCacheStats(),
    readingHistoryCount: getReadingHistoryCount(),
  });
});

app.put('/api/settings', async (c) => {
  const body = (await c.req.json().catch(() => ({}))) as {
    cache?: { coversLimitMb?: number; pagesLimitMb?: number };
  };
  const cache = saveCacheSettings(body.cache ?? {});
  return c.json({
    cache,
    cacheStats: getCacheStats(),
  });
});

app.post('/api/settings/cache/clear', async (c) => {
  const body = (await c.req.json().catch(() => ({}))) as { target?: string };
  const target =
    body.target === 'covers' || body.target === 'pages' || body.target === 'manifests'
      ? body.target
      : 'all';
  const result = clearCache(target);
  return c.json({
    ...result,
    cacheStats: getCacheStats(),
  });
});

// Catalog status & snapshot updates
app.get('/api/catalog/status', (c) => {
  return c.json({
    ...getCatalogInfo(),
    manifestUrl: getConfiguredManifestUrl(),
  });
});

app.put('/api/catalog/settings', async (c) => {
  const body = (await c.req.json()) as { manifestUrl?: string };
  if (body.manifestUrl !== undefined) {
    setAppSetting('catalog_manifest_url', body.manifestUrl.trim());
  }
  return c.json({ manifestUrl: getConfiguredManifestUrl() });
});

app.post('/api/catalog/check', async (c) => {
  const body = (await c.req.json().catch(() => ({}))) as { manifestUrl?: string };
  try {
    const result = await checkForCatalogUpdate(body.manifestUrl);
    return c.json(result);
  } catch (err) {
    return c.json(
      { error: err instanceof Error ? err.message : 'Unable to check catalog manifest' },
      502
    );
  }
});

app.post('/api/catalog/update', async (c) => {
  const body = (await c.req.json().catch(() => ({}))) as { manifestUrl?: string };
  try {
    const result = await applyCatalogUpdate(body.manifestUrl);
    return c.json(result);
  } catch (err) {
    return c.json(
      { error: err instanceof Error ? err.message : 'Catalog update failed' },
      502
    );
  }
});

app.get('/api/reading/recent', (c) => {
  const showAll = c.req.query('all') === '1';
  const limitRaw = Number(c.req.query('limit') ?? '8') || 8;
  const limit = Math.max(1, Math.min(100, limitRaw));
  const rows = showAll ? getRecentReadingRows() : getRecentReadingRows(limit);
  const recent = rows
    .map((r) => {
      const iss = getIssueById(r.identifier);
      if (!iss) return null;
      const ser = getSeriesById(iss.series_id);
      return {
        ...r,
        title: iss.title,
        series_id: iss.series_id,
        series_name: ser?.name ?? iss.series_id,
        pub_year: iss.pub_year,
        pub_month: iss.pub_month,
      };
    })
    .filter((v): v is NonNullable<typeof v> => Boolean(v));
  return c.json({ recent, totalCount: getReadingHistoryCount() });
});

app.delete('/api/reading/:identifier', (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  const deleted = deleteReadingProgress(identifier);
  return c.json({ deleted, totalCount: getReadingHistoryCount() });
});

app.delete('/api/reading', (c) => {
  const deletedCount = clearReadingHistory();
  return c.json({ deletedCount });
});

app.get('/api/reader/:identifier/manifest', async (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  const issue = getIssueById(identifier);
  const progress = getReadingProgress(identifier);

  try {
    const manifest = await getReaderManifest(identifier);
    return c.json({
      manifest,
      issue: issue ?? null,
      progress: progress
        ? {
            currentPage: progress.current_page,
            totalPages: progress.total_pages,
            bookmarks: JSON.parse(progress.bookmarks_json) as number[],
          }
        : { currentPage: 0, totalPages: manifest.pageCount, bookmarks: [] },
    });
  } catch (err) {
    return c.json(
      {
        error: err instanceof Error ? err.message : 'Manifest unavailable',
        issue: issue ?? null,
        accessRestricted: issue?.access_restricted === 1,
      },
      502
    );
  }
});

app.get('/api/reader/:identifier/page/:pageIndex', async (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  const pageIndex = Number(c.req.param('pageIndex'));
  const width = Number(c.req.query('w') ?? '1200') || 1200;

  if (Number.isNaN(pageIndex) || pageIndex < 0) {
    return c.json({ error: 'Invalid page index' }, 400);
  }

  try {
    const { buffer, contentType } = await fetchPageImage(identifier, pageIndex, width);
    return c.body(new Uint8Array(buffer), 200, {
      'Content-Type': contentType,
      'Cache-Control': 'public, max-age=604800',
    });
  } catch (err) {
    return c.json({ error: err instanceof Error ? err.message : 'Page fetch failed' }, 502);
  }
});

app.put('/api/reader/:identifier/progress', async (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  const body = (await c.req.json()) as {
    currentPage: number;
    totalPages: number;
    bookmarks?: number[];
  };
  const saved = saveReadingProgress(
    identifier,
    body.currentPage ?? 0,
    body.totalPages ?? 0,
    body.bookmarks
  );
  return c.json({
    progress: {
      currentPage: saved.current_page,
      totalPages: saved.total_pages,
      bookmarks: JSON.parse(saved.bookmarks_json) as number[],
    },
  });
});

app.get('/api/img/:identifier', async (c) => {
  const identifier = decodeParam(c.req.param('identifier'));
  try {
    const { buffer, contentType, isFallback } = await fetchCoverImage(identifier);
    return c.body(new Uint8Array(buffer), 200, {
      'Content-Type': contentType,
      'Cache-Control': isFallback ? 'public, max-age=300' : 'public, max-age=604800',
    });
  } catch {
    return c.text('Cover not found', 404);
  }
});

// Serve built client in production
const clientDist = path.resolve(import.meta.dirname, '..', '..', 'client', 'dist');
if (fs.existsSync(clientDist)) {
  app.use('/*', async (c, next) => {
    await next();
    if (c.req.path === '/' || c.req.path === '/index.html' || c.req.path === '/sw.js') {
      c.header('Cache-Control', 'no-cache');
    }
  });
  app.use('/*', serveStatic({ root: clientDist }));
  app.get('*', (c) => {
    const html = fs.readFileSync(path.join(clientDist, 'index.html'), 'utf8');
    c.header('Cache-Control', 'no-cache');
    return c.html(html);
  });
}

enforceCacheLimits();

const port = Number(process.env.PORT ?? 3001);
const host = process.env.HOST ?? '127.0.0.1';
console.log(`ArchiveReader API listening on http://${host}:${port}`);
serve({ fetch: app.fetch, port, hostname: host });
