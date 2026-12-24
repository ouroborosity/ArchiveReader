# Changelog

All notable changes to **ArchiveReader** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.0] - 2026-12-24

### Highlights & Migration Notes
- **Catalog Schema v3:** ArchiveReader 2.0.0 requires **Schema v3** catalog packs with normalized, indexed `series_categories` and `series_tags` join tables.
  - Older Schema v2 `catalog-*.db` packs are safely skipped/hidden on startup without crashing. Update or reinstall packs from **Settings → Catalog** after upgrading.
  - Your existing `data/user.db` (reading progress, bookmarks, smart shelves, overrides, and settings) is **100% preserved**.
  - For catalog builders, existing v2 `catalog-staging.db` databases remain usable without re-scraping Internet Archive. Run one incremental update with `reorganize: true` to pick up the parser and folding fixes when exporting v3 packs.

### Added
- **Reader upgrades (`client/src/components/reader/`):**
  - Desktop mouse wheel zoom and click-and-drag pan on zoomed pages.
  - Virtualized **Vertical Scroll** reading mode using `@tanstack/react-virtual`.
  - Virtualized, auto-scrolling thumbnail filmstrip.
  - **RTL (right-to-left)** reading direction toggle with persisted `readerPrefs`.
  - Full **Bookmarks** drawer on both desktop and mobile (removed the previous 5-item cap).
  - Click-to-jump page number input in the reader toolbar.
  - Keyboard shortcut help overlay (`?`).
- **Browsing & search UX:**
  - Infinite scroll on Home (`60` series/page via `IntersectionObserver` + accessible **Load More Series** button) with accurate `Showing X of Y` counts.
  - Preserved Home state, filters, and scroll position when navigating back from a series or reader.
  - Global `/` and `Ctrl+K` shortcuts to focus search.
  - **Resume / Start Reading** CTA and quick in-series issue filter on `SeriesPage`.
  - Shared accessible `<Modal>` component with focus trapping, Escape/backdrop handling, and focus restoration.
- **Observability & testing:**
  - Rotating `tracing` diagnostic logs on desktop at `data/logs/archivereader.log`.
  - Frontend test suite (`vitest`, `@testing-library/react`, `jsdom`) and ESLint 9 config (`typescript-eslint`, `eslint-plugin-react-hooks`, `eslint-plugin-jsx-a11y`).
  - Expanded Rust workspace unit tests (80 tests across `archive-core`, `archive-builder`, and `archive-reader`).
- **Catalog Builder CLI (`archive-builder`):**
  - Structured `clap` subcommands (`status`, `sync`, `unpack`, `backfill`, `reorganize`, `reclassify`, `classify-audit`, `merge-report`, `compact`, `export`) and global `--db <PATH>`.
  - `--no-compact` flag on `sync` to avoid redundant compaction before `export`.
  - Cross-config validation tests ensuring `subpacks.toml` matches `packs.toml` with no duplicate category keywords.

### Changed
- **Schema v3 database & backend architecture:**
  - Extracted shared Schema v3 DDL and CSV term splitting into `crates/core/src/schema.rs`.
  - Switched `CatalogReader` to `RwLock<Option<BTreeMap<String, Arc<PackEntry>>>>` with per-pack `Mutex<Connection>` for concurrent pack reads.
  - Replaced substring category/tag filtering with indexed `EXISTS` queries against `series_categories` and `series_tags`.
  - Modularized `src-tauri/src/api.rs` into domain modules under `src-tauri/src/api/{mod,middleware,catalog,series,reader,settings,static_files}.rs`.
  - Switched `user_issue_overrides` patches to `DoubleOption` so explicit `null` clears fields, and fixed Wiki unlink to clear catalog-sourced metadata fields.
- **Frontend foundations & performance:**
  - Self-hosted `@fontsource` fonts (`Inter`, `Instrument Serif`, `JetBrains Mono`) bundled directly into the app—removed external Google Fonts requests.
  - Replaced unlayered `.safe-*` classes with composable Tailwind v4 `@utility safe-pt-*` / `safe-pb-*` / `safe-px-*` utilities.
  - Replaced `CoverImage` observer/URL handling with a single shared `IntersectionObserver` and a bounded 200-entry ref-counted LRU Blob URL cache.
  - Removed legacy service worker (`sw.js`) and `manifest.webmanifest`, adding one-time stale SW/cache cleanup on loopback origins.
  - Debounced Tag filter input (`250ms`) and propagated `AbortSignal` across API requests.
- **Settings & pack management:**
  - Accessible ARIA `tablist`/`tab`/`tabpanel` navigation in `SettingsModal`.
  - Added inline confirmation before removing an installed catalog pack.
  - Switched cache limit inputs to string state with an unsaved-changes indicator and eliminated duplicate manifest fetches.
- **Builder performance & quality:**
  - Precompiled `CompiledPacksConfig` rules once before bulk series classification.
  - Streamed `collect_classification_inputs`, chunked `reorganize_catalog` (5k issues/tx), added `idx_issues_downloads`, and persisted auto-merges into `series_aliases`.
  - Single-pass streaming SHA-256 while gzipping exports, gzip level 6 default, parallel subpack compression via `std::thread::scope`, and non-clobbering single-pack `catalog-manifest.json` updates.
  - Extended `scripts/bump-version.mjs --check` to verify all 7 manifests and lockfiles (including `Cargo.lock`, `package-lock.json`, and `client/package-lock.json`).

### Fixed
- **Parser & metadata fixes:**
  - Guarded month extraction against bare words in titles (e.g. `"Next Gen"`, `"Mars Attacks"`, `"March of Science"`, `"Years Ago"`) while preserving numeric day prefixes (e.g. `[11 Noviembre`).
  - Extended year parsing beyond 2029 (`20\d{2}`, bounded `1850..=current_year + 2`).
  - Removed dead `"marzo_it"` entry from `MONTH_MAP` and converted 16 non-lookaround `MARKER_PATTERNS` to `regex::Regex`.
  - Fixed UTF-8 byte-vs-char truncation check in `clean_and_truncate_description`.
  - Fixed 4-issue straggler dead zone (`1..=4` when target `>= 5`) and aligned `subpacks.toml` advertised categories (`scientific`, `lifestyle`).
  - Removed duplicate `"Hollywood"` keyword in `packs.toml`.
- **Reader & UI fixes:**
  - Fixed `ReaderPage` back-history loop, scrubber lock-up, 2→1 finger pinch transition, zero-page guard, and no-op initial progress save.
  - Fixed `HomePage` active pack single-source-of-truth state and `SeriesPage` stale state across series navigation.
  - Fixed `timeline.rs` year clamping (`1700..=2100`), `MAX_YEAR_SPAN`, and invalid daily date routing.
  - Fixed `safe_id` disk cache filename sanitization (length cap, SHA-256 suffix, Windows reserved names) and IIIF v2+v3 `service_id` extraction.
  - Fixed `scripts/explore-ia.mjs` retrying non-429 4xx HTTP responses.
- **Database integrity:**
  - Wrapped `archive-builder` pack unpacking (`apply_unpacked_pack`) in a single atomic SQLite transaction; permanently dark/404/410 items are recorded with `subfile_count = -1`.
  - Strengthened monthly scrape prune guard to require `seen_root_ids.len() >= existing_roots / 2` when `existing_roots >= 1000`.
  - Hardened `rate_limit.rs` backoff math (`saturating_mul`, bounded `checked_shl`, HTTP-date `Retry-After`, ±25% jitter).

### Security
- **Windows self-updater:** Verifies `SHA256SUMS.txt` checksums before applying updates, enforces a 256 MB uncompressed zip limit, rejects symlinks, and retries locked `ArchiveReader.exe` / `WebView2Loader.dll` replacements.
- **Loopback API & CSP:** Added loopback `Host` + `Origin`/`Sec-Fetch-Site` guard on mutating routes (`X-ArchiveReader-Client: 1`), `nosniff`/`no-referrer` headers, strict CSP in `src-tauri/tauri.conf.json`, and `http(s)`-only `manifestUrl` by default (local manifests require `ARCHIVEREADER_ALLOW_LOCAL_MANIFEST=1`).

### CI/CD & Developer Tooling
- **CI (`.github/workflows/ci.yml`):** Added `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, client `lint` and `test`, and a parallel `ubuntu-latest` job for `archive-core` and `archive-builder`.
- **Releases (`.github/workflows/release.yml`):** Added `main` branch guard on `workflow_dispatch`, fail-fast Android signing (passphrases via `env:`), build-before-tag publishing, and `SHA256SUMS.txt` generation/upload.
- **Catalog Sync (`.github/workflows/update-catalog.yml`):** Added retry/fail-fast handling on transient `gh release download` errors, `--no-compact` during sync, and automatic pruning of obsolete `catalog-*.db.gz` assets on `catalog-latest`.
- **Hygiene:** Added `.gitattributes` for LF normalization, updated `.gitignore` (`scratch/`, `*.p12`, `*.pem`, `*.key`), added builder/lint/test npm scripts in root `package.json`, and updated `GEMINI.md` and `README.md`.

---

## [1.2.0] - Previous Release
- Last release on Catalog Schema v2. See commit `541c904` and tag `v1.2.0`.
