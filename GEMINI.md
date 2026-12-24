ArchiveReader — Project Context & Guardrails


Architecture Overview

ArchiveReader is a cross-platform (portable Windows x64 + Android arm64) Internet Archive magazine rack and reader built with Tauri v2, an embedded Rust / Axum local API server, SQLite (rusqlite), and a React 19 + TypeScript + Vite + Tailwind CSS v4 frontend.

Workspace Layout

• crates/core/ (archive-core): Shared domain types (types.rs), Schema v3 DDL & helpers (schema.rs), portable path resolution (paths.rs), ISO/MARC language normalization (language.rs), and retry/semaphore primitives (rate_limit.rs).
• crates/builder/ (archive-builder): clap CLI catalog scraper (scrape.rs), metadata/date/volume parser (parser.rs), magazine_packs sub-book unpacker (unpack.rs), precompiled classifier (classify.rs), SQLite catalog builder (catalog_db.rs), and streaming v3 .db.gz + manifest exporter (export.rs).
• src-tauri/ (archive-reader): Tauri v2 desktop/mobile entrypoints (lib.rs), modular embedded Axum HTTP router (api/{mod,middleware,catalog,series,reader,settings,static_files}.rs), read-only Schema v3 catalog reader (catalog_reader.rs), atomic catalog snapshot updater (catalog_updater.rs), read-write user.db store (user_db.rs), chronological/sequential shelf builder (timeline.rs), and disk/IIIF/Wikipedia/updater services (services/).
• client/: React 19 SPA compiled to client/dist/ and embedded into the Rust binary via rust-embed.
• scripts/bump-version.mjs: Synchronizes SemVer across Cargo.toml, Cargo.lock, src-tauri/tauri.conf.json, package.json, package-lock.json, client/package.json, and client/package-lock.json.

Core Architectural Invariants


1. Cross-Platform Parity (Windows Portable & Android)

• Loopback WebView Architecture: Both desktop (#[cfg(not(mobile))]) and Android (#[cfg(mobile)]) serve the frontend from an embedded Axum server bound to 127.0.0.1 via rust-embed.
	• Never register or enable Service Worker caching on loopback origins (127.0.0.1, localhost, [::1]).
	• Keep external links (target="_blank") compatible with Android WebView navigation.
• 100% Portable Desktop Storage: Desktop builds must keep all runtime data (catalog.db, user.db, cache/, webview/) inside <exe_dir>/data (or <workspace_root>/data during cargo run). Never hardcode OS user profile or %APPDATA% paths on desktop; Android uses app.path().app_data_dir()/data.
• Ephemeral Generated Artifacts: Never commit or depend on src-tauri/gen/schemas/ or src-tauri/gen/android/ existing in Git. Tauri regenerates them automatically per platform.

2. Dual-Database Separation & Data Integrity

• catalog.db packs are strictly read-only at runtime: Never write user preferences, reading progress, or overrides into catalog-<id>.db. All user state belongs in user.db (reading_progress, user_series_prefs, user_issue_overrides, app_settings) so CatalogUpdater can atomically swap catalog pack DBs on install/update/remove.
• Bounded SQLite Queries: Never fetch an entire table into Rust memory to filter by ID in application code. Always use parameterized WHERE col IN (?, ...) queries chunked to <= 500 parameters per batch.
• Builder-Side Series Resolution: Series deduplication and merging happen in the builder (aliases.toml + scored straggler folding) before pack export. Do not reintroduce runtime user_series_merges indirection.
• Destructive Write Ordering: Never delete or overwrite parent records (such as unpacked packs in unpack.rs or active databases in catalog_updater.rs) unless the replacement INSERT/UPSERT or SHA-256 checksum verification has explicitly returned Ok(...).

3. Concurrency, Caching & Frontend Performance

• Backend Semaphore & Request Coalescing: Keep IIIF manifest/page/cover fetches coalesced through InFlightMap and bounded by AsyncSemaphore. Keep frontend image prefetching debounced (>= 300ms) so rapid keyboard or slider scrubbing does not saturate backend HTTP permits.
• Composite Pack Identifiers: Sub-books unpacked from multi-issue archives use <root_identifier>/<sub_prefix> identifiers. Always URL-encode / (%2F) in API path segments and preserve safe_id sanitization for disk cache filenames.

4. CI/CD Workflows (.github/workflows/)

• Default top-level permissions to contents: read and scope contents: write strictly to release-publishing jobs.
• Include concurrency groups on all workflows (cancel-in-progress: true for CI and release tags; false for stateful catalog syncs).
• Match build outputs deterministically (e.g., */release/*-unsigned.apk rather than unordered find | head -n 1).
• Always verify full URLs in workflow scripts (Maven Central mirrors, GitHub Release asset URLs) so domains and paths are never truncated.

Pre-Commit Audit & Verification Protocol

Before concluding any task, modifying workflows/configs, or marking a feature complete, run a brief self-audit against the invariants above—do not stop at "it compiles":
1. Run Rust checks & tests: cargo fmt --all -- --check, cargo clippy --workspace --all-targets -- -D warnings, cargo test --workspace
2. Run frontend checks & tests: npm --prefix client run typecheck, npm --prefix client run lint, npm --prefix client run test, npm --prefix client run build
3. Verify version sync (if any manifest or version file changed): node scripts/bump-version.mjs --check
4. Report: Summarize modified files, verification results, and any cross-platform or SQLite edge cases checked.
