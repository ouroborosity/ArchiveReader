import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowRight,
  ArrowUpDown,
  BookMarked,
  BookmarkPlus,
  Check,
  ChevronDown,
  Clock,
  Flag,
  Layers,
  Loader2,
  Search,
  SlidersHorizontal,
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
import { ReportCatalogModal } from './ReportCatalogModal';

const PAGE_SIZE = 60;

interface HomePageProps {
  searchQuery: string;
  onSearchQueryChange?: (q: string) => void;
  refreshTrigger: number;
  catalogStatus: CatalogStatus | null;
  prefsLoaded: boolean;
  sort: HomeSort;
  onSortChange: (sort: HomeSort) => void;
  activePack: string | null | undefined;
  onActivePackChange: (pack: string | null) => void;
  filters: SearchFilters;
  onFiltersChange: (filters: SearchFilters) => void;
  onOpenSeries: (seriesId: string, nameHint?: string) => void;
  onOpenReader: (identifier: string, magazineName?: string) => void;
  onOpenCatalogSettings?: () => void;
}

const SORT_OPTIONS: ReadonlyArray<{ value: HomeSort; label: string }> = [
  { value: 'popular', label: 'Most Popular' },
  { value: 'issues', label: 'Most Issues' },
  { value: 'name', label: 'A–Z' },
  { value: 'year', label: 'Earliest' },
];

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

function isAbortError(err: unknown): boolean {
  return err instanceof DOMException && err.name === 'AbortError';
}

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
  onOpenCatalogSettings,
}: HomePageProps) {
  const [seriesList, setSeriesList] = useState<Series[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [matchingIssues, setMatchingIssues] = useState<IssueSearchHit[]>([]);
  const [featured, setFeatured] = useState<FeaturedMagazine[]>([]);
  const [recent, setRecent] = useState<RecentReadingItem[]>([]);
  const [recentTotalCount, setRecentTotalCount] = useState(0);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [loading, setLoading] = useState(true);
  const [hasLoaded, setHasLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mutationError, setMutationError] = useState<string | null>(null);
  const [retryCount, setRetryCount] = useState(0);

  const installedPacks = useMemo(
    () => catalogStatus?.installedPacks ?? [],
    [catalogStatus?.installedPacks]
  );
  const effectivePack = activePack ?? '';
  const [openMenu, setOpenMenu] = useState<'pack' | 'topic' | 'filters' | null>(null);
  const [topicSearch, setTopicSearch] = useState('');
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
  const [tagDraft, setTagDraft] = useState(filters.tag ?? '');
  const [reportedSeriesIds, setReportedSeriesIds] = useState<Set<string>>(() => new Set());
  const [reportingSeries, setReportingSeries] = useState<Series | null>(null);

  const sentinelRef = useRef<HTMLDivElement | null>(null);
  const shelfNameInputRef = useRef<HTMLInputElement | null>(null);
  const filtersPopoverRef = useRef<HTMLDivElement | null>(null);
  const filtersButtonRef = useRef<HTMLButtonElement | null>(null);
  const packMenuRef = useRef<HTMLDivElement | null>(null);
  const packButtonRef = useRef<HTMLButtonElement | null>(null);
  const topicMenuRef = useRef<HTMLDivElement | null>(null);
  const topicButtonRef = useRef<HTMLButtonElement | null>(null);
  const topicSearchInputRef = useRef<HTMLInputElement | null>(null);
  const loadMoreAbortRef = useRef<AbortController | null>(null);
  const queryKeyRef = useRef('');

  useEffect(() => {
    if (openMenu !== 'topic') {
      setTopicSearch('');
    }
  }, [openMenu]);

  useEffect(() => {
    if (openMenu === null) return;

    const isMobile =
      typeof window.matchMedia === 'function' && window.matchMedia('(max-width: 639px)').matches;
    const prevOverflow = document.body.style.overflow;
    if (isMobile) {
      document.body.style.overflow = 'hidden';
    }

    const onPointerDown = (e: PointerEvent) => {
      const target = e.target;
      if (!(target instanceof Node)) return;
      if (
        openMenu === 'filters' &&
        filtersPopoverRef.current &&
        !filtersPopoverRef.current.contains(target)
      ) {
        setOpenMenu(null);
      } else if (
        openMenu === 'pack' &&
        packMenuRef.current &&
        !packMenuRef.current.contains(target)
      ) {
        setOpenMenu(null);
      } else if (
        openMenu === 'topic' &&
        topicMenuRef.current &&
        !topicMenuRef.current.contains(target)
      ) {
        setOpenMenu(null);
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      if (openMenu === 'filters') {
        setOpenMenu(null);
        filtersButtonRef.current?.focus();
      } else if (openMenu === 'pack') {
        setOpenMenu(null);
        packButtonRef.current?.focus();
      } else if (openMenu === 'topic') {
        setOpenMenu(null);
        topicButtonRef.current?.focus();
      }
    };

    document.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      if (isMobile) {
        document.body.style.overflow = prevOverflow;
      }
      document.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [openMenu]);

  useEffect(() => {
    if (savingShelf) {
      shelfNameInputRef.current?.focus();
    }
  }, [savingShelf]);

  // Keep tagDraft synced when filters.tag changes externally (e.g. applying a smart shelf or clearing filters)
  useEffect(() => {
    setTagDraft(filters.tag ?? '');
  }, [filters.tag]);

  // Debounce tag input before updating filters / querying backend
  useEffect(() => {
    const normalizedDraft = tagDraft.trim() || undefined;
    if (normalizedDraft === (filters.tag || undefined)) return;
    const timer = setTimeout(() => {
      onFiltersChange({ ...filters, tag: normalizedDraft });
    }, 250);
    return () => clearTimeout(timer);
  }, [tagDraft, filters, onFiltersChange]);

  // Ensure activePack points to an installed pack when one is missing/removed
  useEffect(() => {
    if (!prefsLoaded || installedPacks.length === 0) return;
    if (activePack && installedPacks.some((p) => p.id === activePack)) return;
    if (activePack === null && installedPacks.length > 1) return;
    if (activePack === '' && installedPacks.length > 1) {
      onActivePackChange(null);
      return;
    }
    const def = installedPacks.find((p) => p.defaultInstalled) ?? installedPacks[0];
    const nextPack = def ? def.id : null;
    if (nextPack !== activePack) {
      onActivePackChange(nextPack);
    }
  }, [prefsLoaded, installedPacks, activePack, onActivePackChange]);

  const updateFilters = useCallback(
    (patch: Partial<SearchFilters>) => {
      onFiltersChange({ ...filters, ...patch });
    },
    [filters, onFiltersChange]
  );

  const handleSelectPack = (nextPack: string | null) => {
    setOpenMenu(null);
    onActivePackChange(nextPack);
    if (filters.category || filters.pack) {
      const rest = { ...filters };
      delete rest.pack;
      delete rest.category;
      onFiltersChange(rest);
    }
  };

  const isAllInstalledView = effectivePack === '' && installedPacks.length > 1;
  const hasTopics = availableFilters.categories.length > 1 || Boolean(filters.category);
  const showTopicSearch = isAllInstalledView || availableFilters.categories.length > 10;

  const topicGroups = useMemo(() => {
    if (!isAllInstalledView) {
      return [
        {
          packId: effectivePack || null,
          packLabel: null as string | null,
          categories: availableFilters.categories,
        },
      ];
    }

    const availableSet = new Set(availableFilters.categories);
    const covered = new Set<string>();
    const groups: Array<{ packId: string | null; packLabel: string | null; categories: string[] }> =
      [];

    for (const p of installedPacks) {
      const rawCats = p.categories.filter((c) => c.trim().length > 0);
      const intersected =
        availableSet.size > 0 ? rawCats.filter((c) => availableSet.has(c)) : rawCats;
      const cats = intersected.length > 0 ? intersected : rawCats;
      if (cats.length === 0) continue;
      for (const c of cats) covered.add(c);
      groups.push({ packId: p.id, packLabel: p.label, categories: cats });
    }

    const uncovered = availableFilters.categories.filter((c) => !covered.has(c));
    if (uncovered.length > 0) {
      groups.push({ packId: null, packLabel: 'Other', categories: uncovered });
    }

    return groups;
  }, [isAllInstalledView, effectivePack, installedPacks, availableFilters.categories]);

  const filteredTopicGroups = useMemo(() => {
    const q = topicSearch.trim().toLowerCase();
    if (!q) return topicGroups;
    const result: typeof topicGroups = [];
    for (const group of topicGroups) {
      if (group.packLabel && group.packLabel.toLowerCase().includes(q)) {
        result.push(group);
        continue;
      }
      const cats = group.categories.filter((c) => c.toLowerCase().includes(q));
      if (cats.length > 0) {
        result.push({ ...group, categories: cats });
      }
    }
    return result;
  }, [topicGroups, topicSearch]);

  const handleSelectTopic = (packId: string | null, category: string | undefined) => {
    setOpenMenu(null);
    setTopicSearch('');
    if (category === undefined) {
      updateFilters({ category: undefined });
      return;
    }
    if (isAllInstalledView && packId && packId !== effectivePack) {
      onActivePackChange(packId);
      const nextFilters: SearchFilters = { ...filters, category };
      delete nextFilters.pack;
      onFiltersChange(nextFilters);
      return;
    }
    updateFilters({ category });
  };

  const handleClearPopoverFilters = () => {
    setTagDraft('');
    onFiltersChange(filters.category ? { category: filters.category } : {});
  };

  const handleResetAll = () => {
    setTagDraft('');
    onFiltersChange({});
    onSearchQueryChange?.('');
  };

  const activePackInfo = installedPacks.find((p) => p.id === effectivePack) ?? null;

  const popoverFilterCount =
    (filters.decade ? 1 : 0) +
    (filters.minIssues && filters.minIssues > 1 ? 1 : 0) +
    (filters.tag ? 1 : 0) +
    (filters.country ? 1 : 0) +
    (filters.language ? 1 : 0) +
    (filters.publisher ? 1 : 0) +
    (filters.openOnly ? 1 : 0);

  const hasActiveFilters = popoverFilterCount > 0 || Boolean(filters.category);
  const canSaveShelf = hasActiveFilters || searchQuery.trim().length > 0;

  const activeFilterChips: Array<{ key: string; label: string; onRemove: () => void }> = [];
  if (filters.decade) {
    const label = DECADE_OPTIONS.find((o) => o.value === filters.decade)?.label ?? filters.decade;
    activeFilterChips.push({
      key: 'decade',
      label,
      onRemove: () => updateFilters({ decade: undefined }),
    });
  }
  if (filters.minIssues && filters.minIssues > 1) {
    activeFilterChips.push({
      key: 'minIssues',
      label: `${filters.minIssues}+ issues`,
      onRemove: () => updateFilters({ minIssues: undefined }),
    });
  }
  if (filters.tag) {
    activeFilterChips.push({
      key: 'tag',
      label: `Tag: ${filters.tag}`,
      onRemove: () => {
        setTagDraft('');
        updateFilters({ tag: undefined });
      },
    });
  }
  if (filters.country) {
    activeFilterChips.push({
      key: 'country',
      label: filters.country,
      onRemove: () => updateFilters({ country: undefined }),
    });
  }
  if (filters.language) {
    activeFilterChips.push({
      key: 'language',
      label: filters.language,
      onRemove: () => updateFilters({ language: undefined }),
    });
  }
  if (filters.publisher) {
    activeFilterChips.push({
      key: 'publisher',
      label: filters.publisher,
      onRemove: () => updateFilters({ publisher: undefined }),
    });
  }
  if (filters.openOnly) {
    activeFilterChips.push({
      key: 'openOnly',
      label: 'Open Access',
      onRemove: () => updateFilters({ openOnly: undefined }),
    });
  }

  useEffect(() => {
    const controller = new AbortController();
    void api
      .getSmartShelves(controller.signal)
      .then((res) => setSmartShelves(res.shelves))
      .catch((err) => {
        if (!isAbortError(err)) {
          // non-fatal on initial load
        }
      });
    void api
      .getCatalogReports(controller.signal)
      .then((res) => setReportedSeriesIds(new Set(res.reportedSeriesIds)))
      .catch(() => {});
    return () => controller.abort();
  }, [refreshTrigger]);

  const handleSaveShelf = async () => {
    const trimmed = newShelfName.trim();
    if (!trimmed) return;
    setMutationError(null);
    try {
      const cleanFilters: SearchFilters = { ...filters };
      if (effectivePack) {
        cleanFilters.pack = effectivePack;
      } else {
        delete cleanFilters.pack;
      }
      const res = await api.saveSmartShelf({
        name: trimmed,
        query: searchQuery.trim(),
        sort,
        filters: cleanFilters,
      });
      setSmartShelves((prev) => [...prev.filter((s) => s.id !== res.shelf.id), res.shelf]);
      setNewShelfName('');
      setSavingShelf(false);
    } catch (err) {
      setMutationError(err instanceof Error ? err.message : 'Failed to save shelf.');
    }
  };

  const handleApplyShelf = (shelf: SmartShelf) => {
    const nextPack = shelf.filters.pack ? shelf.filters.pack : null;
    onActivePackChange(nextPack);
    onSortChange(shelf.sort || 'popular');
    const nextFilters = { ...shelf.filters };
    delete nextFilters.pack;
    setTagDraft(nextFilters.tag ?? '');
    onFiltersChange(nextFilters);
    onSearchQueryChange?.(shelf.query ?? '');
  };

  const handleDeleteShelf = async (id: string) => {
    setMutationError(null);
    try {
      await api.deleteSmartShelf(id);
      setSmartShelves((prev) => prev.filter((s) => s.id !== id));
    } catch (err) {
      setMutationError(err instanceof Error ? err.message : 'Failed to remove shelf.');
    }
  };

  useEffect(() => {
    if (!prefsLoaded) return;
    const controller = new AbortController();
    void api
      .getFilters(effectivePack || undefined, controller.signal)
      .then(setAvailableFilters)
      .catch(() => {});
    return () => controller.abort();
  }, [prefsLoaded, effectivePack, refreshTrigger]);

  useEffect(() => {
    const controller = new AbortController();
    void Promise.allSettled([
      api.getFeatured(controller.signal),
      api.getRecentReading({ limit: 8, signal: controller.signal }),
    ]).then(([fResult, rResult]) => {
      if (controller.signal.aborted) return;
      if (fResult.status === 'fulfilled') {
        setFeatured(fResult.value.featured);
      }
      if (rResult.status === 'fulfilled') {
        setRecent(rResult.value.recent);
        setRecentTotalCount(rResult.value.totalCount);
      }
    });
    return () => controller.abort();
  }, [refreshTrigger]);

  // First page fetch
  useEffect(() => {
    if (!prefsLoaded) return;
    loadMoreAbortRef.current?.abort();
    loadMoreAbortRef.current = null;
    setLoadingMore(false);

    const controller = new AbortController();
    const requestFilters: SearchFilters = {
      ...filters,
      pack: effectivePack || undefined,
    };
    const key = JSON.stringify({
      q: searchQuery.trim(),
      sort,
      filters: requestFilters,
      refreshTrigger,
      retryCount,
    });
    queryKeyRef.current = key;

    setLoading(true);
    setLoadError(null);
    const timer = setTimeout(
      () => {
        api
          .getSeriesList(searchQuery.trim(), sort, requestFilters, {
            limit: PAGE_SIZE,
            offset: 0,
            signal: controller.signal,
          })
          .then((sRes) => {
            if (controller.signal.aborted) return;
            setSeriesList(sRes.series);
            setMatchingIssues(sRes.issues ?? []);
            const nextTotal = sRes.totalCount ?? sRes.series.length;
            setHasMore(sRes.hasMore ?? sRes.series.length < nextTotal);
            setHasLoaded(true);
          })
          .catch((err) => {
            if (controller.signal.aborted || isAbortError(err)) return;
            setLoadError(
              err instanceof Error ? err.message : 'Failed to load magazines from catalog.'
            );
            setHasLoaded(true);
          })
          .finally(() => {
            if (!controller.signal.aborted) setLoading(false);
          });
      },
      searchQuery.trim() ? 150 : 0
    );

    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [prefsLoaded, searchQuery, sort, filters, effectivePack, refreshTrigger, retryCount]);

  const loadMore = useCallback(() => {
    if (loading || loadingMore || !hasMore || !prefsLoaded) return;
    const activeKey = queryKeyRef.current;
    const offset = seriesList.length;
    const controller = new AbortController();
    loadMoreAbortRef.current = controller;
    setLoadingMore(true);

    const requestFilters: SearchFilters = {
      ...filters,
      pack: effectivePack || undefined,
    };

    void api
      .getSeriesList(searchQuery.trim(), sort, requestFilters, {
        limit: PAGE_SIZE,
        offset,
        signal: controller.signal,
      })
      .then((sRes) => {
        if (controller.signal.aborted || queryKeyRef.current !== activeKey) return;
        setSeriesList((prev) => {
          const seen = new Set(prev.map((item) => item.id));
          const merged = [...prev];
          for (const item of sRes.series) {
            if (!seen.has(item.id)) {
              seen.add(item.id);
              merged.push(item);
            }
          }
          return merged;
        });
        const nextTotal = sRes.totalCount ?? offset + sRes.series.length;
        setHasMore(sRes.hasMore ?? (sRes.series.length > 0 && offset + sRes.series.length < nextTotal));
      })
      .catch((err) => {
        if (controller.signal.aborted || isAbortError(err)) return;
        setMutationError(err instanceof Error ? err.message : 'Failed to load more magazines.');
      })
      .finally(() => {
        if (!controller.signal.aborted) {
          setLoadingMore(false);
          loadMoreAbortRef.current = null;
        }
      });
  }, [loading, loadingMore, hasMore, prefsLoaded, seriesList.length, filters, effectivePack, searchQuery, sort]);

  useEffect(() => {
    const el = sentinelRef.current;
    if (!el || !hasMore || loading || loadingMore) return;
    if (typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          loadMore();
        }
      },
      { rootMargin: '400px 0px' }
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [hasMore, loading, loadingMore, loadMore]);

  const saveShelfForm = (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void handleSaveShelf();
      }}
      className="flex items-center gap-1.5"
    >
      <input
        ref={shelfNameInputRef}
        type="text"
        aria-label="Smart shelf name"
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
        aria-label="Cancel saving shelf"
        onClick={() => {
          setSavingShelf(false);
          setNewShelfName('');
        }}
        className="rounded-md px-1.5 py-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
      >
        <X className="h-3.5 w-3.5" />
      </button>
    </form>
  );

  const packSwitcherMenu = installedPacks.length > 1 && openMenu === 'pack' && (
    <div
      id="catalog-pack-menu"
      role="menu"
      aria-label="Catalog packs"
      className="fixed right-0 bottom-0 left-0 z-50 flex max-h-[82dvh] flex-col rounded-t-2xl border-t border-zinc-800 bg-[#14171d] shadow-2xl shadow-black/80 sm:absolute sm:top-full sm:right-auto sm:bottom-auto sm:left-0 sm:z-40 sm:mt-2 sm:max-h-[70vh] sm:w-72 sm:rounded-xl sm:border"
    >
      <div className="flex flex-col border-b border-zinc-800/80 px-4 pt-2.5 pb-2.5 sm:hidden">
        <div className="mx-auto mb-2.5 h-1 w-9 rounded-full bg-zinc-700" aria-hidden="true" />
        <div className="flex items-center justify-between gap-2">
          <span className="text-xs font-semibold tracking-wider text-zinc-300 uppercase">
            Catalog Packs
          </span>
          <button
            type="button"
            aria-label="Close catalog packs"
            onClick={() => {
              setOpenMenu(null);
              packButtonRef.current?.focus();
            }}
            className="rounded-md p-1.5 text-zinc-400 transition hover:bg-zinc-800 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="safe-pb-4 overflow-y-auto p-2 sm:p-1.5">
        {installedPacks.map((p) => {
          const active = effectivePack === p.id;
          return (
            <button
              key={p.id}
              type="button"
              role="menuitemradio"
              aria-checked={active}
              onClick={() => handleSelectPack(p.id)}
              className={`flex min-h-11 w-full items-center justify-between gap-2 rounded-lg px-3 py-2.5 text-left text-sm transition sm:min-h-0 sm:px-2.5 sm:py-2 sm:text-xs ${
                active
                  ? 'bg-amber-500/15 font-medium text-amber-300'
                  : 'text-zinc-300 hover:bg-zinc-800/80 hover:text-zinc-100'
              }`}
            >
              <span className="flex min-w-0 items-center gap-2">
                <Check className={`h-3.5 w-3.5 shrink-0 ${active ? 'opacity-100' : 'opacity-0'}`} />
                <span className="truncate">{p.label}</span>
              </span>
              <span className="shrink-0 font-mono-code text-[11px] text-zinc-500 sm:text-[10px]">
                {p.seriesCount.toLocaleString()}
              </span>
            </button>
          );
        })}
        <div className="my-1 border-t border-zinc-800/80" />
        <button
          type="button"
          role="menuitemradio"
          aria-checked={effectivePack === ''}
          onClick={() => handleSelectPack(null)}
          className={`flex min-h-11 w-full items-center justify-between gap-2 rounded-lg px-3 py-2.5 text-left text-sm transition sm:min-h-0 sm:px-2.5 sm:py-2 sm:text-xs ${
            effectivePack === ''
              ? 'bg-amber-500/15 font-medium text-amber-300'
              : 'text-zinc-300 hover:bg-zinc-800/80 hover:text-zinc-100'
          }`}
        >
          <span className="flex min-w-0 items-center gap-2">
            <Check
              className={`h-3.5 w-3.5 shrink-0 ${effectivePack === '' ? 'opacity-100' : 'opacity-0'}`}
            />
            <span className="truncate">All Installed</span>
          </span>
        </button>
      </div>
    </div>
  );

  const normalizedTopicSearch = topicSearch.trim().toLowerCase();
  const showAllTopicsOption =
    !normalizedTopicSearch || 'all topics'.includes(normalizedTopicSearch);

  const topicMenuPanel = hasTopics && openMenu === 'topic' && (
    <div
      id="catalog-topic-menu"
      role="region"
      aria-label="Catalog topics"
      className={`fixed right-0 bottom-0 left-0 z-50 flex max-h-[82dvh] flex-col rounded-t-2xl border-t border-zinc-800 bg-[#14171d] shadow-2xl shadow-black/80 sm:absolute sm:top-full sm:right-auto sm:bottom-auto sm:left-0 sm:z-40 sm:mt-2 sm:max-h-[70vh] sm:rounded-2xl sm:border ${
        isAllInstalledView ? 'sm:w-[32rem]' : 'sm:w-[26rem]'
      }`}
    >
      <div className="shrink-0 px-4 pt-2.5 pb-2 sm:pt-3.5">
        <div className="mx-auto mb-2.5 h-1 w-9 rounded-full bg-zinc-700 sm:hidden" aria-hidden="true" />
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-xs font-semibold tracking-wider text-zinc-300 uppercase">Topics</h2>
          <div className="flex items-center gap-1.5">
            {filters.category && (
              <button
                type="button"
                onClick={() => handleSelectTopic(null, undefined)}
                className="rounded-md px-2 py-1 text-xs font-medium text-amber-300 transition hover:bg-zinc-800"
              >
                Clear
              </button>
            )}
            <button
              type="button"
              aria-label="Close topics"
              onClick={() => {
                setOpenMenu(null);
                topicButtonRef.current?.focus();
              }}
              className="rounded-md p-1 text-zinc-400 transition hover:bg-zinc-800 hover:text-zinc-200"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {showTopicSearch && (
          <div className="relative mt-2.5">
            <Search
              className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500"
              aria-hidden="true"
            />
            <input
              ref={topicSearchInputRef}
              type="text"
              aria-label="Search topics"
              value={topicSearch}
              onChange={(e) => setTopicSearch(e.target.value)}
              placeholder="Filter topics..."
              className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 py-1.5 pr-8 pl-8 text-sm text-zinc-200 placeholder-zinc-500 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
            />
            {topicSearch && (
              <button
                type="button"
                aria-label="Clear topic search"
                onClick={() => {
                  setTopicSearch('');
                  topicSearchInputRef.current?.focus();
                }}
                className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        )}
      </div>

      <div className="safe-pb-4 overflow-y-auto px-3 pb-3 sm:pb-3">
        {showAllTopicsOption && (
          <button
            type="button"
            aria-pressed={!filters.category}
            onClick={() => handleSelectTopic(null, undefined)}
            className={`mb-1 flex min-h-11 w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-sm font-medium transition sm:min-h-9 sm:text-xs ${
              !filters.category
                ? 'bg-amber-500/15 text-amber-300'
                : 'text-zinc-200 hover:bg-zinc-800/80 hover:text-white'
            }`}
          >
            <Check
              className={`h-3.5 w-3.5 shrink-0 ${!filters.category ? 'opacity-100' : 'opacity-0'}`}
            />
            <span>All Topics</span>
          </button>
        )}

        {filteredTopicGroups.length === 0 ? (
          <div className="py-6 text-center text-xs text-zinc-500">
            No topics matching “{topicSearch.trim()}”
          </div>
        ) : (
          filteredTopicGroups.map((group) => (
            <div key={group.packId ?? group.packLabel ?? 'default'}>
              {group.packLabel && (
                <div className="px-2 pt-3 pb-1.5 text-[11px] font-semibold tracking-wider text-zinc-500 uppercase">
                  {group.packLabel}
                </div>
              )}
              <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                {group.categories.map((cat) => {
                  const active =
                    filters.category === cat &&
                    (!isAllInstalledView || group.packId === effectivePack);
                  return (
                    <button
                      key={`${group.packId ?? 'other'}-${cat}`}
                      type="button"
                      aria-pressed={active}
                      onClick={() => handleSelectTopic(group.packId, cat)}
                      className={`flex min-h-11 items-center gap-2 rounded-lg px-2.5 py-2 text-left text-sm transition sm:min-h-9 sm:text-xs ${
                        active
                          ? 'bg-amber-500/15 font-medium text-amber-300'
                          : 'text-zinc-300 hover:bg-zinc-800/80 hover:text-zinc-100'
                      }`}
                    >
                      <Check
                        className={`h-3.5 w-3.5 shrink-0 ${active ? 'opacity-100' : 'opacity-0'}`}
                      />
                      <span className="truncate">{cat}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );

  const filterBar = (
    <div className="space-y-2">
      {/* Active filter chips & quick actions */}
      {(activeFilterChips.length > 0 ||
        (searchQuery.trim().length > 0 && openMenu !== 'filters')) && (
        <div className="flex flex-wrap items-center gap-1.5">
          {activeFilterChips.map((chip) => (
            <span
              key={chip.key}
              className="flex items-center gap-1 rounded-full border border-amber-500/35 bg-amber-500/10 py-1 pr-1.5 pl-2.5 text-xs text-amber-200"
            >
              <span>{chip.label}</span>
              <button
                type="button"
                aria-label={`Remove ${chip.label} filter`}
                onClick={chip.onRemove}
                className="rounded-full p-0.5 text-amber-300/80 transition hover:bg-amber-500/20 hover:text-amber-100"
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          ))}

          {canSaveShelf && openMenu !== 'filters' && !savingShelf && (
            <button
              type="button"
              onClick={() => setSavingShelf(true)}
              className="flex items-center gap-1 rounded-full border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-300 transition hover:border-amber-500/40 hover:text-amber-300"
            >
              <BookmarkPlus className="h-3.5 w-3.5" />
              <span>Save Shelf</span>
            </button>
          )}

          {savingShelf && openMenu !== 'filters' && saveShelfForm}

          {popoverFilterCount > 0 && (
            <button
              type="button"
              onClick={handleClearPopoverFilters}
              className="flex items-center gap-1 rounded-full px-2 py-1 text-xs text-zinc-400 transition hover:bg-zinc-800 hover:text-amber-300"
            >
              <X className="h-3 w-3" />
              Clear
            </button>
          )}
        </div>
      )}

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
                aria-label={`Remove shelf ${shelf.name}`}
                className="pr-2 pl-0.5 text-zinc-500 hover:text-rose-400"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          ))}
        </div>
      )}

      {mutationError && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-200"
        >
          <span className="flex items-center gap-2">
            <AlertCircle className="h-3.5 w-3.5 shrink-0 text-red-400" />
            {mutationError}
          </span>
          <button
            type="button"
            onClick={() => setMutationError(null)}
            aria-label="Dismiss error"
            className="rounded p-1 text-red-300 hover:bg-red-500/20"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}
    </div>
  );

  return (
    <main className="safe-pb-8 safe-px-4 sm:safe-px-6 mx-auto max-w-7xl space-y-5 py-4 sm:space-y-10 sm:py-8">
      {/* Continue Reading */}
      {!searchQuery.trim() && recent.length > 0 && (
        <section>
          <div className="mb-2 flex items-center justify-between gap-2 sm:mb-4">
            <div className="flex items-center gap-2 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              <Clock className="h-3.5 w-3.5 text-amber-400" />
              Continue Reading
            </div>
            <button
              type="button"
              onClick={() => setHistoryOpen(true)}
              className="flex min-h-8 items-center gap-1 text-xs font-medium text-zinc-400 transition hover:text-amber-300 sm:min-h-9"
            >
              <span>View more{recentTotalCount > 8 ? ` (${recentTotalCount})` : ''}</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="no-scrollbar-mobile flex snap-x snap-mandatory gap-2.5 overflow-x-auto pb-0.5 sm:gap-3 sm:pb-2">
            {recent.map((item) => {
              const pct =
                item.total_pages > 0
                  ? Math.min(100, Math.round(((item.current_page + 1) / item.total_pages) * 100))
                  : 0;
              return (
                <div
                  key={item.identifier}
                  className="group relative flex w-60 shrink-0 snap-start rounded-xl border border-zinc-800/80 bg-[#171a21] transition hover:border-amber-500/40 hover:bg-[#1c2029] sm:w-72"
                >
                  <button
                    type="button"
                    onClick={() => onOpenReader(item.identifier, item.series_name || item.title)}
                    className="flex min-w-0 flex-1 items-center gap-2.5 p-2 pr-8 text-left sm:gap-3.5 sm:p-3 sm:pr-10"
                  >
                    <div className="h-14 w-10 shrink-0 overflow-hidden rounded-md bg-zinc-900 ring-1 ring-zinc-800 sm:h-20 sm:w-14">
                      <CoverImage
                        src={coverUrl(item.identifier)}
                        alt={item.title}
                        className="h-full w-full object-cover"
                        iconClassName="h-4 w-4 text-zinc-700 sm:h-5 sm:w-5"
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[11px] font-medium text-amber-400 sm:text-xs">
                        {item.series_name}
                      </div>
                      <div className="mt-0.5 truncate text-xs font-medium text-zinc-100 group-hover:text-white sm:line-clamp-2 sm:whitespace-normal sm:text-sm">
                        {item.title}
                      </div>
                      <div className="mt-1.5 flex items-center gap-2 sm:mt-2">
                        <div className="h-1 flex-1 overflow-hidden rounded-full bg-zinc-800 sm:h-1.5">
                          <div
                            className="h-full rounded-full bg-amber-500"
                            style={{ width: `${pct}%` }}
                          />
                        </div>
                        <span className="font-mono-code text-[10px] text-zinc-400 sm:text-[11px]">
                          p.{item.current_page + 1}
                        </span>
                      </div>
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMutationError(null);
                      void api
                        .removeReadingHistoryItem(item.identifier)
                        .then(() => api.getRecentReading({ limit: 8 }))
                        .then((rRes) => {
                          setRecent(rRes.recent);
                          setRecentTotalCount(rRes.totalCount);
                        })
                        .catch((err) => {
                          setMutationError(
                            err instanceof Error ? err.message : 'Failed to remove reading history item.'
                          );
                        });
                    }}
                    title="Remove from history"
                    aria-label={`Remove ${item.title} from history`}
                    className="absolute right-1 top-1 flex h-8 w-8 items-center justify-center rounded-md text-zinc-500 opacity-70 transition hover:bg-zinc-800 hover:text-zinc-200 group-hover:opacity-100 sm:right-1.5 sm:top-1.5 sm:h-7 sm:w-7"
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
      <section className="space-y-2.5 sm:space-y-4">
        {openMenu !== null && (
          <button
            type="button"
            tabIndex={-1}
            aria-label="Close menu"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={() => setOpenMenu(null)}
            className="fixed inset-0 z-40 bg-black/60 backdrop-blur-[1px] sm:hidden"
          />
        )}

        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-2 sm:gap-y-2.5">
          {/* 1. Pack Title / Search Heading */}
          <div className="flex w-full items-center gap-2 sm:w-auto">
            {searchQuery.trim() ? (
              <div className="flex flex-wrap items-center gap-2.5">
                <Search className="h-4 w-4 shrink-0 text-amber-400" />
                <h1 className="font-serif-display text-2xl tracking-wide text-zinc-100">
                  Results matching “{searchQuery.trim()}”
                </h1>
                {installedPacks.length > 1 && (
                  <div ref={packMenuRef} className="relative">
                    <button
                      ref={packButtonRef}
                      type="button"
                      aria-haspopup="menu"
                      aria-expanded={openMenu === 'pack'}
                      aria-controls="catalog-pack-menu"
                      onClick={() => setOpenMenu((m) => (m === 'pack' ? null : 'pack'))}
                      className="flex min-h-8 items-center gap-1 rounded-full border border-zinc-800 bg-zinc-900/70 px-2.5 py-1 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:text-amber-300"
                    >
                      <span>in {activePackInfo ? activePackInfo.label : 'All Installed'}</span>
                      <ChevronDown
                        className={`h-3.5 w-3.5 text-zinc-400 transition-transform ${
                          openMenu === 'pack' ? 'rotate-180' : ''
                        }`}
                      />
                    </button>
                    {packSwitcherMenu}
                  </div>
                )}
                {loading && hasLoaded && (
                  <Loader2
                    className="h-3.5 w-3.5 animate-spin text-amber-400"
                    aria-label="Updating catalog"
                  />
                )}
              </div>
            ) : installedPacks.length > 1 ? (
              <div ref={packMenuRef} className="relative flex items-center gap-2">
                <button
                  ref={packButtonRef}
                  type="button"
                  aria-haspopup="menu"
                  aria-expanded={openMenu === 'pack'}
                  aria-controls="catalog-pack-menu"
                  onClick={() => setOpenMenu((m) => (m === 'pack' ? null : 'pack'))}
                  className="-ml-2 flex min-h-9 items-center gap-2 rounded-xl px-2 py-0.5 text-left transition hover:bg-zinc-800/70 focus-visible:ring-2 focus-visible:ring-amber-500/50 focus-visible:outline-none sm:min-h-10 sm:py-1"
                >
                  <Layers className="h-4 w-4 shrink-0 text-amber-400" />
                  <h1 className="font-serif-display text-xl tracking-wide text-zinc-100 sm:text-2xl">
                    {activePackInfo ? activePackInfo.label : 'All Installed'}
                  </h1>
                  <ChevronDown
                    className={`h-4 w-4 shrink-0 text-zinc-400 transition-transform ${
                      openMenu === 'pack' ? 'rotate-180' : ''
                    }`}
                  />
                </button>
                {packSwitcherMenu}
                {loading && hasLoaded && (
                  <Loader2
                    className="h-3.5 w-3.5 animate-spin text-amber-400"
                    aria-label="Updating catalog"
                  />
                )}
              </div>
            ) : (
              <div className="flex items-center gap-2.5">
                <Layers className="h-4 w-4 shrink-0 text-amber-400" />
                <h1 className="font-serif-display text-xl tracking-wide text-zinc-100 sm:text-2xl">
                  {activePackInfo ? activePackInfo.label : 'Catalog Shelf'}
                </h1>
                {loading && hasLoaded && (
                  <Loader2
                    className="h-3.5 w-3.5 animate-spin text-amber-400"
                    aria-label="Updating catalog"
                  />
                )}
              </div>
            )}
          </div>

          {/* 2. Breadcrumb slash (sm+) + Topic Picker Trigger */}
          {hasTopics && (
            <div ref={topicMenuRef} className="relative flex items-center gap-2">
              <span
                className="hidden select-none text-lg font-light text-zinc-700 sm:inline"
                aria-hidden="true"
              >
                /
              </span>
              <button
                ref={topicButtonRef}
                type="button"
                aria-expanded={openMenu === 'topic'}
                aria-controls="catalog-topic-menu"
                onClick={() => setOpenMenu((m) => (m === 'topic' ? null : 'topic'))}
                className={`flex min-h-10 max-w-[10.5rem] items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition sm:min-h-[34px] sm:max-w-[14rem] ${
                  openMenu === 'topic' || filters.category
                    ? 'border-amber-500/45 bg-amber-500/12 text-amber-300'
                    : 'border-zinc-800 bg-zinc-900/80 text-zinc-300 hover:border-zinc-700 hover:text-zinc-100'
                }`}
              >
                <span className="truncate">{filters.category ?? 'All Topics'}</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 shrink-0 transition-transform ${
                    openMenu === 'topic' ? 'rotate-180' : ''
                  } ${filters.category ? 'text-amber-300/80' : 'text-zinc-400'}`}
                />
              </button>
              {topicMenuPanel}
            </div>
          )}

          {/* 3. Right controls: Responsive Sort + Filters */}
          <div className="ml-auto flex items-center gap-2">
            {/* Compact sort dropdown below lg */}
            <div className="relative lg:hidden">
              <ArrowUpDown
                className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-400"
                aria-hidden="true"
              />
              <select
                aria-label="Sort magazines"
                value={sort}
                onChange={(e) => onSortChange(e.target.value as HomeSort)}
                className="min-h-10 appearance-none rounded-lg border border-zinc-800 bg-zinc-900/80 py-1.5 pr-7 pl-8 text-xs font-medium text-zinc-200 transition outline-none focus:border-amber-500 sm:min-h-[34px]"
              >
                {SORT_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
              <ChevronDown
                className="pointer-events-none absolute top-1/2 right-2 h-3.5 w-3.5 -translate-y-1/2 text-zinc-400"
                aria-hidden="true"
              />
            </div>

            {/* Segmented sort control at lg+ */}
            <div
              role="group"
              aria-label="Sort magazines"
              className="hidden items-center gap-1 rounded-lg border border-zinc-800 bg-zinc-900/70 p-1 text-xs lg:flex"
            >
              {SORT_OPTIONS.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  aria-pressed={sort === opt.value}
                  onClick={() => onSortChange(opt.value)}
                  className={`rounded-md px-2.5 py-1 font-medium whitespace-nowrap transition ${
                    sort === opt.value
                      ? 'bg-zinc-800 text-amber-300'
                      : 'text-zinc-400 hover:text-zinc-200'
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>

            {/* Filters button & floating popover / mobile bottom sheet */}
            <div ref={filtersPopoverRef} className="relative">
              <button
                ref={filtersButtonRef}
                type="button"
                aria-label="Filters"
                aria-expanded={openMenu === 'filters'}
                aria-controls="catalog-filters-popover"
                onClick={() => setOpenMenu((m) => (m === 'filters' ? null : 'filters'))}
                className={`flex min-h-10 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition sm:min-h-[34px] sm:gap-2 sm:px-3 ${
                  openMenu === 'filters' || popoverFilterCount > 0
                    ? 'border-amber-500/40 bg-amber-500/10 text-amber-300'
                    : 'border-zinc-800 bg-zinc-900/80 text-zinc-300 hover:border-zinc-700 hover:text-zinc-100'
                }`}
              >
                <SlidersHorizontal className="h-3.5 w-3.5 text-amber-400" />
                <span className="hidden sm:inline">Filters</span>
                {popoverFilterCount > 0 && (
                  <span className="rounded-full bg-amber-500 px-1.5 py-0.5 font-mono-code text-[10px] leading-none font-semibold text-zinc-950">
                    {popoverFilterCount}
                  </span>
                )}
              </button>

              {openMenu === 'filters' && (
                <div
                  id="catalog-filters-popover"
                  role="region"
                  aria-label="Catalog filters"
                  className="fixed right-0 bottom-0 left-0 z-50 flex max-h-[85dvh] flex-col rounded-t-2xl border-t border-zinc-800 bg-[#14171d] shadow-2xl shadow-black/80 sm:absolute sm:top-full sm:right-0 sm:bottom-auto sm:left-auto sm:z-40 sm:mt-2 sm:max-h-[75vh] sm:w-[27rem] sm:rounded-2xl sm:border"
                >
                  <div className="shrink-0 px-4 pt-3 pb-2 sm:pt-4">
                    <div
                      className="mx-auto mb-2.5 h-1 w-9 rounded-full bg-zinc-700 sm:hidden"
                      aria-hidden="true"
                    />
                    <div className="flex items-center justify-between gap-2">
                      <h2 className="text-xs font-semibold tracking-wider text-zinc-300 uppercase">
                        Filters
                      </h2>
                      <div className="flex items-center gap-1.5">
                        {popoverFilterCount > 0 && (
                          <button
                            type="button"
                            onClick={handleClearPopoverFilters}
                            className="rounded-md px-2 py-1 text-xs font-medium text-amber-300 transition hover:bg-zinc-800"
                          >
                            Reset
                          </button>
                        )}
                        <button
                          type="button"
                          aria-label="Close filters"
                          onClick={() => {
                            setOpenMenu(null);
                            filtersButtonRef.current?.focus();
                          }}
                          className="rounded-md p-1 text-zinc-400 transition hover:bg-zinc-800 hover:text-zinc-200"
                        >
                          <X className="h-4 w-4" />
                        </button>
                      </div>
                    </div>
                  </div>

                  <div className="overflow-y-auto px-4 pb-3">
                    <div className="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <div className="space-y-1">
                        <label
                          htmlFor="filter-era-select"
                          className="block text-[11px] font-medium text-zinc-400"
                        >
                          Era
                        </label>
                        <select
                          id="filter-era-select"
                          aria-label="Filter by era"
                          value={filters.decade ?? ''}
                          onChange={(e) => updateFilters({ decade: e.target.value || undefined })}
                          className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                        >
                          {DECADE_OPTIONS.map((opt) => (
                            <option key={opt.value} value={opt.value}>
                              {opt.label}
                            </option>
                          ))}
                        </select>
                      </div>

                      <div className="space-y-1">
                        <label
                          htmlFor="filter-min-issues-select"
                          className="block text-[11px] font-medium text-zinc-400"
                        >
                          Minimum Issues
                        </label>
                        <select
                          id="filter-min-issues-select"
                          aria-label="Filter by minimum issue count"
                          value={filters.minIssues ?? 1}
                          onChange={(e) => {
                            const val = Number(e.target.value);
                            updateFilters({ minIssues: val > 1 ? val : undefined });
                          }}
                          className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                        >
                          <option value={1}>Any issue count</option>
                          <option value={2}>2+ issues</option>
                          <option value={10}>10+ issues</option>
                          <option value={50}>50+ issues</option>
                        </select>
                      </div>

                      {availableFilters.languages.length > 0 && (
                        <div className="space-y-1">
                          <label
                            htmlFor="filter-language-select"
                            className="block text-[11px] font-medium text-zinc-400"
                          >
                            Language
                          </label>
                          <select
                            id="filter-language-select"
                            aria-label="Filter by language"
                            value={filters.language ?? ''}
                            onChange={(e) =>
                              updateFilters({ language: e.target.value || undefined })
                            }
                            className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                          >
                            <option value="">All Languages</option>
                            {availableFilters.languages.map((l) => (
                              <option key={l} value={l}>
                                {l}
                              </option>
                            ))}
                          </select>
                        </div>
                      )}

                      {availableFilters.countries.length > 0 && (
                        <div className="space-y-1">
                          <label
                            htmlFor="filter-country-select"
                            className="block text-[11px] font-medium text-zinc-400"
                          >
                            Country
                          </label>
                          <select
                            id="filter-country-select"
                            aria-label="Filter by country"
                            value={filters.country ?? ''}
                            onChange={(e) =>
                              updateFilters({ country: e.target.value || undefined })
                            }
                            className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                          >
                            <option value="">All Countries</option>
                            {availableFilters.countries.map((c) => (
                              <option key={c} value={c}>
                                {c}
                              </option>
                            ))}
                          </select>
                        </div>
                      )}

                      {availableFilters.publishers.length > 0 && (
                        <div className="space-y-1 sm:col-span-2">
                          <label
                            htmlFor="filter-publisher-select"
                            className="block text-[11px] font-medium text-zinc-400"
                          >
                            Publisher
                          </label>
                          <select
                            id="filter-publisher-select"
                            aria-label="Filter by publisher"
                            value={filters.publisher ?? ''}
                            onChange={(e) =>
                              updateFilters({ publisher: e.target.value || undefined })
                            }
                            className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                          >
                            <option value="">All Publishers</option>
                            {availableFilters.publishers.map((p) => (
                              <option key={p} value={p}>
                                {p}
                              </option>
                            ))}
                          </select>
                        </div>
                      )}

                      <div className="space-y-1 sm:col-span-2">
                        <label
                          htmlFor="filter-tag-input"
                          className="block text-[11px] font-medium text-zinc-400"
                        >
                          Tag
                        </label>
                        <div className="relative">
                          <Tag
                            className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-zinc-500"
                            aria-hidden="true"
                          />
                          <input
                            id="filter-tag-input"
                            type="text"
                            aria-label="Filter by tag"
                            list="available-tag-options"
                            value={tagDraft}
                            onChange={(e) => setTagDraft(e.target.value)}
                            placeholder="e.g. short stories"
                            className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 py-1.5 pr-2.5 pl-8 text-sm text-zinc-200 placeholder-zinc-500 outline-none focus:border-amber-500 sm:min-h-9 sm:text-xs"
                          />
                        </div>
                        {availableFilters.tags.length > 0 && (
                          <datalist id="available-tag-options">
                            {availableFilters.tags.map((t) => (
                              <option key={t} value={t} />
                            ))}
                          </datalist>
                        )}
                      </div>
                    </div>

                    <button
                      type="button"
                      aria-pressed={Boolean(filters.openOnly)}
                      onClick={() => updateFilters({ openOnly: !filters.openOnly || undefined })}
                      className={`mt-3 flex min-h-10 w-full items-center justify-between rounded-lg border px-3 py-2 text-xs font-medium transition sm:min-h-9 ${
                        filters.openOnly
                          ? 'border-amber-500/50 bg-amber-500/15 text-amber-300'
                          : 'border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600'
                      }`}
                    >
                      <span>Open Access Only</span>
                      <span
                        aria-hidden="true"
                        className={`flex h-4 w-7 items-center rounded-full p-0.5 transition ${
                          filters.openOnly ? 'justify-end bg-amber-500' : 'justify-start bg-zinc-700'
                        }`}
                      >
                        <span className="h-3 w-3 rounded-full bg-zinc-950" />
                      </span>
                    </button>
                  </div>

                  <div className="safe-pb-4 flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-zinc-800/80 px-4 pt-3 sm:pb-4">
                    <div>
                      {canSaveShelf && !savingShelf && (
                        <button
                          type="button"
                          onClick={() => setSavingShelf(true)}
                          className="flex items-center gap-1 rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-300 transition hover:border-amber-500/40 hover:text-amber-300"
                        >
                          <BookmarkPlus className="h-3.5 w-3.5" />
                          <span>Save Shelf</span>
                        </button>
                      )}
                      {savingShelf && saveShelfForm}
                    </div>
                    <button
                      type="button"
                      onClick={() => setOpenMenu(null)}
                      className="min-h-10 rounded-lg bg-amber-500 px-4 py-1.5 text-xs font-semibold text-zinc-950 transition hover:bg-amber-400 sm:min-h-0 sm:px-3"
                    >
                      Done
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>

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
            <h3 className="mt-3 text-base font-medium text-zinc-100">No catalog downloaded yet</h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-zinc-400">
              Open <strong className="text-zinc-200">Settings → Catalog</strong> to check for and
              download the latest magazine catalog snapshot.
            </p>
            {onOpenCatalogSettings && (
              <button
                type="button"
                onClick={onOpenCatalogSettings}
                className="mt-4 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 transition hover:bg-amber-400"
              >
                Open Catalog Packs
              </button>
            )}
          </div>
        ) : seriesList.length === 0 && matchingIssues.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-800 bg-zinc-900/30 p-12 text-center">
            <BookMarked className="mx-auto h-10 w-10 text-zinc-600" />
            <h3 className="mt-3 text-base font-medium text-zinc-200">No matching results found</h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-zinc-400">
              Try clearing active filters or searching different keywords.
            </p>
            {(hasActiveFilters || searchQuery.trim()) && (
              <button
                type="button"
                onClick={handleResetAll}
                className="mt-4 rounded-lg border border-zinc-700 bg-zinc-800 px-4 py-2 text-xs font-medium text-zinc-100 transition hover:border-amber-500/50 hover:text-amber-300"
              >
                Reset Filters &amp; Search
              </button>
            )}
          </div>
        ) : (
          <div className="space-y-8">
            {seriesList.length > 0 && (
              <>
                <div
                  className={`grid grid-cols-2 gap-4 transition-opacity sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 ${
                    loading ? 'opacity-60' : 'opacity-100'
                  }`}
                >
                  {seriesList.map((s) => {
                    const isReported = reportedSeriesIds.has(s.id);
                    return (
                      <div
                        key={s.id}
                        className="group relative flex flex-col overflow-hidden rounded-xl border border-zinc-800/80 bg-[#171a21] transition hover:-translate-y-0.5 hover:border-amber-500/50 hover:shadow-lg hover:shadow-black/40"
                      >
                        <button
                          type="button"
                          onClick={() => onOpenSeries(s.id, s.name)}
                          className="flex flex-1 flex-col text-left"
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
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            setReportingSeries(s);
                          }}
                          title={isReported ? 'Catalog issue reported' : 'Report wrong catalog'}
                          aria-label={`Report wrong catalog for ${s.name}`}
                          className={`absolute top-2 right-2 flex h-7 w-7 items-center justify-center rounded-lg border backdrop-blur-sm transition focus-visible:opacity-100 ${
                            isReported
                              ? 'border-amber-500/60 bg-amber-500/25 text-amber-300 opacity-100'
                              : 'border-white/10 bg-black/60 text-zinc-300 opacity-75 hover:border-amber-500/50 hover:bg-black/80 hover:text-amber-300 sm:opacity-0 sm:group-hover:opacity-100'
                          }`}
                        >
                          <Flag className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    );
                  })}
                </div>

                {(hasMore || loadingMore) && (
                  <div ref={sentinelRef} className="flex flex-col items-center gap-3 pt-2">
                    <button
                      type="button"
                      onClick={loadMore}
                      disabled={loadingMore}
                      className="flex min-h-10 items-center gap-2 rounded-lg border border-zinc-700 bg-zinc-900 px-5 py-2 text-xs font-medium text-zinc-200 transition hover:border-amber-500/50 hover:text-amber-300 disabled:opacity-60"
                    >
                      {loadingMore && <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-400" />}
                      {loadingMore ? 'Loading more...' : 'Load More Series'}
                    </button>
                  </div>
                )}
              </>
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
                      <div className="flex min-w-0 flex-1 flex-col justify-between">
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
                type="button"
                onClick={() => onOpenSeries(f.id, f.name)}
                className="group flex flex-col justify-between rounded-xl border border-zinc-800/80 bg-[#171a21] p-4 text-left transition hover:border-amber-500/40 hover:bg-[#1c2029]"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="font-medium text-zinc-100 group-hover:text-amber-300">{f.name}</h3>
                    <span className="font-mono-code text-[11px] text-zinc-500">{f.yearsHint}</span>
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

      <ReportCatalogModal
        open={reportingSeries !== null}
        onClose={() => setReportingSeries(null)}
        series={reportingSeries}
        reportedFromPack={effectivePack || null}
        onReported={(report) => {
          setReportedSeriesIds((prev) => {
            const next = new Set(prev);
            next.add(report.seriesId);
            return next;
          });
        }}
      />
    </main>
  );
}
