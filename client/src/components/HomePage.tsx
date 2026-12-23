import { useEffect, useState } from 'react';
import {
  ArrowRight,
  BookMarked,
  BookmarkPlus,
  Clock,
  Filter,
  Layers,
  Loader2,
  Search,
  Sparkles,
  Tag,
  X,
} from 'lucide-react';
import {
  api,
  coverUrl,
  type AvailableFilters,
  type CatalogStatus,
  type FeaturedMagazine,
  type HomeSort,
  type IssueSearchHit,
  type RecentReadingItem,
  type SearchFilters,
  type Series,
  type SmartShelf,
} from '../api';
import { CoverImage } from './CoverImage';
import { ReadingHistoryModal } from './ReadingHistoryModal';

interface HomePageProps {
  searchQuery: string;
  onSearchQueryChange?: (q: string) => void;
  refreshTrigger: number;
  catalogStatus: CatalogStatus | null;
  prefsLoaded: boolean;
  sort: HomeSort;
  onSortChange: (sort: HomeSort) => void;
  activePack: string | undefined;
  onActivePackChange: (pack: string) => void;
  filters: SearchFilters;
  onFiltersChange: (filters: SearchFilters) => void;
  onOpenSeries: (seriesId: string, nameHint?: string) => void;
  onOpenReader: (identifier: string, magazineName?: string) => void;
}

const DECADE_OPTIONS = [
  { value: '', label: 'All Eras' },
  { value: 'pre1950', label: 'Pre-1950' },
  { value: '1950', label: '1950s' },
  { value: '1960', label: '1960s' },
  { value: '1970', label: '1970s' },
  { value: '1980', label: '1980s' },
  { value: '1990', label: '1990s' },
  { value: '2000', label: '2000s' },
  { value: '2010', label: '2010s' },
  { value: '2020', label: '2020s' },
];

export function HomePage({
  searchQuery,
  onSearchQueryChange,
  refreshTrigger,
  catalogStatus,
  prefsLoaded,
  sort,
  onSortChange,
  activePack,
  onActivePackChange,
  filters,
  onFiltersChange,
  onOpenSeries,
  onOpenReader,
}: HomePageProps) {
  const [seriesList, setSeriesList] = useState<Series[]>([]);
  const [matchingIssues, setMatchingIssues] = useState<IssueSearchHit[]>([]);
  const [featured, setFeatured] = useState<FeaturedMagazine[]>([]);
  const [recent, setRecent] = useState<RecentReadingItem[]>([]);
  const [recentTotalCount, setRecentTotalCount] = useState(0);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [loading, setLoading] = useState(true);
  const [hasLoaded, setHasLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [retryCount, setRetryCount] = useState(0);

  const installedPacks = catalogStatus?.installedPacks ?? [];
  const effectivePack = activePack ?? '';
  const [mobileFiltersOpen, setMobileFiltersOpen] = useState(false);
  const [availableFilters, setAvailableFilters] = useState<AvailableFilters>({
    categories: [],
    tags: [],
    countries: [],
    languages: [],
    publishers: [],
  });
  const [smartShelves, setSmartShelves] = useState<SmartShelf[]>([]);
  const [savingShelf, setSavingShelf] = useState(false);
  const [newShelfName, setNewShelfName] = useState('');

  useEffect(() => {
    if (!prefsLoaded || installedPacks.length === 0) return;
    if (activePack && installedPacks.some((p) => p.id === activePack)) return;
    if (activePack === '' && installedPacks.length > 1) return;
    const def = installedPacks.find((p) => p.defaultInstalled) ?? installedPacks[0];
    const nextPack = def ? def.id : '';
    if (nextPack !== activePack) {
      onActivePackChange(nextPack);
    }
  }, [prefsLoaded, installedPacks, activePack]);

  const updateFilters = (patch: Partial<SearchFilters>) => {
    onFiltersChange({ ...filters, ...patch });
  };

  const handleSelectPack = (nextPack: string) => {
    onActivePackChange(nextPack);
    onFiltersChange({
      ...filters,
      pack: nextPack || undefined,
      category: undefined,
    });
  };

  const activePackInfo = installedPacks.find((p) => p.id === effectivePack) ?? null;

  const activeFilterCount =
    (filters.decade ? 1 : 0) +
    (filters.minIssues && filters.minIssues > 1 ? 1 : 0) +
    (filters.category ? 1 : 0) +
    (filters.tag ? 1 : 0) +
    (filters.language ? 1 : 0) +
    (filters.publisher ? 1 : 0) +
    (filters.openOnly ? 1 : 0);

  const hasActiveFilters = activeFilterCount > 0;
  const canSaveShelf = hasActiveFilters || searchQuery.trim().length > 0;

  useEffect(() => {
    void api
      .getSmartShelves()
      .then((res) => setSmartShelves(res.shelves))
      .catch(() => {});
  }, [refreshTrigger]);

  const handleSaveShelf = async () => {
    const trimmed = newShelfName.trim();
    if (!trimmed) return;
    try {
      const res = await api.saveSmartShelf({
        name: trimmed,
        query: searchQuery.trim(),
        sort,
        filters: { ...filters, pack: effectivePack || undefined },
      });
      setSmartShelves((prev) => [...prev.filter((s) => s.id !== res.shelf.id), res.shelf]);
      setNewShelfName('');
      setSavingShelf(false);
    } catch {
      // keep form open on error
    }
  };

  const handleApplyShelf = (shelf: SmartShelf) => {
    const nextPack = shelf.filters.pack ?? '';
    onActivePackChange(nextPack);
    onSortChange(shelf.sort || 'popular');
    onFiltersChange({ ...shelf.filters, pack: nextPack || undefined });
    onSearchQueryChange?.(shelf.query ?? '');
  };

  const handleDeleteShelf = async (id: string) => {
    try {
      await api.deleteSmartShelf(id);
      setSmartShelves((prev) => prev.filter((s) => s.id !== id));
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    if (!prefsLoaded) return;
    void api
      .getFilters(effectivePack || undefined)
      .then(setAvailableFilters)
      .catch(() => {});
  }, [prefsLoaded, effectivePack, refreshTrigger]);

  useEffect(() => {
    let cancelled = false;
    Promise.all([api.getFeatured(), api.getRecentReading({ limit: 8 })])
      .then(([fRes, rRes]) => {
        if (cancelled) return;
        setFeatured(fRes.featured);
        setRecent(rRes.recent);
        setRecentTotalCount(rRes.totalCount);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [refreshTrigger]);

  useEffect(() => {
    if (!prefsLoaded) return;
    let cancelled = false;
    setLoading(true);
    setLoadError(null);
    const timer = setTimeout(
      () => {
        api
          .getSeriesList(searchQuery.trim(), sort, {
            ...filters,
            pack: effectivePack || undefined,
          })
          .then((sRes) => {
            if (cancelled) return;
            setSeriesList(sRes.series);
            setMatchingIssues(sRes.issues ?? []);
            setHasLoaded(true);
          })
          .catch((err) => {
            if (cancelled) return;
            setLoadError(
              err instanceof Error ? err.message : 'Failed to load magazines from catalog.'
            );
            setHasLoaded(true);
          })
          .finally(() => {
            if (!cancelled) setLoading(false);
          });
      },
      searchQuery.trim() ? 150 : 0
    );

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [prefsLoaded, searchQuery, sort, filters, effectivePack, refreshTrigger, retryCount]);

  const filterBar = (
    <div className="space-y-2">
      {/* Mobile Filter Toggle */}
      <div className="flex items-center justify-between gap-2 md:hidden">
        <button
          onClick={() => setMobileFiltersOpen((v) => !v)}
          className={`flex min-h-10 items-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition ${
            mobileFiltersOpen || hasActiveFilters
              ? 'border-amber-500/40 bg-amber-500/10 text-amber-300'
              : 'border-zinc-800 bg-zinc-900/80 text-zinc-300'
          }`}
        >
          <Filter className="h-3.5 w-3.5 text-amber-400" />
          <span>Filters</span>
          {activeFilterCount > 0 && (
            <span className="rounded-full bg-amber-500 px-1.5 py-0.5 font-mono-code text-[10px] font-semibold text-zinc-950">
              {activeFilterCount}
            </span>
          )}
        </button>

        {hasActiveFilters && (
          <button
            onClick={() => onFiltersChange({ pack: effectivePack || undefined })}
            className="flex min-h-10 items-center gap-1 rounded-lg px-2.5 py-2 text-xs text-amber-300 hover:bg-zinc-800"
          >
            <X className="h-3.5 w-3.5" />
            Clear
          </button>
        )}
      </div>

      <div
        className={`${
          mobileFiltersOpen ? 'grid' : 'hidden'
        } grid-cols-1 gap-2 rounded-xl border border-zinc-800/80 bg-[#171a21]/70 p-3.5 text-sm sm:grid-cols-2 md:flex md:flex-wrap md:items-center md:px-3.5 md:py-2.5 md:text-xs`}
      >
        <span className="hidden md:flex items-center gap-1.5 font-medium text-zinc-400">
          <Filter className="h-3.5 w-3.5 text-amber-400" />
          Filters:
        </span>

        <select
          value={filters.decade ?? ''}
          onChange={(e) => updateFilters({ decade: e.target.value || undefined })}
          className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 outline-none focus:border-amber-500 md:py-1 md:text-xs"
        >
          {DECADE_OPTIONS.map((opt) => (
            <option key={opt.value} value={opt.value}>
              {opt.label}
            </option>
          ))}
        </select>

        <select
          value={filters.minIssues ?? 1}
          onChange={(e) => {
            const val = Number(e.target.value);
            updateFilters({ minIssues: val > 1 ? val : undefined });
          }}
          className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 outline-none focus:border-amber-500 md:py-1 md:text-xs"
        >
          <option value={1}>Any issue count</option>
          <option value={2}>2+ issues</option>
          <option value={10}>10+ issues</option>
          <option value={50}>50+ issues</option>
        </select>

        {availableFilters.categories.length > 0 && (
          <select
            value={filters.category ?? ''}
            onChange={(e) => updateFilters({ category: e.target.value || undefined })}
            className="w-full rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 outline-none focus:border-amber-500 md:w-auto md:max-w-[200px] md:py-1 md:text-xs"
          >
            <option value="">All Categories</option>
            {availableFilters.categories.map((c) => (
              <option key={c} value={c}>
                {c}
              </option>
            ))}
          </select>
        )}

        <div className="flex w-full items-center gap-1 md:w-auto">
          <Tag className="hidden h-3 w-3 shrink-0 text-zinc-500 md:block" />
          <input
            type="text"
            list="available-tag-options"
            value={filters.tag ?? ''}
            onChange={(e) => updateFilters({ tag: e.target.value || undefined })}
            placeholder="Tag (e.g. short stories)"
            className="w-full rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 placeholder-zinc-500 outline-none focus:border-amber-500 md:w-40 md:py-1 md:text-xs"
          />
          {availableFilters.tags.length > 0 && (
            <datalist id="available-tag-options">
              {availableFilters.tags.map((t) => (
                <option key={t} value={t} />
              ))}
            </datalist>
          )}
        </div>

        {availableFilters.languages.length > 0 && (
          <select
            value={filters.language ?? ''}
            onChange={(e) => updateFilters({ language: e.target.value || undefined })}
            className="w-full rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 outline-none focus:border-amber-500 md:w-auto md:max-w-[150px] md:py-1 md:text-xs"
          >
            <option value="">All Languages</option>
            {availableFilters.languages.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
        )}

        {availableFilters.publishers.length > 0 && (
          <select
            value={filters.publisher ?? ''}
            onChange={(e) => updateFilters({ publisher: e.target.value || undefined })}
            className="w-full rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-sm text-zinc-200 outline-none focus:border-amber-500 md:w-auto md:max-w-[170px] md:py-1 md:text-xs"
          >
            <option value="">All Publishers</option>
            {availableFilters.publishers.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        )}

        <button
          onClick={() => updateFilters({ openOnly: !filters.openOnly || undefined })}
          className={`min-h-10 rounded-md border px-2.5 py-2 font-medium transition md:min-h-0 md:py-1 ${
            filters.openOnly
              ? 'border-amber-500/50 bg-amber-500/15 text-amber-300'
              : 'border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600'
          }`}
        >
          Open Access Only
        </button>

        <div className="ml-auto flex items-center gap-2">
          {canSaveShelf && !savingShelf && (
            <button
              type="button"
              onClick={() => setSavingShelf(true)}
              className="flex min-h-10 items-center gap-1 rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-zinc-300 transition hover:border-amber-500/40 hover:text-amber-300 md:min-h-0 md:py-1"
            >
              <BookmarkPlus className="h-3.5 w-3.5" />
              <span>Save Shelf</span>
            </button>
          )}

          {savingShelf && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void handleSaveShelf();
              }}
              className="flex items-center gap-1.5"
            >
              <input
                type="text"
                autoFocus
                value={newShelfName}
                onChange={(e) => setNewShelfName(e.target.value)}
                placeholder="Shelf name..."
                className="w-36 rounded-md border border-amber-500/50 bg-zinc-900 px-2 py-1 text-xs text-zinc-100 outline-none"
              />
              <button
                type="submit"
                className="rounded-md bg-amber-500 px-2 py-1 text-xs font-medium text-zinc-950 hover:bg-amber-400"
              >
                Save
              </button>
              <button
                type="button"
                onClick={() => {
                  setSavingShelf(false);
                  setNewShelfName('');
                }}
                className="rounded-md px-1.5 py-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </form>
          )}

          {hasActiveFilters && (
            <button
              onClick={() => onFiltersChange({ pack: effectivePack || undefined })}
              className="hidden md:flex items-center gap-1 rounded-md px-2 py-1 text-amber-300 hover:bg-zinc-800"
            >
              <X className="h-3 w-3" />
              Clear
            </button>
          )}
        </div>
      </div>

      {/* Smart Shelves */}
      {smartShelves.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 pt-1">
          <span className="flex items-center gap-1 text-[11px] font-medium text-zinc-500">
            <BookMarked className="h-3 w-3 text-amber-400/80" />
            Shelves:
          </span>
          {smartShelves.map((shelf) => (
            <div
              key={shelf.id}
              className="group flex items-center rounded-full border border-zinc-800 bg-zinc-900/80 text-xs text-zinc-300 transition hover:border-amber-500/40"
            >
              <button
                type="button"
                onClick={() => handleApplyShelf(shelf)}
                className="px-2.5 py-1 hover:text-amber-300"
              >
                {shelf.name}
              </button>
              <button
                type="button"
                onClick={() => void handleDeleteShelf(shelf.id)}
                title={`Remove shelf "${shelf.name}"`}
                className="pr-2 pl-0.5 text-zinc-500 hover:text-rose-400"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );

  return (
    <main className="safe-bottom safe-x mx-auto max-w-7xl px-4 py-8 sm:px-6 space-y-10">
      {/* Continue Reading */}
      {!searchQuery.trim() && recent.length > 0 && (
        <section>
          <div className="mb-4 flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              <Clock className="h-3.5 w-3.5 text-amber-400" />
              Continue Reading
            </div>
            <button
              type="button"
              onClick={() => setHistoryOpen(true)}
              className="flex items-center gap-1 text-xs font-medium text-zinc-400 transition hover:text-amber-300"
            >
              <span>View more{recentTotalCount > 8 ? ` (${recentTotalCount})` : ''}</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="flex gap-3 overflow-x-auto pb-2 snap-x snap-mandatory">
            {recent.map((item) => {
              const pct =
                item.total_pages > 0
                  ? Math.min(100, Math.round(((item.current_page + 1) / item.total_pages) * 100))
                  : 0;
              return (
                <div
                  key={item.identifier}
                  className="group relative flex w-64 shrink-0 snap-start rounded-xl border border-zinc-800/80 bg-[#171a21] transition hover:border-amber-500/40 hover:bg-[#1c2029] sm:w-72"
                >
                  <button
                    type="button"
                    onClick={() => onOpenReader(item.identifier, item.series_name || item.title)}
                    className="flex min-w-0 flex-1 items-center gap-3.5 p-3 pr-8 text-left"
                  >
                    <div className="h-20 w-14 shrink-0 overflow-hidden rounded-md bg-zinc-900 ring-1 ring-zinc-800">
                      <CoverImage
                        src={coverUrl(item.identifier)}
                        alt={item.title}
                        className="h-full w-full object-cover"
                        iconClassName="h-5 w-5 text-zinc-700"
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-medium text-amber-400">
                        {item.series_name}
                      </div>
                      <div className="mt-0.5 line-clamp-2 text-sm font-medium text-zinc-100 group-hover:text-white">
                        {item.title}
                      </div>
                      <div className="mt-2 flex items-center gap-2">
                        <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-zinc-800">
                          <div
                            className="h-full rounded-full bg-amber-500"
                            style={{ width: `${pct}%` }}
                          />
                        </div>
                        <span className="font-mono-code text-[11px] text-zinc-400">
                          p.{item.current_page + 1}
                        </span>
                      </div>
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void api
                        .removeReadingHistoryItem(item.identifier)
                        .then(() => api.getRecentReading({ limit: 8 }))
                        .then((rRes) => {
                          setRecent(rRes.recent);
                          setRecentTotalCount(rRes.totalCount);
                        })
                        .catch(() => {});
                    }}
                    title="Remove from history"
                    aria-label="Remove from history"
                    className="absolute right-2 top-2 flex h-6 w-6 items-center justify-center rounded-md text-zinc-500 opacity-70 transition hover:bg-zinc-800 hover:text-zinc-200 group-hover:opacity-100"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
              );
            })}
          </div>
        </section>
      )}

      {/* Magazine Catalog */}
      <section className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            {searchQuery.trim() ? (
              <Search className="h-4 w-4 text-amber-400" />
            ) : (
              <Layers className="h-4 w-4 text-amber-400" />
            )}
            <h1 className="font-serif-display text-2xl tracking-wide text-zinc-100">
              {searchQuery.trim()
                ? `Results matching “${searchQuery.trim()}”`
                : activePackInfo
                ? activePackInfo.label
                : 'Catalog Shelf'}
            </h1>
            {searchQuery.trim() ? (
              !hasLoaded && loading ? null : (
                <span className="flex items-center gap-1.5 rounded-full bg-zinc-800/90 px-2.5 py-0.5 font-mono-code text-xs text-zinc-400">
                  {loading && <Loader2 className="h-3 w-3 animate-spin text-amber-400" />}
                  {seriesList.length} series{matchingIssues.length > 0 ? ` • ${matchingIssues.length} issues` : ''}
                </span>
              )
            ) : (
              catalogStatus && (
                <span className="flex items-center gap-1.5 rounded-full bg-zinc-800/90 px-2.5 py-0.5 font-mono-code text-xs text-zinc-400">
                  {loading && <Loader2 className="h-3 w-3 animate-spin text-amber-400" />}
                  {(activePackInfo ? activePackInfo.seriesCount : catalogStatus.seriesCount).toLocaleString()} Series
                </span>
              )
            )}
          </div>

          <div className="flex max-w-full items-center gap-1.5 overflow-x-auto rounded-lg border border-zinc-800 bg-zinc-900/70 p-1 text-xs">
            {(['popular', 'issues', 'name', 'year'] as const).map((s) => (
              <button
                key={s}
                onClick={() => onSortChange(s)}
                className={`whitespace-nowrap rounded-md px-2.5 py-1.5 font-medium transition sm:py-1 ${
                  sort === s
                    ? 'bg-zinc-800 text-amber-300'
                    : 'text-zinc-400 hover:text-zinc-200'
                }`}
              >
                {s === 'popular'
                  ? 'Most Popular'
                  : s === 'issues'
                  ? 'Most Issues'
                  : s === 'name'
                  ? 'A–Z'
                  : 'Earliest'}
              </button>
            ))}
          </div>
        </div>

        {installedPacks.length > 1 && (
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
            {installedPacks.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => handleSelectPack(p.id)}
                className={`whitespace-nowrap rounded-full border px-3.5 py-1.5 text-xs font-medium transition ${
                  effectivePack === p.id
                    ? 'border-amber-500/60 bg-amber-500/15 text-amber-300'
                    : 'border-zinc-800 bg-zinc-900/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'
                }`}
              >
                {p.label}
                <span className="ml-1.5 font-mono-code text-[10px] opacity-70">
                  {p.seriesCount.toLocaleString()}
                </span>
              </button>
            ))}
            <button
              type="button"
              onClick={() => handleSelectPack('')}
              className={`whitespace-nowrap rounded-full border px-3.5 py-1.5 text-xs font-medium transition ${
                effectivePack === ''
                  ? 'border-amber-500/60 bg-amber-500/15 text-amber-300'
                  : 'border-zinc-800 bg-zinc-900/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200'
              }`}
            >
              All Installed
            </button>
          </div>
        )}

        {filterBar}

        {loadError ? (
          <div className="rounded-2xl border border-red-500/30 bg-red-500/10 p-8 text-center">
            <h3 className="text-base font-medium text-red-200">Unable to load magazines</h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-red-300/90">{loadError}</p>
            <button
              type="button"
              onClick={() => setRetryCount((c) => c + 1)}
              className="mt-4 rounded-lg bg-zinc-800 px-4 py-1.5 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
            >
              Retry
            </button>
          </div>
        ) : !hasLoaded && loading ? (
          <div className="flex items-center justify-center py-20 text-sm text-zinc-400">
            <Loader2 className="mr-2.5 h-5 w-5 animate-spin text-amber-400" />
            Searching catalog...
          </div>
        ) : catalogStatus && !catalogStatus.available ? (
          <div className="rounded-2xl border border-dashed border-amber-500/30 bg-amber-500/5 p-12 text-center">
            <BookMarked className="mx-auto h-10 w-10 text-amber-400/80" />
            <h3 className="mt-3 text-base font-medium text-zinc-100">
              No catalog downloaded yet
            </h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-zinc-400">
              Open <strong className="text-zinc-200">Settings → Catalog</strong> to check for and download the latest magazine catalog snapshot.
            </p>
          </div>
        ) : seriesList.length === 0 && matchingIssues.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-800 bg-zinc-900/30 p-12 text-center">
            <BookMarked className="mx-auto h-10 w-10 text-zinc-600" />
            <h3 className="mt-3 text-base font-medium text-zinc-200">
              No matching results found
            </h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-zinc-400">
              Try clearing active filters or searching different keywords.
            </p>
          </div>
        ) : (
          <div className="space-y-8">
            {seriesList.length > 0 && (
              <div
                className={`grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 transition-opacity ${
                  loading ? 'opacity-60' : 'opacity-100'
                }`}
              >
                {seriesList.map((s) => (
                  <button
                    key={s.id}
                    onClick={() => onOpenSeries(s.id, s.name)}
                    className="group flex flex-col overflow-hidden rounded-xl border border-zinc-800/80 bg-[#171a21] text-left transition hover:-translate-y-0.5 hover:border-amber-500/50 hover:shadow-lg hover:shadow-black/40"
                  >
                    <div className="relative aspect-[3/4] w-full overflow-hidden bg-zinc-900">
                      {s.cover_identifier ? (
                        <CoverImage
                          src={coverUrl(s.cover_identifier)}
                          alt={s.name}
                          className="h-full w-full object-cover transition duration-300 group-hover:scale-105"
                          iconClassName="h-10 w-10 text-zinc-700"
                        />
                      ) : (
                        <div className="flex h-full w-full items-center justify-center text-zinc-700">
                          <BookMarked className="h-10 w-10" />
                        </div>
                      )}
                      <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 via-black/40 to-transparent p-3 pt-8">
                        <span className="inline-block rounded-md bg-black/70 px-2 py-0.5 font-mono-code text-[11px] font-medium text-amber-300 ring-1 ring-white/10">
                          {s.issue_count} {s.issue_count === 1 ? 'issue' : 'issues'}
                        </span>
                      </div>
                    </div>
                    <div className="p-3">
                      <div className="line-clamp-1 font-medium text-zinc-100 group-hover:text-amber-300">
                        {s.name}
                      </div>
                      <div className="mt-1 text-xs text-zinc-500">
                        {s.first_year
                          ? s.last_year && s.last_year !== s.first_year
                            ? `${s.first_year}–${s.last_year}`
                            : `${s.first_year}`
                          : 'Undated'}
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            )}

            {searchQuery.trim() && matchingIssues.length > 0 && (
              <div className="space-y-3">
                <div className="flex items-center gap-2 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
                  <BookMarked className="h-3.5 w-3.5 text-amber-400" />
                  Matching Issues ({matchingIssues.length})
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                  {matchingIssues.map((hit) => (
                    <div
                      key={hit.identifier}
                      className="group flex gap-3 rounded-xl border border-zinc-800/80 bg-[#171a21] p-3 transition hover:border-amber-500/40 hover:bg-[#1c2029]"
                    >
                      <button
                        type="button"
                        onClick={() => onOpenReader(hit.identifier, hit.seriesName || hit.title)}
                        className="h-20 w-14 shrink-0 overflow-hidden rounded-md bg-zinc-900 ring-1 ring-zinc-800"
                      >
                        <CoverImage
                          src={coverUrl(hit.identifier)}
                          alt={hit.title}
                          className="h-full w-full object-cover"
                          iconClassName="h-5 w-5 text-zinc-700"
                        />
                      </button>
                      <div className="min-w-0 flex-1 flex flex-col justify-between">
                        <button
                          type="button"
                          onClick={() => onOpenReader(hit.identifier, hit.seriesName || hit.title)}
                          className="text-left"
                        >
                          <div className="line-clamp-1 text-sm font-medium text-zinc-100 group-hover:text-amber-300">
                            {hit.title}
                          </div>
                          {hit.description && (
                            <p className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-zinc-400">
                              {hit.description}
                            </p>
                          )}
                        </button>
                        <div className="mt-2 flex items-center justify-between gap-2 text-[11px]">
                          <button
                            type="button"
                            onClick={() => onOpenSeries(hit.seriesId, hit.seriesName)}
                            className="truncate font-medium text-amber-400/90 hover:text-amber-300"
                          >
                            {hit.seriesName}
                          </button>
                          <span className="shrink-0 font-mono-code text-zinc-500">
                            {hit.pubYear ?? ''}
                            {hit.pubYear && hit.issueNumber ? ' • ' : ''}
                            {hit.issueNumber ? `#${hit.issueNumber}` : ''}
                          </span>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
      </section>

      {/* Featured Classics */}
      {!searchQuery.trim() && featured.length > 0 && (
        <section>
          <div className="mb-4 flex items-center gap-2 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
            <Sparkles className="h-3.5 w-3.5 text-amber-400" />
            Featured Classic Magazines
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            {featured.map((f) => (
              <button
                key={f.id}
                onClick={() => onOpenSeries(f.id, f.name)}
                className="group flex flex-col justify-between rounded-xl border border-zinc-800/80 bg-[#171a21] p-4 text-left transition hover:border-amber-500/40 hover:bg-[#1c2029]"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="font-medium text-zinc-100 group-hover:text-amber-300">{f.name}</h3>
                    <span className="font-mono-code text-[11px] text-zinc-500">
                      {f.yearsHint}
                    </span>
                  </div>
                  <p className="mt-1.5 text-xs leading-relaxed text-zinc-400">{f.tagline}</p>
                </div>
                <div className="mt-4 flex items-center justify-between text-xs font-medium text-amber-400">
                  <span>{f.imported ? `${f.issueCount} issues` : 'Browse Magazine'}</span>
                  <ArrowRight className="h-3.5 w-3.5 transition-transform group-hover:translate-x-0.5" />
                </div>
              </button>
            ))}
          </div>
        </section>
      )}

      <ReadingHistoryModal
        open={historyOpen}
        onClose={() => setHistoryOpen(false)}
        onOpenReader={onOpenReader}
        onHistoryChanged={() => {
          void api
            .getRecentReading({ limit: 8 })
            .then((rRes) => {
              setRecent(rRes.recent);
              setRecentTotalCount(rRes.totalCount);
            })
            .catch(() => {});
        }}
      />
    </main>
  );
}
