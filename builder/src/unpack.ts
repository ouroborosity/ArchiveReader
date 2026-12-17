import {
  deleteIssueById,
  getPackCandidates,
  markPackChecked,
  refreshAllSeriesStats,
  upsertIssues,
} from './catalogDb.js';
import { parseIAItem } from './parser.js';
import { createSemaphore, fetchWithRetry } from './rateLimit.js';
import type { RawIAItem } from './types.js';

const USER_AGENT = 'ArchiveReader-Builder/1.0 (https://github.com/ArchiveReader)';

export interface IAFileEntry {
  name: string;
  format?: string;
}

export interface ExtractedSubBook {
  subPrefix: string;
  title: string;
}

export function extractSubBooksFromFiles(files: IAFileEntry[]): ExtractedSubBook[] {
  const seen = new Set<string>();
  const results: ExtractedSubBook[] = [];

  for (const file of files) {
    if (!file.name) continue;
    const isJp2Zip =
      /_jp2\.zip$/i.test(file.name) || file.format === 'Single Page Processed JP2 ZIP';
    if (!isJp2Zip) continue;

    const subPrefix = file.name.replace(/_jp2\.zip$/i, '');
    if (!subPrefix || seen.has(subPrefix)) continue;
    seen.add(subPrefix);

    const parts = subPrefix.split('/');
    const baseName = parts[parts.length - 1] ?? subPrefix;
    const parentPath = parts.slice(0, -1).join(' ');
    const yearMatch = parentPath.match(/\b(18\d{2}|19\d{2}|20\d{2})\b/);

    let cleanTitle = baseName.replace(/_/g, ' ').replace(/\s+/g, ' ').trim();
    if (yearMatch && !/\b(18\d{2}|19\d{2}|20\d{2})\b/.test(cleanTitle)) {
      cleanTitle = `${cleanTitle} ${yearMatch[1]}`;
    }

    results.push({
      subPrefix,
      title: cleanTitle,
    });
  }

  return results;
}

export async function runUnpackPacks(
  opts: { id?: string; limit?: number; force?: boolean } = {}
): Promise<{ checked: number; unpackedPacks: number; addedIssues: number }> {
  const candidates = getPackCandidates(opts);
  if (candidates.length === 0) {
    console.log('No pack candidates to unpack.');
    return { checked: 0, unpackedPacks: 0, addedIssues: 0 };
  }

  console.log(`Checking ${candidates.length} pack candidate(s) for multi-issue sub-files...`);
  const sem = createSemaphore(4);
  let checked = 0;
  let unpackedPacks = 0;
  let addedIssues = 0;

  await Promise.all(
    candidates.map((candidate) =>
      sem.run(async () => {
        try {
          const url = `https://archive.org/metadata/${encodeURIComponent(candidate.identifier)}/files`;
          const res = await fetchWithRetry(url, {
            headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
            signal: AbortSignal.timeout(20_000),
          });
          if (!res.ok) {
            console.warn(`[unpack] ${candidate.identifier}: HTTP ${res.status}`);
            return;
          }
          const json = (await res.json()) as { result?: IAFileEntry[] };
          const subBooks = extractSubBooksFromFiles(json.result ?? []);
          checked++;

          if (subBooks.length < 2) {
            markPackChecked(candidate.identifier, subBooks.length);
            return;
          }

          let collections: string[] = [];
          try {
            collections = (JSON.parse(candidate.collections_json || '[]') as string[]).filter(
              (c) => c !== 'magazine_packs'
            );
          } catch {
            collections = [];
          }

          const perIssueDownloads = Math.max(1, Math.round(candidate.downloads / subBooks.length));
          const parsedSubIssues = subBooks.map(({ subPrefix, title }) => {
            const raw: RawIAItem = {
              identifier: `${candidate.identifier}/${subPrefix}`,
              title,
              collection: collections,
              downloads: perIssueDownloads,
              'access-restricted-item': candidate.access_restricted === 1 ? 'true' : 'false',
            };
            return parseIAItem(raw);
          });

          upsertIssues(parsedSubIssues);
          deleteIssueById(candidate.identifier);
          markPackChecked(candidate.identifier, subBooks.length);
          unpackedPacks++;
          addedIssues += parsedSubIssues.length;

          if (unpackedPacks % 10 === 0 || opts.id) {
            console.log(
              `[unpack] ${candidate.identifier}: unpacked ${parsedSubIssues.length} issues`
            );
          }
        } catch (err) {
          console.warn(
            `[unpack] ${candidate.identifier} failed:`,
            err instanceof Error ? err.message : err
          );
        }
      })
    )
  );

  if (unpackedPacks > 0) {
    refreshAllSeriesStats();
  }

  console.log({ checked, unpackedPacks, addedIssues });
  return { checked, unpackedPacks, addedIssues };
}
