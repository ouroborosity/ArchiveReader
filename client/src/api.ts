export type Cadence =
  | 'auto'
  | 'daily'
  | 'weekly'
  | 'biweekly'
  | 'monthly'
  | 'bimonthly'
  | 'quarterly'
  | 'annual'
  | 'sequential';
export type TimelineMode = 'auto' | 'calendar' | 'sequential';

export interface WikiFacts {
  publisher?: string[];
  country?: string[];
  inception?: string;
  dissolved?: string;
  frequency?: string;
  genre?: string[];
  issn?: string;
  precededBy?: string[];
  succeededBy?: string[];
  language?: string;
  source?: 'wikipedia' | 'wikidata' | 'archive' | 'synthesized';
}

export interface SearchFilters {
  pack?: string;
  decade?: string;
  minIssues?: number;
  category?: string;
  tag?: string;
  country?: string;
  language?: string;
  publisher?: string;
  openOnly?: boolean;
}

export interface AvailableFilters {
  categories: string[];
  tags: string[];
  countries: string[];
  languages: string[];
  publishers: string[];
}

export interface SmartShelf {
  id: string;
  name: string;
  query: string;
  sort: HomeSort;
  filters: SearchFilters;
  createdAt: number;
}

export interface Series {
  id: string;
  name: string;
  sort_name: string;
  ia_collection: string | null;
  description: string | null;
  cover_identifier: string | null;
  issue_count: number;
  first_year: number | null;
  last_year: number | null;
  cadence: Cadence;
  timeline_mode: TimelineMode;
  wiki_title: string | null;
  wiki_summary: string | null;
  wiki_url: string | null;
  wiki_thumbnail: string | null;
  wiki_wikidata_id: string | null;
  wiki_facts_json: string | null;
  wikiFacts?: WikiFacts | null;
  wiki_status: 'pending' | 'matched' | 'not_found' | 'unlinked';
  content_type?: string | null;
  categories?: string | null;
  tags?: string | null;
}

export interface Issue {
  identifier: string;
  series_id: string;
  title: string;
  raw_date: string | null;
  pub_year: number | null;
  pub_month: number | null;
  pub_month_end: number | null;
  pub_day: number | null;
  volume: number | null;
  issue_number: number | null;
  issue_number_end: number | null;
  is_special: number;
  special_label: string | null;
  downloads: number;
  access_restricted: number;
  tags?: string | null;
  description?: string | null;
}

export interface IssueSearchHit {
  identifier: string;
  seriesId: string;
  seriesName: string;
  packId: string;
  title: string;
  pubYear: number | null;
  pubMonth: number | null;
  volume: number | null;
  issueNumber: number | null;
  downloads: number;
  accessRestricted: number;
  tags: string | null;
  description: string | null;
}

export type CalendarSlot =
  | {
      status: 'available';
      slotIndex: number;
      month: number;
      monthEnd: number | null;
      label: string;
      primary: Issue;
      scans: Issue[];
    }
  | {
      status: 'covered';
      slotIndex: number;
      month: number;
      label: string;
      coveredByMonth: number;
    }
  | {
      status: 'missing';
      slotIndex: number;
      month: number;
      year: number;
      label: string;
    };

export interface StackedIssue {
  primary: Issue;
  scans: Issue[];
}

export type DailyDayCell =
  | { day: number; status: 'available'; primary: Issue; scans: Issue[] }
  | { day: number; status: 'missing' };

export interface DailyMonthGrid {
  month: number;
  label: string;
  daysInMonth: number;
  availableCount: number;
  days: DailyDayCell[];
}

export type TimelineYearSection =
  | {
      type: 'year';
      year: number;
      availableCount: number;
      expectedCount: number;
      slots: CalendarSlot[];
      dailyMonths?: DailyMonthGrid[];
      specials: Issue[];
      undatedInYear: StackedIssue[];
    }
  | {
      type: 'missing_year';
      year: number;
    };

export type SequentialSlot =
  | { type: 'available'; issueNumber: number; primary: Issue; scans: Issue[] }
  | { type: 'missing_issue'; issueNumber: number }
  | { type: 'missing_range'; from: number; to: number; count: number };

export interface SeriesTimeline {
  effectiveMode: 'calendar' | 'sequential';
  effectiveCadence: 'daily' | 'weekly' | 'biweekly' | 'monthly' | 'bimonthly' | 'quarterly' | 'annual' | 'sequential';
  totalIssues: number;
  visibleIssues: number;
  restrictedCount: number;
  years: TimelineYearSection[];
  sequentialSlots: SequentialSlot[];
  coverage: Array<{ year: number; available: number; expected: number; ratio: number }>;
  unmatched: Issue[];
}

export interface DiscoveredMagazine {
  id: string;
  name: string;
  issueCount: number;
  firstYear: number | null;
  lastYear: number | null;
  coverIdentifier: string | null;
  sampleTitles: string[];
  source: 'local' | 'archive';
}

export interface FeaturedMagazine {
  id: string;
  name: string;
  collectionId: string;
  tagline: string;
  yearsHint: string;
  imported: boolean;
  issueCount: number;
  coverIdentifier: string | null;
}

export interface InstalledPackInfo {
  id: string;
  label: string;
  description: string;
  defaultInstalled: boolean;
  categories: string[];
  version: string | null;
  builtAt: number | null;
  issueCount: number;
  seriesCount: number;
  dbSizeBytes: number;
}

export interface RemotePackManifestEntry {
  id: string;
  label: string;
  description: string;
  defaultInstalled: boolean;
  version: string;
  issueCount: number;
  seriesCount: number;
  uncompressedBytes: number;
  compressedBytes: number;
  sha256: string;
  fileName: string;
  url: string;
  categories: string[];
}

export interface CatalogPackEntry {
  id: string;
  label: string;
  description: string;
  defaultInstalled: boolean;
  categories: string[];
  installed: boolean;
  installedVersion: string | null;
  remoteVersion: string;
  updateAvailable: boolean;
  issueCount: number;
  seriesCount: number;
  uncompressedBytes: number;
  compressedBytes: number;
}

export interface PackUpdateStatus {
  id: string;
  installed: boolean;
  installedVersion: string | null;
  remoteVersion: string;
  updateAvailable: boolean;
}

export interface CatalogStatus {
  available: boolean;
  version: string | null;
  builtAt: number | null;
  lastFullSyncDate: string | null;
  issueCount: number;
  seriesCount: number;
  seriesCountOver5: number;
  dbSizeBytes: number;
  manifestUrl: string;
  installedPacks: InstalledPackInfo[];
}

export interface RemoteCatalogManifest {
  version: string;
  schemaVersion: number;
  builtAt: number;
  packs: RemotePackManifestEntry[];
}

export interface RecentReadingItem {
  identifier: string;
  current_page: number;
  total_pages: number;
  last_read_at: number;
  title: string;
  series_id: string;
  series_name: string;
  pub_year: number | null;
  pub_month: number | null;
}

export interface ReaderManifest {
  identifier: string;
  title: string;
  pageCount: number;
  pages: Array<{ index: number; width: number; height: number; label: string }>;
}

export interface CacheSettings {
  coversLimitMb: number;
  pagesLimitMb: number;
}

export interface CacheDirStats {
  fileCount: number;
  totalBytes: number;
}

export interface CacheStats {
  covers: CacheDirStats;
  pages: CacheDirStats;
  manifests: CacheDirStats;
  totalBytes: number;
}

export type HomeSort = 'popular' | 'issues' | 'name' | 'year';

export interface UiPreferences {
  homeSort?: HomeSort;
  homePack?: string;
  homeFilters?: SearchFilters;
  showGaps?: boolean;
}

export interface AppSettingsResponse {
  appVersion?: string;
  cache: CacheSettings;
  cacheStats: CacheStats;
  readingHistoryCount: number;
  preferences?: UiPreferences;
}

export interface AppUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  tagName: string;
  updateAvailable: boolean;
  platform: 'windows' | 'android' | 'other' | string;
  canSelfUpdate: boolean;
  downloadUrl: string;
  releaseUrl: string;
  checkedAt: number;
  cached?: boolean;
}

export function coverUrl(identifier: string): string {
  const base = `/api/img/${encodeURIComponent(identifier)}`;
  return identifier.includes('/') ? `${base}?v=2` : base;
}

export function archiveDetailsUrl(identifier: string): string {
  return `https://archive.org/details/${identifier.split('/').map(encodeURIComponent).join('/')}`;
}

export class ApiError extends Error {
  status: number;
  data: Record<string, unknown>;

  constructor(message: string, status: number, data: Record<string, unknown>) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.data = data;
  }
}

async function apiJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
  });
  const text = await res.text();
  let data: Record<string, unknown> = {};
  if (text) {
    try {
      const parsed = JSON.parse(text) as unknown;
      if (parsed && typeof parsed === 'object') {
        data = parsed as Record<string, unknown>;
      }
    } catch {
      if (res.ok) {
        throw new ApiError('Invalid JSON response from server', res.status, {});
      }
    }
  }
  if (!res.ok) {
    const message =
      typeof data.error === 'string' && data.error.trim()
        ? data.error
        : text.trim().slice(0, 140) || `HTTP ${res.status}`;
    throw new ApiError(message, res.status, data);
  }
  return data as T;
}

function buildFilterParams(base: Record<string, string>, filters?: SearchFilters): string {
  const qs = new URLSearchParams(base);
  if (filters?.pack) qs.set('pack', filters.pack);
  if (filters?.decade) qs.set('decade', filters.decade);
  if (filters?.minIssues && filters.minIssues > 1) qs.set('minIssues', String(filters.minIssues));
  if (filters?.category) qs.set('category', filters.category);
  if (filters?.tag) qs.set('tag', filters.tag);
  if (filters?.country) qs.set('country', filters.country);
  if (filters?.language) qs.set('language', filters.language);
  if (filters?.publisher) qs.set('publisher', filters.publisher);
  if (filters?.openOnly) qs.set('openOnly', '1');
  return qs.toString();
}

export const api = {
  getFeatured: () => apiJson<{ featured: FeaturedMagazine[] }>('/api/featured'),
  getFilters: (pack?: string) => {
    const qs = pack ? `?pack=${encodeURIComponent(pack)}` : '';
    return apiJson<AvailableFilters>(`/api/filters${qs}`);
  },
  getSmartShelves: () => apiJson<{ shelves: SmartShelf[] }>('/api/shelves'),
  saveSmartShelf: (body: { id?: string; name: string; query: string; sort: HomeSort; filters: SearchFilters }) =>
    apiJson<{ shelf: SmartShelf }>('/api/shelves', {
      method: 'POST',
      body: JSON.stringify(body),
    }),
  deleteSmartShelf: (id: string) =>
    apiJson<{ deleted: boolean }>(`/api/shelves/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),
  getSeriesList: (q = '', sort: 'popular' | 'name' | 'issues' | 'year' = 'popular', filters?: SearchFilters) =>
    apiJson<{ series: Series[]; issues: IssueSearchHit[] }>(
      `/api/series?${buildFilterParams({ q, sort }, filters)}`
    ),
  getSeriesDetail: (id: string, hideRestricted = false, nameHint?: string) => {
    const qs = new URLSearchParams({ hideRestricted: hideRestricted ? '1' : '0' });
    if (nameHint) qs.set('name', nameHint);
    return apiJson<{
      series: Series;
      timeline: SeriesTimeline;
      progressMap: Record<string, { currentPage: number; totalPages: number }>;
    }>(`/api/series/${encodeURIComponent(id)}?${qs.toString()}`);
  },
  discoverMagazines: (q: string, filters?: SearchFilters) =>
    apiJson<{ magazines: DiscoveredMagazine[]; totalIssuesMatched: number }>(
      `/api/discover?${buildFilterParams({ q }, filters)}`
    ),
  loadMagazine: (id: string, name?: string) =>
    apiJson<{ seriesId: string; importedCount: number }>(
      `/api/series/${encodeURIComponent(id)}/load`,
      { method: 'POST', body: JSON.stringify({ name }) }
    ),
  reorganizeCatalog: () =>
    apiJson<{ reorganizedIssues: number; seriesCount: number }>('/api/catalog/reorganize', {
      method: 'POST',
    }),
  compactDatabase: () =>
    apiJson<{ dbBytes: number; walBytes: number; totalBytes: number }>('/api/catalog/compact', {
      method: 'POST',
    }),
  getSeriesGuide: (id: string) =>
    apiJson<{ series: Series }>(`/api/series/${encodeURIComponent(id)}/guide`),
  updateSeriesSettings: (id: string, patch: { name?: string; cadence?: Cadence; timeline_mode?: TimelineMode }) =>
    apiJson<{ series: Series }>(`/api/series/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    }),
  searchWiki: (seriesId: string, q: string) =>
    apiJson<{ candidates: Array<{ title: string; snippet: string }> }>(
      `/api/series/${encodeURIComponent(seriesId)}/wiki/search?q=${encodeURIComponent(q)}`
    ),
  updateSeriesWiki: (seriesId: string, body: { action: 'assign' | 'unlink' | 'refresh'; title?: string }) =>
    apiJson<{ series: Series }>(`/api/series/${encodeURIComponent(seriesId)}/wiki`, {
      method: 'PUT',
      body: JSON.stringify(body),
    }),
  updateIssueOverride: (
    identifier: string,
    patch: {
      pub_year?: number | null;
      pub_month?: number | null;
      pub_month_end?: number | null;
      volume?: number | null;
      issue_number?: number | null;
      is_special?: boolean;
      special_label?: string | null;
    }
  ) =>
    apiJson<{ issue: Issue }>(`/api/issues/${encodeURIComponent(identifier)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    }),
  getRecentReading: (opts?: { limit?: number; all?: boolean }) => {
    const qs = opts?.all
      ? 'all=1'
      : `limit=${opts?.limit ?? 8}`;
    return apiJson<{ recent: RecentReadingItem[]; totalCount: number }>(
      `/api/reading/recent?${qs}`
    );
  },
  removeReadingHistoryItem: (identifier: string) =>
    apiJson<{ deleted: boolean; totalCount: number }>(
      `/api/reading/${encodeURIComponent(identifier)}`,
      { method: 'DELETE' }
    ),
  clearReadingHistory: () =>
    apiJson<{ deletedCount: number }>('/api/reading', { method: 'DELETE' }),
  getCatalogStatus: () => apiJson<CatalogStatus>('/api/catalog/status'),
  getCatalogPacks: (includeRemote = false) =>
    apiJson<{
      manifestUrl: string;
      installed: InstalledPackInfo[];
      remote: RemoteCatalogManifest | null;
      packs?: CatalogPackEntry[];
      remoteError?: string;
    }>(`/api/catalog/packs${includeRemote ? '?remote=1' : ''}`),
  installCatalogPack: (packId: string, manifestUrl?: string) =>
    apiJson<{ id: string; version: string; issueCount: number; seriesCount: number }>(
      `/api/catalog/packs/${encodeURIComponent(packId)}/install`,
      { method: 'POST', body: JSON.stringify({ manifestUrl }) }
    ),
  removeCatalogPack: (packId: string) =>
    apiJson<{ id: string; removed: boolean }>(
      `/api/catalog/packs/${encodeURIComponent(packId)}`,
      { method: 'DELETE' }
    ),
  saveCatalogSettings: (manifestUrl: string) =>
    apiJson<{ manifestUrl: string }>('/api/catalog/settings', {
      method: 'PUT',
      body: JSON.stringify({ manifestUrl }),
    }),
  checkCatalogUpdate: (manifestUrl?: string) =>
    apiJson<{
      manifestUrl: string;
      currentVersion: string | null;
      remote: RemoteCatalogManifest;
      updateAvailable: boolean;
      packs: PackUpdateStatus[];
    }>('/api/catalog/check', {
      method: 'POST',
      body: JSON.stringify({ manifestUrl }),
    }),
  applyCatalogUpdate: (manifestUrl?: string) =>
    apiJson<{
      version: string;
      issueCount: number;
      seriesCount: number;
      updatedPacks: Array<{ id: string; version: string; issueCount: number; seriesCount: number }>;
    }>('/api/catalog/update', {
      method: 'POST',
      body: JSON.stringify({ manifestUrl }),
    }),
  getAppUpdate: () => apiJson<AppUpdateInfo>('/api/app/update'),
  checkAppUpdate: (force = false) =>
    apiJson<AppUpdateInfo>('/api/app/update/check', {
      method: 'POST',
      body: JSON.stringify({ force }),
    }),
  installAppUpdate: () =>
    apiJson<{ restarting: boolean }>('/api/app/update/install', {
      method: 'POST',
    }),
  openExternalUrl: (url: string) =>
    apiJson<{ opened: boolean }>('/api/app/open-url', {
      method: 'POST',
      body: JSON.stringify({ url }),
    }),
  getReaderManifest: (identifier: string) =>
    apiJson<{
      manifest: ReaderManifest;
      issue: Issue | null;
      progress: { currentPage: number; totalPages: number; bookmarks: number[] };
    }>(`/api/reader/${encodeURIComponent(identifier)}/manifest`),
  saveReaderProgress: (
    identifier: string,
    body: { currentPage: number; totalPages: number; bookmarks?: number[] }
  ) =>
    apiJson<{ progress: { currentPage: number; totalPages: number; bookmarks: number[] } }>(
      `/api/reader/${encodeURIComponent(identifier)}/progress`,
      { method: 'PUT', body: JSON.stringify(body) }
    ),
  getSettings: () => apiJson<AppSettingsResponse>('/api/settings'),
  updateSettings: (body: { cache?: Partial<CacheSettings>; preferences?: Partial<UiPreferences> }) =>
    apiJson<AppSettingsResponse>('/api/settings', {
      method: 'PUT',
      body: JSON.stringify(body),
    }),
  clearCache: (target: 'covers' | 'pages' | 'manifests' | 'all' = 'all') =>
    apiJson<{ deletedFiles: number; freedBytes: number; cacheStats: CacheStats }>(
      '/api/settings/cache/clear',
      { method: 'POST', body: JSON.stringify({ target }) }
    ),
};
