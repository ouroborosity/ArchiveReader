const SHELL_CACHE = 'ar-shell-v3';
const MEDIA_CACHE = 'ar-media-v3';
const MAX_MEDIA_ENTRIES = 250;
const IS_LOOPBACK =
  self.location.hostname === '127.0.0.1' ||
  self.location.hostname === 'localhost' ||
  self.location.hostname === '[::1]';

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

  // Media images: covers and reader pages -> cache-first (skip on loopback where Rust caches on disk)
  if (url.pathname.startsWith('/api/img/') || (url.pathname.startsWith('/api/reader/') && url.pathname.includes('/page/'))) {
    if (IS_LOOPBACK) {
      return;
    }
    event.respondWith(
      caches.open(MEDIA_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        if (cached) return cached;
        const response = await fetch(request);
        const cacheControl = response.headers.get('cache-control') || '';
        if (response.ok && !cacheControl.includes('max-age=300')) {
          await cache.put(request, response.clone());
          const keys = await cache.keys();
          if (keys.length > MAX_MEDIA_ENTRIES) {
            await Promise.all(
              keys.slice(0, keys.length - MAX_MEDIA_ENTRIES).map((k) => cache.delete(k))
            );
          }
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
