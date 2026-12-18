# ArchiveReader

A modern, publication-first explorer and reader for the **Internet Archive Magazine Rack** (`collection:magazine_rack`), built as a **100% portable Tauri + Rust desktop application** (`ArchiveReader.exe`) with a matching Rust Catalog Builder CLI (`archive-builder.exe`).

Instead of dumping issues into an unsorted pile or mirroring Internet Archive's upload buckets, **ArchiveReader** parses issues into distinct magazines, lays them out in **chronological order with missing-issue gaps clearly visible**, enriches each magazine with a **Wikipedia / Wikidata / Archive Magazine Guide**, and streams pages efficiently via **IIIF** without downloading massive full-issue PDFs.

---

## Features

- **100% Portable Desktop App**
  - Single standalone `ArchiveReader.exe` with zero external runtime dependencies (no Node.js required for end users).
  - Keeps **everything** inside its own `data/` folder next to the executable (`catalog.db`, `user.db`, cached covers/pages/manifests, and Edge WebView2 profile data in `data/webview/`).
- **Chronological Shelves with Visible Gaps**
  - **Calendar Grid** (Daily mini-calendars, Weekly, Bi-weekly, Monthly, Bi-monthly, Quarterly, Annual) with dashed *"Not in archive"* placeholders for missing issues and dividers for missing years.
  - **Sequential Issue Grid** for numbered series with collapsible missing-issue ranges.
  - **Duplicate Scan Stacking** groups multiple scans of the same issue into a single slot with a scan picker.
- **Fast Local Search & Faceted Filters**
  - Powered by bundled SQLite **FTS5** across hundreds of thousands of issues.
  - Filter by **Era / Decade**, **Minimum Issue Count**, **Topic**, **Country**, **Language**, **Publisher**, and **Open Access Only**, and sort by **Most Popular**, **Most Issues**, **A–Z**, or **Earliest**.
- **Magazine Guides (4-Tier Cascade)**
  - Automatically fetches a summary and structured fact sheet (Run Dates, Publisher, Country, Frequency, Language, Topics) from **English Wikipedia → Multilingual Wikidata → Internet Archive Metadata → Archive Summary**, with manual re-matching.
- **Modern IIIF Spread Reader**
  - Two-page spread (with **Cover Solo** offset toggle), single-page, and vertical scroll modes.
  - Zoom, background page prefetching, filmstrip thumbnail scrubber, bookmarks, reading progress, and keyboard shortcuts (`←`/`→`, `Space`, `D`, `C`, `F`, `+`/`-`/`0`, `B`).
- **Separated Architecture (`catalog.db` + `user.db`)**
  - Catalog updates swap `data/catalog.db` cleanly without ever touching your reading progress, bookmarks, guide cache, or 1-click series merges in `data/user.db`.

---

## Repository Structure

```text
ArchiveReader/
├── crates/
│   ├── core/         # Shared types, portable paths, rate limiter, language normalizer
│   └── builder/      # Standalone Rust Catalog Builder CLI (`archive-builder`)
├── src-tauri/        # Tauri v2 + embedded Axum API + bundled SQLite/FTS5 (`ArchiveReader`)
├── client/           # React + TypeScript + Vite + Tailwind CSS v4 frontend
├── .github/          # CI, catalog snapshot, and portable release workflows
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

4. **Run unit tests:**
   ```bash
   npm test
   ```

---

## Publishing a Release on GitHub

This repository includes [`.github/workflows/release.yml`](.github/workflows/release.yml). Whenever you push a version tag starting with `v`, GitHub Actions automatically builds both platforms in parallel and publishes them to the same GitHub Release:

- `ArchiveReader-windows-x64-portable.zip` (`ArchiveReader.exe` and `README.txt`)
- `ArchiveReader-android-arm64.apk` (signed Android arm64 APK)

```bash
git tag v1.0.0
git push origin v1.0.0
```

*(Optional)* For persistent Android APK signing across upgrades, add `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` to your repository's GitHub Secrets. Otherwise, the workflow signs the APK with a temporary keystore.

---

## Catalog Builder CLI (`crates/builder`)

The `archive-builder` binary is standalone so end-user apps never need to scrape Internet Archive directly:

```bash
npm run builder:status      # Show catalog stats, version, and DB size
npm run builder:sync        # Incremental sync + unpack multi-issue packs + reorganize + compact (pass -- --full to force)
npm run builder:unpack      # Standalone/targeted pack unpacking (e.g. -- --id=OMNI197908 --limit=100)
npm run builder:backfill    # Backfill Topic, Language, and Publisher metadata across all issues
npm run builder:reorganize  # Re-parse titles, fold stragglers, and compact catalog.db
npm run builder:export      # Compact, gzip to data/releases/catalog.db.gz, and write catalog-manifest.json
```

### Publishing Catalog Snapshots on GitHub Releases

Export with your repository's release URL so `catalog-manifest.json` points directly to the hosted `.db.gz`:

```bash
npm run builder:export -- --base-url=https://github.com/<owner>/<repo>/releases/download/catalog-latest
```

Upload `data/releases/catalog.db.gz` and `data/releases/catalog-manifest.json` to a GitHub Release tagged `catalog-latest`. Users can then pull updates in one click from **Catalog → Check for Update → Download & Update**.

---

## Attribution

- **Magazine Scans & Metadata:** [Internet Archive](https://archive.org/) (`magazine_rack` collection) and its [IIIF APIs](https://iiif.archive.org/).
- **Magazine Guides & Facts:** [Wikipedia](https://en.wikipedia.org/) (CC BY-SA) and [Wikidata](https://www.wikidata.org/) (CC0).

---

## License

[MIT](LICENSE)
