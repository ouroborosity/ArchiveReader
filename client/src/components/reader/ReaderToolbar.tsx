import { useEffect, useRef, useState } from 'react';
import {
  ArrowLeft,
  ArrowRightLeft,
  Bookmark,
  BookOpen,
  Columns2,
  ExternalLink,
  FileText,
  Film,
  HelpCircle,
  Maximize2,
  Minimize2,
  RotateCcw,
  Rows3,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { archiveDetailsUrl, type ReaderViewMode, type ReadingDirection } from '../../api';

interface ReaderToolbarProps {
  identifier: string;
  title: string;
  currentPage: number;
  pageCount: number;
  viewMode: ReaderViewMode;
  onViewModeChange: (mode: ReaderViewMode) => void;
  coverOffset: boolean;
  onToggleCoverOffset: () => void;
  readingDirection: ReadingDirection;
  onToggleReadingDirection: () => void;
  zoom: number;
  onZoomChange: (nextZoom: number) => void;
  onResetZoom: () => void;
  isBookmarked: boolean;
  bookmarkCount: number;
  onToggleBookmark: () => void;
  onOpenBookmarks: () => void;
  showFilmstrip: boolean;
  onToggleFilmstrip: () => void;
  canFullscreen: boolean;
  isFullscreen: boolean;
  onToggleFullscreen: () => void;
  onOpenShortcuts: () => void;
  onJumpToPage: (pageIdx: number) => void;
  onBack: () => void;
}

export function ReaderToolbar({
  identifier,
  title,
  currentPage,
  pageCount,
  viewMode,
  onViewModeChange,
  coverOffset,
  onToggleCoverOffset,
  readingDirection,
  onToggleReadingDirection,
  zoom,
  onZoomChange,
  onResetZoom,
  isBookmarked,
  bookmarkCount,
  onToggleBookmark,
  onOpenBookmarks,
  showFilmstrip,
  onToggleFilmstrip,
  canFullscreen,
  isFullscreen,
  onToggleFullscreen,
  onOpenShortcuts,
  onJumpToPage,
  onBack,
}: ReaderToolbarProps) {
  const [editingPage, setEditingPage] = useState(false);
  const [pageInput, setPageInput] = useState('');
  const pageInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (editingPage) {
      pageInputRef.current?.focus();
      pageInputRef.current?.select();
    }
  }, [editingPage]);

  const commitPageJump = () => {
    setEditingPage(false);
    const parsed = Number.parseInt(pageInput, 10);
    if (Number.isFinite(parsed) && pageCount > 0) {
      onJumpToPage(Math.max(0, Math.min(pageCount - 1, parsed - 1)));
    }
  };

  return (
    <header className="safe-pt-2 safe-px-3 sm:safe-px-4 flex shrink-0 items-center justify-between gap-2 border-b border-zinc-800/80 bg-[#111318] pb-2 sm:gap-3 sm:pb-2.5">
      <div className="flex min-w-0 flex-1 items-center gap-2 sm:gap-3">
        <button
          type="button"
          onClick={onBack}
          aria-label="Back to shelf"
          title="Back to shelf"
          className="flex h-9 w-9 shrink-0 items-center justify-center gap-1.5 rounded-lg text-xs font-medium text-zinc-300 hover:bg-zinc-800 hover:text-white sm:h-10 sm:w-auto sm:px-2.5"
        >
          <ArrowLeft className="h-4 w-4" />
          <span className="hidden sm:inline">Shelf</span>
        </button>
        <div className="min-w-0">
          <div className="truncate text-sm font-medium text-zinc-100">{title}</div>
          {editingPage ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                commitPageJump();
              }}
              className="flex items-center gap-1 font-mono-code text-[11px] text-zinc-400"
            >
              <span>Page</span>
              <input
                type="number"
                min={1}
                max={Math.max(1, pageCount)}
                ref={pageInputRef}
                value={pageInput}
                onChange={(e) => setPageInput(e.target.value)}
                onBlur={commitPageJump}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    e.stopPropagation();
                    setEditingPage(false);
                  }
                }}
                aria-label="Jump to page number"
                className="w-14 rounded border border-amber-500/60 bg-zinc-900 px-1.5 py-0.5 text-[11px] text-zinc-100 outline-none"
              />
              <span>of {pageCount}</span>
            </form>
          ) : (
            <button
              type="button"
              onClick={() => {
                setPageInput(String(currentPage + 1));
                setEditingPage(true);
              }}
              disabled={pageCount <= 0}
              title="Click to jump to a page"
              className="font-mono-code text-[11px] text-zinc-500 hover:text-amber-300 disabled:hover:text-zinc-500"
            >
              {pageCount > 0 ? `Page ${currentPage + 1} of ${pageCount}` : '0 pages'}
            </button>
          )}
        </div>
      </div>

      {/* Controls */}
      <div className="flex shrink-0 flex-nowrap items-center gap-1 sm:gap-1.5">
        {zoom > 1.05 && (
          <button
            type="button"
            onClick={onResetZoom}
            aria-label="Reset zoom"
            title="Reset zoom"
            className="flex h-9 items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/15 px-2 font-mono-code text-xs text-amber-300 sm:hidden"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            {Math.round(zoom * 100)}%
          </button>
        )}

        {/* Mobile View Mode Cycle */}
        <button
          type="button"
          onClick={() =>
            onViewModeChange(
              viewMode === 'single' ? 'scroll' : viewMode === 'scroll' ? 'spread' : 'single'
            )
          }
          aria-label={`View mode: ${viewMode}. Tap to switch`}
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
        <div className="hidden items-center rounded-lg border border-zinc-800 bg-zinc-900 p-0.5 text-xs sm:flex">
          <button
            type="button"
            onClick={() => onViewModeChange('spread')}
            aria-pressed={viewMode === 'spread'}
            aria-label="Two-page spread view"
            title="Two-page spread (D)"
            className={`flex min-h-9 items-center gap-1 rounded-md px-2.5 py-1.5 ${
              viewMode === 'spread' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Columns2 className="h-3.5 w-3.5" />
            <span className="hidden md:inline">Spread</span>
          </button>
          <button
            type="button"
            onClick={() => onViewModeChange('single')}
            aria-pressed={viewMode === 'single'}
            aria-label="Single page view"
            title="Single page (D)"
            className={`flex min-h-9 items-center gap-1 rounded-md px-2.5 py-1.5 ${
              viewMode === 'single' ? 'bg-zinc-800 text-amber-300' : 'text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <FileText className="h-3.5 w-3.5" />
            <span className="hidden md:inline">Single</span>
          </button>
          <button
            type="button"
            onClick={() => onViewModeChange('scroll')}
            aria-pressed={viewMode === 'scroll'}
            aria-label="Vertical scroll view"
            title="Vertical scroll (S)"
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
            type="button"
            onClick={onToggleCoverOffset}
            aria-pressed={coverOffset}
            aria-label="Cover page solo offset"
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

        {viewMode !== 'scroll' && (
          <button
            type="button"
            onClick={onToggleReadingDirection}
            aria-pressed={readingDirection === 'rtl'}
            aria-label={`Reading direction: ${readingDirection.toUpperCase()}`}
            title="Toggle RTL reading direction (R)"
            className={`hidden h-10 items-center justify-center gap-1 rounded-lg border px-2 text-xs font-mono-code md:flex ${
              readingDirection === 'rtl'
                ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white'
            }`}
          >
            <ArrowRightLeft className="h-3.5 w-3.5" />
            <span>{readingDirection.toUpperCase()}</span>
          </button>
        )}

        {/* Zoom */}
        <div className="hidden items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900 px-1.5 py-1 text-xs sm:flex">
          <button
            type="button"
            onClick={() => onZoomChange(Math.max(0.5, Number((zoom - 0.25).toFixed(2))))}
            aria-label="Zoom out"
            className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
            title="Zoom out (-)"
          >
            <ZoomOut className="h-3.5 w-3.5" />
          </button>
          <span className="w-11 text-center font-mono-code text-[11px] text-zinc-300">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => onZoomChange(Math.min(3.0, Number((zoom + 0.25).toFixed(2))))}
            aria-label="Zoom in"
            className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
            title="Zoom in (+)"
          >
            <ZoomIn className="h-3.5 w-3.5" />
          </button>
          {zoom !== 1 && (
            <button
              type="button"
              onClick={onResetZoom}
              aria-label="Reset zoom"
              className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white"
              title="Reset zoom (0)"
            >
              <RotateCcw className="h-3 w-3" />
            </button>
          )}
        </div>

        <button
          type="button"
          onClick={onToggleBookmark}
          aria-pressed={isBookmarked}
          aria-label={isBookmarked ? 'Remove bookmark' : 'Bookmark page'}
          title="Bookmark page (B)"
          className={`flex h-9 w-9 items-center justify-center rounded-lg border sm:h-10 sm:w-10 ${
            isBookmarked
              ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
              : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white'
          }`}
        >
          <Bookmark className="h-4 w-4" />
        </button>

        {bookmarkCount > 0 && (
          <button
            type="button"
            onClick={onOpenBookmarks}
            aria-label={`View all ${bookmarkCount} bookmarks`}
            title="View all bookmarks"
            className="flex h-9 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 px-2 font-mono-code text-[11px] text-amber-300 hover:bg-zinc-800 sm:h-10"
          >
            {bookmarkCount}
          </button>
        )}

        <button
          type="button"
          onClick={onToggleFilmstrip}
          aria-pressed={showFilmstrip}
          aria-label="Toggle thumbnail strip"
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
          rel="noopener noreferrer"
          title="Open on Archive.org"
          aria-label="Open on Archive.org"
          className="flex h-9 items-center justify-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 text-xs text-zinc-400 hover:border-zinc-700 hover:text-amber-300 sm:h-10"
        >
          <ExternalLink className="h-4 w-4" />
          <span className="hidden xl:inline">Archive.org</span>
        </a>

        <button
          type="button"
          onClick={onOpenShortcuts}
          aria-label="Keyboard shortcuts"
          title="Keyboard shortcuts (?)"
          className="hidden h-10 w-10 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white sm:flex"
        >
          <HelpCircle className="h-4 w-4" />
        </button>

        {canFullscreen && (
          <button
            type="button"
            onClick={onToggleFullscreen}
            aria-pressed={isFullscreen}
            aria-label={isFullscreen ? 'Exit fullscreen' : 'Enter fullscreen'}
            title="Toggle fullscreen (F)"
            className="hidden h-10 w-10 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-white sm:flex"
          >
            {isFullscreen ? <Minimize2 className="h-4 w-4" /> : <Maximize2 className="h-4 w-4" />}
          </button>
        )}
      </div>
    </header>
  );
}
