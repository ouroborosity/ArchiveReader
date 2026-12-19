# ArchiveReader

[![Latest Release](https://img.shields.io/github/v/release/ouroborosity/ArchiveReader?display_name=tag)](https://github.com/ouroborosity/ArchiveReader/releases/latest)
[![CI](https://github.com/ouroborosity/ArchiveReader/actions/workflows/ci.yml/badge.svg)](https://github.com/ouroborosity/ArchiveReader/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-amber.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/Platforms-Windows%20x64%20%7C%20Android%20ARM64-blue)

A modern, publication-first explorer and reader for the **Internet Archive Magazine Rack** (`collection:magazine_rack`), built with **Tauri + Rust** for **Windows** (100% portable `ArchiveReader.exe`) and **Android** (ARM64 APK), with a matching Rust Catalog Builder CLI (`archive-builder.exe`).

Instead of dumping issues into an unsorted pile or mirroring Internet Archive's upload buckets, **ArchiveReader** parses issues into distinct magazines, lays them out in **chronological order with missing-issue gaps clearly visible**, enriches each magazine with a **Wikipedia / Wikidata / Archive Magazine Guide**, and streams pages efficiently via **IIIF** without downloading massive full-issue PDFs.

<!-- Screenshots: add docs/screenshots/{home,timeline,reader}.png and uncomment below -->
<!--
| Home Rack | Chronological Timeline | Spread Reader |
| :---: | :---: | :---: |
| ![Home Rack](docs/screenshots/home.png) | ![Chronological Timeline](docs/screenshots/timeline.png) | ![Spread Reader](docs/screenshots/reader.png) |
-->

---

## Download & Quick Start

Download the latest release from **[GitHub Releases](https://github.com/ouroborosity/ArchiveReader/releases/latest)**:

- **Windows (Portable x64):** Download `ArchiveReader-windows-x64-portable.zip`, extract it to any folder, and run `ArchiveReader.exe`. No installer or Node.js required.
  - *Upgrading:* Replace `ArchiveReader.exe` inside your existing folder—your `data/` folder (catalog, reading progress, bookmarks, and cache) is preserved automatically.
- **Android (ARM64):** Download `ArchiveReader-android-arm64.apk` and install it on your device.
- **First Launch:** ArchiveReader automatically checks for the latest catalog snapshot in the background, or you can open **Catalog → Check for Update → Download & Update** manually.

> **Borrow-Only Issues:** Items marked with a **lock icon** are restricted to controlled digital lending on Internet Archive. ArchiveReader does not bypass lending restrictions and links straight to the item's `archive.org` page so you can borrow it with an Internet Archive account.

---

## Features

- **Portable Desktop & Mobile App**
  - Standalone Windows executable (`ArchiveReader.exe`) and Android ARM64 APK with zero external runtime dependencies.
  - On Windows, **everything** stays inside the `data/` folder next to the executable (`catalog.db`, `user.db`, cached covers/pages/manifests, and Edge WebView2 profile data in `data/webview/`).
- **Chronological Shelves with Visible Gaps**
  - **Calendar Grid** (Daily mini-calendars, Weekly, Bi-weekly, Monthly, Bi-monthly, Quarterly, Annual) with dashed *"Not in archive"* placeholders for missing issues and dividers for missing years.
  - **Sequential Issue Grid** for numbered series with collapsible missing-issue ranges.
  - **Duplicate Scan Stacking** groups multiple scans of the same issue into a single slot with a scan picker.
- **Fast Local Search & Faceted Filters**
  - Powered by bundled SQLite **FTS5** across hundreds of thousands of issues.
  - Filter by **Era / Decade**, **Minimum Issue Count**, **Topic**, **Language**, **Publisher**, and **Open Access Only**, and sort by **Most Popular**, **Most Issues**, **A–Z**, or **Earliest**.
- **Magazine Guides (4-Tier Cascade)**
  - Automatically fetches a summary and structured fact sheet (Run Dates, Publisher, Country, Frequency, Language, Topics) from **English Wikipedia → Multilingual Wikidata → Internet Archive Metadata → Archive Summary**, with manual re-matching.
- **Modern IIIF Spread Reader**
  - Two-page spread (with **Cover Solo** offset toggle), single-page, and vertical scroll modes.
  - Zoom, background page prefetching, filmstrip thumbnail scrubber, bookmarks, reading progress, configurable disk cache limits, and a direct **Open on Archive.org** link in the reader header.
  - **Keyboard shortcuts:** `←`/`→`, `Space`, `D`, `C`, `F`, `+`/`-`/`0`, `B`.
  - **Mobile touch gestures:** Swipe left/right to turn pages, pinch or double-tap to zoom, and tap left/right/center zones to turn pages or toggle controls.
- **Separated Architecture (`catalog.db` + `user.db`)**
  - Catalog updates swap `data/catalog.db` cleanly without ever touching your reading progress, bookmarks, guide cache, or 1-click series merges in `data/user.db`.
  - Manifest `schemaVersion` checks prevent older app versions from downloading an incompatible database schema.

---

## Repository Structure

```text
ArchiveReader/
├── crates/
│   ├── core/         # Shared types, portable paths, rate limiter, language normalizer, catalog schema version
│   └── builder/      # Standalone Rust Catalog Builder CLI (`archive-builder`)
├── src-tauri/        # Tauri v2 + embedded Axum API + bundled SQLite/FTS5 (`ArchiveReader`)
├── client/           # React + TypeScript + Vite + Tailwind CSS v4 frontend
├── scripts/          # Release/versioning helpers (`bump-version.mjs`)
├── .github/          # CI, automated catalog snapshot, and portable release workflows
└── data/             # Local SQLite databases, releases, cache, and WebView2 data (gitignored)
```

---

## Development & Building from Source

### Requirements
- **Rust** (stable toolchain)
- **Node.js 22+** (to build the React frontend in `client/`)

### Commands

1. **Install frontend dependencies:**
   ```bash
   npm install
   npm --prefix client install
   ```

2. **Build the frontend & Rust release binaries:**
   ```bash
   npm run build
   ```
   Outputs:
   - `target/release/ArchiveReader.exe`
   - `target/release/archive-builder.exe`

3. **Run in development:**
   - Desktop window: `npm run dev:tauri`
   - Browser dev mode (Vite HMR + headless Rust API): `npm run dev` and open **http://localhost:5173**

4. **Run unit tests & checks:**
   ```bash
   npm test
   npm run version:check
   ```

---

## Publishing a Release on GitHub

This repository includes [`.github/workflows/release.yml`](.github/workflows/release.yml). Whenever you push a version tag starting with `v`, GitHub Actions verifies version consistency, builds both platforms in parallel, and publishes them to the same GitHub Release:

- `ArchiveReader-windows-x64-portable.zip` (`ArchiveReader.exe` and `README.txt`)
- `ArchiveReader-android-arm64.apk` (signed Android arm64 APK)

```bash
npm run bump -- patch          # or minor, major, or an explicit version like 1.1.0
git push origin main --follow-tags
```

The bump script keeps `Cargo.toml` (`[workspace.package]`), `Cargo.lock`, `src-tauri/tauri.conf.json`, `package.json`, `package-lock.json`, `client/package.json`, and `client/package-lock.json` in sync, commits `chore: release vX.Y.Z`, and creates the `vX.Y.Z` tag. Pass `--no-git` to update files without committing/tagging, or run `npm run version:check` to verify consistency (which `release.yml` enforces on every `v*` tag so Windows and Android `versionCode` stay in sync).

*(Optional)* For persistent Android APK signing across upgrades, add `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` to your repository's GitHub Secrets. Otherwise, the workflow signs the APK with a temporary keystore.

---

## Catalog Builder CLI (`crates/builder`)

The `archive-builder` binary is standalone so end-user apps never need to scrape Internet Archive directly:

```bash
npm run builder:status      # Show catalog stats, version, and DB size
npm run builder:sync        # Incremental sync + unpack multi-issue packs + reorganize + compact (pass -- --full --reset to prune removed IA items)
npm run builder:unpack      # Standalone/targeted pack unpacking (e.g. -- --id=OMNI197908 --limit=100)
npm run builder:backfill    # Backfill Topic, Language, and Publisher metadata across all issues
npm run builder:reorganize  # Re-parse titles, fold stragglers, and compact catalog.db
npm run builder:export      # Compact, gzip to data/releases/catalog.db.gz, and write catalog-manifest.json
```

### Publishing Catalog Snapshots on GitHub Releases

[`.github/workflows/update-catalog.yml`](.github/workflows/update-catalog.yml) automatically updates the rolling `catalog-latest` release every Sunday (incremental sync), and runs a full sync with pruning on the first Sunday of each month so items removed from Internet Archive are cleaned out of the catalog while preserving `unpacked_packs`.

To export manually with the repository's release URL so `catalog-manifest.json` points directly to the hosted `.db.gz`:

```bash
npm run builder:export -- --base-url=https://github.com/ouroborosity/ArchiveReader/releases/download/catalog-latest
```

Upload `data/releases/catalog.db.gz` and `data/releases/catalog-manifest.json` to the `catalog-latest` GitHub Release. Users can then pull updates in one click from **Catalog → Check for Update → Download & Update**.

---

## Attribution & Legal Notice

- **Magazine Scans & Metadata:** [Internet Archive](https://archive.org/) (`magazine_rack` collection) and its [IIIF APIs](https://iiif.archive.org/).
- **Magazine Guides & Facts:** [Wikipedia](https://en.wikipedia.org/) ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)) and [Wikidata](https://www.wikidata.org/) ([CC0](https://creativecommons.org/publicdomain/zero/1.0/)).

> **Disclaimer:** ArchiveReader is an independent, unofficial open-source client and is not affiliated with or endorsed by the Internet Archive or any magazine publisher. ArchiveReader does not host or redistribute magazine scans; catalog releases contain only bibliographic metadata, and each user's device streams pages directly from Internet Archive. The copyright status of items in Internet Archive's `magazine_rack` collection varies by publication and jurisdiction—users are solely responsible for ensuring their use complies with applicable copyright laws and [Internet Archive's Terms of Use & Copyright Policy](https://archive.org/about/terms.php).

---

## License

[MIT](LICENSE)
