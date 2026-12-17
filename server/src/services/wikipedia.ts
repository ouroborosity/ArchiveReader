import type { WikiFacts } from '../types.js';
import { fetchWithRetry } from './rateLimit.js';

const USER_AGENT = 'ArchiveReader/1.0 (https://localhost; local magazine rack reader)';

interface WikiSummaryResponse {
  title: string;
  description?: string;
  extract?: string;
  wikibase_item?: string;
  thumbnail?: { source: string };
  content_urls?: { desktop?: { page?: string } };
}

export interface WikiGuideResult {
  title: string;
  summary: string;
  url: string;
  thumbnail: string | null;
  wikidataId: string | null;
  facts: WikiFacts;
}

export interface MagazineGuideContext {
  iaCollection?: string | null;
  coverIdentifier?: string | null;
  issueCount?: number;
  firstYear?: number | null;
  lastYear?: number | null;
  cadence?: string;
}

const MAGAZINE_INSTANCE_QIDS = new Set([
  'Q41298', // magazine
  'Q1002697', // periodical
  'Q11032', // newspaper
  'Q1092563', // fanzine
  'Q5633421', // scientific journal
  'Q737498', // academic journal
  'Q1700470', // trade magazine
  'Q1631107', // online magazine
  'Q49850', // video game magazine
  'Q13420675', // computer magazine
  'Q1110794', // daily newspaper
  'Q1153191', // online newspaper
]);

async function fetchJson<T>(url: string): Promise<T | null> {
  try {
    const res = await fetchWithRetry(url, {
      headers: { 'User-Agent': USER_AGENT, Accept: 'application/json' },
      signal: AbortSignal.timeout(12_000),
    });
    if (!res.ok) return null;
    return (await res.json()) as T;
  } catch {
    return null;
  }
}

async function fetchWikiSummary(pageTitle: string, lang = 'en'): Promise<WikiSummaryResponse | null> {
  const slug = encodeURIComponent(pageTitle.replace(/\s+/g, '_'));
  return fetchJson<WikiSummaryResponse>(`https://${lang}.wikipedia.org/api/rest_v1/page/summary/${slug}`);
}

function isLikelyMagazineSummary(summary: WikiSummaryResponse): boolean {
  const desc = (summary.description ?? '').toLowerCase();
  const extract = (summary.extract ?? '').slice(0, 300).toLowerCase();
  return (
    desc.includes('magazine') ||
    desc.includes('periodical') ||
    desc.includes('journal') ||
    desc.includes('newspaper') ||
    desc.includes('zine') ||
    extract.includes('magazine') ||
    extract.includes('periodical')
  );
}

interface WikidataEntity {
  id: string;
  labels?: Record<string, { value: string }>;
  descriptions?: Record<string, { value: string }>;
  sitelinks?: Record<string, { title: string }>;
  claims?: Record<
    string,
    Array<{
      mainsnak?: {
        datavalue?: {
          type?: string;
          value?: unknown;
        };
      };
    }>
  >;
}

async function extractFactsFromWikidataEntity(
  entity: WikidataEntity
): Promise<{ isPeriodical: boolean; facts: WikiFacts }> {
  const claims = entity.claims ?? {};
  const getEntityIds = (prop: string): string[] => {
    const list = claims[prop] ?? [];
    const ids: string[] = [];
    for (const c of list) {
      const val = c.mainsnak?.datavalue?.value as { id?: string } | undefined;
      if (val?.id) ids.push(val.id);
    }
    return ids;
  };

  const getTimeYear = (prop: string): string | undefined => {
    const list = claims[prop] ?? [];
    for (const c of list) {
      const val = c.mainsnak?.datavalue?.value as { time?: string } | undefined;
      if (val?.time) {
        const m = val.time.match(/^[+-]?(\d{4})/);
        if (m) return m[1];
      }
    }
    return undefined;
  };

  const getString = (prop: string): string | undefined => {
    const list = claims[prop] ?? [];
    for (const c of list) {
      const val = c.mainsnak?.datavalue?.value;
      if (typeof val === 'string') return val;
    }
    return undefined;
  };

  const instanceIds = getEntityIds('P31');
  const isPeriodical = instanceIds.some((id) => MAGAZINE_INSTANCE_QIDS.has(id));

  const publisherIds = getEntityIds('P123');
  const countryIds = getEntityIds('P495');
  const freqIds = getEntityIds('P2896');
  const genreIds = [...getEntityIds('P136'), ...getEntityIds('P921')];
  const langIds = getEntityIds('P407');
  const prevIds = getEntityIds('P155');
  const nextIds = getEntityIds('P156');

  const allLinkedIds = Array.from(
    new Set([...publisherIds, ...countryIds, ...freqIds, ...genreIds, ...langIds, ...prevIds, ...nextIds])
  ).slice(0, 40);

  const labelMap = new Map<string, string>();
  if (allLinkedIds.length > 0) {
    const labelsUrl = `https://www.wikidata.org/w/api.php?action=wbgetentities&ids=${allLinkedIds.join(
      '|'
    )}&props=labels&languages=en&format=json`;
    const labelsData = await fetchJson<{ entities?: Record<string, WikidataEntity> }>(labelsUrl);
    for (const [id, ent] of Object.entries(labelsData?.entities ?? {})) {
      const lbl = ent.labels?.en?.value;
      if (lbl) labelMap.set(id, lbl);
    }
  }

  const resolve = (ids: string[]) =>
    ids.map((id) => labelMap.get(id)).filter((v): v is string => Boolean(v));

  const facts: WikiFacts = {
    publisher: resolve(publisherIds).slice(0, 3),
    country: resolve(countryIds).slice(0, 2),
    inception: getTimeYear('P571'),
    dissolved: getTimeYear('P576'),
    frequency: resolve(freqIds)[0],
    genre: resolve(genreIds).slice(0, 4),
    issn: getString('P236'),
    language: resolve(langIds)[0],
    precededBy: resolve(prevIds).slice(0, 2),
    succeededBy: resolve(nextIds).slice(0, 2),
  };

  return { isPeriodical, facts };
}

async function fetchWikidataFacts(
  qid: string
): Promise<{ isPeriodical: boolean; facts: WikiFacts }> {
  const url = `https://www.wikidata.org/w/api.php?action=wbgetentities&ids=${encodeURIComponent(
    qid
  )}&props=claims&format=json`;
  const data = await fetchJson<{ entities?: Record<string, WikidataEntity> }>(url);
  const entity = data?.entities?.[qid];
  if (!entity?.claims) {
    return { isPeriodical: false, facts: {} };
  }
  return extractFactsFromWikidataEntity(entity);
}

export async function searchWikipediaCandidates(
  query: string
): Promise<Array<{ title: string; snippet: string }>> {
  const url = `https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch=${encodeURIComponent(
    query
  )}&srlimit=6&format=json`;
  const data = await fetchJson<{
    query?: { search?: Array<{ title: string; snippet: string }> };
  }>(url);
  return (data?.query?.search ?? []).map((s) => ({
    title: s.title,
    snippet: s.snippet.replace(/<[^>]+>/g, ''),
  }));
}

export async function fetchWikipediaByTitle(title: string): Promise<WikiGuideResult | null> {
  const summary = await fetchWikiSummary(title);
  if (!summary || !summary.extract) return null;

  let facts: WikiFacts = { source: 'wikipedia' };
  if (summary.wikibase_item) {
    const wd = await fetchWikidataFacts(summary.wikibase_item);
    facts = { ...wd.facts, source: 'wikipedia' };
  }

  return {
    title: summary.title,
    summary: summary.extract,
    url:
      summary.content_urls?.desktop?.page ??
      `https://en.wikipedia.org/wiki/${encodeURIComponent(summary.title.replace(/\s+/g, '_'))}`,
    thumbnail: summary.thumbnail?.source ?? null,
    wikidataId: summary.wikibase_item ?? null,
    facts,
  };
}

// Tier 2: Multilingual Wikidata search + native-language Wikipedia summary
async function tryWikidataMultilingual(seriesName: string): Promise<WikiGuideResult | null> {
  const searchUrl = `https://www.wikidata.org/w/api.php?action=wbsearchentities&search=${encodeURIComponent(
    seriesName
  )}&language=en&limit=5&format=json`;
  const searchData = await fetchJson<{ search?: Array<{ id: string }> }>(searchUrl);
  const qids = (searchData?.search ?? []).map((s) => s.id).filter(Boolean);
  if (qids.length === 0) return null;

  const entUrl = `https://www.wikidata.org/w/api.php?action=wbgetentities&ids=${qids.join(
    '|'
  )}&props=claims|labels|descriptions|sitelinks&format=json`;
  const entData = await fetchJson<{ entities?: Record<string, WikidataEntity> }>(entUrl);
  const entities = entData?.entities ?? {};

  for (const qid of qids) {
    const ent = entities[qid];
    if (!ent) continue;
    const { isPeriodical, facts } = await extractFactsFromWikidataEntity(ent);
    const enDesc = (ent.descriptions?.en?.value ?? '').toLowerCase();
    const looksLikePeriodical =
      isPeriodical ||
      enDesc.includes('magazine') ||
      enDesc.includes('newspaper') ||
      enDesc.includes('periodical') ||
      enDesc.includes('gazette') ||
      enDesc.includes('journal');
    if (!looksLikePeriodical) continue;

    // Prefer enwiki, then major European/Asian Wikipedias
    const sitelinks = ent.sitelinks ?? {};
    const langOrder = ['en', 'es', 'fr', 'it', 'de', 'pt', 'nl', 'ja'];
    for (const lang of langOrder) {
      const link = sitelinks[`${lang}wiki`];
      if (!link?.title) continue;
      const sum = await fetchWikiSummary(link.title, lang);
      if (sum?.extract) {
        return {
          title: sum.title,
          summary: sum.extract,
          url:
            sum.content_urls?.desktop?.page ??
            `https://${lang}.wikipedia.org/wiki/${encodeURIComponent(sum.title.replace(/\s+/g, '_'))}`,
          thumbnail: sum.thumbnail?.source ?? null,
          wikidataId: qid,
          facts: { ...facts, source: 'wikidata' },
        };
      }
    }

    const label = ent.labels?.en?.value ?? Object.values(ent.labels ?? {})[0]?.value ?? seriesName;
    const desc = ent.descriptions?.en?.value ?? Object.values(ent.descriptions ?? {})[0]?.value;
    if (desc || facts.publisher?.length || facts.country?.length) {
      return {
        title: label,
        summary: desc
          ? `${label} — ${desc}.`
          : `${label} is a periodical cataloged on Wikidata.`,
        url: `https://www.wikidata.org/wiki/${qid}`,
        thumbnail: null,
        wikidataId: qid,
        facts: { ...facts, source: 'wikidata' },
      };
    }
  }

  return null;
}

function asStrArray(val: string | string[] | undefined): string[] {
  if (!val) return [];
  return Array.isArray(val) ? val : [val];
}

function cleanIaHtml(raw: string): string {
  return raw.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();
}

// Tier 3 & 4: Internet Archive metadata + synthesized fallback
async function fetchArchiveOrSynthesizedGuide(
  seriesName: string,
  context: MagazineGuideContext
): Promise<WikiGuideResult> {
  const targetId = context.iaCollection || context.coverIdentifier;
  let iaDesc = '';
  let publishers: string[] = [];
  let subjects: string[] = [];
  let language: string | undefined;

  if (targetId) {
    const meta = await fetchJson<{
      metadata?: {
        description?: string | string[];
        publisher?: string | string[];
        creator?: string | string[];
        subject?: string | string[];
        language?: string | string[];
      };
    }>(`https://archive.org/metadata/${encodeURIComponent(targetId)}`);

    const m = meta?.metadata;
    if (m) {
      const rawDesc = asStrArray(m.description)[0];
      if (rawDesc) iaDesc = cleanIaHtml(rawDesc);
      publishers = asStrArray(m.publisher).concat(asStrArray(m.creator)).slice(0, 2);
      subjects = asStrArray(m.subject)
        .flatMap((s) => s.split(/[;,]/))
        .map((s) => s.trim())
        .filter((s) => s.length >= 2 && s.length <= 40 && !/magazine_rack/i.test(s))
        .slice(0, 4);
      language = asStrArray(m.language)[0];
    }
  }

  if (iaDesc.length >= 40) {
    const trimmedDesc = iaDesc.length > 520 ? `${iaDesc.slice(0, 517)}...` : iaDesc;
    return {
      title: seriesName,
      summary: trimmedDesc,
      url: targetId
        ? `https://archive.org/details/${encodeURIComponent(targetId)}`
        : 'https://archive.org/details/magazine_rack',
      thumbnail: null,
      wikidataId: null,
      facts: {
        publisher: publishers,
        genre: subjects,
        language,
        source: 'archive',
      },
    };
  }

  // Tier 4: Synthesized factual summary
  const count = context.issueCount ?? 0;
  const span =
    context.firstYear && context.lastYear && context.lastYear !== context.firstYear
      ? `spanning ${context.firstYear}–${context.lastYear}`
      : context.firstYear
      ? `from ${context.firstYear}`
      : '';
  const parts: string[] = [
    `${seriesName} is a publication archived in Internet Archive's Magazine Rack with ${count} ${
      count === 1 ? 'issue' : 'issues'
    }${span ? ` ${span}` : ''}.`,
  ];
  if (publishers.length > 0) {
    parts.push(`Published by ${publishers.join(', ')}.`);
  }
  if (subjects.length > 0) {
    parts.push(`Topics include ${subjects.join(', ')}.`);
  }

  return {
    title: seriesName,
    summary: parts.join(' '),
    url: targetId
      ? `https://archive.org/details/${encodeURIComponent(targetId)}`
      : 'https://archive.org/details/magazine_rack',
    thumbnail: null,
    wikidataId: null,
    facts: {
      publisher: publishers,
      genre: subjects,
      language,
      source: 'synthesized',
    },
  };
}

export async function fetchMagazineGuide(
  seriesName: string,
  context: MagazineGuideContext = {}
): Promise<WikiGuideResult> {
  const cleanName = seriesName.replace(/\s*\([^)]*\)\s*/g, ' ').trim();
  const baseWithoutMag = cleanName.replace(/\s+magazine$/i, '').trim();

  // Tier 1: Direct English Wikipedia + Wikidata verification
  const directCandidates = Array.from(
    new Set([`${baseWithoutMag} (magazine)`, cleanName, `${baseWithoutMag} magazine`])
  );

  for (const candidate of directCandidates) {
    const summary = await fetchWikiSummary(candidate);
    if (!summary || !summary.extract) continue;

    if (summary.wikibase_item) {
      const wd = await fetchWikidataFacts(summary.wikibase_item);
      if (wd.isPeriodical || isLikelyMagazineSummary(summary)) {
        return {
          title: summary.title,
          summary: summary.extract,
          url:
            summary.content_urls?.desktop?.page ??
            `https://en.wikipedia.org/wiki/${encodeURIComponent(summary.title.replace(/\s+/g, '_'))}`,
          thumbnail: summary.thumbnail?.source ?? null,
          wikidataId: summary.wikibase_item,
          facts: { ...wd.facts, source: 'wikipedia' },
        };
      }
    } else if (isLikelyMagazineSummary(summary)) {
      return {
        title: summary.title,
        summary: summary.extract,
        url:
          summary.content_urls?.desktop?.page ??
          `https://en.wikipedia.org/wiki/${encodeURIComponent(summary.title.replace(/\s+/g, '_'))}`,
        thumbnail: summary.thumbnail?.source ?? null,
        wikidataId: null,
        facts: { source: 'wikipedia' },
      };
    }
  }

  // English Wikipedia search fallback
  const searchHits = await searchWikipediaCandidates(`${baseWithoutMag} magazine`);
  for (const hit of searchHits.slice(0, 3)) {
    const summary = await fetchWikiSummary(hit.title);
    if (!summary || !summary.extract) continue;
    if (summary.wikibase_item) {
      const wd = await fetchWikidataFacts(summary.wikibase_item);
      if (wd.isPeriodical || isLikelyMagazineSummary(summary)) {
        return {
          title: summary.title,
          summary: summary.extract,
          url:
            summary.content_urls?.desktop?.page ??
            `https://en.wikipedia.org/wiki/${encodeURIComponent(summary.title.replace(/\s+/g, '_'))}`,
          thumbnail: summary.thumbnail?.source ?? null,
          wikidataId: summary.wikibase_item,
          facts: { ...wd.facts, source: 'wikipedia' },
        };
      }
    }
  }

  // Tier 2: Multilingual Wikidata + native Wikipedia
  const wdGuide = await tryWikidataMultilingual(cleanName);
  if (wdGuide) return wdGuide;

  // Tier 3 & 4: Internet Archive metadata or synthesized summary
  return fetchArchiveOrSynthesizedGuide(seriesName, context);
}
