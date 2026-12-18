const SHELL_CACHE = 'ar-shell-v2';
const MEDIA_CACHE = 'ar-media-v2';

const PRECACHE_URLS = [
  '/',
  '/manifest.webmanifest',
  '/icons/icon-192.png',
  '/icons/icon-512.png',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(SHELL_CACHE)
      .then((cache) => cache.addAll(PRECACHE_URLS))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  const validCaches = new Set([SHELL_CACHE, MEDIA_CACHE]);
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((k) => !validCaches.has(k)).map((k) => caches.delete(k)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;

  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  // Media images: covers and reader pages -> cache-first
  if (url.pathname.startsWith('/api/img/') || (url.pathname.startsWith('/api/reader/') && url.pathname.includes('/page/'))) {
    event.respondWith(
      caches.open(MEDIA_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        if (cached) return cached;
        const response = await fetch(request);
        const cacheControl = response.headers.get('cache-control') || '';
        if (response.ok && !cacheControl.includes('max-age=300')) {
          cache.put(request, response.clone());
        }
        return response;
      })
    );
    return;
  }

  // All other API requests -> network-only
  if (url.pathname.startsWith('/api/')) {
    return;
  }

  // Navigation requests -> network-first, falling back to cached '/'
  if (request.mode === 'navigate') {
    event.respondWith(
      fetch(request).catch(async () => {
        const cached = await caches.match('/');
        return cached || Response.error();
      })
    );
    return;
  }

  // Hashed Vite assets -> cache-first
  if (url.pathname.startsWith('/assets/')) {
    event.respondWith(
      caches.open(SHELL_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        if (cached) return cached;
        const response = await fetch(request);
        const cacheControl = response.headers.get('cache-control') || '';
        if (response.ok && !cacheControl.includes('max-age=300')) {
          cache.put(request, response.clone());
        }
        return response;
      })
    );
  }
});
