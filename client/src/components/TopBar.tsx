import { BookOpen, Database, Search, X } from 'lucide-react';
import type { CatalogStatus } from '../api';

interface TopBarProps {
  searchQuery: string;
  onSearchChange: (q: string) => void;
  onNavigateHome: () => void;
  onOpenCatalog: () => void;
  catalogStatus: CatalogStatus | null;
}

export function TopBar({
  searchQuery,
  onSearchChange,
  onNavigateHome,
  onOpenCatalog,
  catalogStatus,
}: TopBarProps) {
  return (
    <header className="sticky top-0 z-30 border-b border-zinc-800/80 bg-[#0f1115]/90 backdrop-blur-md">
      <div className="mx-auto flex max-w-7xl items-center gap-4 px-4 py-3 sm:px-6">
        <button
          onClick={onNavigateHome}
          className="flex items-center gap-2.5 text-left transition-opacity hover:opacity-90"
        >
          <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-amber-500/15 text-amber-400 ring-1 ring-amber-500/30">
            <BookOpen className="h-5 w-5" />
          </div>
          <div>
            <div className="font-serif-display text-xl leading-none tracking-wide text-zinc-100">
              ArchiveReader
            </div>
            <div className="text-[11px] font-medium tracking-wider text-zinc-500 uppercase">
              Magazine Rack
            </div>
          </div>
        </button>

        <div className="relative flex-1 max-w-xl ml-auto sm:ml-6">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-zinc-500" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="Search magazines (e.g. Star Trek, BYTE, Asimov, Omni)..."
            className="w-full rounded-lg border border-zinc-800 bg-zinc-900/80 py-2 pl-9 pr-9 text-sm text-zinc-100 placeholder-zinc-500 outline-none transition focus:border-amber-500/60 focus:ring-2 focus:ring-amber-500/15"
          />
          {searchQuery && (
            <button
              onClick={() => onSearchChange('')}
              className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded p-0.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-300"
              aria-label="Clear search"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        <button
          onClick={onOpenCatalog}
          title="Catalog status & updates"
          className="ml-auto flex items-center gap-2 rounded-lg border border-zinc-800 bg-zinc-900/80 px-3 py-2 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:bg-zinc-800 hover:text-amber-300"
        >
          <Database className="h-3.5 w-3.5 text-zinc-400" />
          <span className="hidden sm:inline">
            {catalogStatus?.seriesCount
              ? `${catalogStatus.seriesCount.toLocaleString()} Magazines`
              : 'Catalog'}
          </span>
        </button>
      </div>
    </header>
  );
}
