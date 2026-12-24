import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowLeft,
  Bookmark,
  BookOpen,
  Columns2,
  ExternalLink,
  FileText,
  Film,
  Loader2,
  Lock,
  Maximize2,
  Minimize2,
  RotateCcw,
  Rows3,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { ApiError, api, archiveDetailsUrl, coverUrl, type Issue, type ReaderManifest } from '../api';

interface ReaderPageProps {
  identifier: string;
  magazineName?: string;
  onBack: (seriesId?: string) => void;
}

type ViewMode = 'spread' | 'single' | 'scroll';

export function ReaderPage({ identifier, magazineName, onBack }: ReaderPageProps) {
  const [manifest, setManifest] = useState<ReaderManifest | null>(null);
  const [issue, setIssue] = useState<Issue | null>(null);
  const [loading, setLoading] = useState(true);
  const [coverFailed, setCoverFailed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [accessRestricted, setAccessRestricted] = useState(false);

  const [currentPage, setCurrentPage] = useState(0);
  const [bookmarks, setBookmarks] = useState<number[]>([]);
  const [viewMode, setViewMode] = useState<ViewMode>(() =>
    typeof window !== 'undefined' && window.innerWidth < 768 ? 'single' : 'spread'
  );
  const [isCompactViewport, setIsCompactViewport] = useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 768 : false
  );
  const [coverOffset, setCoverOffset] = useState(true);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [chromeVisible, setChromeVisible] = useState(true);
  const [showFilmstrip, setShowFilmstrip] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [displayedSpread, setDisplayedSpread] = useState<{ pages: number[]; width: number } | null>(null);
  const [spreadLoading, setSpreadLoading] = useState(false);
  const [retryKey, setRetryKey] = useState(0);
  const [scrubPage, setScrubPage] = useState<number | null>(null);

  const [failedPages, setFailedPages] = useState<Record<string, boolean>>({});
  const [pageRetryNonce, setPageRetryNonce] = useState<Record<number, number>>({});
  const pendingProgressRef = useRef<{
    identifier: string;
    currentPage: number;
    totalPages: number;
    bookmarks: number[];
  } | null>(null);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const stageContentRef = useRef<HTMLDivElement | null>(null);
  const isScrubbingRef = useRef(false);
  const touchStateRef = useRef<{
    mode: 'none' | 'pan' | 'swipe' | 'pinch';
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    startPanX: number;
    startPanY: number;
    livePanX: number;
    livePanY: number;
    startTime: number;
    moved: boolean;
    pinchStartDist: number;
    pinchStartZoom: number;
    liveZoom: number;
  }>({
    mode: 'none',
    startX: 0,
    startY: 0,
    lastX: 0,
    lastY: 0,
    startPanX: 0,
    startPanY: 0,
    livePanX: 0,
    livePanY: 0,
    startTime: 0,
    moved: false,
    pinchStartDist: 0,
    pinchStartZoom: 1,
    liveZoom: 1,
  });
  const lastTapRef = useRef<{ time: number; x: number; y: number } | null>(null);
  const singleTapTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastTouchTimeRef = useRef(0);

  useEffect(() => {
    const onResize = () => setIsCompactViewport(window.innerWidth < 768);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => {
    setPan({ x: 0, y: 0 });
    setCoverFailed(false);
  }, [currentPage, viewMode, identifier]);

  useEffect(() => {
    if (zoom <= 1.05) {
      setPan({ x: 0, y: 0 });
    }
  }, [zoom]);

  useEffect(() => {
    return () => {
      if (singleTapTimerRef.current) clearTimeout(singleTapTimerRef.current);
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setAccessRestricted(false);

    api
      .getReaderManifest(identifier)
      .then((res) => {
        if (cancelled) return;
        setManifest(res.manifest);
        setIssue(res.issue);
        setCurrentPage(
          Math.max(0, Math.min(res.progress.currentPage ?? 0, res.manifest.pageCount - 1))
        );
        setBookmarks(res.progress.bookmarks ?? []);
      })
      .catch((err) => {
        if (cancelled) return;
        if (err instanceof ApiError) {
          if (err.data.accessRestricted === true) {
            setAccessRestricted(true);
          }
          if (err.data.issue && typeof err.data.issue === 'object') {
            setIssue(err.data.issue as Issue);
          }
        }
        setError(err instanceof Error ? err.message : 'Unable to load magazine pages');
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [identifier, retryKey]);

  // Save reading progress (debounced) and flush on unmount
  useEffect(() => {
    if (!manifest) return;
    pendingProgressRef.current = {
      identifier,
      currentPage,
      totalPages: manifest.pageCount,
      bookmarks,
    };
    const timer = setTimeout(() => {
      const payload = pendingProgressRef.current;
      pendingProgressRef.current = null;
      if (!payload) return;
      void api
        .saveReaderProgress(payload.identifier, {
          currentPage: payload.currentPage,
          totalPages: payload.totalPages,
          bookmarks: payload.bookmarks,
        })
        .catch(() => {});
    }, 500);
    return () => clearTimeout(timer);
  }, [identifier, currentPage, bookmarks, manifest]);

  useEffect(() => {
    return () => {
      const payload = pendingProgressRef.current;
      pendingProgressRef.current = null;
      if (!payload) return;
      void api
        .saveReaderProgress(payload.identifier, {
          currentPage: payload.currentPage,
          totalPages: payload.totalPages,
          bookmarks: payload.bookmarks,
        })
        .catch(() => {});
    };
  }, [identifier]);

  // Compute visible page indices for current view
  const visiblePages = useMemo(() => {
    if (!manifest) return [];
    const total = manifest.pageCount;
    if (viewMode === 'single') {
      return [currentPage];
    }
    if (viewMode === 'spread') {
      if (coverOffset && currentPage === 0) {
        return [0];
      }
      const left = coverOffset
        ? currentPage % 2 === 1
          ? currentPage
          : currentPage - 1
        : currentPage % 2 === 0
        ? currentPage
        : currentPage - 1;
      const safeLeft = Math.max(0, left);
      const right = safeLeft + 1;
      return right < total ? [safeLeft, right] : [safeLeft];
    }
    return [];
  }, [manifest, viewMode, coverOffset, currentPage]);

  const baseWidth = isCompactViewport ? 900 : 1200;
  const targetWidth = isCompactViewport
    ? zoom > 1.3
      ? 1600
      : 900
    : zoom > 1.3
    ? 2000
    : 1200;

  const [requestedWidth, setRequestedWidth] = useState(targetWidth);
  const prevCompactRef = useRef(isCompactViewport);

  useEffect(() => {
    if (prevCompactRef.current !== isCompactViewport) {
      prevCompactRef.current = isCompactViewport;
      setRequestedWidth(targetWidth);
      return;
    }
    if (targetWidth === requestedWidth) return;
    const timer = setTimeout(() => {
      setRequestedWidth(targetWidth);
    }, 200);
    return () => clearTimeout(timer);
  }, [targetWidth, requestedWidth, isCompactViewport]);

  useEffect(() => {
    setDisplayedSpread(null);
    setSpreadLoading(false);
    setScrubPage(null);
    isScrubbingRef.current = false;
  }, [identifier]);

  useEffect(() => {
    if (scrubPage === null) return;
    const commitScrub = () => {
      if (isScrubbingRef.current) {
        isScrubbingRef.current = false;
        setCurrentPage(scrubPage);
        setScrubPage(null);
      }
    };
    window.addEventListener('pointerup', commitScrub);
    window.addEventListener('pointercancel', commitScrub);
    return () => {
      window.removeEventListener('pointerup', commitScrub);
      window.removeEventListener('pointercancel', commitScrub);
    };
  }, [scrubPage]);

  useEffect(() => {
    if (viewMode === 'scroll') {
      setDisplayedSpread(null);
      setSpreadLoading(false);
    }
  }, [viewMode]);

  // Preload all visible pages together so spreads render atomically without snapping
  useEffect(() => {
    if (!manifest || viewMode === 'scroll' || visiblePages.length === 0) return;
    let cancelled = false;
    const activeImages: HTMLImageElement[] = [];
    const loadingTimer = setTimeout(() => {
      if (!cancelled) setSpreadLoading(true);
    }, 180);

    const loadPage = (pageIdx: number) =>
      new Promise<void>((resolve) => {
        const img = new Image();
        activeImages.push(img);
        img.onload = () => {
          if (cancelled) {
            resolve();
            return;
          }
          if (typeof img.decode === 'function') {
            img.decode().catch(() => {}).finally(resolve);
          } else {
            resolve();
          }
        };
        img.onerror = () => resolve();
        img.src = `/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${requestedWidth}`;
      });

    void Promise.all(visiblePages.map(loadPage)).then(() => {
      if (cancelled) return;
      clearTimeout(loadingTimer);
      setSpreadLoading(false);
      setDisplayedSpread({ pages: visiblePages, width: requestedWidth });
    });

    return () => {
      cancelled = true;
      clearTimeout(loadingTimer);
      for (const img of activeImages) {
        img.onload = null;
        img.onerror = null;
        img.src = '';
      }
    };
  }, [identifier, manifest, viewMode, visiblePages, requestedWidth]);

  // Prefetch next 3 pages & previous 1 page after active spread is displayed
  useEffect(() => {
    if (!manifest || viewMode === 'scroll' || visiblePages.length === 0) return;
    const activeReady =
      displayedSpread !== null &&
      displayedSpread.pages.length === visiblePages.length &&
      displayedSpread.pages.every((p, idx) => p === visiblePages[idx]);
    if (!activeReady) return;

    const prefetchImages: HTMLImageElement[] = [];
    const timer = setTimeout(() => {
      const toPrefetch = [
        currentPage - 1,
        currentPage + 1,
        currentPage + 2,
        currentPage + 3,
        currentPage + 4,
      ].filter((p) => p >= 0 && p < manifest.pageCount && !visiblePages.includes(p));

      for (const p of toPrefetch) {
        const img = new Image();
        img.src = `/api/reader/${encodeURIComponent(identifier)}/page/${p}?w=${baseWidth}`;
        prefetchImages.push(img);
      }
    }, 350);

    return () => {
      clearTimeout(timer);
      for (const img of prefetchImages) {
        img.onload = null;
        img.onerror = null;
        img.src = '';
      }
    };
  }, [identifier, manifest, currentPage, visiblePages, displayedSpread, viewMode, baseWidth]);

  const goPrev = useCallback(() => {
    if (!manifest) return;
    if (viewMode === 'spread') {
      if (coverOffset && currentPage <= 1) {
        setCurrentPage(0);
      } else {
        setCurrentPage((p) => Math.max(0, p - 2));
      }
    } else {
      setCurrentPage((p) => Math.max(0, p - 1));
    }
  }, [manifest, viewMode, coverOffset, currentPage]);

  const goNext = useCallback(() => {
    if (!manifest) return;
    const max = manifest.pageCount - 1;
    if (viewMode === 'spread') {
      if (coverOffset && currentPage === 0) {
        setCurrentPage(Math.min(max, 1));
      } else {
        setCurrentPage((p) => Math.min(max, p + 2));
      }
    } else {
      setCurrentPage((p) => Math.min(max, p + 1));
    }
  }, [manifest, viewMode, coverOffset, currentPage]);

  const toggleBookmark = useCallback(() => {
    setBookmarks((prev) =>
      prev.includes(currentPage)
        ? prev.filter((p) => p !== currentPage)
        : [...prev, currentPage].sort((a, b) => a - b)
    );
  }, [currentPage]);

  useEffect(() => {
    const onFullscreenChange = () => {
      setIsFullscreen(Boolean(document.fullscreenElement));
    };
    document.addEventListener('fullscreenchange', onFullscreenChange);
    return () => document.removeEventListener('fullscreenchange', onFullscreenChange);
  }, []);

  const toggleFullscreen = useCallback(() => {
    if (!document.fullscreenElement) {
      void containerRef.current?.requestFullscreen();
    } else {
      void document.exitFullscreen();
    }
  }, []);

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const target = e.target;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement ||
        (target instanceof HTMLElement && target.isContentEditable)
      ) {
        return;
      }
      if (e.key === 'ArrowRight' || e.key === ' ') {
        e.preventDefault();
        goNext();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        goPrev();
      } else if (e.key === 'd' || e.key === 'D') {
        setViewMode((m) => (m === 'spread' ? 'single' : 'spread'));
      } else if (e.key === 'c' || e.key === 'C') {
        setCoverOffset((v) => !v);
      } else if (e.key === 'f' || e.key === 'F') {
        toggleFullscreen();
      } else if (e.key === '+' || e.key === '=') {
        setZoom((z) => Math.min(2.5, Number((z + 0.25).toFixed(2))));
      } else if (e.key === '-') {
        setZoom((z) => Math.max(0.5, Number((z - 0.25).toFixed(2))));
      } else if (e.key === '0') {
        setZoom(1);
      } else if (e.key === 'b' || e.key === 'B') {
        toggleBookmark();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [goNext, goPrev, toggleFullscreen, toggleBookmark]);

  if (loading) {
    return (
      <div className="flex h-dvh flex-col items-center justify-center bg-[#0b0d10] px-6 text-center text-zinc-300">
        <p className="text-xs font-medium tracking-wider text-zinc-400 uppercase">
          Opening your issue of:
        </p>
        {magazineName && (
          <h2 className="mt-1.5 font-serif-display text-2xl tracking-wide text-zinc-100 sm:text-3xl">
            {magazineName}
          </h2>
        )}
        {!coverFailed && (
          <img
            src={coverUrl(identifier)}
            alt={magazineName ?? 'Issue cover'}
            decoding="async"
            onError={() => setCoverFailed(true)}
            className="mt-5 h-64 w-auto max-w-[220px] rounded-xl bg-zinc-900 object-contain shadow-2xl ring-1 ring-zinc-800 sm:h-72"
          />
        )}
        <Loader2 className="mt-5 h-5 w-5 animate-spin text-amber-400" />
      </div>
    );
  }

  if (error || !manifest) {
    return (
      <div className="flex h-dvh flex-col items-center justify-center bg-[#0b0d10] px-6 text-center">
        <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-amber-500/15 text-amber-400">
          <Lock className="h-6 w-6" />
        </div>
        <h2 className="mt-4 text-lg font-semibold text-zinc-100">
          {accessRestricted ? 'Borrow-Only on Internet Archive' : 'Unable to Stream This Issue'}
        </h2>
        <p className="mt-1.5 max-w-md text-sm text-zinc-400">
          {error ?? 'This item may be borrow-only or does not have an IIIF manifest on Internet Archive.'}
        </p>
        <div className="mt-6 flex items-center gap-3">
          <button
            onClick={() => onBack(issue?.series_id)}
            className="rounded-lg bg-zinc-800 px-4 py-2 text-sm text-zinc-200 hover:bg-zinc-700"
          >
            Go Back
          </button>
          {!accessRestricted && (
            <button
              onClick={() => setRetryKey((k) => k + 1)}
              className="flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2 text-sm text-zinc-200 hover:bg-zinc-800"
            >
              <RotateCcw className="h-4 w-4" />
              Try Again
            </button>
          )}
          <a
            href={archiveDetailsUrl(identifier)}
            target="_blank"
            rel="noreferrer"
            className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-sm font-semibold text-zinc-950 hover:bg-amber-400"
          >
            Open on Archive.org
            <ExternalLink className="h-4 w-4" />
          </a>
        </div>
      </div>
    );
  }

  const isBookmarked = bookmarks.includes(currentPage);
  const canFullscreen = typeof document !== 'undefined' && document.fullscreenEnabled;

  const getTouchDist = (t1: React.Touch, t2: React.Touch) =>
    Math.hypot(t2.clientX - t1.clientX, t2.clientY - t1.clientY);

  const handleStageTouchStart = (e: React.TouchEvent<HTMLDivElement>) => {
    lastTouchTimeRef.current = Date.now();
    if (e.touches.length === 2) {
      const t0 = e.touches[0];
      const t1 = e.touches[1];
      if (!t0 || !t1) return;
      const dist = getTouchDist(t0, t1);
      touchStateRef.current = {
        ...touchStateRef.current,
        mode: 'pinch',
        moved: true,
        pinchStartDist: dist || 1,
        pinchStartZoom: zoom,
        liveZoom: zoom,
        livePanX: pan.x,
        livePanY: pan.y,
      };
      return;
    }

    if (e.touches.length === 1) {
      const t = e.touches[0];
      if (!t) return;
      touchStateRef.current = {
        mode: zoom > 1.05 ? 'pan' : 'swipe',
        startX: t.clientX,
        startY: t.clientY,
        lastX: t.clientX,
        lastY: t.clientY,
        startPanX: pan.x,
        startPanY: pan.y,
        livePanX: pan.x,
        livePanY: pan.y,
        startTime: Date.now(),
        moved: false,
        pinchStartDist: 0,
        pinchStartZoom: zoom,
        liveZoom: zoom,
      };
    }
  };

  const handleStageTouchMove = (e: React.TouchEvent<HTMLDivElement>) => {
    const state = touchStateRef.current;
    if (e.touches.length === 2 && state.mode === 'pinch') {
      const t0 = e.touches[0];
      const t1 = e.touches[1];
      if (!t0 || !t1) return;
      const dist = getTouchDist(t0, t1);
      const nextZoom = Number(
        Math.min(3, Math.max(1, state.pinchStartZoom * (dist / state.pinchStartDist))).toFixed(2)
      );
      state.liveZoom = nextZoom;
      if (stageContentRef.current) {
        stageContentRef.current.style.transition = 'none';
        stageContentRef.current.style.transform = `translate3d(${state.livePanX}px, ${state.livePanY}px, 0) scale(${nextZoom})`;
      }
      return;
    }

    if (e.touches.length === 1) {
      const t = e.touches[0];
      if (!t) return;
      const dx = t.clientX - state.startX;
      const dy = t.clientY - state.startY;
      if (Math.hypot(dx, dy) >= 10) {
        state.moved = true;
      }
      state.lastX = t.clientX;
      state.lastY = t.clientY;

      if (state.mode === 'pan' && zoom > 1.05) {
        const rect = stageRef.current?.getBoundingClientRect();
        const maxPanX = rect ? (rect.width * (zoom - 1)) / 2 : 600;
        const maxPanY = rect ? (rect.height * (zoom - 1)) / 2 : 600;
        const nextPanX = Math.max(-maxPanX, Math.min(maxPanX, state.startPanX + dx));
        const nextPanY = Math.max(-maxPanY, Math.min(maxPanY, state.startPanY + dy));
        state.livePanX = nextPanX;
        state.livePanY = nextPanY;
        if (stageContentRef.current) {
          stageContentRef.current.style.transition = 'none';
          stageContentRef.current.style.transform = `translate3d(${nextPanX}px, ${nextPanY}px, 0) scale(${state.liveZoom})`;
        }
      }
    }
  };

  const handleStageTouchEnd = (e: React.TouchEvent<HTMLDivElement>) => {
    lastTouchTimeRef.current = Date.now();
    const state = touchStateRef.current;
    if (stageContentRef.current) {
      stageContentRef.current.style.transition = '';
    }

    if (state.mode === 'pinch') {
      if (e.touches.length < 2) {
        setZoom(state.liveZoom);
        state.mode = 'none';
      }
      return;
    }

    if (state.mode === 'pan' && state.moved) {
      setPan({ x: state.livePanX, y: state.livePanY });
      state.mode = 'none';
      return;
    }

    const dx = state.lastX - state.startX;
    const dy = state.lastY - state.startY;
    const elapsed = Date.now() - state.startTime;

    if (state.mode === 'swipe' && zoom <= 1.05 && Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.2) {
      if (dx < 0) goNext();
      else goPrev();
      state.mode = 'none';
      return;
    }

    // Tap / Double-tap
    if (!state.moved && elapsed < 300) {
      const now = Date.now();
      const prevTap = lastTapRef.current;
      const tapX = state.startX;
      const tapY = state.startY;

      if (prevTap && now - prevTap.time < 300 && Math.hypot(tapX - prevTap.x, tapY - prevTap.y) < 40) {
        if (singleTapTimerRef.current) {
          clearTimeout(singleTapTimerRef.current);
          singleTapTimerRef.current = null;
        }
        lastTapRef.current = null;
        setZoom((z) => (z > 1.05 ? 1 : 2));
        setPan({ x: 0, y: 0 });
      } else {
        lastTapRef.current = { time: now, x: tapX, y: tapY };
        if (singleTapTimerRef.current) clearTimeout(singleTapTimerRef.current);
        const rect = stageRef.current?.getBoundingClientRect();
        singleTapTimerRef.current = setTimeout(() => {
          singleTapTimerRef.current = null;
          if (zoom > 1.05 || !rect) {
            setChromeVisible((v) => !v);
            return;
          }
          const relX = (tapX - rect.left) / Math.max(1, rect.width);
          if (relX < 0.25) {
            goPrev();
          } else if (relX > 0.75) {
            goNext();
          } else {
            setChromeVisible((v) => !v);
          }
        }, 240);
      }
    }

    state.mode = 'none';
  };

  return (
    <div
      ref={containerRef}
      className="flex h-dvh flex-col overflow-hidden overscroll-none select-none bg-[#0a0c0f] text-zinc-100"
    >
      {/* Reader Top Bar */}
      {chromeVisible && (
        <header className="safe-top safe-x flex shrink-0 items-center justify-between gap-2 border-b border-zinc-800/80 bg-[#111318] px-3 py-2 sm:gap-3 sm:px-4 sm:py-2.5">
          <div className="flex min-w-0 flex-1 items-center gap-2 sm:gap-3">
            <button
              onClick={() => onBack(issue?.series_id)}
              className="flex h-9 w-9 shrink-0 items-center justify-center gap-1.5 rounded-lg text-xs font-medium text-zinc-300 hover:bg-zinc-800 hover:text-white sm:h-10 sm:w-auto sm:px-2.5"
            >
              <ArrowLeft className="h-4 w-4" />
              <span className="hidden sm:inline">Shelf</span>
            </button>
            <div className="min-w-0">
              <div className="truncate text-sm font-medium text-zinc-100">
                {issue?.title ?? manifest.title}
              </div>
              <div className="font-mono-code text-[11px] text-zinc-500">
                Page {(scrubPage ?? currentPage) + 1} of {manifest.pageCount}
              </div>
            </div>
          </div>

          {/* Controls */}
          <div className="flex shrink-0 flex-nowrap items-center gap-1 sm:gap-1.5">
            {zoom > 1.05 && (
              <button
                onClick={() => {
                  setZoom(1);
                  setPan({ x: 0, y: 0 });
                }}
                title="Reset zoom"
                className="flex h-9 items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/15 px-2 font-mono-code text-xs text-amber-300 sm:hidden"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                {Math.round(zoom * 100)}%
              </button>
            )}

            {/* Mobile View Mode Cycle */}
            <button
              onClick={() =>
                setViewMode((m) => (m === 'single' ? 'scroll' : m === 'scroll' ? 'spread' : 'single'))
              }
              title={`View mode: ${viewMode} (tap to switch)`}
              className="flex h-9 w-9 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-amber-300 sm:hidden"
            >
              {viewMode === 'spread' ? (
                <Columns2 className="h-4 w-4" />
              ) : viewMode === 'scroll' ? (
                <Rows3 className="h-4 w-4" />
              ) : (
                <FileText className="h-4 w-4" />
              )}
            </button>

            {/* Desktop/Tablet View Mode */}
            <div className="hidden sm:flex items-center rounded-lg border border-zinc-800 bg-zinc-900 p-0.5 text-xs">
              <button
                onClick={() => setViewMode('spread')}
                title="Two-page spread (D)"
                className={`flex min-h-9 items-center gap-1 rounded-md px-2.5 py-1.5 ${
                  viewMode === 'spread' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
                }`}
              >
                <Columns2 className="h-3.5 w-3.5" />
                <span className="hidden md:inline">Spread</span>
              </button>
              <button
                onClick={() => setViewMode('single')}
                title="Single page (D)"
                className={`flex min-h-9 items-center gap-1 rounded-md px-2.5 py-1.5 ${
                  viewMode === 'single' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
                }`}
              >
                <FileText className="h-3.5 w-3.5" />
                <span className="hidden md:inline">Single</span>
              </button>
              <button
                onClick={() => setViewMode('scroll')}
                title="Vertical scroll"
                className={`flex min-h-9 items-center gap-1 rounded-md px-2.5 py-1.5 ${
                  viewMode === 'scroll' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
                }`}
              >
                <Rows3 className="h-3.5 w-3.5" />
                <span className="hidden md:inline">Scroll</span>
              </button>
            </div>

            {viewMode === 'spread' && (
              <button
                onClick={() => setCoverOffset((v) => !v)}
                title="Cover page solo offset (C)"
                className={`flex h-9 w-9 items-center justify-center gap-1 rounded-lg border text-xs sm:h-10 sm:w-auto sm:px-2.5 ${
                  coverOffset
                    ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                    : 'border-zinc-800 bg-zinc-900 text-zinc-400'
                }`}
              >
                <BookOpen className="h-4 w-4 sm:h-3.5 sm:w-3.5" />
                <span className="hidden lg:inline">Cover Solo</span>
              </button>
            )}

            {/* Zoom */}
            <div className="hidden sm:flex items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-1.5 py-1 text-xs">
              <button
                onClick={() => setZoom((z) => Math.max(0.5, Number((z - 0.25).toFixed(2))))}
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
                title="Zoom out (-)"
              >
                <ZoomOut className="h-3.5 w-3.5" />
              </button>
              <span className="w-11 text-center font-mono-code text-[11px] text-zinc-300">
                {Math.round(zoom * 100)}%
              </span>
              <button
                onClick={() => setZoom((z) => Math.min(2.5, Number((z + 0.25).toFixed(2))))}
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
                title="Zoom in (+)"
              >
                <ZoomIn className="h-3.5 w-3.5" />
              </button>
              {zoom !== 1 && (
                <button
                  onClick={() => setZoom(1)}
                  className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
                  title="Reset zoom (0)"
                >
                  <RotateCcw className="h-3 w-3" />
                </button>
              )}
            </div>

            <button
              onClick={toggleBookmark}
              title="Bookmark page (B)"
              className={`flex h-9 w-9 items-center justify-center rounded-lg border sm:h-10 sm:w-10 ${
                isBookmarked
                  ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                  : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white'
              }`}
            >
              <Bookmark className="h-4 w-4" />
            </button>

            <button
              onClick={() => setShowFilmstrip((v) => !v)}
              title="Toggle thumbnail strip"
              className={`flex h-9 w-9 items-center justify-center rounded-lg border sm:h-10 sm:w-10 ${
                showFilmstrip
                  ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                  : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white'
              }`}
            >
              <Film className="h-4 w-4" />
            </button>

            <a
              href={archiveDetailsUrl(identifier)}
              target="_blank"
              rel="noreferrer"
              title="Open on Archive.org"
              aria-label="Open on Archive.org"
              className="flex h-9 items-center justify-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 text-xs text-zinc-400 hover:border-zinc-700 hover:text-amber-300 sm:h-10"
            >
              <ExternalLink className="h-4 w-4" />
              <span className="hidden xl:inline">Archive.org</span>
            </a>

            {canFullscreen && (
              <button
                onClick={toggleFullscreen}
                title="Toggle fullscreen (F)"
                className="hidden sm:flex h-10 w-10 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white"
              >
                {isFullscreen ? <Minimize2 className="h-4 w-4" /> : <Maximize2 className="h-4 w-4" />}
              </button>
            )}
          </div>
        </header>
      )}

      {/* Main Reader Viewport */}
      {viewMode === 'scroll' ? (
        <div
          className="flex-1 overflow-y-auto px-3 py-4 sm:px-4 sm:py-6"
          onClick={() => {
            if (Date.now() - lastTouchTimeRef.current > 500) {
              setChromeVisible((v) => !v);
            }
          }}
        >
          <div className="mx-auto flex max-w-4xl flex-col items-center gap-4">
            {manifest.pages.map((p) => (
              <div
                key={p.index}
                className="w-full text-center"
                style={{ contentVisibility: 'auto', containIntrinsicSize: 'auto 900px' }}
              >
                <img
                  src={`/api/reader/${encodeURIComponent(identifier)}/page/${p.index}?w=${requestedWidth}`}
                  alt={p.label}
                  loading="lazy"
                  decoding="async"
                  style={{
                    width: `${Math.min(100, zoom * 100)}%`,
                    aspectRatio:
                      p.width > 0 && p.height > 0 ? `${p.width} / ${p.height}` : '3 / 4',
                  }}
                  className="mx-auto rounded bg-zinc-900 shadow-2xl"
                />
                <div className="mt-1 font-mono-code text-[11px] text-zinc-500">
                  Page {p.index + 1}
                </div>
              </div>
            ))}
          </div>
        </div>
      ) : (
        <div
          ref={stageRef}
          onTouchStart={handleStageTouchStart}
          onTouchMove={handleStageTouchMove}
          onTouchEnd={handleStageTouchEnd}
          onTouchCancel={handleStageTouchEnd}
          onClick={(e) => {
            if (Date.now() - lastTouchTimeRef.current < 500) return;
            if (e.target === e.currentTarget) {
              setChromeVisible((v) => !v);
            }
          }}
          className="relative flex flex-1 touch-none items-center justify-center overflow-hidden p-2 sm:p-4"
        >
          {/* Click zones for prev / next when not zoomed (desktop mouse) */}
          {zoom <= 1.05 && (
            <>
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  if (Date.now() - lastTouchTimeRef.current < 500) return;
                  goPrev();
                }}
                disabled={currentPage === 0}
                aria-label="Previous page"
                className="hidden sm:block absolute inset-y-0 left-0 z-10 w-1/5 cursor-w-resize opacity-0"
              />
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  if (Date.now() - lastTouchTimeRef.current < 500) return;
                  goNext();
                }}
                disabled={currentPage >= manifest.pageCount - 1}
                aria-label="Next page"
                className="hidden sm:block absolute inset-y-0 right-0 z-10 w-1/5 cursor-e-resize opacity-0"
              />
            </>
          )}

          <div
            ref={stageContentRef}
            className="flex h-full w-full items-center justify-center gap-1 transition-transform duration-75"
            style={{
              transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`,
              transformOrigin: 'center center',
              willChange: zoom > 1.05 ? 'transform' : undefined,
            }}
          >
            {!displayedSpread ? (
              <div className="flex flex-col items-center gap-3 text-center text-zinc-400">
                <Loader2 className="h-6 w-6 animate-spin text-amber-400" />
                <span className="text-xs">
                  Loading {visiblePages.length > 1 ? `pages ${(visiblePages[0] ?? 0) + 1}–${(visiblePages[visiblePages.length - 1] ?? 0) + 1}` : `page ${(visiblePages[0] ?? currentPage) + 1}`}...
                </span>
              </div>
            ) : (
              displayedSpread.pages.map((pageIdx) => {
                const pageMeta = manifest.pages[pageIdx];
                const retryNonce = pageRetryNonce[pageIdx] ?? 0;
                const pageKey = `${identifier}:${pageIdx}:${displayedSpread.width}:${retryNonce}`;
                if (failedPages[pageKey]) {
                  return (
                    <div
                      key={pageIdx}
                      style={{
                        aspectRatio: pageMeta ? `${pageMeta.width} / ${pageMeta.height}` : '3 / 4',
                      }}
                      className="flex h-full max-h-full flex-col items-center justify-center gap-3 rounded-sm border border-zinc-800 bg-zinc-900/90 px-6 text-center text-xs text-zinc-400 shadow-2xl shadow-black/80"
                    >
                      <AlertCircle className="h-6 w-6 text-amber-400" />
                      <span>Page {pageIdx + 1} failed to load</span>
                      <button
                        type="button"
                        onClick={() => {
                          setFailedPages((prev) => {
                            const next = { ...prev };
                            delete next[pageKey];
                            return next;
                          });
                          setPageRetryNonce((prev) => ({
                            ...prev,
                            [pageIdx]: (prev[pageIdx] ?? 0) + 1,
                          }));
                        }}
                        className="rounded-md bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
                      >
                        Retry
                      </button>
                    </div>
                  );
                }
                const pageUrl = `/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${displayedSpread.width}${retryNonce > 0 ? `&r=${retryNonce}` : ''}`;
                return (
                  <img
                    key={pageKey}
                    src={pageUrl}
                    alt={`Page ${pageIdx + 1}`}
                    draggable={false}
                    style={{
                      aspectRatio: pageMeta ? `${pageMeta.width} / ${pageMeta.height}` : undefined,
                    }}
                    onError={() => {
                      setFailedPages((prev) => ({ ...prev, [pageKey]: true }));
                    }}
                    onClick={() => {
                      if (Date.now() - lastTouchTimeRef.current < 500) return;
                      setChromeVisible((v) => !v);
                    }}
                    className="max-h-full w-auto max-w-full rounded-sm bg-zinc-900 object-contain shadow-2xl shadow-black/80"
                  />
                );
              })
            )}
          </div>

          {displayedSpread && spreadLoading && (
            <div className="pointer-events-none absolute right-4 top-4 z-20 flex items-center gap-1.5 rounded-full border border-zinc-700/80 bg-zinc-900/90 px-2.5 py-1 text-[11px] text-zinc-300 shadow-lg backdrop-blur-xs">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-400" />
              <span>Loading spread...</span>
            </div>
          )}
        </div>
      )}

      {/* Filmstrip Thumbnail Scrubber */}
      {chromeVisible && showFilmstrip && (
        <div className="safe-x flex shrink-0 gap-2 overflow-x-auto border-t border-zinc-800 bg-[#111318] px-4 py-2.5">
          {manifest.pages.map((p) => {
            const active = visiblePages.includes(p.index) || currentPage === p.index;
            return (
              <button
                key={p.index}
                onClick={() => setCurrentPage(p.index)}
                className={`shrink-0 rounded-md p-0.5 transition ${
                  active ? 'ring-2 ring-amber-400' : 'opacity-65 hover:opacity-100'
                }`}
              >
                <img
                  src={`/api/reader/${encodeURIComponent(identifier)}/page/${p.index}?w=180`}
                  alt={`Thumb ${p.index + 1}`}
                  loading="lazy"
                  decoding="async"
                  className="h-20 w-14 rounded-xs bg-zinc-900 object-cover"
                />
                <div className="mt-0.5 text-center font-mono-code text-[10px] text-zinc-400">
                  {p.index + 1}
                </div>
              </button>
            );
          })}
        </div>
      )}

      {/* Bottom Scrubber Bar */}
      {chromeVisible && (
        <footer className="safe-bottom safe-x flex shrink-0 items-center gap-3 border-t border-zinc-800/80 bg-[#111318] px-3 py-2 sm:gap-4 sm:px-4 sm:py-2.5">
          <button
            onClick={goPrev}
            disabled={currentPage === 0}
            className="min-h-10 rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
          >
            Prev
          </button>

          <input
            type="range"
            aria-label="Page scrubber"
            aria-valuetext={`Page ${(scrubPage ?? currentPage) + 1} of ${manifest.pageCount}`}
            min={0}
            max={Math.max(0, manifest.pageCount - 1)}
            value={scrubPage ?? currentPage}
            onPointerDown={() => {
              isScrubbingRef.current = true;
            }}
            onChange={(e) => {
              const next = Number(e.target.value);
              if (isScrubbingRef.current) {
                setScrubPage(next);
              } else {
                setCurrentPage(next);
              }
            }}
            onPointerUp={() => {
              if (isScrubbingRef.current) {
                isScrubbingRef.current = false;
                if (scrubPage !== null) {
                  setCurrentPage(scrubPage);
                  setScrubPage(null);
                }
              }
            }}
            className="h-2 flex-1 cursor-pointer accent-amber-500"
          />

          <button
            onClick={goNext}
            disabled={currentPage >= manifest.pageCount - 1}
            className="min-h-10 rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
          >
            Next
          </button>

          {bookmarks.length > 0 && (
            <div className="hidden md:flex items-center gap-1 text-xs text-zinc-400">
              <Bookmark className="h-3 w-3 text-amber-400" />
              {bookmarks.slice(0, 5).map((b) => (
                <button
                  key={b}
                  onClick={() => setCurrentPage(b)}
                  className="rounded bg-zinc-800 px-1.5 py-0.5 font-mono-code text-[10px] text-amber-300 hover:bg-zinc-700"
                >
                  p.{b + 1}
                </button>
              ))}
            </div>
          )}
        </footer>
      )}
    </div>
  );
}
