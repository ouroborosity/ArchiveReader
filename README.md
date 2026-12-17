# ArchiveReader

A modern, publication-first explorer and reader for the **Internet Archive Magazine Rack** (`collection:magazine_rack`).

Instead of dumping issues into an unsorted pile or mirroring Internet Archive's upload buckets, **ArchiveReader** parses issues into distinct magazines, lays them out in **chronological order with missing-issue gaps clearly visible**, enriches each magazine with a **Wikipedia / Wikidata / Archive Magazine Guide**, and streams pages efficiently via **IIIF** without downloading massive full-issue PDFs.

---

## Features

- **Chronological Shelves with Visible Gaps**
  - **Calendar Grid** (Daily mini-calendars, Weekly, Bi-weekly, Monthly, Bi-monthly, Quarterly, Annual) with dashed *"Not in archive"* placeholders for missing issues and dividers for missing years.
  - **Sequential Issue Grid** for numbered series with collapsible missing-issue ranges.
  - **Duplicate Scan Stacking** groups multiple scans of the same issue into a single slot with a scan picker.
- **Fast Local Search & Faceted Filters**
  - Powered by SQLite **FTS5** across hundreds of thousands of issues.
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
├── builder/          # Standalone Catalog Builder CLI (scrapes IA, organizes, compacts, exports .db.gz)
├── server/           # Lightweight Reader App API (Hono + Node built-in SQLite)
├── client/           # React + TypeScript + Vite + Tailwind CSS v4 frontend
├── .github/          # CI workflow
└── data/             # Local SQLite databases, releases, and image cache (gitignored)
```

---

## Requirements

- **Node.js 22.13+ / 24+** (uses Node's built-in `node:sqlite` with FTS5 — no native C++ build tools required)

---

## Quick Start

1. **Install dependencies:**
   ```bash
   npm install
   npm --prefix builder install
   npm --prefix server install
   npm --prefix client install
   ```

2. **Obtain a catalog database (`data/catalog.db`):**
   - Either download a pre-built `catalog.db.gz` release in the app via **Catalog → Check for Update → Download & Update**, or build one yourself using the Catalog Builder CLI below.

3. **Run in development:**
   ```bash
   npm run dev
   ```
   Open **http://localhost:5173** in your browser.

4. **Production build & start:**
   ```bash
   npm run build
   npm start
   ```

---

## Catalog Builder CLI (`builder/`)

The `builder/` package is standalone so end-user apps never need to scrape Internet Archive directly:

```bash
npm run builder:status      # Show catalog stats, version, and DB size
npm run builder:sync        # Incremental sync + unpack multi-issue packs + reorganize + compact (pass -- --full to force)
npm run builder:unpack      # Standalone/targeted pack unpacking (e.g. -- --id=OMNI197908 or -- --limit=100)
npm run builder:backfill    # Backfill Topic, Language, and Publisher metadata across all issues
npm run builder:reorganize  # Re-parse titles, fold stragglers, and compact catalog.db
npm run builder:export      # Compact, gzip to data/releases/catalog.db.gz, and write catalog-manifest.json
```

### Publishing Catalog Snapshots on GitHub Releases

Export with your repository's release URL so `catalog-manifest.json` points directly to the hosted `.db.gz`:

```bash
npm run builder:export -- --base-url=https://github.com/<owner>/<repo>/releases/download/catalog-latest
```

Upload `data/releases/catalog.db.gz` and `data/releases/catalog-manifest.json` to a GitHub Release tagged `catalog-latest`. Users can then paste the manifest URL into **Catalog → Catalog Manifest URL** in the app to pull updates in one click.

---

## Attribution

- **Magazine Scans & Metadata:** [Internet Archive](https://archive.org/) (`magazine_rack` collection) and its [IIIF APIs](https://iiif.archive.org/).
- **Magazine Guides & Facts:** [Wikipedia](https://en.wikipedia.org/) (CC BY-SA) and [Wikidata](https://www.wikidata.org/) (CC0).

---

## License

[MIT](LICENSE)
