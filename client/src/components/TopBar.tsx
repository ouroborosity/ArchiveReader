import { useEffect, useRef } from 'react';
import { BookOpen, Download, Search, Settings, X } from 'lucide-react';
import type { AppUpdateInfo } from '../api';

interface TopBarProps {
  searchQuery: string;
  onSearchChange: (q: string) => void;
  onNavigateHome: () => void;
  onOpenSettings: () => void;
  onOpenAbout: () => void;
  appVersion?: string | null;
  appUpdate?: AppUpdateInfo | null;
  onOpenAppUpdate?: () => void;
}

export function TopBar({
  searchQuery,
  onSearchChange,
  onNavigateHome,
  onOpenSettings,
  onOpenAbout,
  appVersion,
  appUpdate,
  onOpenAppUpdate,
}: TopBarProps) {
  const headerRef = useRef<HTMLElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  // Dismiss mobile keyboard when scrolling results outside the header.
  useEffect(() => {
    let startY = 0;
    let tracking = false;

    const onTouchStart = (e: TouchEvent) => {
      if (document.activeElement !== inputRef.current) return;
      if (headerRef.current && e.target instanceof Node && headerRef.current.contains(e.target)) {
        tracking = false;
        return;
      }
      startY = e.touches[0]?.clientY ?? 0;
      tracking = true;
    };

    const onTouchMove = (e: TouchEvent) => {
      if (!tracking) return;
      const y = e.touches[0]?.clientY ?? 0;
      if (Math.abs(y - startY) > 10) {
        tracking = false;
        inputRef.current?.blur();
      }
    };

    window.addEventListener('touchstart', onTouchStart, { passive: true });
    window.addEventListener('touchmove', onTouchMove, { passive: true });
    return () => {
      window.removeEventListener('touchstart', onTouchStart);
      window.removeEventListener('touchmove', onTouchMove);
    };
  }, []);

  // Global `/` and `Ctrl+K` / `Cmd+K` shortcuts to focus search.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        inputRef.current?.focus();
        inputRef.current?.select();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey || e.key !== '/') return;
      const target = e.target;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement ||
        (target instanceof HTMLElement && target.isContentEditable)
      ) {
        return;
      }
      e.preventDefault();
      inputRef.current?.focus();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  return (
    <header
      ref={headerRef}
      className="safe-pt-0 safe-px-0 sticky top-0 z-30 border-b border-zinc-800/80 bg-[#0f1115]/90 backdrop-blur-md"
    >
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:absolute focus:left-3 focus:top-3 focus:z-50 focus:rounded-lg focus:bg-amber-500 focus:px-3 focus:py-1.5 focus:text-xs focus:font-semibold focus:text-zinc-950"
      >
        Skip to content
      </a>
      <div className="mx-auto flex max-w-7xl flex-wrap items-center gap-3 px-4 py-3 sm:flex-nowrap sm:gap-4 sm:px-6">
        <button
          type="button"
          onClick={onNavigateHome}
          className="flex min-h-10 items-center gap-2.5 text-left transition-opacity hover:opacity-90"
        >
          <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-amber-500/15 text-amber-400 ring-1 ring-amber-500/30">
            <BookOpen className="h-5 w-5" />
          </div>
          <div className="font-serif-display text-xl leading-none tracking-wide text-zinc-100">
            ArchiveReader
          </div>
        </button>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            inputRef.current?.blur();
          }}
          className="relative order-last w-full sm:order-none sm:ml-6 sm:max-w-xl sm:flex-1"
        >
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-zinc-500" />
          <input
            ref={inputRef}
            type="search"
            aria-label="Search magazines and issues"
            enterKeyHint="search"
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                inputRef.current?.blur();
              }
            }}
            placeholder="Search magazines (e.g. Star Trek, BYTE, Asimov, Omni)..."
            className="min-h-10 w-full rounded-lg border border-zinc-800 bg-zinc-900/80 py-2 pl-9 pr-9 text-base text-zinc-100 placeholder-zinc-500 outline-none transition focus:border-amber-500/60 focus:ring-2 focus:ring-amber-500/15 sm:text-sm"
          />
          {searchQuery && (
            <button
              type="button"
              onClick={() => onSearchChange('')}
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-300"
              aria-label="Clear search"
            >
              <X className="h-4 w-4" />
            </button>
          )}
        </form>

        <div className="ml-auto flex items-center gap-2">
          {appUpdate?.updateAvailable && onOpenAppUpdate && (
            <button
              type="button"
              onClick={onOpenAppUpdate}
              title={`ArchiveReader v${appUpdate.latestVersion} is available`}
              aria-label={`Update available: v${appUpdate.latestVersion}`}
              className="flex min-h-10 items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/15 px-2.5 py-2 font-mono-code text-xs font-medium text-amber-300 transition hover:bg-amber-500/25"
            >
              <Download className="h-3 w-3" />
              <span>v{appUpdate.latestVersion}</span>
            </button>
          )}

          <button
            type="button"
            onClick={onOpenAbout}
            title="About & Legal"
            aria-label="About and Legal"
            className="flex min-h-10 items-center rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 py-2 font-mono-code text-xs font-medium text-zinc-400 transition hover:border-zinc-700 hover:bg-zinc-800 hover:text-amber-300"
          >
            {appVersion || appUpdate?.currentVersion
              ? `v${appVersion ?? appUpdate?.currentVersion}`
              : 'About'}
          </button>

          <button
            type="button"
            onClick={onOpenSettings}
            title="Settings"
            aria-label="Settings"
            className="flex min-h-10 items-center gap-2 rounded-lg border border-zinc-800 bg-zinc-900/80 px-3 py-2 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:bg-zinc-800 hover:text-amber-300"
          >
            <Settings className="h-3.5 w-3.5 text-zinc-400" />
            <span className="hidden sm:inline">Settings</span>
          </button>
        </div>
      </div>
    </header>
  );
}
