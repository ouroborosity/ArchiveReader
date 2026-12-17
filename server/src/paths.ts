import fs from 'node:fs';
import path from 'node:path';

const ROOT_DIR = path.resolve(import.meta.dirname, '..', '..');
export const DATA_DIR = path.join(ROOT_DIR, 'data');
export const RELEASES_DIR = path.join(DATA_DIR, 'releases');
export const CACHE_COVERS_DIR = path.join(DATA_DIR, 'cache', 'covers');
export const CACHE_PAGES_DIR = path.join(DATA_DIR, 'cache', 'pages');
export const CACHE_MANIFESTS_DIR = path.join(DATA_DIR, 'cache', 'manifests');
export const CATALOG_DB_PATH = path.join(DATA_DIR, 'catalog.db');
export const USER_DB_PATH = path.join(DATA_DIR, 'user.db');
export const LEGACY_DB_PATH = path.join(DATA_DIR, 'archive.db');

for (const dir of [DATA_DIR, RELEASES_DIR, CACHE_COVERS_DIR, CACHE_PAGES_DIR, CACHE_MANIFESTS_DIR]) {
  fs.mkdirSync(dir, { recursive: true });
}
