import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AlertCircle, ExternalLink, Loader2, Lock, RotateCcw } from 'lucide-react';
import {
  ApiError,
  api,
  archiveDetailsUrl,
  coverUrl,
  type Issue,
  type ReaderManifest,
  type ReaderPrefs,
  type ReaderViewMode,
  type ReadingDirection,
} from '../api';
import { ReaderBookmarksDrawer } from './reader/ReaderBookmarksDrawer';
import { ReaderFilmstrip } from './reader/ReaderFilmstrip';
import {
  canGoNext,
  canGoPrev,
  computeNextPage,
  computePrevPage,
  computeVisiblePages,
  getDisplayOrderedPages,
  getPrefetchPages,
} from './reader/readerMath';
import { ReaderScrollView, type ReaderScrollViewHandle } from './reader/ReaderScrollView';
import { ReaderToolbar } from './reader/ReaderToolbar';
import { ShortcutHelpModal } from './reader/ShortcutHelpModal';

interface ReaderPageProps {
  identifier: string;
  magazineName?: string;
  initialPrefs?: ReaderPrefs;
  onPrefsChange?: (patch: ReaderPrefs) => void;
  onBack: (seriesId?: string) => void;
}

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 3.0;

function clampZoom(z: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Number(z.toFixed(2))));
}

export function ReaderPage({
  identifier,
  magazineName,
  initialPrefs,
  onPrefsChange,
  onBack,
}: ReaderPageProps) {
  const [manifest, setManifest] = useState<ReaderManifest | null>(null);
  const [issue, setIssue] = useState<Issue | null>(null);
  const [loading, setLoading] = useState(true);
  const [coverFailed, setCoverFailed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [accessRestricted, setAccessRestricted] = useState(false);

  const [currentPage, setCurrentPage] = useState(0);
  const [bookmarks, setBookmarks] = useState<number[]>([]);
  const [viewMode, setViewModeState] = useState<ReaderViewMode>(() => {
    if (initialPrefs?.viewMode) return initialPrefs.viewMode;
    return typeof window !== 'undefined' && window.innerWidth < 768 ? 'single' : 'spread';
  });
  const [isCompactViewport, setIsCompactViewport] = useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 768 : false
  );
  const [coverOffset, setCoverOffsetState] = useState<boolean>(
    initialPrefs?.coverOffset ?? true
  );
  const [readingDirection, setReadingDirectionState] = useState<ReadingDirection>(
    initialPrefs?.readingDirection ?? 'ltr'
  );
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [chromeVisible, setChromeVisible] = useState(true);
  const [showFilmstrip, setShowFilmstrip] = useState(false);
  const [showBookmarks, setShowBookmarks] = useState(false);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [displayedSpread, setDisplayedSpread] = useState<{ pages: number[]; width: number } | null>(
    null
  );
  const [spreadLoading, setSpreadLoading] = useState(false);
  const [retryKey, setRetryKey] = useState(0);
  const [scrubPage, setScrubPage] = useState<number | null>(null);
  const [failedPages, setFailedPages] = useState<Record<string, boolean>>({});
  const [pageRetryNonce, setPageRetryNonce] = useState<Record<number, number>>({});

  // Skip no-op initial saveReaderProgress immediately after opening an issue.
  const userInteractedRef = useRef(false);
  const pendingProgressRef = useRef<{
    identifier: string;
    currentPage: number;
    totalPages: number;
    bookmarks: number[];
  } | null>(null);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const stageContentRef = useRef<HTMLDivElement | null>(null);
  const scrollViewRef = useRef<ReaderScrollViewHandle | null>(null);
  const isScrubbingRef = useRef(false);
  const scrubValueRef = useRef<number | null>(null);
  const dragPanRef = useRef<{
    active: boolean;
    pointerId: number;
    startX: number;
    startY: number;
    startPanX: number;
    startPanY: number;
    maxPanX: number;
    maxPanY: number;
    moved: boolean;
  } | null>(null);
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
    rectWidth: number;
    rectHeight: number;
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
    rectWidth: 0,
    rectHeight: 0,
    startTime: 0,
    moved: false,
    pinchStartDist: 0,
    pinchStartZoom: 1,
    liveZoom: 1,
  });
  const lastTapRef = useRef<{ time: number; x: number; y: number } | null>(null);
  const singleTapTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastTouchTimeRef = useRef(0);

  const setViewMode = useCallback(
    (mode: ReaderViewMode) => {
      setViewModeState(mode);
      onPrefsChange?.({ viewMode: mode });
    },
    [onPrefsChange]
  );

  const setCoverOffset = useCallback(
    (next: boolean | ((v: boolean) => boolean)) => {
      setCoverOffsetState((prev) => {
        const val = typeof next === 'function' ? next(prev) : next;
        onPrefsChange?.({ coverOffset: val });
        return val;
      });
    },
    [onPrefsChange]
  );

  const toggleReadingDirection = useCallback(() => {
    setReadingDirectionState((prev) => {
      const next: ReadingDirection = prev === 'ltr' ? 'rtl' : 'ltr';
      onPrefsChange?.({ readingDirection: next });
      return next;
    });
  }, [onPrefsChange]);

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

  // Reset per-issue transient state cleanly when switching issues.
  useEffect(() => {
    setDisplayedSpread(null);
    setSpreadLoading(false);
    setScrubPage(null);
    setFailedPages({});
    setPageRetryNonce({});
    isScrubbingRef.current = false;
    scrubValueRef.current = null;
    userInteractedRef.current = false;
  }, [identifier]);

  // Always release scrubber lock on global pointerup/pointercancel.
  useEffect(() => {
    const finishScrub = () => {
      if (!isScrubbingRef.current) return;
      isScrubbingRef.current = false;
      const target = scrubValueRef.current;
      scrubValueRef.current = null;
      if (target !== null) {
        userInteractedRef.current = true;
        setCurrentPage(target);
        if (viewMode === 'scroll') {
          scrollViewRef.current?.scrollToPage(target);
        }
        setScrubPage(null);
      }
    };
    window.addEventListener('pointerup', finishScrub);
    window.addEventListener('pointercancel', finishScrub);
    return () => {
      window.removeEventListener('pointerup', finishScrub);
      window.removeEventListener('pointercancel', finishScrub);
    };
  }, [viewMode]);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setAccessRestricted(false);

    api
      .getReaderManifest(identifier, controller.signal)
      .then((res) => {
        setManifest(res.manifest);
        setIssue(res.issue);
        const maxPage = Math.max(0, res.manifest.pageCount - 1);
        setCurrentPage(Math.max(0, Math.min(res.progress.currentPage ?? 0, maxPage)));
        setBookmarks(res.progress.bookmarks ?? []);
      })
      .catch((err) => {
        if (controller.signal.aborted) return;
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
        if (!controller.signal.aborted) setLoading(false);
      });

    return () => {
      controller.abort();
    };
  }, [identifier, retryKey]);

  // Save reading progress (debounced) only after user interaction, and flush on unmount.
  useEffect(() => {
    if (!manifest || manifest.pageCount <= 0 || !userInteractedRef.current) return;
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

  const pageCount = manifest?.pageCount ?? 0;

  const visiblePages = useMemo(
    () => computeVisiblePages(pageCount, currentPage, viewMode, coverOffset),
    [pageCount, viewMode, coverOffset, currentPage]
  );

  const orderedVisiblePages = useMemo(
    () => getDisplayOrderedPages(visiblePages, readingDirection),
    [visiblePages, readingDirection]
  );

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
    if (viewMode === 'scroll') {
      setDisplayedSpread(null);
      setSpreadLoading(false);
    }
  }, [viewMode]);

  // Preload active spread pages atomically so spreads render without snapping.
  useEffect(() => {
    if (!manifest || manifest.pageCount <= 0 || viewMode === 'scroll' || visiblePages.length === 0) {
      return;
    }
    let cancelled = false;
    const activeImages: HTMLImageElement[] = [];
    const failedHere: Record<string, boolean> = {};
    const loadingTimer = setTimeout(() => {
      if (!cancelled) setSpreadLoading(true);
    }, 180);

    const loadPage = (pageIdx: number) =>
      new Promise<void>((resolve) => {
        const retryNonce = pageRetryNonce[pageIdx] ?? 0;
        const pageKey = `${identifier}:${pageIdx}:${requestedWidth}:${retryNonce}`;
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
        img.onerror = () => {
          failedHere[pageKey] = true;
          resolve();
        };
        img.src = `/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${requestedWidth}${
          retryNonce > 0 ? `&r=${retryNonce}` : ''
        }`;
      });

    void Promise.all(visiblePages.map(loadPage)).then(() => {
      if (cancelled) return;
      clearTimeout(loadingTimer);
      setSpreadLoading(false);
      if (Object.keys(failedHere).length > 0) {
        setFailedPages((prev) => ({ ...prev, ...failedHere }));
      }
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
  }, [identifier, manifest, viewMode, visiblePages, requestedWidth, pageRetryNonce]);

  // Prefetch adjacent pages at matching width, capped to 2 concurrent requests.
  useEffect(() => {
    if (!manifest || manifest.pageCount <= 0 || viewMode === 'scroll' || visiblePages.length === 0) {
      return;
    }
    const activeReady =
      displayedSpread !== null &&
      displayedSpread.pages.length === visiblePages.length &&
      displayedSpread.pages.every((p, idx) => p === visiblePages[idx]);
    if (!activeReady) return;

    let cancelled = false;
    const activeImages: HTMLImageElement[] = [];
    const timer = setTimeout(() => {
      const queue = getPrefetchPages(manifest.pageCount, visiblePages);
      let inFlight = 0;

      const pump = () => {
        while (!cancelled && inFlight < 2 && queue.length > 0) {
          const pageIdx = queue.shift();
          if (pageIdx === undefined) break;
          inFlight += 1;
          const img = new Image();
          activeImages.push(img);
          const done = () => {
            inFlight -= 1;
            pump();
          };
          img.onload = done;
          img.onerror = done;
          img.src = `/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${requestedWidth}`;
        }
      };
      pump();
    }, 350);

    return () => {
      cancelled = true;
      clearTimeout(timer);
      for (const img of activeImages) {
        img.onload = null;
        img.onerror = null;
        img.src = '';
      }
    };
  }, [identifier, manifest, visiblePages, displayedSpread, viewMode, requestedWidth]);

  const jumpToPage = useCallback(
    (pageIdx: number) => {
      if (pageCount <= 0) return;
      const clamped = Math.max(0, Math.min(pageCount - 1, pageIdx));
      userInteractedRef.current = true;
      setCurrentPage(clamped);
      if (viewMode === 'scroll') {
        scrollViewRef.current?.scrollToPage(clamped);
      }
    },
    [pageCount, viewMode]
  );

  const goPrev = useCallback(() => {
    if (pageCount <= 0) return;
    const next = computePrevPage(pageCount, currentPage, viewMode, coverOffset);
    jumpToPage(next);
  }, [pageCount, currentPage, viewMode, coverOffset, jumpToPage]);

  const goNext = useCallback(() => {
    if (pageCount <= 0) return;
    const next = computeNextPage(pageCount, currentPage, viewMode, coverOffset);
    jumpToPage(next);
  }, [pageCount, currentPage, viewMode, coverOffset, jumpToPage]);

  const toggleBookmark = useCallback(() => {
    userInteractedRef.current = true;
    setBookmarks((prev) =>
      prev.includes(currentPage)
        ? prev.filter((p) => p !== currentPage)
        : [...prev, currentPage].sort((a, b) => a - b)
    );
  }, [currentPage]);

  const removeBookmark = useCallback((pageIdx: number) => {
    userInteractedRef.current = true;
    setBookmarks((prev) => prev.filter((p) => p !== pageIdx));
  }, []);

  useEffect(() => {
    const onFullscreenChange = () => {
      setIsFullscreen(Boolean(document.fullscreenElement));
    };
    document.addEventListener('fullscreenchange', onFullscreenChange);
    return () => document.removeEventListener('fullscreenchange', onFullscreenChange);
  }, []);

  const toggleFullscreen = useCallback(() => {
    if (!document.fullscreenElement) {
      void containerRef.current?.requestFullscreen?.();
    } else {
      void document.exitFullscreen?.();
    }
  }, []);

  // Keyboard shortcuts (RTL-aware ArrowLeft/ArrowRight).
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
      if (e.key === 'Escape') {
        if (showShortcuts) {
          setShowShortcuts(false);
        } else if (showBookmarks) {
          setShowBookmarks(false);
        } else if (showFilmstrip) {
          setShowFilmstrip(false);
        }
        return;
      }
      if (showBookmarks || showShortcuts) return;

      if (e.key === 'ArrowRight') {
        e.preventDefault();
        if (readingDirection === 'rtl') goPrev();
        else goNext();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        if (readingDirection === 'rtl') goNext();
        else goPrev();
      } else if (e.key === ' ') {
        e.preventDefault();
        if (e.shiftKey) goPrev();
        else goNext();
      } else if (e.key === 'PageDown') {
        e.preventDefault();
        goNext();
      } else if (e.key === 'PageUp') {
        e.preventDefault();
        goPrev();
      } else if (e.key === 'Home') {
        e.preventDefault();
        jumpToPage(0);
      } else if (e.key === 'End') {
        e.preventDefault();
        jumpToPage(pageCount - 1);
      } else if (e.key === 'd' || e.key === 'D') {
        setViewMode(viewMode === 'spread' ? 'single' : 'spread');
      } else if (e.key === 's' || e.key === 'S') {
        setViewMode(viewMode === 'scroll' ? 'single' : 'scroll');
      } else if (e.key === 'c' || e.key === 'C') {
        setCoverOffset((v) => !v);
      } else if (e.key === 'r' || e.key === 'R') {
        toggleReadingDirection();
      } else if (e.key === 'f' || e.key === 'F') {
        toggleFullscreen();
      } else if (e.key === '+' || e.key === '=') {
        setZoom((z) => clampZoom(z + 0.25));
      } else if (e.key === '-') {
        setZoom((z) => clampZoom(z - 0.25));
      } else if (e.key === '0') {
        setZoom(1);
      } else if (e.key === 'b' || e.key === 'B') {
        toggleBookmark();
      } else if (e.key === '?') {
        e.preventDefault();
        setShowShortcuts(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    goNext,
    goPrev,
    jumpToPage,
    pageCount,
    viewMode,
    setViewMode,
    setCoverOffset,
    toggleReadingDirection,
    readingDirection,
    toggleFullscreen,
    toggleBookmark,
    showBookmarks,
    showShortcuts,
    showFilmstrip,
  ]);

  if (loading) {
    return (
      <div className="flex h-dvh flex-col items-center justify-center bg-[#0b0d10] px-6 text-center text-zinc-300">
        <p className="text-xs font-medium uppercase tracking-wider text-zinc-400">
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
          {error ??
            'This item may be borrow-only or does not have an IIIF manifest on Internet Archive.'}
        </p>
        <div className="mt-6 flex flex-wrap items-center justify-center gap-3">
          <button
            type="button"
            onClick={() => onBack(issue?.series_id)}
            className="rounded-lg bg-zinc-800 px-4 py-2 text-sm text-zinc-200 hover:bg-zinc-700"
          >
            Go Back
          </button>
          {!accessRestricted && (
            <button
              type="button"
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
            rel="noopener noreferrer"
            className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-sm font-semibold text-zinc-950 hover:bg-amber-400"
          >
            Open on Archive.org
            <ExternalLink className="h-4 w-4" />
          </a>
        </div>
      </div>
    );
  }

  if (manifest.pageCount <= 0) {
    return (
      <div className="flex h-dvh flex-col items-center justify-center bg-[#0b0d10] px-6 text-center">
        <AlertCircle className="h-10 w-10 text-amber-400" />
        <h2 className="mt-4 text-lg font-semibold text-zinc-100">No Pages Available</h2>
        <p className="mt-1.5 max-w-md text-sm text-zinc-400">
          This Internet Archive item returned an empty page manifest.
        </p>
        <button
          type="button"
          onClick={() => onBack(issue?.series_id)}
          className="mt-6 rounded-lg bg-zinc-800 px-4 py-2 text-sm text-zinc-200 hover:bg-zinc-700"
        >
          Go Back
        </button>
      </div>
    );
  }

  const isBookmarked = bookmarks.includes(currentPage);
  const canFullscreen = typeof document !== 'undefined' && document.fullscreenEnabled;
  const prevDisabled = !canGoPrev(pageCount, currentPage, viewMode, coverOffset);
  const nextDisabled = !canGoNext(pageCount, currentPage, viewMode, coverOffset);

  const getTouchDist = (t1: React.Touch, t2: React.Touch) =>
    Math.hypot(t2.clientX - t1.clientX, t2.clientY - t1.clientY);

  const handleStageTouchStart = (e: React.TouchEvent<HTMLDivElement>) => {
    if ((e.target as Element).closest?.('button, a')) return;
    lastTouchTimeRef.current = Date.now();
    const rect = stageRef.current?.getBoundingClientRect();

    if (e.touches.length === 2) {
      const t0 = e.touches[0];
      const t1 = e.touches[1];
      if (!t0 || !t1) return;
      const dist = getTouchDist(t0, t1);
      touchStateRef.current = {
        ...touchStateRef.current,
        mode: 'pinch',
        moved: true,
        rectWidth: rect?.width ?? 0,
        rectHeight: rect?.height ?? 0,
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
        rectWidth: rect?.width ?? 0,
        rectHeight: rect?.height ?? 0,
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
    if (state.mode === 'none') return;

    if (e.touches.length === 2 && state.mode === 'pinch') {
      const t0 = e.touches[0];
      const t1 = e.touches[1];
      if (!t0 || !t1) return;
      const dist = getTouchDist(t0, t1);
      const nextZoom = Math.min(
        MAX_ZOOM,
        Math.max(1, Number((state.pinchStartZoom * (dist / state.pinchStartDist)).toFixed(2)))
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

      if (state.mode === 'pan' && state.liveZoom > 1.05) {
        const maxPanX = state.rectWidth > 0 ? (state.rectWidth * (state.liveZoom - 1)) / 2 : 600;
        const maxPanY = state.rectHeight > 0 ? (state.rectHeight * (state.liveZoom - 1)) / 2 : 600;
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
    if (state.mode === 'none') return;
    if (stageContentRef.current) {
      stageContentRef.current.style.transition = '';
    }

    if (state.mode === 'pinch') {
      // Smooth 2-finger -> 1-finger transition into pan without bogus tap/swipe.
      if (e.touches.length === 1 && e.touches[0]) {
        const rem = e.touches[0];
        setZoom(state.liveZoom);
        state.mode = state.liveZoom > 1.05 ? 'pan' : 'none';
        state.startX = rem.clientX;
        state.startY = rem.clientY;
        state.lastX = rem.clientX;
        state.lastY = rem.clientY;
        state.startPanX = state.livePanX;
        state.startPanY = state.livePanY;
        state.moved = true;
        return;
      }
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

    if (
      state.mode === 'swipe' &&
      zoom <= 1.05 &&
      Math.abs(dx) > 50 &&
      Math.abs(dx) > Math.abs(dy) * 1.2
    ) {
      if (dx < 0) {
        if (readingDirection === 'rtl') goPrev();
        else goNext();
      } else {
        if (readingDirection === 'rtl') goNext();
        else goPrev();
      }
      state.mode = 'none';
      return;
    }

    if (!state.moved && elapsed < 300) {
      const now = Date.now();
      const prevTap = lastTapRef.current;
      const tapX = state.startX;
      const tapY = state.startY;
      const rect = stageRef.current?.getBoundingClientRect();

      if (prevTap && now - prevTap.time < 300 && Math.hypot(tapX - prevTap.x, tapY - prevTap.y) < 40) {
        if (singleTapTimerRef.current) {
          clearTimeout(singleTapTimerRef.current);
          singleTapTimerRef.current = null;
        }
        lastTapRef.current = null;
        if (zoom > 1.05) {
          setZoom(1);
          setPan({ x: 0, y: 0 });
        } else {
          // Zoom toward the tapped coordinates.
          const nextZoom = 2;
          setZoom(nextZoom);
          if (rect) {
            const offsetX = rect.left + rect.width / 2 - tapX;
            const offsetY = rect.top + rect.height / 2 - tapY;
            const maxX = (rect.width * (nextZoom - 1)) / 2;
            const maxY = (rect.height * (nextZoom - 1)) / 2;
            setPan({
              x: Math.max(-maxX, Math.min(maxX, offsetX)),
              y: Math.max(-maxY, Math.min(maxY, offsetY)),
            });
          }
        }
      } else {
        lastTapRef.current = { time: now, x: tapX, y: tapY };
        if (singleTapTimerRef.current) clearTimeout(singleTapTimerRef.current);
        singleTapTimerRef.current = setTimeout(() => {
          singleTapTimerRef.current = null;
          if (zoom > 1.05 || !rect) {
            setChromeVisible((v) => !v);
            return;
          }
          const relX = (tapX - rect.left) / Math.max(1, rect.width);
          if (relX < 0.25) {
            if (readingDirection === 'rtl') goNext();
            else goPrev();
          } else if (relX > 0.75) {
            if (readingDirection === 'rtl') goPrev();
            else goNext();
          } else {
            setChromeVisible((v) => !v);
          }
        }, 240);
      }
    }

    state.mode = 'none';
  };

  // Desktop mouse drag-to-pan when zoomed.
  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.pointerType !== 'mouse' || e.button !== 0 || zoom <= 1.05) return;
    if ((e.target as Element).closest?.('button, a')) return;
    const rect = stageRef.current?.getBoundingClientRect();
    dragPanRef.current = {
      active: true,
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      startPanX: pan.x,
      startPanY: pan.y,
      maxPanX: rect ? (rect.width * (zoom - 1)) / 2 : 600,
      maxPanY: rect ? (rect.height * (zoom - 1)) / 2 : 600,
      moved: false,
    };
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleStagePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragPanRef.current;
    if (!drag || !drag.active || e.pointerId !== drag.pointerId) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (Math.hypot(dx, dy) >= 4) drag.moved = true;
    const nextX = Math.max(-drag.maxPanX, Math.min(drag.maxPanX, drag.startPanX + dx));
    const nextY = Math.max(-drag.maxPanY, Math.min(drag.maxPanY, drag.startPanY + dy));
    setPan({ x: nextX, y: nextY });
  };

  const handleStagePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragPanRef.current;
    if (!drag || e.pointerId !== drag.pointerId) return;
    dragPanRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (!drag.moved) {
      setChromeVisible((v) => !v);
    }
  };

  const handleStageWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (!e.ctrlKey && zoom <= 1.05) return;
    e.preventDefault();
    const delta = e.deltaY < 0 ? 0.2 : -0.2;
    setZoom((z) => clampZoom(z + delta));
  };

  const loadingText =
    viewMode === 'spread' && visiblePages.length > 1 ? 'Loading spread...' : 'Loading page...';

  return (
    <div
      ref={containerRef}
      className="flex h-dvh flex-col overflow-hidden overscroll-none select-none bg-[#0a0c0f] text-zinc-100"
    >
      {chromeVisible && (
        <ReaderToolbar
          identifier={identifier}
          title={issue?.title ?? manifest.title}
          currentPage={scrubPage ?? currentPage}
          pageCount={pageCount}
          viewMode={viewMode}
          onViewModeChange={setViewMode}
          coverOffset={coverOffset}
          onToggleCoverOffset={() => setCoverOffset((v) => !v)}
          readingDirection={readingDirection}
          onToggleReadingDirection={toggleReadingDirection}
          zoom={zoom}
          onZoomChange={(z) => setZoom(clampZoom(z))}
          onResetZoom={() => {
            setZoom(1);
            setPan({ x: 0, y: 0 });
          }}
          isBookmarked={isBookmarked}
          bookmarkCount={bookmarks.length}
          onToggleBookmark={toggleBookmark}
          onOpenBookmarks={() => setShowBookmarks(true)}
          showFilmstrip={showFilmstrip}
          onToggleFilmstrip={() => setShowFilmstrip((v) => !v)}
          canFullscreen={canFullscreen}
          isFullscreen={isFullscreen}
          onToggleFullscreen={toggleFullscreen}
          onOpenShortcuts={() => setShowShortcuts(true)}
          onJumpToPage={jumpToPage}
          onBack={() => onBack(issue?.series_id)}
        />
      )}

      {viewMode === 'scroll' ? (
        <ReaderScrollView
          ref={scrollViewRef}
          identifier={identifier}
          manifest={manifest}
          zoom={zoom}
          requestedWidth={requestedWidth}
          initialPage={currentPage}
          onActivePageChange={(idx) => {
            userInteractedRef.current = true;
            setCurrentPage(idx);
          }}
          onToggleChrome={() => setChromeVisible((v) => !v)}
        />
      ) : (
        <div
          ref={stageRef}
          onTouchStart={handleStageTouchStart}
          onTouchMove={handleStageTouchMove}
          onTouchEnd={handleStageTouchEnd}
          onTouchCancel={handleStageTouchEnd}
          onPointerDown={handleStagePointerDown}
          onPointerMove={handleStagePointerMove}
          onPointerUp={handleStagePointerUp}
          onPointerCancel={handleStagePointerUp}
          onWheel={handleStageWheel}
          onClick={(e) => {
            if (Date.now() - lastTouchTimeRef.current < 500) return;
            if (zoom > 1.05) return;
            if (e.target === e.currentTarget) {
              setChromeVisible((v) => !v);
            }
          }}
          className={`relative flex flex-1 touch-none items-center justify-center overflow-hidden p-2 sm:p-4 ${
            zoom > 1.05 ? 'cursor-grab active:cursor-grabbing' : ''
          }`}
        >
          {/* Click zones for prev / next when not zoomed (desktop mouse, RTL-aware) */}
          {zoom <= 1.05 && (
            <>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  if (Date.now() - lastTouchTimeRef.current < 500) return;
                  if (readingDirection === 'rtl') goNext();
                  else goPrev();
                }}
                disabled={readingDirection === 'rtl' ? nextDisabled : prevDisabled}
                aria-label={readingDirection === 'rtl' ? 'Next page' : 'Previous page'}
                className="absolute inset-y-0 left-0 z-10 hidden w-1/5 cursor-w-resize opacity-0 sm:block"
              />
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  if (Date.now() - lastTouchTimeRef.current < 500) return;
                  if (readingDirection === 'rtl') goPrev();
                  else goNext();
                }}
                disabled={readingDirection === 'rtl' ? prevDisabled : nextDisabled}
                aria-label={readingDirection === 'rtl' ? 'Previous page' : 'Next page'}
                className="absolute inset-y-0 right-0 z-10 hidden w-1/5 cursor-e-resize opacity-0 sm:block"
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
                  Loading{' '}
                  {orderedVisiblePages.length > 1
                    ? `pages ${(orderedVisiblePages[0] ?? 0) + 1}–${(orderedVisiblePages[orderedVisiblePages.length - 1] ?? 0) + 1}`
                    : `page ${(orderedVisiblePages[0] ?? currentPage) + 1}`}
                  ...
                </span>
              </div>
            ) : (
              getDisplayOrderedPages(displayedSpread.pages, readingDirection).map((pageIdx) => {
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
                const pageUrl = `/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${displayedSpread.width}${
                  retryNonce > 0 ? `&r=${retryNonce}` : ''
                }`;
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
                      if (Date.now() - lastTouchTimeRef.current < 500 || zoom > 1.05) return;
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
              <span>{loadingText}</span>
            </div>
          )}
        </div>
      )}

      {chromeVisible && showFilmstrip && (
        <ReaderFilmstrip
          identifier={identifier}
          manifest={manifest}
          visiblePages={visiblePages}
          currentPage={currentPage}
          onSelectPage={jumpToPage}
        />
      )}

      {chromeVisible && (
        <footer className="safe-pb-2 safe-px-3 sm:safe-px-4 flex shrink-0 items-center gap-3 border-t border-zinc-800/80 bg-[#111318] pt-2 sm:gap-4 sm:pt-2.5">
          <button
            type="button"
            onClick={goPrev}
            disabled={prevDisabled}
            className="min-h-10 rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
          >
            Prev
          </button>

          <input
            type="range"
            aria-label="Page scrubber"
            aria-valuetext={`Page ${(scrubPage ?? currentPage) + 1} of ${pageCount}`}
            min={0}
            max={Math.max(0, pageCount - 1)}
            value={scrubPage ?? currentPage}
            onPointerDown={() => {
              isScrubbingRef.current = true;
              scrubValueRef.current = currentPage;
            }}
            onChange={(e) => {
              const next = Number(e.target.value);
              if (isScrubbingRef.current) {
                scrubValueRef.current = next;
                setScrubPage(next);
              } else {
                jumpToPage(next);
              }
            }}
            className="h-2 flex-1 cursor-pointer accent-amber-500"
          />

          <button
            type="button"
            onClick={goNext}
            disabled={nextDisabled}
            className="min-h-10 rounded-md border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
          >
            Next
          </button>
        </footer>
      )}

      <ReaderBookmarksDrawer
        open={showBookmarks}
        onClose={() => setShowBookmarks(false)}
        bookmarks={bookmarks}
        currentPage={currentPage}
        pageCount={pageCount}
        onJumpToPage={jumpToPage}
        onRemoveBookmark={removeBookmark}
      />

      <ShortcutHelpModal open={showShortcuts} onClose={() => setShowShortcuts(false)} />
    </div>
  );
}
