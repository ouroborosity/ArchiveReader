/// <reference types="vite/client" />
import '@fontsource-variable/inter';
import '@fontsource/instrument-serif/400.css';
import '@fontsource/instrument-serif/400-italic.css';
import '@fontsource-variable/jetbrains-mono';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './index.css';
import { App } from './App';
import { api } from './api';
import { ErrorBoundary } from './components/ErrorBoundary';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </StrictMode>
);

const isLoopback =
  window.location.hostname === '127.0.0.1' ||
  window.location.hostname === 'localhost' ||
  window.location.hostname === '[::1]' ||
  window.location.hostname === '::1';

// One-time defensive cleanup: never leave any legacy Service Worker registered on loopback.
if ('serviceWorker' in navigator && isLoopback) {
  void navigator.serviceWorker
    .getRegistrations()
    .then((regs) => {
      for (const reg of regs) {
        void reg.unregister();
      }
    })
    .catch(() => {});
  if ('caches' in window) {
    void caches
      .keys()
      .then((keys) => {
        for (const key of keys) {
          if (key.startsWith('archivereader-')) {
            void caches.delete(key);
          }
        }
      })
      .catch(() => {});
  }
}

if (isLoopback) {
  document.addEventListener('click', (event) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      return;
    }
    const target = event.target;
    if (!(target instanceof Element)) return;
    const anchor = target.closest('a[target="_blank"]');
    if (!(anchor instanceof HTMLAnchorElement)) return;
    const href = anchor.href;
    if (!href) return;
    let parsed: URL;
    try {
      parsed = new URL(href);
    } catch {
      return;
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return;
    if (parsed.origin === window.location.origin) return;

    event.preventDefault();
    void api.openExternalUrl(parsed.toString()).catch(() => {
      window.open(parsed.toString(), '_blank', 'noopener,noreferrer');
    });
  });
}
