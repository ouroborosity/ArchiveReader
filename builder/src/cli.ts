import {
  compactDatabase,
  getCatalogCounts,
  getDbSizeBytes,
  getSyncState,
  migrateFromLegacyArchiveDb,
  reorganizeCatalog,
} from './catalogDb.js';
import { exportCatalogRelease } from './export.js';
import { runScrape } from './scrape.js';
import { runUnpackPacks } from './unpack.js';

const args = process.argv.slice(2);
const command = args[0] ?? 'status';

function printStatus() {
  const counts = getCatalogCounts();
  const size = getDbSizeBytes();
  console.log({
    version: getSyncState('catalog_version'),
    lastFullSyncDate: getSyncState('last_full_sync_date'),
    issues: counts.issueCount,
    magazines: counts.seriesCount,
    dbSizeMB: Number((size.totalBytes / (1024 * 1024)).toFixed(2)),
  });
}

async function main() {
  switch (command) {
    case 'status': {
      printStatus();
      break;
    }
    case 'migrate': {
      const migrated = migrateFromLegacyArchiveDb();
      console.log(migrated ? 'Migrated data/archive.db -> data/catalog.db' : 'catalog.db already present');
      printStatus();
      break;
    }
    case 'sync': {
      const forceFull = args.includes('--full');
      const hasFull = Boolean(getSyncState('last_full_sync_date')) && !getSyncState('scrape_cursor');
      await runScrape({
        mode: forceFull || !hasFull ? 'full' : 'incremental',
        resetCursor: args.includes('--reset'),
      });
      break;
    }
    case 'backfill': {
      await runScrape({ mode: 'backfill' });
      break;
    }
    case 'reorganize': {
      console.log('Re-organizing catalog.db...');
      const res = reorganizeCatalog();
      const size = compactDatabase();
      console.log({ ...res, dbSizeMB: Number((size.totalBytes / (1024 * 1024)).toFixed(2)) });
      break;
    }
    case 'compact': {
      const size = compactDatabase();
      console.log({ dbSizeMB: Number((size.totalBytes / (1024 * 1024)).toFixed(2)), ...size });
      break;
    }
    case 'export': {
      const baseArg = args.find((a) => a.startsWith('--base-url='));
      const baseUrl = baseArg ? baseArg.slice('--base-url='.length) : undefined;
      await exportCatalogRelease({ baseUrl });
      break;
    }
    case 'unpack': {
      const idArg = args.find((a) => a.startsWith('--id='));
      const limitArg = args.find((a) => a.startsWith('--limit='));
      const concArg = args.find((a) => a.startsWith('--concurrency='));
      const maxMinArg = args.find((a) => a.startsWith('--max-minutes='));
      const id = idArg ? idArg.slice('--id='.length) : undefined;
      const limit = limitArg ? Number(limitArg.slice('--limit='.length)) : undefined;
      const concurrency = concArg ? Number(concArg.slice('--concurrency='.length)) : undefined;
      const maxMinutes = maxMinArg ? Number(maxMinArg.slice('--max-minutes='.length)) : undefined;
      const force = args.includes('--force');
      await runUnpackPacks({ id, limit, force, concurrency, maxMinutes });
      break;
    }
    default: {
      console.error(
        `Unknown command "${command}". Available: status | migrate | sync [--full] [--reset] | backfill | unpack [--id=ID] [--limit=N] [--concurrency=N] [--max-minutes=N] [--force] | reorganize | compact | export [--base-url=URL]`
      );
      process.exit(1);
    }
  }
}

void main().catch((err) => {
  console.error(err);
  process.exit(1);
});
