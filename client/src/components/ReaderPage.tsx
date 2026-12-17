import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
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
import { api, type Issue, type ReaderManifest } from '../api';

interface ReaderPageProps {
  identifier: string;
  onBack: (seriesId?: string) => void;
}

type ViewMode = 'spread' | 'single' | 'scroll';

export function ReaderPage({ identifier, onBack }: ReaderPageProps) {
  const [manifest, setManifest] = useState<ReaderManifest | null>(null);
  const [issue, setIssue] = useState<Issue | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [currentPage, setCurrentPage] = useState(0);
  const [bookmarks, setBookmarks] = useState<number[]>([]);
  const [viewMode, setViewMode] = useState<ViewMode>('spread');
  const [coverOffset, setCoverOffset] = useState(true);
  const [zoom, setZoom] = useState(1);
  const [showFilmstrip, setShowFilmstrip] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);

  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);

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
        setError(err instanceof Error ? err.message : 'Unable to load magazine pages');
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [identifier]);

  // Save reading progress (debounced)
  useEffect(() => {
    if (!manifest) return;
    const timer = setTimeout(() => {
      void api
        .saveReaderProgress(identifier, {
          currentPage,
          totalPages: manifest.pageCount,
          bookmarks,
        })
        .catch(() => {});
    }, 500);
    return () => clearTimeout(timer);
  }, [identifier, currentPage, bookmarks, manifest]);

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

  const requestedWidth = zoom > 1.3 ? 2000 : 1200;

  // Prefetch next 3 pages & previous 1 page
  useEffect(() => {
    if (!manifest || viewMode === 'scroll') return;
    const toPrefetch = [
      currentPage - 1,
      currentPage + 1,
      currentPage + 2,
      currentPage + 3,
      currentPage + 4,
    ].filter((p) => p >= 0 && p < manifest.pageCount && !visiblePages.includes(p));

    for (const p of toPrefetch) {
      const img = new Image();
      img.src = `/api/reader/${encodeURIComponent(identifier)}/page/${p}?w=${requestedWidth}`;
    }
  }, [identifier, manifest, currentPage, visiblePages, viewMode, requestedWidth]);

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

  const toggleFullscreen = useCallback(() => {
    if (!document.fullscreenElement) {
      void containerRef.current?.requestFullscreen();
      setIsFullscreen(true);
    } else {
      void document.exitFullscreen();
      setIsFullscreen(false);
    }
  }, []);

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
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
      <div className="flex h-screen flex-col items-center justify-center bg-[#0b0d10] text-zinc-300">
        <Loader2 className="h-8 w-8 animate-spin text-amber-400" />
        <p className="mt-3 text-sm">Loading IIIF page manifest...</p>
      </div>
    );
  }

  if (error || !manifest) {
    return (
      <div className="flex h-screen flex-col items-center justify-center bg-[#0b0d10] px-6 text-center">
        <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-amber-500/15 text-amber-400">
          <Lock className="h-6 w-6" />
        </div>
        <h2 className="mt-4 text-lg font-semibold text-zinc-100">
          Unable to Stream This Issue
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
          <a
            href={`https://archive.org/details/${encodeURIComponent(identifier)}`}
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

  return (
    <div ref={containerRef} className="flex h-screen flex-col bg-[#0a0c0f] text-zinc-100">
      {/* Reader Top Bar */}
      <header className="flex shrink-0 items-center justify-between gap-3 border-b border-zinc-800/80 bg-[#111318] px-4 py-2.5">
        <div className="flex min-w-0 items-center gap-3">
          <button
            onClick={() => onBack(issue?.series_id)}
            className="flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-zinc-300 hover:bg-zinc-800 hover:text-white"
          >
            <ArrowLeft className="h-4 w-4" />
            <span className="hidden sm:inline">Shelf</span>
          </button>
          <div className="min-w-0">
            <div className="truncate text-sm font-medium text-zinc-100">
              {issue?.title ?? manifest.title}
            </div>
            <div className="font-mono-code text-[11px] text-zinc-500">
              Page {currentPage + 1} of {manifest.pageCount}
            </div>
          </div>
        </div>

        {/* Controls */}
        <div className="flex flex-wrap items-center gap-1.5">
          {/* View Mode */}
          <div className="flex items-center rounded-lg border border-zinc-800 bg-zinc-900 p-0.5 text-xs">
            <button
              onClick={() => setViewMode('spread')}
              title="Two-page spread (D)"
              className={`flex items-center gap-1 rounded-md px-2 py-1 ${
                viewMode === 'spread' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
              }`}
            >
              <Columns2 className="h-3.5 w-3.5" />
              <span className="hidden md:inline">Spread</span>
            </button>
            <button
              onClick={() => setViewMode('single')}
              title="Single page (D)"
              className={`flex items-center gap-1 rounded-md px-2 py-1 ${
                viewMode === 'single' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
              }`}
            >
              <FileText className="h-3.5 w-3.5" />
              <span className="hidden md:inline">Single</span>
            </button>
            <button
              onClick={() => setViewMode('scroll')}
              title="Vertical scroll"
              className={`flex items-center gap-1 rounded-md px-2 py-1 ${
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
              className={`flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs ${
                coverOffset
                  ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                  : 'border-zinc-800 bg-zinc-900 text-zinc-400'
              }`}
            >
              <BookOpen className="h-3.5 w-3.5" />
              <span className="hidden lg:inline">Cover Solo</span>
            </button>
          )}

          {/* Zoom */}
          <div className="hidden sm:flex items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-1.5 py-1 text-xs">
            <button
              onClick={() => setZoom((z) => Math.max(0.5, Number((z - 0.25).toFixed(2))))}
              className="rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-white"
              title="Zoom out (-)"
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <span className="w-11 text-center font-mono-code text-[11px] text-zinc-300">
              {Math.round(zoom * 100)}%
            </span>
            <button
              onClick={() => setZoom((z) => Math.min(2.5, Number((z + 0.25).toFixed(2))))}
              className="rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-white"
              title="Zoom in (+)"
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
            {zoom !== 1 && (
              <button
                onClick={() => setZoom(1)}
                className="rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-white"
                title="Reset zoom (0)"
              >
                <RotateCcw className="h-3 w-3" />
              </button>
            )}
          </div>

          <button
            onClick={toggleBookmark}
            title="Bookmark page (B)"
            className={`rounded-lg border p-1.5 ${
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
            className={`rounded-lg border p-1.5 ${
              showFilmstrip
                ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white'
            }`}
          >
            <Film className="h-4 w-4" />
          </button>

          <button
            onClick={toggleFullscreen}
            title="Toggle fullscreen (F)"
            className="rounded-lg border border-zinc-800 bg-zinc-900 p-1.5 text-zinc-400 hover:text-white"
          >
            {isFullscreen ? <Minimize2 className="h-4 w-4" /> : <Maximize2 className="h-4 w-4" />}
          </button>
        </div>
      </header>

      {/* Main Reader Viewport */}
      {viewMode === 'scroll' ? (
        <div className="flex-1 overflow-y-auto px-4 py-6">
          <div className="mx-auto flex max-w-4xl flex-col items-center gap-4">
            {manifest.pages.map((p) => (
              <div key={p.index} className="w-full text-center">
                <img
                  src={`/api/reader/${encodeURIComponent(identifier)}/page/${p.index}?w=${requestedWidth}`}
                  alt={p.label}
                  loading="lazy"
                  style={{ width: `${Math.min(100, zoom * 100)}%` }}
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
        <div className="relative flex flex-1 items-center justify-center overflow-auto p-4">
          {/* Click zones for prev / next when not zoomed */}
          {zoom <= 1.05 && (
            <>
              <button
                onClick={goPrev}
                disabled={currentPage === 0}
                aria-label="Previous page"
                className="absolute inset-y-0 left-0 z-10 w-1/5 cursor-w-resize opacity-0"
              />
              <button
                onClick={goNext}
                disabled={currentPage >= manifest.pageCount - 1}
                aria-label="Next page"
                className="absolute inset-y-0 right-0 z-10 w-1/5 cursor-e-resize opacity-0"
              />
            </>
          )}

          <div
            className="flex items-center justify-center gap-1 transition-transform duration-150"
            style={{ transform: `scale(${zoom})`, transformOrigin: 'center center' }}
          >
            {visiblePages.map((pageIdx) => (
              <img
                key={pageIdx}
                src={`/api/reader/${encodeURIComponent(identifier)}/page/${pageIdx}?w=${requestedWidth}`}
                alt={`Page ${pageIdx + 1}`}
                className="max-h-[calc(100vh-140px)] w-auto max-w-full rounded-sm bg-zinc-900 object-contain shadow-2xl shadow-black/80"
              />
            ))}
          </div>
        </div>
      )}

      {/* Filmstrip Thumbnail Scrubber */}
      {showFilmstrip && (
        <div className="flex shrink-0 gap-2 overflow-x-auto border-t border-zinc-800 bg-[#111318] px-4 py-2.5">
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
      <footer className="flex shrink-0 items-center gap-4 border-t border-zinc-800/80 bg-[#111318] px-4 py-2.5">
        <button
          onClick={goPrev}
          disabled={currentPage === 0}
          className="rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
        >
          Prev
        </button>

        <input
          type="range"
          min={0}
          max={Math.max(0, manifest.pageCount - 1)}
          value={currentPage}
          onChange={(e) => setCurrentPage(Number(e.target.value))}
          className="h-1.5 flex-1 cursor-pointer accent-amber-500"
        />

        <button
          onClick={goNext}
          disabled={currentPage >= manifest.pageCount - 1}
          className="rounded-md border border-zinc-800 bg-zinc-900 px-3 py-1 text-xs text-zinc-300 hover:bg-zinc-800 disabled:opacity-40"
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
    </div>
  );
}
