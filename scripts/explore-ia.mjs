#!/usr/bin/env node
/**
 * explore-ia.mjs — Zero-dependency Internet Archive text collection explorer
 * for planning ArchiveReader database packs.
 *
 * Examples:
 *   node scripts/explore-ia.mjs --discover "game manual"
 *   node scripts/explore-ia.mjs --collection gamemanuals
 *   node scripts/explore-ia.mjs --query "video game manual" --samples 300 --top
 *   node scripts/explore-ia.mjs --collection gamemanuals --out data/reports/gamemanuals.md
 *   node scripts/explore-ia.mjs --item super-mario-world-manual
 */

import fs from "node:fs";
import path from "node:path";

const USER_AGENT = "ArchiveReaderExplore/1.0 (https://github.com/ouroborosity/ArchiveReader; discovery CLI)";
const ADVANCED_SEARCH_URL = "https://archive.org/advancedsearch.php";
const SCRAPE_URL = "https://archive.org/services/search/v1/scrape";
const METADATA_URL = "https://archive.org/metadata";

const SCRAPE_FIELDS = [
  "identifier",
  "title",
  "date",
  "mediatype",
  "collection",
  "subject",
  "language",
  "publisher",
  "downloads",
  "access-restricted-item",
  "description",
];

function printHelp() {
  console.log(`
ArchiveReader — Internet Archive Explorer

Usage:
  node scripts/explore-ia.mjs [options]

Modes:
  -q, --query <lucene>       Explore items matching a Lucene query (defaults to mediatype:texts)
  -c, --collection <id,...>  Explore one or more IA collections (comma-separated or repeatable)
  --discover <keyword>       Find IA collections matching a keyword (sorted by downloads)
  --item <identifier>        Inspect full metadata & file formats for a single IA item

Options:
  -n, --samples <num>        Number of items to sample (default: 250, max: 5000)
  --top                      Sample top items by downloads (uses advancedsearch.php, max 1000)
  --open-only                Restrict sample query to non-restricted items
  --all-media                Do not restrict the main query to mediatype:texts
  --top-k <num>              Rows to show in breakdown tables (default: 20)
  --out <path>               Write a Markdown report to this file
  --json <path>              Write raw analysis JSON to this file
  -h, --help                 Show this help message

Examples:
  node scripts/explore-ia.mjs --discover "game manual"
  node scripts/explore-ia.mjs -c gamemanuals -n 500 --top
  node scripts/explore-ia.mjs -q "strategy guide" --top --out scratch/strategy-guides.md
  node scripts/explore-ia.mjs --item nes_manual_zelda
`.trim());
}

function parseArgs(argv) {
  const opts = {
    query: null,
    collections: [],
    discover: null,
    item: null,
    samples: 250,
    top: false,
    openOnly: false,
    allMedia: false,
    topK: 20,
    out: null,
    json: null,
    help: false,
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) throw new Error(`Missing value for ${arg}`);
      return argv[++i];
    };

    switch (arg) {
      case "-q":
      case "--query":
        opts.query = next();
        break;
      case "-c":
      case "--collection":
        for (const part of next().split(",")) {
          const trimmed = part.trim();
          if (trimmed) opts.collections.push(trimmed);
        }
        break;
      case "--discover":
        opts.discover = next();
        break;
      case "--item":
        opts.item = next();
        break;
      case "-n":
      case "--samples":
        opts.samples = Math.max(1, Math.min(5000, parseInt(next(), 10) || 250));
        break;
      case "--top":
        opts.top = true;
        break;
      case "--open-only":
        opts.openOnly = true;
        break;
      case "--all-media":
        opts.allMedia = true;
        break;
      case "--top-k":
        opts.topK = Math.max(5, Math.min(100, parseInt(next(), 10) || 20));
        break;
      case "--out":
        opts.out = next();
        break;
      case "--json":
        opts.json = next();
        break;
      case "-h":
      case "--help":
        opts.help = true;
        break;
      default:
        throw new Error(`Unknown option: ${arg}`);
    }
  }

  return opts;
}

async function fetchJson(url, retries = 3) {
  let lastErr;
  for (let attempt = 1; attempt <= retries; attempt++) {
    try {
      const res = await fetch(url, {
        headers: {
          "User-Agent": USER_AGENT,
          Accept: "application/json",
        },
        signal: AbortSignal.timeout(45_000),
      });
      if (res.status === 429 || res.status >= 500) {
        lastErr = new Error(`HTTP ${res.status} for ${url}`);
        await new Promise((r) => setTimeout(r, 1000 * attempt));
        continue;
      }
      if (!res.ok) {
        const err = new Error(`HTTP ${res.status} ${res.statusText} for ${url}`);
        err.noRetry = true;
        throw err;
      }
      return await res.json();
    } catch (err) {
      if (err && err.noRetry) {
        throw err;
      }
      lastErr = err;
      if (attempt < retries) {
        await new Promise((r) => setTimeout(r, 800 * attempt));
      }
    }
  }
  throw lastErr;
}

function asArray(value) {
  if (value == null) return [];
  if (Array.isArray(value)) return value.map((v) => String(v).trim()).filter(Boolean);
  const s = String(value).trim();
  return s ? [s] : [];
}

function firstText(value) {
  if (value == null) return "";
  if (Array.isArray(value)) return value.map((v) => String(v)).join(" ").trim();
  return String(value).trim();
}

function isRestricted(item) {
  const val = item?.["access-restricted-item"];
  return val === true || val === "true" || val === "1";
}

function truncate(text, max = 140) {
  const clean = String(text || "").replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim();
  if (clean.length <= max) return clean;
  return clean.slice(0, max - 1).trimEnd() + "…";
}

function formatNumber(n) {
  return Number(n || 0).toLocaleString("en-US");
}

function pct(part, total) {
  if (!total) return "0.0%";
  return `${((part / total) * 100).toFixed(1)}%`;
}

function formatBytes(bytes) {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let val = bytes;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i++;
  }
  return `${val.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

function sortedTop(map, k) {
  return [...map.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, k);
}

function bump(map, key) {
  if (!key) return;
  map.set(key, (map.get(key) || 0) + 1);
}

async function getCount(query) {
  const url = `${ADVANCED_SEARCH_URL}?q=${encodeURIComponent(query)}&rows=0&output=json`;
  const data = await fetchJson(url);
  return data?.response?.numFound ?? 0;
}

async function fetchTopDocs(query, rows) {
  const capped = Math.min(rows, 1000);
  const params = new URLSearchParams({
    q: query,
    rows: String(capped),
    page: "1",
    output: "json",
  });
  for (const f of SCRAPE_FIELDS) {
    params.append("fl[]", f);
  }
  params.append("sort[]", "downloads desc");
  const data = await fetchJson(`${ADVANCED_SEARCH_URL}?${params.toString()}`);
  return data?.response?.docs ?? [];
}

async function fetchScrapeDocs(query, limit) {
  const items = [];
  let cursor = null;

  while (items.length < limit) {
    const batch = Math.max(100, Math.min(10000, limit - items.length));
    let url = `${SCRAPE_URL}?q=${encodeURIComponent(query)}&fields=${encodeURIComponent(SCRAPE_FIELDS.join(","))}&count=${batch}`;
    if (cursor) url += `&cursor=${encodeURIComponent(cursor)}`;
    const data = await fetchJson(url);
    const pageItems = data?.items ?? [];
    if (pageItems.length === 0) break;
    items.push(...pageItems);
    cursor = data?.cursor ?? null;
    if (!cursor) break;
  }

  return items.slice(0, limit);
}

function buildBaseQuery(opts) {
  const parts = [];
  if (opts.collections.length === 1) {
    parts.push(`collection:${opts.collections[0]}`);
  } else if (opts.collections.length > 1) {
    parts.push(`(${opts.collections.map((c) => `collection:${c}`).join(" OR ")})`);
  }
  if (opts.query) {
    parts.push(`(${opts.query})`);
  }
  if (parts.length === 0) {
    throw new Error("Provide --query, --collection, --discover, or --item.");
  }
  return parts.join(" AND ");
}

async function runDiscover(keyword, opts) {
  const query = `mediatype:collection AND (${keyword})`;
  const params = new URLSearchParams({
    q: query,
    rows: String(Math.min(Math.max(opts.topK, 25), 100)),
    page: "1",
    output: "json",
  });
  for (const f of ["identifier", "title", "downloads", "item_count", "description"]) {
    params.append("fl[]", f);
  }
  params.append("sort[]", "downloads desc");

  console.log(`Discovering IA collections matching: ${keyword}`);
  const data = await fetchJson(`${ADVANCED_SEARCH_URL}?${params.toString()}`);
  const total = data?.response?.numFound ?? 0;
  const docs = data?.response?.docs ?? [];

  console.log(`Found ${formatNumber(total)} matching collections (showing top ${docs.length} by downloads):\n`);
  const rows = docs.map((d) => ({
    id: d.identifier,
    title: truncate(d.title || "", 48),
    items: d.item_count ?? "?",
    downloads: d.downloads ?? 0,
    desc: truncate(firstText(d.description), 80),
  }));

  for (const r of rows) {
    console.log(
      `- ${r.id}  | items: ${typeof r.items === "number" ? formatNumber(r.items) : r.items}  | dl: ${formatNumber(r.downloads)}  | ${r.title}`
    );
    if (r.desc) console.log(`    ${r.desc}`);
  }

  if (opts.out) {
    const md = [
      `# IA Collection Discovery: \`${keyword}\``,
      ``,
      `Found **${formatNumber(total)}** matching collections (showing top ${rows.length} by downloads).`,
      ``,
      `| Collection ID | Items | Downloads | Title | Description |`,
      `| :--- | ---: | ---: | :--- | :--- |`,
      ...rows.map(
        (r) =>
          `| \`${r.id}\` | ${typeof r.items === "number" ? formatNumber(r.items) : r.items} | ${formatNumber(r.downloads)} | ${r.title.replace(/\|/g, "\\|")} | ${r.desc.replace(/\|/g, "\\|")} |`
      ),
      ``,
    ].join("\n");
    writeFile(opts.out, md);
    console.log(`\nSaved Markdown report to ${opts.out}`);
  }
  if (opts.json) {
    writeFile(opts.json, JSON.stringify({ keyword, total, collections: docs }, null, 2));
    console.log(`Saved JSON to ${opts.json}`);
  }
}

async function runInspectItem(identifier, opts) {
  console.log(`Fetching metadata for item: ${identifier}`);
  const data = await fetchJson(`${METADATA_URL}/${encodeURIComponent(identifier)}`);
  if (!data || !data.metadata) {
    throw new Error(`No metadata returned for identifier "${identifier}".`);
  }

  const m = data.metadata;
  const files = Array.isArray(data.files) ? data.files : [];
  const formats = new Map();
  let totalBytes = 0;

  for (const f of files) {
    const fmt = String(f.format || "unknown");
    const sz = Number(f.size || 0);
    totalBytes += sz;
    const prev = formats.get(fmt) || { count: 0, bytes: 0 };
    formats.set(fmt, { count: prev.count + 1, bytes: prev.bytes + sz });
  }

  console.log(`\nTitle:       ${firstText(m.title)}`);
  console.log(`Identifier:  ${m.identifier}`);
  console.log(`Media Type:  ${m.mediatype || "unknown"}`);
  console.log(`Date:        ${firstText(m.date) || "unknown"}`);
  console.log(`Language:    ${asArray(m.language).join(", ") || "unknown"}`);
  console.log(`Publisher:   ${asArray(m.publisher).join(", ") || "unknown"}`);
  console.log(`Restricted:  ${isRestricted(m) ? "YES (lending/borrow)" : "No (open)"}`);
  console.log(`Collections: ${asArray(m.collection).join(", ") || "none"}`);
  console.log(`Subjects:    ${asArray(m.subject).join(", ") || "none"}`);
  console.log(`Description: ${truncate(firstText(m.description), 260) || "none"}`);
  console.log(`\nFiles: ${files.length} total (${formatBytes(totalBytes)})`);
  const topFormats = [...formats.entries()].sort((a, b) => b[1].bytes - a[1].bytes).slice(0, 15);
  for (const [fmt, info] of topFormats) {
    console.log(`  - ${fmt}: ${info.count} file(s), ${formatBytes(info.bytes)}`);
  }

  if (opts.json) {
    writeFile(opts.json, JSON.stringify(data, null, 2));
    console.log(`\nSaved raw metadata JSON to ${opts.json}`);
  }
}

function analyzeSample(docs, counts, opts, baseQuery, activeQuery) {
  const collections = new Map();
  const subjects = new Map();
  const languages = new Map();
  const publishers = new Map();
  const decades = new Map();
  const mediatypes = new Map();

  let restrictedCount = 0;
  let missingDate = 0;
  let missingSubject = 0;
  let missingDescription = 0;
  let inMagazineRack = 0;

  for (const doc of docs) {
    if (isRestricted(doc)) restrictedCount++;
    bump(mediatypes, doc.mediatype || "unknown");

    const cols = asArray(doc.collection);
    if (cols.some((c) => c.toLowerCase() === "magazine_rack")) inMagazineRack++;
    for (const c of cols) bump(collections, c);

    const subs = asArray(doc.subject);
    if (subs.length === 0) missingSubject++;
    for (const s of subs) bump(subjects, s.toLowerCase());

    const langs = asArray(doc.language);
    if (langs.length === 0) bump(languages, "(missing)");
    for (const l of langs) bump(languages, l.toLowerCase());

    const pubs = asArray(doc.publisher);
    if (pubs.length === 0) bump(publishers, "(missing)");
    for (const p of pubs) bump(publishers, p);

    const rawDate = firstText(doc.date);
    const yearMatch = rawDate.match(/\b(1[5-9]\d{2}|20\d{2})\b/);
    if (!yearMatch) {
      missingDate++;
      bump(decades, "Unknown");
    } else {
      const decade = `${yearMatch[1].slice(0, 3)}0s`;
      bump(decades, decade);
    }

    if (!firstText(doc.description)) missingDescription++;
  }

  const n = docs.length;
  const openRatioGlobal = counts.texts > 0 ? counts.openTexts / counts.texts : 0;
  const estUncompressedMB = (counts.openTexts * 1.5) / 1024;
  const estGzippedMB = (counts.openTexts * 0.45) / 1024;

  const hints = [];
  if (counts.texts === 0) {
    hints.push("No `mediatype:texts` items matched. Try `--discover` or loosen the query.");
  } else {
    if (openRatioGlobal < 0.5) {
      hints.push(`Low open-access ratio (${pct(counts.openTexts, counts.texts)}). A large share may be borrow-only.`);
    } else if (openRatioGlobal >= 0.85) {
      hints.push(`Strong open-access ratio (${pct(counts.openTexts, counts.texts)}). Great fit for direct IIIF reading.`);
    }
    if (n > 0 && inMagazineRack / n > 0.6) {
      hints.push(`High overlap with \`magazine_rack\` (${pct(inMagazineRack, n)} of sample) — consider making this a category inside \`magazines\` instead of a separate pack.`);
    }
    if (counts.openTexts > 150000) {
      hints.push(`Large item count (${formatNumber(counts.openTexts)} open texts). Keep it in an isolated staging DB (\`--pack=<id>\`) and consider splitting by sub-collection or platform.`);
    }
    if (n > 0 && missingDate / n > 0.5) {
      hints.push(`${pct(missingDate, n)} of sample is missing a year — alphabetical or platform/collection grouping will work better than chronological sorting.`);
    }
    if (n > 0 && missingSubject / n > 0.5) {
      hints.push(`${pct(missingSubject, n)} of sample has no \`subject\` tags — you'll want title/description/collection rules in \`packs.toml\`.`);
    }
  }

  const samples = docs.slice(0, 15).map((d) => ({
    identifier: d.identifier,
    title: truncate(firstText(d.title), 70),
    date: firstText(d.date).slice(0, 10) || "—",
    downloads: d.downloads ?? 0,
    restricted: isRestricted(d),
    description: truncate(firstText(d.description), 100),
  }));

  return {
    generatedAt: new Date().toISOString(),
    baseQuery,
    activeQuery,
    mode: opts.top ? "top-by-downloads" : "scrape-cursor",
    counts,
    sampleSize: n,
    sampleStats: {
      restrictedCount,
      missingDate,
      missingSubject,
      missingDescription,
      inMagazineRack,
      openRatioGlobal,
    },
    estimates: {
      uncompressedMB: Number(estUncompressedMB.toFixed(1)),
      gzippedMB: Number(estGzippedMB.toFixed(1)),
    },
    topCollections: sortedTop(collections, opts.topK),
    topSubjects: sortedTop(subjects, opts.topK),
    topLanguages: sortedTop(languages, Math.min(opts.topK, 12)),
    topPublishers: sortedTop(publishers, Math.min(opts.topK, 15)),
    decades: [...decades.entries()].sort((a, b) => a[0].localeCompare(b[0])),
    mediatypes: sortedTop(mediatypes, 10),
    hints,
    samples,
  };
}

function renderConsole(report) {
  const { counts, sampleSize: n, sampleStats: s, estimates } = report;
  console.log(`\n=== IA Exploration Report ===`);
  console.log(`Query:       ${report.baseQuery}`);
  console.log(`Sample mode: ${report.mode} (${n} item(s))`);
  console.log(`\nCounts:`);
  console.log(`  All media:        ${formatNumber(counts.allMedia)}`);
  console.log(`  mediatype:texts:  ${formatNumber(counts.texts)} (${pct(counts.texts, counts.allMedia)} of all media)`);
  console.log(`  Open texts:       ${formatNumber(counts.openTexts)} (${pct(counts.openTexts, counts.texts)} of texts)`);
  console.log(`  Est. DB size*:    ~${estimates.uncompressedMB} MB raw / ~${estimates.gzippedMB} MB .db.gz`);
  console.log(`    (*rough heuristic: ~1.5 KB/issue raw, ~0.45 KB/issue gz for open texts)`);

  console.log(`\nSample Quality (${n} items):`);
  console.log(`  Restricted:       ${s.restrictedCount} (${pct(s.restrictedCount, n)})`);
  console.log(`  In magazine_rack: ${s.inMagazineRack} (${pct(s.inMagazineRack, n)})`);
  console.log(`  Missing date:     ${s.missingDate} (${pct(s.missingDate, n)})`);
  console.log(`  Missing subject:  ${s.missingSubject} (${pct(s.missingSubject, n)})`);
  console.log(`  Missing desc:     ${s.missingDescription} (${pct(s.missingDescription, n)})`);

  const printSection = (title, entries) => {
    console.log(`\n${title}:`);
    for (const [k, v] of entries) {
      console.log(`  ${String(v).padStart(5)}  (${pct(v, n).padStart(5)})  ${k}`);
    }
  };

  printSection("Top Co-occurring Collections", report.topCollections);
  printSection("Top Subject Tags", report.topSubjects);
  printSection("Top Languages", report.topLanguages);
  printSection("Top Publishers", report.topPublishers);
  printSection("Decades", report.decades);

  if (report.hints.length > 0) {
    console.log(`\nPack Readiness Hints:`);
    for (const h of report.hints) console.log(`  • ${h}`);
  }

  console.log(`\nSample Items (first ${report.samples.length}):`);
  for (const item of report.samples) {
    const flag = item.restricted ? " [RESTRICTED]" : "";
    console.log(`  - ${item.identifier} (${item.date}, dl:${formatNumber(item.downloads)})${flag}`);
    console.log(`      ${item.title}`);
    if (item.description) console.log(`      ${item.description}`);
  }
}

function renderMarkdown(report) {
  const { counts, sampleSize: n, sampleStats: s, estimates } = report;
  const table = (title, colLabel, entries) => [
    `## ${title}`,
    ``,
    `| ${colLabel} | Count | % of Sample |`,
    `| :--- | ---: | ---: |`,
    ...entries.map(([k, v]) => `| \`${String(k).replace(/\|/g, "\\|")}\` | ${v} | ${pct(v, n)} |`),
    ``,
  ];

  return [
    `# IA Exploration Report`,
    ``,
    `- **Query:** \`${report.baseQuery}\``,
    `- **Sample mode:** \`${report.mode}\` (${n} items)`,
    `- **Generated:** ${report.generatedAt}`,
    ``,
    `## Counts & Estimates`,
    ``,
    `| Metric | Value |`,
    `| :--- | ---: |`,
    `| All media | ${formatNumber(counts.allMedia)} |`,
    `| \`mediatype:texts\` | ${formatNumber(counts.texts)} (${pct(counts.texts, counts.allMedia)}) |`,
    `| Open \`mediatype:texts\` | ${formatNumber(counts.openTexts)} (${pct(counts.openTexts, counts.texts)}) |`,
    `| Estimated DB size (rough) | ~${estimates.uncompressedMB} MB raw / ~${estimates.gzippedMB} MB \`.db.gz\` |`,
    ``,
    `## Sample Quality`,
    ``,
    `| Signal | Count | % |`,
    `| :--- | ---: | ---: |`,
    `| Restricted (\`access-restricted-item\`) | ${s.restrictedCount} | ${pct(s.restrictedCount, n)} |`,
    `| In \`magazine_rack\` | ${s.inMagazineRack} | ${pct(s.inMagazineRack, n)} |`,
    `| Missing date | ${s.missingDate} | ${pct(s.missingDate, n)} |`,
    `| Missing subject | ${s.missingSubject} | ${pct(s.missingSubject, n)} |`,
    `| Missing description | ${s.missingDescription} | ${pct(s.missingDescription, n)} |`,
    ``,
    ...(report.hints.length > 0
      ? [`## Pack Readiness Hints`, ``, ...report.hints.map((h) => `- ${h}`), ``]
      : []),
    ...table("Top Co-occurring Collections", "Collection", report.topCollections),
    ...table("Top Subject Tags", "Subject", report.topSubjects),
    ...table("Top Languages", "Language", report.topLanguages),
    ...table("Top Publishers", "Publisher", report.topPublishers),
    ...table("Decades", "Decade", report.decades),
    `## Sample Items`,
    ``,
    `| Identifier | Date | Downloads | Access | Title |`,
    `| :--- | :--- | ---: | :--- | :--- |`,
    ...report.samples.map(
      (item) =>
        `| \`${item.identifier}\` | ${item.date} | ${formatNumber(item.downloads)} | ${item.restricted ? "Restricted" : "Open"} | ${item.title.replace(/\|/g, "\\|")} |`
    ),
    ``,
  ].join("\n");
}

function writeFile(targetPath, content) {
  const resolved = path.resolve(targetPath);
  fs.mkdirSync(path.dirname(resolved), { recursive: true });
  fs.writeFileSync(resolved, content, "utf8");
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help) {
    printHelp();
    return;
  }

  if (opts.discover) {
    await runDiscover(opts.discover, opts);
    return;
  }

  if (opts.item) {
    await runInspectItem(opts.item, opts);
    return;
  }

  const baseQuery = buildBaseQuery(opts);
  const notCollection = `NOT mediatype:collection`;
  const allMediaQuery = `(${baseQuery}) AND ${notCollection}`;
  const textsQuery = `(${baseQuery}) AND mediatype:texts AND ${notCollection}`;
  const openTextsQuery = `(${textsQuery}) AND NOT access-restricted-item:true`;

  let activeQuery = opts.allMedia ? allMediaQuery : textsQuery;
  if (opts.openOnly) {
    activeQuery = `(${activeQuery}) AND NOT access-restricted-item:true`;
  }

  console.log(`Querying IA counts for: ${baseQuery} ...`);
  const [allMedia, texts, openTexts] = await Promise.all([
    getCount(allMediaQuery),
    getCount(textsQuery),
    getCount(openTextsQuery),
  ]);

  console.log(`Sampling up to ${opts.samples} item(s) (${opts.top ? "top by downloads" : "scrape cursor"})...`);
  const docs = opts.top
    ? await fetchTopDocs(activeQuery, opts.samples)
    : await fetchScrapeDocs(activeQuery, opts.samples);

  const report = analyzeSample(docs, { allMedia, texts, openTexts }, opts, baseQuery, activeQuery);
  renderConsole(report);

  if (opts.out) {
    writeFile(opts.out, renderMarkdown(report));
    console.log(`\nSaved Markdown report to ${opts.out}`);
  }
  if (opts.json) {
    writeFile(opts.json, JSON.stringify(report, null, 2));
    console.log(`Saved JSON report to ${opts.json}`);
  }
}

main().catch((err) => {
  console.error(`Error: ${err.message || err}`);
  process.exit(1);
});
