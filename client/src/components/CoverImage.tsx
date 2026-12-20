import { useEffect, useRef, useState } from 'react';
import { BookOpen } from 'lucide-react';

// Keep concurrency strictly below Chromium/WebView2's ~6 HTTP/1.1 connections
// per loopback origin so API calls and reader pages always have headroom.
const MAX_CONCURRENT_COVERS = 3;
const VISIBILITY_DEBOUNCE_MS = 150;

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
    const job = pendingQueue.pop()!;
    if (job.controller.signal.aborted) {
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
 * Debounces visibility so rapid scrolling skips off-screen covers,
 * bounds concurrent loopback requests, and cancels in-flight fetches on exit.
 */
export function CoverImage({
  src,
  alt,
  className = 'h-full w-full object-cover',
  iconClassName = 'h-6 w-6 text-zinc-700',
}: CoverImageProps) {
  const isLocalApi = src.startsWith('/api/');
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [inView, setInView] = useState(!isLocalApi);
  const [blobUrl, setBlobUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  // Track previous src to reset state cleanly when src changes.
  useEffect(() => {
    setBlobUrl((prev) => {
      if (prev) URL.revokeObjectURL(prev);
      return null;
    });
    setFailed(false);
    if (!isLocalApi) {
      setInView(true);
    }
  }, [src, isLocalApi]);

  // Observe whether the cover container is inside (or near) the viewport.
  useEffect(() => {
    if (!isLocalApi) return;
    const el = containerRef.current;
    if (!el) return;

    if (typeof IntersectionObserver === 'undefined') {
      setInView(true);
      return;
    }

    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          setInView(entry.isIntersecting);
        }
      },
      { rootMargin: '200px 0px' }
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [isLocalApi, src]);

  // Debounce and enqueue the fetch only while visible and not yet loaded.
  useEffect(() => {
    if (!isLocalApi || !inView || blobUrl || failed) return;

    let cancelJob: (() => void) | null = null;
    let active = true;

    const timer = window.setTimeout(() => {
      if (!active) return;
      cancelJob = enqueueCover(
        src,
        (url) => {
          if (!active) {
            URL.revokeObjectURL(url);
            return;
          }
          setBlobUrl(url);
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

  // Revoke any created object URL when unmounting.
  useEffect(() => {
    return () => {
      if (blobUrl) {
        URL.revokeObjectURL(blobUrl);
      }
    };
  }, [blobUrl]);

  if (!isLocalApi) {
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
