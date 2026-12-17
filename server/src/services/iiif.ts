import fs from 'node:fs';
import path from 'node:path';
import { CACHE_COVERS_DIR, CACHE_MANIFESTS_DIR, CACHE_PAGES_DIR } from '../paths.js';
import { createSemaphore, fetchWithRetry } from './rateLimit.js';

const USER_AGENT = 'ArchiveReader/1.0 (https://localhost; local magazine rack reader)';
const coverSemaphore = createSemaphore(5);

export interface ReaderPage {
  index: number;
  width: number;
  height: number;
  label: string;
  serviceId?: string;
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

export async function getReaderManifest(identifier: string): Promise<ReaderManifest> {
  const cacheFile = path.join(CACHE_MANIFESTS_DIR, `${safeId(identifier)}.json`);
  if (fs.existsSync(cacheFile)) {
    try {
      return JSON.parse(fs.readFileSync(cacheFile, 'utf8')) as ReaderManifest;
    } catch {
      // re-fetch if corrupted
    }
  }

  const url = `https://iiif.archive.org/iiif/${encodeIIIFIdentifier(identifier)}/manifest.json`;
  const res = await fetchWithRetry(url, {
    headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
    signal: AbortSignal.timeout(20_000),
  });

  if (!res.ok) {
    throw new Error(`IIIF manifest unavailable (HTTP ${res.status})`);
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
    return { buffer: fs.readFileSync(cachePath), contentType: 'image/jpeg' };
  }

  let serviceId: string | undefined;
  try {
    const manifest = await getReaderManifest(identifier);
    serviceId = manifest.pages[pageIndex]?.serviceId;
  } catch {
    // fallback to legacy URL pattern
  }

  const iiifId = `${encodeIIIFIdentifier(identifier)}$${pageIndex}`;
  const urls = [
    ...(serviceId ? [`${serviceId}/full/${clampedWidth},/0/default.jpg`, `${serviceId}/full/max/0/default.jpg`] : []),
    `https://iiif.archive.org/iiif/${iiifId}/full/${clampedWidth},/0/default.jpg`,
    `https://iiif.archive.org/iiif/${iiifId}/full/full/0/default.jpg`,
  ];

  for (const url of urls) {
    const res = await fetchWithRetry(url, {
      headers: { 'User-Agent': USER_AGENT },
      signal: AbortSignal.timeout(25_000),
    });
    if (res.ok) {
      const arrayBuf = await res.arrayBuffer();
      const buffer = Buffer.from(arrayBuf);
      fs.writeFileSync(cachePath, buffer);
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
): Promise<{ buffer: Buffer; contentType: string }> {
  const cachePath = path.join(CACHE_COVERS_DIR, `${safeId(identifier)}.jpg`);
  if (fs.existsSync(cachePath)) {
    return { buffer: fs.readFileSync(cachePath), contentType: 'image/jpeg' };
  }

  if (identifier.includes('/')) {
    const iiifPage0Url = `https://iiif.archive.org/iiif/${encodeIIIFIdentifier(identifier)}$0/full/360,/0/default.jpg`;
    try {
      const res = await coverSemaphore.run(() =>
        fetchWithRetry(iiifPage0Url, {
          headers: { 'User-Agent': USER_AGENT },
          redirect: 'follow',
          signal: AbortSignal.timeout(15_000),
        })
      );
      if (res.ok) {
        const buffer = Buffer.from(await res.arrayBuffer());
        fs.writeFileSync(cachePath, buffer);
        return {
          buffer,
          contentType: res.headers.get('content-type') || 'image/jpeg',
        };
      }
    } catch {
      // fall through to manifest-resolved page 0
    }

    try {
      const page0 = await fetchPageImage(identifier, 0, 360);
      fs.writeFileSync(cachePath, page0.buffer);
      return page0;
    } catch {
      // fall through to parent pack cover
    }
  }

  const rootIdentifier = identifier.split('/')[0];
  const url = `https://archive.org/services/img/${encodeURIComponent(rootIdentifier)}`;
  const res = await coverSemaphore.run(() =>
    fetchWithRetry(url, {
      headers: { 'User-Agent': USER_AGENT },
      redirect: 'follow',
      signal: AbortSignal.timeout(15_000),
    })
  );

  if (!res.ok) {
    throw new Error(`Cover unavailable (HTTP ${res.status})`);
  }

  const buffer = Buffer.from(await res.arrayBuffer());
  fs.writeFileSync(cachePath, buffer);
  return {
    buffer,
    contentType: res.headers.get('content-type') || 'image/jpeg',
  };
}
