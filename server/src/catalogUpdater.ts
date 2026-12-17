import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import zlib from 'node:zlib';
import { closeCatalogDb, getCatalogInfo, reloadCatalogDb } from './catalogReader.js';
import { CATALOG_DB_PATH, RELEASES_DIR } from './paths.js';
import { fetchWithRetry } from './services/rateLimit.js';
import { getAppSetting } from './userDb.js';

export interface RemoteCatalogManifest {
  version: string;
  builtAt: number;
  issueCount: number;
  seriesCount: number;
  uncompressedBytes: number;
  compressedBytes: number;
  sha256: string;
  fileName: string;
  url: string;
}

export function getConfiguredManifestUrl(): string {
  return (
    getAppSetting('catalog_manifest_url') ||
    process.env.CATALOG_MANIFEST_URL ||
    path.join(RELEASES_DIR, 'catalog-manifest.json')
  );
}

async function readManifest(source: string): Promise<RemoteCatalogManifest> {
  if (/^https?:\/\//i.test(source)) {
    const res = await fetchWithRetry(source, {
      headers: { Accept: 'application/json' },
      signal: AbortSignal.timeout(15_000),
    });
    if (!res.ok) {
      throw new Error(`Manifest HTTP ${res.status}`);
    }
    return (await res.json()) as RemoteCatalogManifest;
  }

  if (!fs.existsSync(source)) {
    throw new Error(`Local manifest not found at ${source}`);
  }
  return JSON.parse(fs.readFileSync(source, 'utf8')) as RemoteCatalogManifest;
}

export async function checkForCatalogUpdate(overrideUrl?: string): Promise<{
  manifestUrl: string;
  currentVersion: string | null;
  remote: RemoteCatalogManifest;
  updateAvailable: boolean;
}> {
  const manifestUrl = overrideUrl?.trim() || getConfiguredManifestUrl();
  const remote = await readManifest(manifestUrl);
  const current = getCatalogInfo();
  const updateAvailable = !current.available || current.version !== remote.version;
  return {
    manifestUrl,
    currentVersion: current.version,
    remote,
    updateAvailable,
  };
}

export async function applyCatalogUpdate(overrideUrl?: string): Promise<{
  version: string;
  issueCount: number;
  seriesCount: number;
}> {
  const manifestUrl = overrideUrl?.trim() || getConfiguredManifestUrl();
  const remote = await readManifest(manifestUrl);

  const gzUrl = /^https?:\/\//i.test(remote.url)
    ? remote.url
    : /^https?:\/\//i.test(manifestUrl)
    ? new URL(remote.url, manifestUrl).toString()
    : path.resolve(path.dirname(manifestUrl), remote.url);

  const tmpGzPath = `${CATALOG_DB_PATH}.gz.tmp`;
  const tmpDbPath = `${CATALOG_DB_PATH}.tmp`;

  try {
    if (/^https?:\/\//i.test(gzUrl)) {
      const res = await fetchWithRetry(gzUrl, { signal: AbortSignal.timeout(180_000) });
      if (!res.ok || !res.body) {
        throw new Error(`Catalog download HTTP ${res.status}`);
      }
      await pipeline(res.body as unknown as NodeJS.ReadableStream, fs.createWriteStream(tmpGzPath));
    } else {
      fs.copyFileSync(gzUrl, tmpGzPath);
    }

    if (remote.sha256) {
      const hash = crypto.createHash('sha256');
      await pipeline(fs.createReadStream(tmpGzPath), hash);
      const actual = hash.digest('hex');
      if (actual !== remote.sha256) {
        throw new Error('Catalog SHA-256 checksum mismatch');
      }
    }

    await pipeline(
      fs.createReadStream(tmpGzPath),
      zlib.createGunzip(),
      fs.createWriteStream(tmpDbPath)
    );

    closeCatalogDb();
    for (const suffix of ['-wal', '-shm']) {
      const p = `${CATALOG_DB_PATH}${suffix}`;
      if (fs.existsSync(p)) fs.rmSync(p, { force: true });
    }
    fs.renameSync(tmpDbPath, CATALOG_DB_PATH);
    reloadCatalogDb();

    const info = getCatalogInfo();
    return {
      version: info.version ?? remote.version,
      issueCount: info.issueCount,
      seriesCount: info.seriesCount,
    };
  } finally {
    if (fs.existsSync(tmpGzPath)) fs.rmSync(tmpGzPath, { force: true });
    if (fs.existsSync(tmpDbPath)) fs.rmSync(tmpDbPath, { force: true });
  }
}
