import { useEffect, useState } from 'react';
import { api, type CatalogStatus } from './api';
import { CatalogUpdateModal } from './components/CatalogUpdateModal';
import { HomePage } from './components/HomePage';
import { ReaderPage } from './components/ReaderPage';
import { SeriesPage } from './components/SeriesPage';
import { TopBar } from './components/TopBar';

type Route =
  | { name: 'home' }
  | { name: 'series'; id: string; nameHint?: string }
  | { name: 'read'; identifier: string };

function parseLocation(): Route {
  const path = window.location.pathname;
  if (path.startsWith('/series/')) {
    const params = new URLSearchParams(window.location.search);
    return {
      name: 'series',
      id: decodeURIComponent(path.slice('/series/'.length)),
      nameHint: params.get('name') ?? undefined,
    };
  }
  if (path.startsWith('/read/')) {
    return { name: 'read', identifier: decodeURIComponent(path.slice('/read/'.length)) };
  }
  return { name: 'home' };
}

export function App() {
  const [route, setRoute] = useState<Route>(parseLocation);
  const [searchQuery, setSearchQuery] = useState('');
  const [catalogOpen, setCatalogOpen] = useState(false);
  const [catalogStatus, setCatalogStatus] = useState<CatalogStatus | null>(null);
  const [refreshTrigger, setRefreshTrigger] = useState(0);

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

  if (route.name === 'read') {
    return (
      <ReaderPage
        identifier={route.identifier}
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
    <div className="min-h-screen bg-[#0f1115] text-zinc-100">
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
        onOpenCatalog={() => setCatalogOpen(true)}
        catalogStatus={catalogStatus}
      />

      {route.name === 'home' && (
        <HomePage
          searchQuery={searchQuery}
          refreshTrigger={refreshTrigger}
          onOpenSeries={openSeries}
          onOpenReader={(identifier) => navigate(`/read/${encodeURIComponent(identifier)}`)}
        />
      )}

      {route.name === 'series' && (
        <SeriesPage
          seriesId={route.id}
          nameHint={route.nameHint}
          onBack={() => navigate('/')}
          onOpenReader={(identifier) => navigate(`/read/${encodeURIComponent(identifier)}`)}
        />
      )}

      <CatalogUpdateModal
        open={catalogOpen}
        onClose={() => setCatalogOpen(false)}
        status={catalogStatus}
        onStatusChange={setCatalogStatus}
        onCatalogUpdated={() => setRefreshTrigger((n) => n + 1)}
      />
    </div>
  );
}

export default App;
