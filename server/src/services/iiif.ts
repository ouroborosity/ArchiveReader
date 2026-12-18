import fs from 'node:fs';
import path from 'node:path';
import { CACHE_COVERS_DIR, CACHE_MANIFESTS_DIR, CACHE_PAGES_DIR } from '../paths.js';
import { getCacheSettings, scheduleCachePrune, touchCacheFile } from './cache.js';
import { createSemaphore, fetchWithRetry } from './rateLimit.js';

const USER_AGENT = 'ArchiveReader/1.0 (https://localhost; local magazine rack reader)';
const coverSemaphore = createSemaphore(5);

export interface ReaderPage {
  index: number;
  width: number;
  height: number;
  label: string;
  serviceId?: string;
  bookReaderUrl?: string;
}

export interface BookReaderPageOpts {
  server: string;
  dir: string;
  rootId: string;
  subPrefix: string;
}

export interface ReaderManifest {
  identifier: string;
  title: string;
  pageCount: number;
  pages: ReaderPage[];
}

export function encodeIIIFIdentifier(identifier: string): string {
  return encodeURIComponent(identifier);
}

function safeId(identifier: string): string {
  return identifier.replace(/[^a-zA-Z0-9._-]/g, '_');
}

function parseCompositeIdentifier(
  identifier: string
): { rootId: string; subPrefix: string; baseName: string } | null {
  const slashIdx = identifier.indexOf('/');
  if (slashIdx <= 0 || slashIdx >= identifier.length - 1) {
    return null;
  }
  const rootId = identifier.slice(0, slashIdx);
  const subPrefix = identifier.slice(slashIdx + 1);
  if (!rootId || !subPrefix) {
    return null;
  }
  const lastSlash = subPrefix.lastIndexOf('/');
  const baseName = lastSlash >= 0 ? subPrefix.slice(lastSlash + 1) : subPrefix;
  if (!baseName) {
    return null;
  }
  return { rootId, subPrefix, baseName };
}

export function buildSubBookServiceId(identifier: string, leafNum: number): string {
  const parsed = parseCompositeIdentifier(identifier);
  if (!parsed) {
    throw new Error(`Invalid composite identifier: ${identifier}`);
  }
  const leafStr = String(leafNum).padStart(4, '0');
  const jp2Path = `${parsed.rootId}/${parsed.subPrefix}_jp2.zip/${parsed.baseName}_jp2/${parsed.baseName}_${leafStr}.jp2`;
  return `https://iiif.archive.org/image/iiif/3/${encodeURIComponent(jp2Path)}`;
}

export function buildBookReaderPageUrl(
  opts: BookReaderPageOpts & { leafNum: number }
): string {
  const baseName = opts.subPrefix.slice(opts.subPrefix.lastIndexOf('/') + 1);
  const leafStr = String(opts.leafNum).padStart(4, '0');
  const zipPath = `${opts.dir}/${opts.subPrefix}_jp2.zip`;
  const filePath = `${baseName}_jp2/${baseName}_${leafStr}.jp2`;
  return `https://${opts.server}/BookReader/BookReaderImages.php?zip=${encodeURIComponent(
    zipPath
  )}&file=${encodeURIComponent(filePath)}&id=${encodeURIComponent(opts.rootId)}&rotate=0`;
}

export function pickBookReaderScale(pageWidth: number, targetWidth: number): number {
  const ratio = (pageWidth || 1200) / Math.max(150, targetWidth);
  if (ratio >= 6) return 8;
  if (ratio >= 3) return 4;
  if (ratio >= 1.5) return 2;
  return 1;
}

export function parseScandataPages(
  xml: string,
  identifier: string,
  bookReaderOpts?: BookReaderPageOpts
): ReaderPage[] {
  const parsedPages: Array<{
    leafNum: number;
    width: number;
    height: number;
    label?: string;
    excluded: boolean;
  }> = [];

  const pageRegex = /<page\b([^>]*)>([\s\S]*?)<\/page>/gi;
  let match: RegExpExecArray | null;
  while ((match = pageRegex.exec(xml)) !== null) {
    const attrs = match[1] ?? '';
    const body = match[2] ?? '';

    const leafMatch = attrs.match(/\bleafNum=["'](\d+)["']/i);
    if (!leafMatch) continue;
    const leafNum = Number(leafMatch[1]);
    if (!Number.isFinite(leafNum)) continue;

    const excluded = /<addToAccessFormats>\s*false\s*<\/addToAccessFormats>/i.test(body);

    const cropMatch = body.match(/<cropBox>[\s\S]*?<w>(\d+)<\/w>[\s\S]*?<h>(\d+)<\/h>/i);
    const origWidthMatch = body.match(/<origWidth>(\d+)<\/origWidth>/i);
    const origHeightMatch = body.match(/<origHeight>(\d+)<\/origHeight>/i);

    const width = Number(cropMatch?.[1] ?? origWidthMatch?.[1] ?? 1200) || 1200;
    const height = Number(cropMatch?.[2] ?? origHeightMatch?.[1] ?? 1600) || 1600;

    const pageNumMatch = body.match(/<pageNumber>([^<]+)<\/pageNumber>/i);
    const pageNumber = pageNumMatch?.[1]?.trim();

    parsedPages.push({
      leafNum,
      width,
      height,
      label: pageNumber || undefined,
      excluded,
    });
  }

  const included = parsedPages.filter((p) => !p.excluded);
  const effective = included.length > 0 ? included : parsedPages;

  return effective.map((p, idx) => ({
    index: idx,
    width: p.width,
    height: p.height,
    label: p.label || `Page ${idx + 1}`,
    serviceId: buildSubBookServiceId(identifier, p.leafNum),
    ...(bookReaderOpts
      ? { bookReaderUrl: buildBookReaderPageUrl({ ...bookReaderOpts, leafNum: p.leafNum }) }
      : {}),
  }));
}

async function fetchBookReaderOpts(
  rootId: string,
  subPrefix: string
): Promise<BookReaderPageOpts | undefined> {
  try {
    const res = await fetchWithRetry(
      `https://archive.org/metadata/${encodeURIComponent(rootId)}`,
      { headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' } },
      { timeoutMs: 20_000, retries: 1 }
    );
    if (!res.ok) return undefined;
    const json = (await res.json()) as { server?: string; dir?: string };
    if (json.server && json.dir) {
      return { server: json.server, dir: json.dir, rootId, subPrefix };
    }
  } catch {
    // ignore
  }
  return undefined;
}

async function getTopLevelFallbackManifest(identifier: string): Promise<ReaderManifest | null> {
  const res = await fetchWithRetry(
    `https://archive.org/metadata/${encodeURIComponent(identifier)}`,
    { headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' } },
    { timeoutMs: 25_000, retries: 1 }
  );
  if (!res.ok) return null;

  const meta = (await res.json()) as {
    server?: string;
    dir?: string;
    metadata?: { title?: string | string[] };
    files?: Array<{ name?: string; format?: string; filecount?: string | number }>;
  };
  const files = meta.files ?? [];
  const jp2Entry = files.find(
    (f) => f.name && (/_jp2\.zip$/i.test(f.name) || f.format === 'Single Page Processed JP2 ZIP')
  );
  if (!jp2Entry?.name) return null;

  const subPrefix = jp2Entry.name.replace(/_jp2\.zip$/i, '');
  if (!subPrefix) return null;
  const baseName = subPrefix.slice(subPrefix.lastIndexOf('/') + 1);
  const compositeId = `${identifier}/${subPrefix}`;
  const bookReaderOpts =
    meta.server && meta.dir ? { server: meta.server, dir: meta.dir, rootId: identifier, subPrefix } : undefined;

  const rawTitle = meta.metadata?.title;
  const metaTitle = Array.isArray(rawTitle) ? rawTitle[0] : rawTitle;
  const title =
    metaTitle?.trim() || baseName.replace(/_/g, ' ').replace(/\s+/g, ' ').trim() || identifier;

  const encodedSubPrefix = subPrefix
    .split('/')
    .map((seg) => encodeURIComponent(seg))
    .join('/');
  const scandataUrl = `https://archive.org/download/${encodeURIComponent(identifier)}/${encodedSubPrefix}_scandata.xml`;
  try {
    const sdRes = await fetchWithRetry(
      scandataUrl,
      { headers: { 'User-Agent': USER_AGENT }, redirect: 'follow' },
      { timeoutMs: 25_000, retries: 1 }
    );
    if (sdRes.ok) {
      const pages = parseScandataPages(await sdRes.text(), compositeId, bookReaderOpts);
      if (pages.length > 0) {
        return { identifier, title, pageCount: pages.length, pages };
      }
    }
  } catch {
    // fall through to filecount
  }

  const filecount = Number(jp2Entry.filecount);
  if (Number.isFinite(filecount) && filecount > 0) {
    const pages: ReaderPage[] = Array.from({ length: filecount }, (_, idx) => ({
      index: idx,
      width: 1200,
      height: 1600,
      label: `Page ${idx + 1}`,
      serviceId: buildSubBookServiceId(compositeId, idx),
      ...(bookReaderOpts
        ? { bookReaderUrl: buildBookReaderPageUrl({ ...bookReaderOpts, leafNum: idx }) }
        : {}),
    }));
    return { identifier, title, pageCount: pages.length, pages };
  }

  return null;
}

async function getSubBookManifest(identifier: string): Promise<ReaderManifest> {
  const parsed = parseCompositeIdentifier(identifier);
  if (!parsed) {
    throw new Error(`Invalid composite identifier: ${identifier}`);
  }

  const title = parsed.baseName.replace(/_/g, ' ').replace(/\s+/g, ' ').trim() || identifier;
  const encodedSubPrefix = parsed.subPrefix
    .split('/')
    .map((seg) => encodeURIComponent(seg))
    .join('/');
  const bookReaderOpts = parsed.subPrefix.includes('#')
    ? await fetchBookReaderOpts(parsed.rootId, parsed.subPrefix)
    : undefined;

  const scandataUrl = `https://archive.org/download/${encodeURIComponent(parsed.rootId)}/${encodedSubPrefix}_scandata.xml`;
  try {
    const res = await fetchWithRetry(
      scandataUrl,
      {
        headers: { 'User-Agent': USER_AGENT },
        redirect: 'follow',
      },
      { timeoutMs: 25_000, retries: 2 }
    );
    if (res.ok) {
      const xml = await res.text();
      const pages = parseScandataPages(xml, identifier, bookReaderOpts);
      if (pages.length > 0) {
        return {
          identifier,
          title,
          pageCount: pages.length,
          pages,
        };
      }
    }
  } catch {
    // fall through to metadata files fallback
  }

  const filesUrl = `https://archive.org/metadata/${encodeURIComponent(parsed.rootId)}/files`;
  const filesRes = await fetchWithRetry(
    filesUrl,
    {
      headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
    },
    { timeoutMs: 25_000, retries: 2 }
  );
  if (filesRes.ok) {
    const json = (await filesRes.json()) as {
      result?: Array<{ name?: string; filecount?: string | number }>;
    };
    const targetName = `${parsed.subPrefix}_jp2.zip`;
    const targetLower = targetName.toLowerCase();
    const entries = json.result ?? [];
    const entry =
      entries.find((e) => e.name === targetName) ??
      entries.find((e) => e.name?.toLowerCase() === targetLower);
    const filecount = Number(entry?.filecount);
    if (Number.isFinite(filecount) && filecount > 0) {
      const pages: ReaderPage[] = Array.from({ length: filecount }, (_, idx) => ({
        index: idx,
        width: 1200,
        height: 1600,
        label: `Page ${idx + 1}`,
        serviceId: buildSubBookServiceId(identifier, idx),
        ...(bookReaderOpts
          ? { bookReaderUrl: buildBookReaderPageUrl({ ...bookReaderOpts, leafNum: idx }) }
          : {}),
      }));
      return {
        identifier,
        title,
        pageCount: pages.length,
        pages,
      };
    }
  }

  throw new Error(`Sub-book manifest unavailable for ${identifier}`);
}

export async function getReaderManifest(identifier: string): Promise<ReaderManifest> {
  const cacheFile = path.join(CACHE_MANIFESTS_DIR, `${safeId(identifier)}.json`);
  if (fs.existsSync(cacheFile)) {
    try {
      return JSON.parse(fs.readFileSync(cacheFile, 'utf8')) as ReaderManifest;
    } catch {
      // re-fetch if corrupted
    }
  }

  if (identifier.includes('/')) {
    const manifest = await getSubBookManifest(identifier);
    fs.writeFileSync(cacheFile, JSON.stringify(manifest));
    return manifest;
  }

  const url = `https://iiif.archive.org/iiif/${encodeIIIFIdentifier(identifier)}/manifest.json`;
  let res: Response | null = null;
  let fetchErr: unknown = null;
  try {
    res = await fetchWithRetry(
      url,
      {
        headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
      },
      { timeoutMs: 30_000, retries: 2 }
    );
  } catch (err) {
    fetchErr = err;
  }

  if (!res || !res.ok) {
    const fallback = await getTopLevelFallbackManifest(identifier).catch(() => null);
    if (fallback) {
      fs.writeFileSync(cacheFile, JSON.stringify(fallback));
      return fallback;
    }
    if (fetchErr) throw fetchErr;
    throw new Error(`IIIF manifest unavailable (HTTP ${res?.status ?? 502})`);
  }

  const raw = (await res.json()) as {
    label?: string | { '@value'?: string; en?: string[]; none?: string[] };
    // IIIF Presentation v2
    sequences?: Array<{
      canvases?: Array<{
        label?: string;
        width?: number;
        height?: number;
      }>;
    }>;
    // IIIF Presentation v3
    items?: Array<{
      type?: string;
      label?: string | { none?: string | string[]; en?: string | string[] };
      width?: number;
      height?: number;
      items?: Array<{
        items?: Array<{
          body?: {
            id?: string;
            service?: Array<{ id?: string; '@id'?: string }>;
          };
        }>;
      }>;
    }>;
  };

  const v2Canvases = raw.sequences?.[0]?.canvases ?? [];
  const v3Canvases = (raw.items ?? []).filter((item) => item.type === 'Canvas' || item.width);
  const canvases = v2Canvases.length > 0 ? v2Canvases : v3Canvases;

  if (canvases.length === 0) {
    throw new Error('IIIF manifest contained no pages');
  }

  let title = identifier;
  if (typeof raw.label === 'string') {
    title = raw.label;
  } else if (raw.label?.['@value']) {
    title = raw.label['@value'];
  } else if (Array.isArray(raw.label?.en) && raw.label.en[0]) {
    title = raw.label.en[0];
  } else if (Array.isArray(raw.label?.none) && raw.label.none[0]) {
    title = raw.label.none[0];
  }

  const manifest: ReaderManifest = {
    identifier,
    title,
    pageCount: canvases.length,
    pages: canvases.map((c, idx) => {
      let lbl = `Page ${idx + 1}`;
      if (typeof c.label === 'string') {
        lbl = c.label;
      } else if (c.label && typeof c.label === 'object') {
        const rawLbl = c.label.none ?? c.label.en;
        if (typeof rawLbl === 'string') lbl = rawLbl;
        else if (Array.isArray(rawLbl) && rawLbl[0]) lbl = rawLbl[0];
      }
      const v3Body = (c as {
        items?: Array<{ items?: Array<{ body?: { service?: Array<{ id?: string; '@id'?: string }> } }> }>;
      }).items?.[0]?.items?.[0]?.body;
      const serviceId = v3Body?.service?.[0]?.id ?? v3Body?.service?.[0]?.['@id'];
      return {
        index: idx,
        width: c.width ?? 1200,
        height: c.height ?? 1600,
        label: lbl,
        serviceId,
      };
    }),
  };

  fs.writeFileSync(cacheFile, JSON.stringify(manifest));
  return manifest;
}

export async function fetchPageImage(
  identifier: string,
  pageIndex: number,
  width = 1200
): Promise<{ buffer: Buffer; contentType: string }> {
  const clampedWidth = Math.max(150, Math.min(2800, Math.round(width)));
  const cacheName = `${safeId(identifier)}_${pageIndex}_w${clampedWidth}.jpg`;
  const cachePath = path.join(CACHE_PAGES_DIR, cacheName);

  if (fs.existsSync(cachePath)) {
    touchCacheFile(cachePath);
    return { buffer: fs.readFileSync(cachePath), contentType: 'image/jpeg' };
  }

  let serviceId: string | undefined;
  let bookReaderUrl: string | undefined;
  let pageWidth = 1200;
  try {
    const manifest = await getReaderManifest(identifier);
    const pageMeta = manifest.pages[pageIndex];
    serviceId = pageMeta?.serviceId;
    bookReaderUrl = pageMeta?.bookReaderUrl;
    if (pageMeta?.width) pageWidth = pageMeta.width;
  } catch {
    // fallback to legacy URL pattern
  }

  if (!serviceId && identifier.includes('/')) {
    serviceId = buildSubBookServiceId(identifier, pageIndex);
  }

  const bookReaderFullUrl = bookReaderUrl
    ? `${bookReaderUrl}&scale=${pickBookReaderScale(pageWidth, clampedWidth)}`
    : undefined;
  const serviceUrls = serviceId
    ? [`${serviceId}/full/${clampedWidth},/0/default.jpg`, `${serviceId}/full/max/0/default.jpg`]
    : [];

  const iiifId = `${encodeIIIFIdentifier(identifier)}$${pageIndex}`;
  const urls = [
    ...(serviceId?.includes('%23') && bookReaderFullUrl
      ? [bookReaderFullUrl, ...serviceUrls]
      : [...serviceUrls, ...(bookReaderFullUrl ? [bookReaderFullUrl] : [])]),
    `https://iiif.archive.org/iiif/${iiifId}/full/${clampedWidth},/0/default.jpg`,
    `https://iiif.archive.org/iiif/${iiifId}/full/full/0/default.jpg`,
  ];

  for (const url of urls) {
    const res = await fetchWithRetry(
      url,
      {
        headers: { 'User-Agent': USER_AGENT },
      },
      { timeoutMs: 30_000, retries: 2 }
    );
    if (res.ok) {
      const arrayBuf = await res.arrayBuffer();
      const buffer = Buffer.from(arrayBuf);
      if (getCacheSettings().pagesLimitMb > 0) {
        fs.writeFileSync(cachePath, buffer);
        scheduleCachePrune('pages');
      }
      return {
        buffer,
        contentType: res.headers.get('content-type') || 'image/jpeg',
      };
    }
  }

  throw new Error(`Failed to fetch page ${pageIndex} for ${identifier}`);
}

export async function fetchCoverImage(
  identifier: string
): Promise<{ buffer: Buffer; contentType: string; isFallback?: boolean }> {
  const isComposite = identifier.includes('/');
  const cachePath = path.join(
    CACHE_COVERS_DIR,
    isComposite ? `${safeId(identifier)}_sub.jpg` : `${safeId(identifier)}.jpg`
  );
  if (fs.existsSync(cachePath)) {
    touchCacheFile(cachePath);
    return { buffer: fs.readFileSync(cachePath), contentType: 'image/jpeg', isFallback: false };
  }

  if (isComposite) {
    const iiifPage0Url = `${buildSubBookServiceId(identifier, 0)}/full/360,/0/default.jpg`;
    try {
      const res = await coverSemaphore.run(() =>
        fetchWithRetry(
          iiifPage0Url,
          {
            headers: { 'User-Agent': USER_AGENT },
            redirect: 'follow',
          },
          { timeoutMs: 15_000, retries: 2 }
        )
      );
      if (res.ok) {
        const buffer = Buffer.from(await res.arrayBuffer());
        if (getCacheSettings().coversLimitMb > 0) {
          fs.writeFileSync(cachePath, buffer);
          scheduleCachePrune('covers');
        }
        return {
          buffer,
          contentType: res.headers.get('content-type') || 'image/jpeg',
          isFallback: false,
        };
      }
    } catch {
      // fall through to manifest-resolved page 0
    }

    try {
      const page0 = await fetchPageImage(identifier, 0, 360);
      if (getCacheSettings().coversLimitMb > 0) {
        fs.writeFileSync(cachePath, page0.buffer);
        scheduleCachePrune('covers');
      }
      return { ...page0, isFallback: false };
    } catch {
      // fall through to parent pack cover
    }
  }

  const rootIdentifier = identifier.split('/')[0];
  const rootCachePath = path.join(CACHE_COVERS_DIR, `${safeId(rootIdentifier)}.jpg`);
  if (isComposite && fs.existsSync(rootCachePath)) {
    touchCacheFile(rootCachePath);
    return {
      buffer: fs.readFileSync(rootCachePath),
      contentType: 'image/jpeg',
      isFallback: true,
    };
  }

  const url = `https://archive.org/services/img/${encodeURIComponent(rootIdentifier)}`;
  const res = await coverSemaphore.run(() =>
    fetchWithRetry(
      url,
      {
        headers: { 'User-Agent': USER_AGENT },
        redirect: 'follow',
      },
      { timeoutMs: 15_000, retries: 2 }
    )
  );

  if (!res.ok) {
    throw new Error(`Cover unavailable (HTTP ${res.status})`);
  }

  const buffer = Buffer.from(await res.arrayBuffer());
  if (getCacheSettings().coversLimitMb > 0) {
    fs.writeFileSync(rootCachePath, buffer);
    scheduleCachePrune('covers');
  }
  return {
    buffer,
    contentType: res.headers.get('content-type') || 'image/jpeg',
    isFallback: isComposite,
  };
}
