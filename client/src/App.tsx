import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { Loader2, X } from 'lucide-react';
import {
  api,
  type AppUpdateInfo,
  type CatalogStatus,
  type HomeSort,
  type ReaderPrefs,
  type SearchFilters,
  type UiPreferences,
} from './api';
import { HomePage } from './components/HomePage';
import { TopBar } from './components/TopBar';
import type { SettingsTab } from './components/SettingsModal';

const ReaderPage = lazy(() =>
  import('./components/ReaderPage').then((m) => ({ default: m.ReaderPage }))
);
const SeriesPage = lazy(() =>
  import('./components/SeriesPage').then((m) => ({ default: m.SeriesPage }))
);
const SettingsModal = lazy(() =>
  import('./components/SettingsModal').then((m) => ({ default: m.SettingsModal }))
);
const AboutModal = lazy(() =>
  import('./components/AboutModal').then((m) => ({ default: m.AboutModal }))
);

type Route =
  | { name: 'home' }
  | { name: 'series'; id: string; nameHint?: string }
  | { name: 'read'; identifier: string; magazineName?: string };

function safeDecodeURIComponent(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function parseLocation(): Route {
  const path = window.location.pathname;
  if (path.startsWith('/series/')) {
    const params = new URLSearchParams(window.location.search);
    return {
      name: 'series',
      id: safeDecodeURIComponent(path.slice('/series/'.length)),
      nameHint: params.get('name') ?? undefined,
    };
  }
  if (path.startsWith('/read/')) {
    const params = new URLSearchParams(window.location.search);
    return {
      name: 'read',
      identifier: safeDecodeURIComponent(path.slice('/read/'.length)),
      magazineName: params.get('name') ?? undefined,
    };
  }
  return { name: 'home' };
}

function RouteFallback() {
  return (
    <div className="flex min-h-[50vh] items-center justify-center text-zinc-400">
      <Loader2 className="h-6 w-6 animate-spin text-amber-400" />
    </div>
  );
}

export function App() {
  const [route, setRoute] = useState<Route>(parseLocation);
  const [searchQuery, setSearchQuery] = useState('');
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTab>('cache');
  const [appVersion, setAppVersion] = useState<string | null>(null);
  const [prefsLoaded, setPrefsLoaded] = useState(false);
  const [homeSort, setHomeSort] = useState<HomeSort>('popular');
  const [homePack, setHomePack] = useState<string | null | undefined>(undefined);
  const [homeFilters, setHomeFilters] = useState<SearchFilters>({});
  const [showGaps, setShowGaps] = useState(true);
  const [readerPrefs, setReaderPrefs] = useState<ReaderPrefs>({});
  const [catalogStatus, setCatalogStatus] = useState<CatalogStatus | null>(null);
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [refreshTrigger, setRefreshTrigger] = useState(0);
  const [updateBanner, setUpdateBanner] = useState<string | null>(null);

  const autoUpdateRanRef = useRef(false);
  const homeScrollRef = useRef(0);
  const pendingPrefsRef = useRef<Partial<UiPreferences>>({});
  const prefsTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inAppHistoryRef = useRef<string[]>([window.location.pathname]);

  // Coalesce rapid preference patches into a single PUT /api/settings call.
  const persistPreferences = useCallback((patch: Partial<UiPreferences>) => {
    pendingPrefsRef.current = {
      ...pendingPrefsRef.current,
      ...patch,
      readerPrefs: patch.readerPrefs
        ? { ...pendingPrefsRef.current.readerPrefs, ...patch.readerPrefs }
        : pendingPrefsRef.current.readerPrefs,
    };
    if (prefsTimerRef.current) clearTimeout(prefsTimerRef.current);
    prefsTimerRef.current = setTimeout(() => {
      const payload = pendingPrefsRef.current;
      pendingPrefsRef.current = {};
      prefsTimerRef.current = null;
      if (Object.keys(payload).length === 0) return;
      void api.updateSettings({ preferences: payload }).catch(() => {});
    }, 150);
  }, []);

  useEffect(() => {
    return () => {
      if (prefsTimerRef.current) clearTimeout(prefsTimerRef.current);
    };
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void api
      .getSettings(controller.signal)
      .then((res) => {
        setAppVersion(res.appVersion ?? null);
        const prefs = res.preferences;
        if (prefs) {
          if (prefs.homeSort) setHomeSort(prefs.homeSort);
          if (prefs.homePack !== undefined) setHomePack(prefs.homePack);
          if (prefs.homeFilters) setHomeFilters(prefs.homeFilters);
          if (typeof prefs.showGaps === 'boolean') setShowGaps(prefs.showGaps);
          if (prefs.readerPrefs) setReaderPrefs(prefs.readerPrefs);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!controller.signal.aborted) setPrefsLoaded(true);
      });
    return () => controller.abort();
  }, []);

  useEffect(() => {
    if (autoUpdateRanRef.current) return;
    autoUpdateRanRef.current = true;

    const conn = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection;
    if (conn?.saveData) return;

    void Promise.allSettled([
      (async () => {
        const check = await api.checkCatalogUpdate();
        if (!check.updateAvailable) return;
        const applied = await api.applyCatalogUpdate();
        const fresh = await api.getCatalogStatus();
        setCatalogStatus(fresh);
        if (applied.updatedPacks.length > 0) {
          setUpdateBanner(
            `Updated ${applied.updatedPacks.length} catalog ${applied.updatedPacks.length === 1 ? 'pack' : 'packs'}.`
          );
        }
        setRefreshTrigger((n) => n + 1);
      })(),
      (async () => {
        const update = await api.checkAppUpdate(false);
        setAppUpdate(update);
      })(),
      (async () => {
        await api.flushCatalogReports();
      })(),
    ]);
  }, []);

  useEffect(() => {
    const onPopState = () => {
      const next = parseLocation();
      setRoute(next);
      if (next.name === 'home') {
        requestAnimationFrame(() => window.scrollTo(0, homeScrollRef.current));
      }
    };
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void api
      .getCatalogStatus(controller.signal)
      .then(setCatalogStatus)
      .catch(() => {});
    return () => controller.abort();
  }, []);

  // Update document title dynamically per route.
  useEffect(() => {
    if (route.name === 'home') {
      document.title = 'ArchiveReader — Magazine Rack';
    } else if (route.name === 'series') {
      document.title = route.nameHint
        ? `${route.nameHint} — ArchiveReader`
        : 'Series — ArchiveReader';
    } else if (route.name === 'read') {
      document.title = route.magazineName
        ? `${route.magazineName} — ArchiveReader`
        : 'Reader — ArchiveReader';
    }
  }, [route]);

  const navigate = useCallback((path: string, replace = false) => {
    if (window.location.pathname === '/' && path !== '/') {
      homeScrollRef.current = window.scrollY;
    }
    if (window.location.pathname + window.location.search !== path) {
      if (replace) {
        window.history.replaceState({}, '', path);
        inAppHistoryRef.current[inAppHistoryRef.current.length - 1] = path;
      } else {
        window.history.pushState({}, '', path);
        inAppHistoryRef.current.push(path);
      }
    }
    const next = parseLocation();
    setRoute(next);
    if (next.name === 'home') {
      requestAnimationFrame(() => window.scrollTo(0, homeScrollRef.current));
    } else {
      window.scrollTo(0, 0);
    }
  }, []);

  const openSeries = useCallback(
    (id: string, nameHint?: string) => {
      const base = `/series/${encodeURIComponent(id)}`;
      navigate(nameHint ? `${base}?name=${encodeURIComponent(nameHint)}` : base);
    },
    [navigate]
  );

  const openReader = useCallback(
    (identifier: string, magazineName?: string) => {
      const base = `/read/${encodeURIComponent(identifier)}`;
      navigate(magazineName ? `${base}?name=${encodeURIComponent(magazineName)}` : base);
    },
    [navigate]
  );

  const openSettings = useCallback((tab: SettingsTab = 'cache') => {
    setSettingsInitialTab(tab);
    setSettingsOpen(true);
  }, []);

  const closeSettings = useCallback(() => setSettingsOpen(false), []);
  const closeAbout = useCallback(() => setAboutOpen(false), []);

  const handleReaderBack = useCallback(
    (seriesId?: string) => {
      const hist = inAppHistoryRef.current;
      const prevPath = hist.length >= 2 ? hist[hist.length - 2] : undefined;
      if (prevPath && (prevPath.startsWith('/series/') || prevPath === '/')) {
        hist.pop();
        window.history.back();
        return;
      }
      if (seriesId) {
        navigate(`/series/${encodeURIComponent(seriesId)}`, true);
      } else {
        navigate('/', true);
      }
    },
    [navigate]
  );

  if (route.name === 'read') {
    return (
      <Suspense fallback={<RouteFallback />}>
        <ReaderPage
          identifier={route.identifier}
          magazineName={route.magazineName}
          initialPrefs={readerPrefs}
          onPrefsChange={(patch) => {
            setReaderPrefs((prev) => ({ ...prev, ...patch }));
            persistPreferences({ readerPrefs: patch });
          }}
          onBack={handleReaderBack}
        />
      </Suspense>
    );
  }

  return (
    <div className="flex min-h-screen flex-col bg-[#0f1115] text-zinc-100">
      <TopBar
        searchQuery={searchQuery}
        onSearchChange={(q) => {
          setSearchQuery(q);
          if (route.name !== 'home' && q.trim().length > 0) {
            navigate('/');
          }
        }}
        onNavigateHome={() => {
          setSearchQuery('');
          homeScrollRef.current = 0;
          navigate('/');
        }}
        onOpenSettings={() => openSettings('cache')}
        onOpenAbout={() => setAboutOpen(true)}
        appVersion={appVersion}
        appUpdate={appUpdate}
        onOpenAppUpdate={() => setAboutOpen(true)}
        hideSearchOnMobile={route.name === 'series'}
        onMobileBack={route.name === 'series' ? () => navigate('/') : undefined}
        mobileTitle={route.name === 'series' ? route.nameHint : undefined}
      />

      {updateBanner && (
        <div className="mx-auto mt-3 flex w-full max-w-7xl items-center justify-between gap-2 px-4 sm:px-6">
          <div className="flex flex-1 items-center justify-between gap-3 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3.5 py-2 text-xs text-amber-200">
            <span>{updateBanner}</span>
            <button
              type="button"
              onClick={() => setUpdateBanner(null)}
              aria-label="Dismiss catalog update notice"
              className="rounded p-1 hover:bg-amber-500/20"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      <main id="main-content" className="flex-1">
        {/* Keep HomePage mounted (hidden) when viewing a series so state & scroll survive Back. */}
        <div className={route.name === 'home' ? '' : 'hidden'}>
          <HomePage
            searchQuery={searchQuery}
            onSearchQueryChange={setSearchQuery}
            refreshTrigger={refreshTrigger}
            catalogStatus={catalogStatus}
            prefsLoaded={prefsLoaded}
            sort={homeSort}
            onSortChange={(next) => {
              setHomeSort(next);
              persistPreferences({ homeSort: next });
            }}
            activePack={homePack}
            onActivePackChange={(next) => {
              setHomePack(next);
              persistPreferences({ homePack: next });
            }}
            filters={homeFilters}
            onFiltersChange={(next) => {
              setHomeFilters(next);
              persistPreferences({ homeFilters: next });
            }}
            onOpenCatalogSettings={() => openSettings('catalog')}
            onOpenSeries={openSeries}
            onOpenReader={openReader}
          />
        </div>

        {route.name === 'series' && (
          <Suspense fallback={<RouteFallback />}>
            <SeriesPage
              seriesId={route.id}
              nameHint={route.nameHint}
              reportedFromPack={homePack ?? null}
              showGaps={showGaps}
              onShowGapsChange={(next) => {
                setShowGaps(next);
                persistPreferences({ showGaps: next });
              }}
              onBack={() => navigate('/')}
              onOpenReader={openReader}
            />
          </Suspense>
        )}
      </main>

      <footer className="safe-pb-5 safe-px-4 sm:safe-px-6 mt-8 border-t border-zinc-800/70 bg-[#0c0e12] pt-5 text-[11px] leading-relaxed text-zinc-500">
        <div className="mx-auto flex max-w-7xl flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
          <p className="max-w-3xl">
            ArchiveReader is an independent, unofficial client not affiliated with or endorsed by the
            Internet Archive or any magazine publisher. No magazine scans are hosted here; all covers
            and pages stream directly from Internet Archive. Users are responsible for respecting
            copyright laws in their jurisdiction.
          </p>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 whitespace-nowrap">
            <a
              href="https://archive.org/"
              target="_blank"
              rel="noopener noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Internet Archive
            </a>
            <a
              href="https://archive.org/about/terms.php"
              target="_blank"
              rel="noopener noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              IA Terms &amp; Copyright
            </a>
            <a
              href="https://creativecommons.org/licenses/by-sa/4.0/"
              target="_blank"
              rel="noopener noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Wikipedia (CC BY-SA 4.0)
            </a>
            <a
              href="https://creativecommons.org/publicdomain/zero/1.0/"
              target="_blank"
              rel="noopener noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Wikidata (CC0)
            </a>
          </div>
        </div>
      </footer>

      {settingsOpen && (
        <Suspense fallback={null}>
          <SettingsModal
            open={settingsOpen}
            onClose={closeSettings}
            initialTab={settingsInitialTab}
            onHistoryCleared={() => setRefreshTrigger((n) => n + 1)}
            catalogStatus={catalogStatus}
            onStatusChange={setCatalogStatus}
            onCatalogUpdated={() => setRefreshTrigger((n) => n + 1)}
          />
        </Suspense>
      )}

      {aboutOpen && (
        <Suspense fallback={null}>
          <AboutModal
            open={aboutOpen}
            onClose={closeAbout}
            appVersion={appVersion}
            appUpdate={appUpdate}
            onAppUpdateChange={setAppUpdate}
          />
        </Suspense>
      )}
    </div>
  );
}

export default App;
