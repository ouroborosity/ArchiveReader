# ArchiveReader Catalog Reports Worker

A tiny Cloudflare Worker (free tier: 100k requests/day) that receives automatic catalog misclassification reports from ArchiveReader (Windows & Android) and aggregates them into deduplicated GitHub Issues labeled `catalog-sorting`.

## 5-Minute Setup

1. **Create a fine-grained GitHub Personal Access Token (PAT):**
   - GitHub → Settings → Developer settings → Personal access tokens → **Fine-grained tokens**
   - Repository access: **Only select repositories** → `ouroborosity/ArchiveReader`
   - Permissions: **Issues → Read and write** (no other permissions needed)

2. **Deploy to Cloudflare Workers:**
   ```bash
   cd workers/catalog-reports
   npx wrangler login
   npx wrangler secret put GITHUB_TOKEN
   npx wrangler deploy
   ```
   Wrangler will print your live URL, e.g.:
   `https://archivereader-catalog-reports.<your-subdomain>.workers.dev`

3. **Connect ArchiveReader:**
   - Either paste `https://archivereader-catalog-reports.<your-subdomain>.workers.dev/report` in **Settings → Catalog → Sorting Report Endpoint**,
   - Or set `DEFAULT_REPORT_ENDPOINT` in `src-tauri/src/services/sorting_reports.rs` (or pass `ARCHIVEREADER_REPORT_ENDPOINT` at build time) so all future desktop & Android builds send reports automatically out of the box.

## How Deduplication Works

- Each reported `seriesId` embeds an invisible marker `<!-- catalog-report-series:<seriesId> -->`.
- If an open `catalog-sorting` issue already exists for that magazine, the Worker appends a structured comment instead of opening duplicate issues.
- Both issue bodies and comments include a fenced ```` ```json catalog-report ```` block so `gh issue list --label catalog-sorting` + `archive-builder triage-reports` can parse and aggregate all reports cleanly.
