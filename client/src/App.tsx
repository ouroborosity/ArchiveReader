import { useEffect, useRef, useState } from 'react';
import {
  api,
  type AppUpdateInfo,
  type CatalogStatus,
  type HomeSort,
  type SearchFilters,
  type UiPreferences,
} from './api';
import { AboutModal } from './components/AboutModal';
import { HomePage } from './components/HomePage';
import { ReaderPage } from './components/ReaderPage';
import { SeriesPage } from './components/SeriesPage';
import { SettingsModal, type SettingsTab } from './components/SettingsModal';
import { TopBar } from './components/TopBar';

type BeforeInstallPromptEvent = Event & {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>;
};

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

export function App() {
  const [route, setRoute] = useState<Route>(parseLocation);
  const [searchQuery, setSearchQuery] = useState('');
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTab>('cache');
  const [appVersion, setAppVersion] = useState<string | null>(null);
  const [prefsLoaded, setPrefsLoaded] = useState(false);
  const [homeSort, setHomeSort] = useState<HomeSort>('popular');
  const [homePack, setHomePack] = useState<string | undefined>(undefined);
  const [homeFilters, setHomeFilters] = useState<SearchFilters>({});
  const [showGaps, setShowGaps] = useState(true);
  const [catalogStatus, setCatalogStatus] = useState<CatalogStatus | null>(null);
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [refreshTrigger, setRefreshTrigger] = useState(0);
  const [installPrompt, setInstallPrompt] = useState<BeforeInstallPromptEvent | null>(null);
  const autoUpdateRanRef = useRef(false);

  const persistPreferences = (patch: Partial<UiPreferences>) => {
    void api.updateSettings({ preferences: patch }).catch(() => {});
  };

  useEffect(() => {
    void api
      .getSettings()
      .then((res) => {
        setAppVersion(res.appVersion ?? null);
        const prefs = res.preferences;
        if (prefs) {
          if (prefs.homeSort) setHomeSort(prefs.homeSort);
          if (prefs.homePack !== undefined) setHomePack(prefs.homePack ?? undefined);
          if (prefs.homeFilters) setHomeFilters(prefs.homeFilters);
          if (typeof prefs.showGaps === 'boolean') setShowGaps(prefs.showGaps);
        }
      })
      .catch(() => {})
      .finally(() => {
        setPrefsLoaded(true);
      });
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
        await api.applyCatalogUpdate();
        const fresh = await api.getCatalogStatus();
        setCatalogStatus(fresh);
        setRefreshTrigger((n) => n + 1);
      })(),
      (async () => {
        const update = await api.checkAppUpdate(false);
        setAppUpdate(update);
      })(),
    ]);
  }, []);

  useEffect(() => {
    const onBeforeInstallPrompt = (e: Event) => {
      e.preventDefault();
      setInstallPrompt(e as BeforeInstallPromptEvent);
    };
    const onAppInstalled = () => {
      setInstallPrompt(null);
    };
    window.addEventListener('beforeinstallprompt', onBeforeInstallPrompt);
    window.addEventListener('appinstalled', onAppInstalled);
    return () => {
      window.removeEventListener('beforeinstallprompt', onBeforeInstallPrompt);
      window.removeEventListener('appinstalled', onAppInstalled);
    };
  }, []);

  useEffect(() => {
    const onPopState = () => setRoute(parseLocation());
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  }, []);

  useEffect(() => {
    void api.getCatalogStatus().then(setCatalogStatus).catch(() => {});
  }, []);

  const navigate = (path: string) => {
    if (window.location.pathname + window.location.search !== path) {
      window.history.pushState({}, '', path);
    }
    setRoute(parseLocation());
    window.scrollTo(0, 0);
  };

  const openSeries = (id: string, nameHint?: string) => {
    const base = `/series/${encodeURIComponent(id)}`;
    navigate(nameHint ? `${base}?name=${encodeURIComponent(nameHint)}` : base);
  };

  const openReader = (identifier: string, magazineName?: string) => {
    const base = `/read/${encodeURIComponent(identifier)}`;
    navigate(magazineName ? `${base}?name=${encodeURIComponent(magazineName)}` : base);
  };

  const handleInstallApp = async () => {
    if (!installPrompt) return;
    await installPrompt.prompt();
    const choice = await installPrompt.userChoice;
    if (choice.outcome === 'accepted') {
      setInstallPrompt(null);
    }
  };

  if (route.name === 'read') {
    return (
      <ReaderPage
        identifier={route.identifier}
        magazineName={route.magazineName}
        onBack={(seriesId) => {
          if (seriesId) {
            openSeries(seriesId);
          } else if (window.history.length > 1) {
            window.history.back();
          } else {
            navigate('/');
          }
        }}
      />
    );
  }

  return (
    <div className="flex min-h-screen flex-col bg-[#0f1115] text-zinc-100">
      <TopBar
        searchQuery={searchQuery}
        onSearchChange={(q) => {
          setSearchQuery(q);
          if (route.name !== 'home') {
            navigate('/');
          }
        }}
        onNavigateHome={() => {
          setSearchQuery('');
          navigate('/');
        }}
        onOpenSettings={() => {
          setSettingsInitialTab('cache');
          setSettingsOpen(true);
        }}
        onOpenAbout={() => setAboutOpen(true)}
        appVersion={appVersion}
        appUpdate={appUpdate}
        onOpenAppUpdate={() => setAboutOpen(true)}
        onInstallApp={installPrompt ? () => void handleInstallApp() : undefined}
      />

      <div className="flex-1">
        {route.name === 'home' && (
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
            onOpenSeries={openSeries}
            onOpenReader={openReader}
          />
        )}

        {route.name === 'series' && (
          <SeriesPage
            seriesId={route.id}
            nameHint={route.nameHint}
            showGaps={showGaps}
            onShowGapsChange={(next) => {
              setShowGaps(next);
              persistPreferences({ showGaps: next });
            }}
            onBack={() => navigate('/')}
            onOpenReader={openReader}
          />
        )}
      </div>

      <footer className="safe-bottom safe-x mt-8 border-t border-zinc-800/70 bg-[#0c0e12] px-4 py-5 text-[11px] leading-relaxed text-zinc-500 sm:px-6">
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
              rel="noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Internet Archive
            </a>
            <a
              href="https://archive.org/about/terms.php"
              target="_blank"
              rel="noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              IA Terms &amp; Copyright
            </a>
            <a
              href="https://creativecommons.org/licenses/by-sa/4.0/"
              target="_blank"
              rel="noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Wikipedia (CC BY-SA 4.0)
            </a>
            <a
              href="https://creativecommons.org/publicdomain/zero/1.0/"
              target="_blank"
              rel="noreferrer"
              className="hover:text-zinc-300 hover:underline"
            >
              Wikidata (CC0)
            </a>
          </div>
        </div>
      </footer>

      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        initialTab={settingsInitialTab}
        onHistoryCleared={() => setRefreshTrigger((n) => n + 1)}
        catalogStatus={catalogStatus}
        onStatusChange={setCatalogStatus}
        onCatalogUpdated={() => setRefreshTrigger((n) => n + 1)}
      />

      <AboutModal
        open={aboutOpen}
        onClose={() => setAboutOpen(false)}
        appVersion={appVersion}
        appUpdate={appUpdate}
        onAppUpdateChange={setAppUpdate}
      />
    </div>
  );
}

export default App;
