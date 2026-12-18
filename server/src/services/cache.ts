import fs from 'node:fs';
import path from 'node:path';
import { CACHE_COVERS_DIR, CACHE_MANIFESTS_DIR, CACHE_PAGES_DIR } from '../paths.js';
import { getAppSetting, setAppSetting } from '../userDb.js';

export const DEFAULT_COVERS_CACHE_MB = 250;
export const DEFAULT_PAGES_CACHE_MB = 250;
export const MAX_CACHE_LIMIT_MB = 10240;

const KEY_COVERS_LIMIT_MB = 'cache_covers_limit_mb';
const KEY_PAGES_LIMIT_MB = 'cache_pages_limit_mb';

export interface CacheSettings {
  coversLimitMb: number;
  pagesLimitMb: number;
}

export interface CacheDirStats {
  fileCount: number;
  totalBytes: number;
}

export interface CacheStats {
  covers: CacheDirStats;
  pages: CacheDirStats;
  manifests: CacheDirStats;
  totalBytes: number;
}

function clampLimitMb(val: unknown, fallback: number): number {
  const num = typeof val === 'number' ? val : Number(val);
  if (!Number.isFinite(num) || Number.isNaN(num)) {
    return fallback;
  }
  return Math.max(0, Math.min(MAX_CACHE_LIMIT_MB, Math.round(num)));
}

export function getCacheSettings(): CacheSettings {
  const rawCovers = getAppSetting(KEY_COVERS_LIMIT_MB);
  const rawPages = getAppSetting(KEY_PAGES_LIMIT_MB);
  return {
    coversLimitMb: rawCovers !== null ? clampLimitMb(rawCovers, DEFAULT_COVERS_CACHE_MB) : DEFAULT_COVERS_CACHE_MB,
    pagesLimitMb: rawPages !== null ? clampLimitMb(rawPages, DEFAULT_PAGES_CACHE_MB) : DEFAULT_PAGES_CACHE_MB,
  };
}

export function saveCacheSettings(patch: Partial<CacheSettings>): CacheSettings {
  const current = getCacheSettings();
  const next: CacheSettings = {
    coversLimitMb:
      patch.coversLimitMb !== undefined
        ? clampLimitMb(patch.coversLimitMb, current.coversLimitMb)
        : current.coversLimitMb,
    pagesLimitMb:
      patch.pagesLimitMb !== undefined
        ? clampLimitMb(patch.pagesLimitMb, current.pagesLimitMb)
        : current.pagesLimitMb,
  };
  setAppSetting(KEY_COVERS_LIMIT_MB, String(next.coversLimitMb));
  setAppSetting(KEY_PAGES_LIMIT_MB, String(next.pagesLimitMb));
  enforceCacheLimits();
  return next;
}

export function getDirStats(dir: string): CacheDirStats {
  if (!fs.existsSync(dir)) {
    return { fileCount: 0, totalBytes: 0 };
  }
  let fileCount = 0;
  let totalBytes = 0;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isFile()) continue;
    try {
      const stat = fs.statSync(path.join(dir, entry.name));
      fileCount++;
      totalBytes += stat.size;
    } catch {
      // ignore files removed concurrently
    }
  }
  return { fileCount, totalBytes };
}

export function getCacheStats(): CacheStats {
  const covers = getDirStats(CACHE_COVERS_DIR);
  const pages = getDirStats(CACHE_PAGES_DIR);
  const manifests = getDirStats(CACHE_MANIFESTS_DIR);
  return {
    covers,
    pages,
    manifests,
    totalBytes: covers.totalBytes + pages.totalBytes + manifests.totalBytes,
  };
}

export function touchCacheFile(filePath: string): void {
  try {
    const stat = fs.statSync(filePath);
    const nowMs = Date.now();
    if (nowMs - stat.mtimeMs > 60_000) {
      const now = new Date(nowMs);
      fs.utimesSync(filePath, now, now);
    }
  } catch {
    // best-effort LRU touch
  }
}

export function pruneDirToLimit(
  dir: string,
  maxBytes: number
): { deletedFiles: number; freedBytes: number } {
  if (!fs.existsSync(dir)) {
    return { deletedFiles: 0, freedBytes: 0 };
  }

  const files: Array<{ fullPath: string; size: number; mtimeMs: number }> = [];
  let totalBytes = 0;

  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const fullPath = path.join(dir, entry.name);
    try {
      const stat = fs.statSync(fullPath);
      files.push({ fullPath, size: stat.size, mtimeMs: stat.mtimeMs });
      totalBytes += stat.size;
    } catch {
      // ignore files removed concurrently
    }
  }

  if (maxBytes <= 0) {
    let deletedFiles = 0;
    let freedBytes = 0;
    for (const f of files) {
      try {
        fs.unlinkSync(f.fullPath);
        deletedFiles++;
        freedBytes += f.size;
      } catch {
        // ignore
      }
    }
    return { deletedFiles, freedBytes };
  }

  if (totalBytes <= maxBytes) {
    return { deletedFiles: 0, freedBytes: 0 };
  }

  files.sort((a, b) => a.mtimeMs - b.mtimeMs);
  let deletedFiles = 0;
  let freedBytes = 0;

  for (const f of files) {
    if (totalBytes <= maxBytes) break;
    try {
      fs.unlinkSync(f.fullPath);
      totalBytes -= f.size;
      deletedFiles++;
      freedBytes += f.size;
    } catch {
      // ignore
    }
  }

  return { deletedFiles, freedBytes };
}

export function enforceCacheLimits(): void {
  const settings = getCacheSettings();
  pruneDirToLimit(CACHE_COVERS_DIR, settings.coversLimitMb * 1024 * 1024);
  pruneDirToLimit(CACHE_PAGES_DIR, settings.pagesLimitMb * 1024 * 1024);
}

const pruneState: Record<
  'covers' | 'pages',
  { writes: number; lastPruneAt: number; timer: ReturnType<typeof setTimeout> | null }
> = {
  covers: { writes: 0, lastPruneAt: 0, timer: null },
  pages: { writes: 0, lastPruneAt: 0, timer: null },
};

function runPrune(kind: 'covers' | 'pages'): void {
  const state = pruneState[kind];
  state.writes = 0;
  state.lastPruneAt = Date.now();
  if (state.timer) {
    clearTimeout(state.timer);
    state.timer = null;
  }
  const settings = getCacheSettings();
  if (kind === 'covers') {
    pruneDirToLimit(CACHE_COVERS_DIR, settings.coversLimitMb * 1024 * 1024);
  } else {
    pruneDirToLimit(CACHE_PAGES_DIR, settings.pagesLimitMb * 1024 * 1024);
  }
}

export function scheduleCachePrune(kind: 'covers' | 'pages'): void {
  const state = pruneState[kind];
  state.writes++;
  const elapsed = Date.now() - state.lastPruneAt;

  if (state.writes >= 25 || elapsed >= 30_000) {
    runPrune(kind);
    return;
  }

  if (!state.timer) {
    state.timer = setTimeout(() => {
      runPrune(kind);
    }, 5_000);
    state.timer.unref?.();
  }
}

export function clearCache(
  target: 'covers' | 'pages' | 'manifests' | 'all'
): { deletedFiles: number; freedBytes: number } {
  const dirs: string[] = [];
  if (target === 'covers' || target === 'all') dirs.push(CACHE_COVERS_DIR);
  if (target === 'pages' || target === 'all') dirs.push(CACHE_PAGES_DIR);
  if (target === 'manifests' || target === 'all') dirs.push(CACHE_MANIFESTS_DIR);

  let deletedFiles = 0;
  let freedBytes = 0;
  for (const dir of dirs) {
    const res = pruneDirToLimit(dir, 0);
    deletedFiles += res.deletedFiles;
    freedBytes += res.freedBytes;
  }
  return { deletedFiles, freedBytes };
}
