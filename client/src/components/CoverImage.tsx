import { useEffect, useRef, useState } from 'react';
import { BookOpen } from 'lucide-react';

// Keep concurrency strictly below Chromium/WebView2's ~6 HTTP/1.1 connections
// per loopback origin so API calls and reader pages always have headroom.
const MAX_CONCURRENT_COVERS = 3;
const VISIBILITY_DEBOUNCE_MS = 150;
const LRU_MAX_ENTRIES = 200;

interface CacheEntry {
  blobUrl: string;
  refs: number;
}

// Bounded, ref-counted LRU cache of cover ObjectURLs so mounted images never
// get revoked out from under the DOM and off-screen covers are cleanly evicted.
const blobCache = new Map<string, CacheEntry>();

function evictOverflow() {
  if (blobCache.size <= LRU_MAX_ENTRIES) return;
  for (const [key, entry] of blobCache) {
    if (blobCache.size <= LRU_MAX_ENTRIES) break;
    if (entry.refs <= 0) {
      URL.revokeObjectURL(entry.blobUrl);
      blobCache.delete(key);
    }
  }
}

export function acquireCachedCover(src: string): string | null {
  const entry = blobCache.get(src);
  if (!entry) return null;
  entry.refs += 1;
  // Refresh LRU recency by reinserting at the end of Map insertion order.
  blobCache.delete(src);
  blobCache.set(src, entry);
  return entry.blobUrl;
}

export function storeAndAcquireCachedCover(src: string, blobUrl: string): string {
  const existing = blobCache.get(src);
  if (existing) {
    URL.revokeObjectURL(blobUrl);
    existing.refs += 1;
    blobCache.delete(src);
    blobCache.set(src, existing);
    return existing.blobUrl;
  }
  blobCache.set(src, { blobUrl, refs: 1 });
  evictOverflow();
  return blobUrl;
}

export function releaseCachedCover(src: string): void {
  const entry = blobCache.get(src);
  if (!entry) return;
  entry.refs = Math.max(0, entry.refs - 1);
  evictOverflow();
}

export function getCoverCacheSizeForTest(): number {
  return blobCache.size;
}

export function clearCoverCacheForTest(): void {
  for (const entry of blobCache.values()) {
    URL.revokeObjectURL(entry.blobUrl);
  }
  blobCache.clear();
}

// Single shared module-level IntersectionObserver across all mounted covers.
type VisibilityCallback = (inView: boolean) => void;
const observerCallbacks = new WeakMap<Element, VisibilityCallback>();
let sharedObserver: IntersectionObserver | null = null;

function getSharedObserver(): IntersectionObserver | null {
  if (typeof IntersectionObserver === 'undefined') return null;
  if (!sharedObserver) {
    sharedObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const cb = observerCallbacks.get(entry.target);
          if (cb) cb(entry.isIntersecting);
        }
      },
      { rootMargin: '200px 0px' }
    );
  }
  return sharedObserver;
}

interface QueueJob {
  id: number;
  src: string;
  controller: AbortController;
  onSuccess: (blobUrl: string) => void;
  onError: () => void;
}

let nextJobId = 1;
let activeCount = 0;
const pendingQueue: QueueJob[] = [];

function pumpQueue() {
  while (activeCount < MAX_CONCURRENT_COVERS && pendingQueue.length > 0) {
    // Prefer the most recently entered visible cover so wherever scrolling stops loads first.
    const job = pendingQueue.pop();
    if (!job || job.controller.signal.aborted) {
      continue;
    }
    activeCount += 1;
    void runJob(job);
  }
}

async function runJob(job: QueueJob) {
  try {
    const res = await fetch(job.src, { signal: job.controller.signal });
    if (!res.ok) {
      if (!job.controller.signal.aborted) job.onError();
      return;
    }
    const blob = await res.blob();
    if (job.controller.signal.aborted) {
      return;
    }
    const blobUrl = URL.createObjectURL(blob);
    job.onSuccess(blobUrl);
  } catch {
    if (!job.controller.signal.aborted) {
      job.onError();
    }
  } finally {
    activeCount -= 1;
    pumpQueue();
  }
}

function enqueueCover(
  src: string,
  onSuccess: (blobUrl: string) => void,
  onError: () => void
): () => void {
  const controller = new AbortController();
  const job: QueueJob = {
    id: nextJobId++,
    src,
    controller,
    onSuccess,
    onError,
  };
  pendingQueue.push(job);
  pumpQueue();

  return () => {
    controller.abort();
    const idx = pendingQueue.findIndex((j) => j.id === job.id);
    if (idx !== -1) {
      pendingQueue.splice(idx, 1);
    }
  };
}

export interface CoverImageProps {
  src: string;
  alt: string;
  className?: string;
  iconClassName?: string;
}

/**
 * Viewport-aware cover loader for `/api/img/...` URLs.
 * Uses a single shared IntersectionObserver, debounces visibility during rapid scrolling,
 * deduplicates & caches covers in a bounded ref-counted LRU Blob cache, and bounds
 * concurrent loopback requests.
 */
export function CoverImage({
  src,
  alt,
  className = 'h-full w-full object-cover',
  iconClassName = 'h-6 w-6 text-zinc-700',
}: CoverImageProps) {
  const isLocalApi = src.startsWith('/api/');
  const containerRef = useRef<HTMLDivElement | null>(null);
  const acquiredSrcRef = useRef<string | null>(null);
  const [inView, setInView] = useState(!isLocalApi);
  const [blobUrl, setBlobUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  // Release any held cache reference when src changes or on unmount.
  useEffect(() => {
    setFailed(false);
    if (!isLocalApi) {
      setBlobUrl(null);
      setInView(true);
      return;
    }

    setInView(false);
    const cached = acquireCachedCover(src);
    if (cached) {
      acquiredSrcRef.current = src;
      setBlobUrl(cached);
    } else {
      acquiredSrcRef.current = null;
      setBlobUrl(null);
    }

    return () => {
      if (acquiredSrcRef.current) {
        releaseCachedCover(acquiredSrcRef.current);
        acquiredSrcRef.current = null;
      }
    };
  }, [src, isLocalApi]);

  // Register container with the shared IntersectionObserver.
  useEffect(() => {
    if (!isLocalApi) return;
    const el = containerRef.current;
    if (!el) return;

    const observer = getSharedObserver();
    if (!observer) {
      setInView(true);
      return;
    }

    observerCallbacks.set(el, setInView);
    observer.observe(el);
    return () => {
      observer.unobserve(el);
      observerCallbacks.delete(el);
    };
  }, [isLocalApi, src]);

  // Debounce and enqueue fetch only while visible and not yet loaded.
  useEffect(() => {
    if (!isLocalApi || !inView || blobUrl || failed) return;

    let cancelJob: (() => void) | null = null;
    let active = true;

    const timer = window.setTimeout(() => {
      if (!active) return;
      // Re-check LRU cache in case another identical cover finished while debouncing.
      const cached = acquireCachedCover(src);
      if (cached) {
        acquiredSrcRef.current = src;
        setBlobUrl(cached);
        return;
      }
      cancelJob = enqueueCover(
        src,
        (rawUrl) => {
          if (!active) {
            URL.revokeObjectURL(rawUrl);
            return;
          }
          const sharedUrl = storeAndAcquireCachedCover(src, rawUrl);
          acquiredSrcRef.current = src;
          setBlobUrl(sharedUrl);
        },
        () => {
          if (active) setFailed(true);
        }
      );
    }, VISIBILITY_DEBOUNCE_MS);

    return () => {
      active = false;
      window.clearTimeout(timer);
      if (cancelJob) cancelJob();
    };
  }, [isLocalApi, inView, src, blobUrl, failed]);

  if (!isLocalApi) {
    if (failed) {
      return (
        <div className="flex h-full w-full items-center justify-center bg-zinc-900">
          <BookOpen className={iconClassName} />
        </div>
      );
    }
    return (
      <img
        src={src}
        alt={alt}
        className={className}
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
      />
    );
  }

  return (
    <div ref={containerRef} className="relative h-full w-full overflow-hidden">
      {blobUrl ? (
        <img src={blobUrl} alt={alt} className={className} decoding="async" />
      ) : failed ? (
        <div className="flex h-full w-full items-center justify-center bg-zinc-900">
          <BookOpen className={iconClassName} />
        </div>
      ) : (
        <div className="h-full w-full bg-zinc-900" aria-hidden="true" />
      )}
    </div>
  );
}
