import { useEffect, useState } from 'react';
import {
  ArrowRight,
  BookMarked,
  Clock,
  Filter,
  Layers,
  Loader2,
  Search,
  Sparkles,
  X,
} from 'lucide-react';
import {
  api,
  type AvailableFilters,
  type FeaturedMagazine,
  type RecentReadingItem,
  type SearchFilters,
  type Series,
} from '../api';

interface HomePageProps {
  searchQuery: string;
  refreshTrigger: number;
  onOpenSeries: (seriesId: string, nameHint?: string) => void;
  onOpenReader: (identifier: string) => void;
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
  refreshTrigger,
  onOpenSeries,
  onOpenReader,
}: HomePageProps) {
  const [seriesList, setSeriesList] = useState<Series[]>([]);
  const [featured, setFeatured] = useState<FeaturedMagazine[]>([]);
  const [recent, setRecent] = useState<RecentReadingItem[]>([]);
  const [sort, setSort] = useState<'popular' | 'issues' | 'name' | 'year'>('popular');
  const [loading, setLoading] = useState(true);

  const [filters, setFilters] = useState<SearchFilters>({});
  const [availableFilters, setAvailableFilters] = useState<AvailableFilters>({
    topics: [],
    countries: [],
    languages: [],
    publishers: [],
  });

  const hasActiveFilters = Boolean(
    filters.decade ||
      (filters.minIssues && filters.minIssues > 1) ||
      filters.topic ||
      filters.country ||
      filters.language ||
      filters.publisher ||
      filters.openOnly
  );

  useEffect(() => {
    void api
      .getFilters()
      .then(setAvailableFilters)
      .catch(() => {});
  }, [refreshTrigger]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const timer = setTimeout(
      () => {
        Promise.all([
          api.getSeriesList(searchQuery.trim(), sort, filters),
          searchQuery.trim() ? Promise.resolve(null) : api.getFeatured(),
          searchQuery.trim() ? Promise.resolve(null) : api.getRecentReading(),
        ])
          .then(([sRes, fRes, rRes]) => {
            if (cancelled) return;
            setSeriesList(sRes.series);
            if (fRes) setFeatured(fRes.featured);
            if (rRes) setRecent(rRes.recent);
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
  }, [searchQuery, sort, filters, refreshTrigger]);

  const filterBar = (
    <div className="flex flex-wrap items-center gap-2 rounded-xl border border-zinc-800/80 bg-[#171a21]/70 px-3.5 py-2.5 text-xs">
      <span className="flex items-center gap-1.5 font-medium text-zinc-400">
        <Filter className="h-3.5 w-3.5 text-amber-400" />
        Filters:
      </span>

      <select
        value={filters.decade ?? ''}
        onChange={(e) => setFilters((f) => ({ ...f, decade: e.target.value || undefined }))}
        className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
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
          setFilters((f) => ({ ...f, minIssues: val > 1 ? val : undefined }));
        }}
        className="rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
      >
        <option value={1}>Any issue count</option>
        <option value={2}>2+ issues</option>
        <option value={10}>10+ issues</option>
        <option value={50}>50+ issues</option>
      </select>

      {availableFilters.topics.length > 0 && (
        <select
          value={filters.topic ?? ''}
          onChange={(e) => setFilters((f) => ({ ...f, topic: e.target.value || undefined }))}
          className="max-w-[180px] rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
        >
          <option value="">All Topics</option>
          {availableFilters.topics.map((t) => (
            <option key={t} value={t}>
              {t}
            </option>
          ))}
        </select>
      )}

      {availableFilters.countries.length > 0 && (
        <select
          value={filters.country ?? ''}
          onChange={(e) => setFilters((f) => ({ ...f, country: e.target.value || undefined }))}
          className="max-w-[160px] rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
        >
          <option value="">All Countries</option>
          {availableFilters.countries.map((c) => (
            <option key={c} value={c}>
              {c}
            </option>
          ))}
        </select>
      )}

      {availableFilters.languages.length > 0 && (
        <select
          value={filters.language ?? ''}
          onChange={(e) => setFilters((f) => ({ ...f, language: e.target.value || undefined }))}
          className="max-w-[150px] rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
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
          onChange={(e) => setFilters((f) => ({ ...f, publisher: e.target.value || undefined }))}
          className="max-w-[170px] rounded-md border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-zinc-200 outline-none focus:border-amber-500"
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
        onClick={() => setFilters((f) => ({ ...f, openOnly: !f.openOnly || undefined }))}
        className={`rounded-md border px-2.5 py-1 font-medium transition ${
          filters.openOnly
            ? 'border-amber-500/50 bg-amber-500/15 text-amber-300'
            : 'border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600'
        }`}
      >
        Open Access Only
      </button>

      {hasActiveFilters && (
        <button
          onClick={() => setFilters({})}
          className="ml-auto flex items-center gap-1 rounded-md px-2 py-1 text-amber-300 hover:bg-zinc-800"
        >
          <X className="h-3 w-3" />
          Clear
        </button>
      )}
    </div>
  );

  return (
    <main className="mx-auto max-w-7xl px-4 py-8 sm:px-6 space-y-10">
      {/* Continue Reading */}
      {!searchQuery.trim() && recent.length > 0 && !hasActiveFilters && (
        <section>
          <div className="mb-4 flex items-center gap-2 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
            <Clock className="h-3.5 w-3.5 text-amber-400" />
            Continue Reading
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            {recent.slice(0, 4).map((item) => {
              const pct =
                item.total_pages > 0
                  ? Math.min(100, Math.round(((item.current_page + 1) / item.total_pages) * 100))
                  : 0;
              return (
                <button
                  key={item.identifier}
                  onClick={() => onOpenReader(item.identifier)}
                  className="group flex items-center gap-3.5 rounded-xl border border-zinc-800/80 bg-[#171a21] p-3 text-left transition hover:border-amber-500/40 hover:bg-[#1c2029]"
                >
                  <img
                    src={`/api/img/${encodeURIComponent(item.identifier)}`}
                    alt={item.title}
                    className="h-20 w-14 shrink-0 rounded-md bg-zinc-900 object-cover ring-1 ring-zinc-800"
                    loading="lazy"
                  />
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
                ? `Magazines matching “${searchQuery.trim()}”`
                : 'Magazine Rack'}
            </h1>
            {!loading && (
              <span className="rounded-full bg-zinc-800/90 px-2.5 py-0.5 font-mono-code text-xs text-zinc-400">
                {seriesList.length}
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900/70 p-1 text-xs">
            {(['popular', 'issues', 'name', 'year'] as const).map((s) => (
              <button
                key={s}
                onClick={() => setSort(s)}
                className={`rounded-md px-2.5 py-1 font-medium transition ${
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

        {filterBar}

        {loading ? (
          <div className="flex items-center justify-center py-20 text-sm text-zinc-400">
            <Loader2 className="mr-2.5 h-5 w-5 animate-spin text-amber-400" />
            Searching catalog...
          </div>
        ) : seriesList.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-800 bg-zinc-900/30 p-12 text-center">
            <BookMarked className="mx-auto h-10 w-10 text-zinc-600" />
            <h3 className="mt-3 text-base font-medium text-zinc-200">
              No matching magazines found
            </h3>
            <p className="mx-auto mt-1 max-w-md text-xs text-zinc-400">
              Try clearing active filters or searching a different magazine title.
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
            {seriesList.map((s) => (
              <button
                key={s.id}
                onClick={() => onOpenSeries(s.id, s.name)}
                className="group flex flex-col overflow-hidden rounded-xl border border-zinc-800/80 bg-[#171a21] text-left transition hover:-translate-y-0.5 hover:border-amber-500/50 hover:shadow-lg hover:shadow-black/40"
              >
                <div className="relative aspect-[3/4] w-full overflow-hidden bg-zinc-900">
                  {s.cover_identifier ? (
                    <img
                      src={`/api/img/${encodeURIComponent(s.cover_identifier)}`}
                      alt={s.name}
                      className="h-full w-full object-cover transition duration-300 group-hover:scale-105"
                      loading="lazy"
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
      </section>

      {/* Featured Classics */}
      {!searchQuery.trim() && !hasActiveFilters && featured.length > 0 && (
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
    </main>
  );
}
