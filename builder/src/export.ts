import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import zlib from 'node:zlib';
import {
  CATALOG_DB_PATH,
  RELEASES_DIR,
  compactDatabase,
  getCatalogCounts,
  setSyncState,
} from './catalogDb.js';

export interface CatalogManifest {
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

export async function exportCatalogRelease(opts: {
  outputDir?: string;
  baseUrl?: string;
} = {}): Promise<CatalogManifest> {
  const outDir = opts.outputDir ?? RELEASES_DIR;
  fs.mkdirSync(outDir, { recursive: true });

  const now = Date.now();
  const version = new Date(now).toISOString();
  setSyncState('catalog_version', version);
  setSyncState('catalog_built_at', String(now));

  console.log('[builder] Compacting catalog.db before export...');
  const size = compactDatabase();
  const counts = getCatalogCounts();

  const fileName = 'catalog.db.gz';
  const gzPath = path.join(outDir, fileName);
  console.log(`[builder] Compressing to ${gzPath}...`);

  await pipeline(
    fs.createReadStream(CATALOG_DB_PATH),
    zlib.createGzip({ level: 9 }),
    fs.createWriteStream(gzPath)
  );

  const hash = crypto.createHash('sha256');
  await pipeline(fs.createReadStream(gzPath), hash);
  const sha256 = hash.digest('hex');
  const compressedBytes = fs.statSync(gzPath).size;

  const baseUrl = opts.baseUrl?.replace(/\/+$/, '');
  const manifest: CatalogManifest = {
    version,
    builtAt: now,
    issueCount: counts.issueCount,
    seriesCount: counts.seriesCount,
    uncompressedBytes: size.dbBytes,
    compressedBytes,
    sha256,
    fileName,
    url: baseUrl ? `${baseUrl}/${fileName}` : fileName,
  };

  const manifestPath = path.join(outDir, 'catalog-manifest.json');
  fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2));
  console.log(
    `[builder] Exported ${fileName} (${(compressedBytes / (1024 * 1024)).toFixed(1)} MB) + catalog-manifest.json`
  );
  return manifest;
}
