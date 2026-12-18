import type { ParsedIssue, RawIAItem } from './types.js';

const UMBRELLA_COLLECTIONS = new Set([
  'magazine_rack',
  'texts',
  'folkscanomy',
  'folkscanomy_electronics',
  'folkscanomy_computer',
  'folkscanomy_science',
  'folkscanomy_gaming',
  'computer-magazine-archive',
  'computermagazines',
  'additional_collections',
  'opensource',
  'community',
  'inlibrary',
  'printdisabled',
  'internetarchivebooks',
  'americana',
  'periodicals',
  'magazines',
  'vintage_magazines',
  'pulp_magazine_archive',
  'pulpmagazinearchive',
  'comics',
  'zine_world',
  'zines',
  'magazine_contributions',
  'retrocomputing',
  'videogames',
  'computer_history',
  'scanning_center',
  'toronto',
  'bostonpubliclibrary',
  'library_of_congress',
  'cinemamagazinesmisc',
  'magazine_packs',
]);

const MONTH_MAP: Record<string, number> = {
  // English
  jan: 1, january: 1,
  feb: 2, february: 2,
  mar: 3, march: 3,
  apr: 4, april: 4,
  may: 5,
  jun: 6, june: 6,
  jul: 7, july: 7,
  aug: 8, august: 8,
  sep: 9, sept: 9, september: 9,
  oct: 10, october: 10,
  nov: 11, november: 11,
  dec: 12, december: 12,
  // Spanish
  enero: 1, ene: 1,
  febrero: 2,
  marzo: 3,
  abril: 4, abr: 4,
  mayo: 5,
  junio: 6,
  julio: 7,
  agosto: 8, ago: 8,
  septiembre: 9, setiembre: 9,
  octubre: 10,
  noviembre: 11,
  diciembre: 12, dic: 12,
  // French
  janvier: 1, janv: 1,
  fevrier: 2, février: 2, fevr: 2, févr: 2,
  mars: 3,
  avril: 4, avr: 4,
  mai: 5,
  juin: 6,
  juillet: 7, juil: 7,
  aout: 8, août: 8,
  septembre: 9,
  octobre: 10,
  novembre: 11,
  decembre: 12, décembre: 12,
  // Italian
  gennaio: 1, gen: 1,
  febbraio: 2,
  marzo_it: 3,
  aprile: 4,
  maggio: 5,
  giugno: 6, giu: 6,
  luglio: 7, lug: 7,
  ottobre: 10, ott: 10,
  dicembre: 12,
  // German
  januar: 1,
  februar: 2,
  maerz: 3, märz: 3,
  juni: 6,
  juli: 7,
  oktober: 10, okt: 10,
  dezember: 12, dez: 12,
};

const SEASON_MAP: Record<string, { start: number; end: number }> = {
  spring: { start: 3, end: 5 },
  summer: { start: 6, end: 8 },
  fall: { start: 9, end: 11 },
  autumn: { start: 9, end: 11 },
  winter: { start: 12, end: 12 },
};

const MONTH_NAMES_ALT = Object.keys(MONTH_MAP)
  .filter((k) => !k.includes('_'))
  .sort((a, b) => b.length - a.length)
  .join('|');
const SEASON_NAMES_ALT = Object.keys(SEASON_MAP).join('|');

const SPECIAL_PATTERNS: Array<{ regex: RegExp; label: string }> = [
  { regex: /\bbuyer'?s\s+guide\b/i, label: "Buyer's Guide" },
  { regex: /\bannual\b/i, label: 'Annual' },
  { regex: /\byearbook\b/i, label: 'Yearbook' },
  { regex: /\bspecial\s*(?:issue|edition)?\b/i, label: 'Special' },
  { regex: /\bsupplemento?\b/i, label: 'Supplement' },
  { regex: /\bholiday\s*(?:issue|special|guide)?\b/i, label: 'Holiday' },
  { regex: /\balmanac\b/i, label: 'Almanac' },
  { regex: /\bhandbook\b/i, label: 'Handbook' },
  { regex: /\bindex\b/i, label: 'Index' },
];

const PLATFORM_WORD_BEFORE_NUMBER = /\b(?:commodore|nintendo|atari|windows|zzap|xbox|playstation|os|mac|pc)$/i;

const IGNORED_LANGUAGE_CODES = new Set([
  'und', 'zxx', 'mul', 'mis', 'qaa', 'none', 'unknown', 'n/a',
]);

const LANGUAGE_MAP: Record<string, string> = {
  eng: 'English', en: 'English', english: 'English',
  spa: 'Spanish', es: 'Spanish', spanish: 'Spanish', español: 'Spanish',
  fre: 'French', fra: 'French', fr: 'French', french: 'French', français: 'French',
  ita: 'Italian', it: 'Italian', italian: 'Italian', italiano: 'Italian',
  ger: 'German', deu: 'German', de: 'German', german: 'German', deutsch: 'German',
  por: 'Portuguese', pt: 'Portuguese', portuguese: 'Portuguese', português: 'Portuguese',
  dut: 'Dutch', nld: 'Dutch', nl: 'Dutch', dutch: 'Dutch', nederlands: 'Dutch',
  rus: 'Russian', ru: 'Russian', russian: 'Russian',
  jpn: 'Japanese', ja: 'Japanese', japanese: 'Japanese',
  chi: 'Chinese', zho: 'Chinese', zh: 'Chinese', chinese: 'Chinese',
  kor: 'Korean', ko: 'Korean', korean: 'Korean',
  pol: 'Polish', pl: 'Polish', polish: 'Polish',
  swe: 'Swedish', sv: 'Swedish', swedish: 'Swedish',
  nor: 'Norwegian', nob: 'Norwegian', nno: 'Norwegian', no: 'Norwegian', norwegian: 'Norwegian',
  dan: 'Danish', da: 'Danish', danish: 'Danish',
  fin: 'Finnish', fi: 'Finnish', finnish: 'Finnish',
  hun: 'Hungarian', hu: 'Hungarian', hungarian: 'Hungarian',
  cze: 'Czech', ces: 'Czech', cs: 'Czech', czech: 'Czech',
  slo: 'Slovak', slk: 'Slovak', sk: 'Slovak', slovak: 'Slovak',
  rum: 'Romanian', ron: 'Romanian', ro: 'Romanian', romanian: 'Romanian',
  gre: 'Greek', ell: 'Greek', el: 'Greek', greek: 'Greek',
  tur: 'Turkish', tr: 'Turkish', turkish: 'Turkish',
  scr: 'Croatian', hrv: 'Croatian', hr: 'Croatian', croatian: 'Croatian',
  scc: 'Serbian', srp: 'Serbian', sr: 'Serbian', serbian: 'Serbian',
  bos: 'Bosnian', bs: 'Bosnian',
  slv: 'Slovenian', sl: 'Slovenian',
  ukr: 'Ukrainian', uk: 'Ukrainian',
  bul: 'Bulgarian', bg: 'Bulgarian',
  bel: 'Belarusian', be: 'Belarusian',
  lit: 'Lithuanian', lt: 'Lithuanian',
  lav: 'Latvian', lv: 'Latvian',
  est: 'Estonian', et: 'Estonian',
  alb: 'Albanian', sqi: 'Albanian', sq: 'Albanian',
  arm: 'Armenian', hye: 'Armenian', hy: 'Armenian',
  baq: 'Basque', eus: 'Basque', eu: 'Basque',
  cat: 'Catalan', ca: 'Catalan',
  glg: 'Galician', gl: 'Galician',
  geo: 'Georgian', kat: 'Georgian', ka: 'Georgian',
  ice: 'Icelandic', isl: 'Icelandic', is: 'Icelandic',
  gle: 'Irish', ga: 'Irish',
  lat: 'Latin', la: 'Latin',
  mac: 'Macedonian', mkd: 'Macedonian', mk: 'Macedonian',
  mlt: 'Maltese', mt: 'Maltese',
  wel: 'Welsh', cym: 'Welsh', cy: 'Welsh',
  yid: 'Yiddish', yi: 'Yiddish',
  epo: 'Esperanto', eo: 'Esperanto',
  ara: 'Arabic', ar: 'Arabic', arabic: 'Arabic',
  heb: 'Hebrew', he: 'Hebrew', hebrew: 'Hebrew',
  per: 'Persian', fas: 'Persian', fa: 'Persian', persian: 'Persian',
  amh: 'Amharic', am: 'Amharic',
  afr: 'Afrikaans', af: 'Afrikaans',
  swa: 'Swahili', sw: 'Swahili',
  tam: 'Tamil', ta: 'Tamil', tamil: 'Tamil',
  hin: 'Hindi', hi: 'Hindi', hindi: 'Hindi',
  urd: 'Urdu', ur: 'Urdu', urdu: 'Urdu',
  ben: 'Bengali', bn: 'Bengali', bengali: 'Bengali',
  guj: 'Gujarati', gu: 'Gujarati', gujarati: 'Gujarati',
  mar: 'Marathi', mr: 'Marathi',
  kan: 'Kannada', kn: 'Kannada',
  mal: 'Malayalam', ml: 'Malayalam',
  pan: 'Punjabi', pa: 'Punjabi',
  ori: 'Odia', or: 'Odia',
  asm: 'Assamese', as: 'Assamese',
  san: 'Sanskrit', sa: 'Sanskrit',
  tel: 'Telugu', te: 'Telugu',
  nep: 'Nepali', ne: 'Nepali',
  sin: 'Sinhala', si: 'Sinhala',
  ind: 'Indonesian', id: 'Indonesian', indonesian: 'Indonesian',
  may: 'Malay', msa: 'Malay', ms: 'Malay',
  tgl: 'Tagalog', fil: 'Tagalog', tl: 'Tagalog',
  hil: 'Hiligaynon',
  vie: 'Vietnamese', vi: 'Vietnamese',
  tha: 'Thai', th: 'Thai',
  bur: 'Burmese', mya: 'Burmese', my: 'Burmese',
  khm: 'Khmer', km: 'Khmer',
  lao: 'Lao', lo: 'Lao',
  tib: 'Tibetan', bod: 'Tibetan', bo: 'Tibetan',
  aze: 'Azerbaijani', az: 'Azerbaijani',
  kaz: 'Kazakh', kk: 'Kazakh',
  uzb: 'Uzbek', uz: 'Uzbek',
  mon: 'Mongolian', mn: 'Mongolian',
};

const languageDisplayNames =
  typeof Intl !== 'undefined' && typeof Intl.DisplayNames === 'function'
    ? new Intl.DisplayNames(['en'], { type: 'language' })
    : null;

const COLLECTION_TOPIC_MAP: Record<string, string> = {
  computermagazines: 'Computers',
  'computer-magazine-archive': 'Computers',
  folkscanomy_computer: 'Computers',
  retrocomputing: 'Computers',
  folkscanomy_electronics: 'Electronics',
  folkscanomy_science: 'Science',
  folkscanomy_gaming: 'Video Games',
  videogames: 'Video Games',
  cinemamagazinesmisc: 'Cinema & Film',
  pulp_magazine_archive: 'Pulp Fiction',
  pulpmagazinearchive: 'Pulp Fiction',
  comics: 'Comics',
  zine_world: 'Zines',
  zines: 'Zines',
};

export function normalizeLanguage(raw?: string | string[]): string | null {
  const first = asArray(raw)[0]
    ?.trim()
    .toLowerCase()
    .replace(/\s*\([^)]*\)\s*/g, '')
    .replace(/-(?:handwritten|ocr)$/i, '')
    .trim();
  if (!first || IGNORED_LANGUAGE_CODES.has(first)) return null;
  const mapped = LANGUAGE_MAP[first];
  if (mapped) return mapped;
  if (/^[a-z]{2,3}$/.test(first) && languageDisplayNames) {
    try {
      const resolved = languageDisplayNames.of(first);
      if (resolved && resolved.toLowerCase() !== first) return resolved;
    } catch {
      // ignore invalid ISO code
    }
  }
  return first.length >= 3 ? first[0].toUpperCase() + first.slice(1) : null;
}

export function extractTopics(rawSubject?: string | string[], collections: string[] = []): string[] {
  const out = new Set<string>();
  for (const col of collections) {
    const mapped = COLLECTION_TOPIC_MAP[col.toLowerCase().trim()];
    if (mapped) out.add(mapped);
  }
  for (const subj of asArray(rawSubject)) {
    for (const part of subj.split(/[;,]/)) {
      const clean = part.trim();
      if (clean.length >= 3 && clean.length <= 36 && !/magazine_rack/i.test(clean)) {
        out.add(clean);
        if (out.size >= 5) return Array.from(out);
      }
    }
  }
  return Array.from(out).slice(0, 5);
}

export function slugify(text: string): string {
  return (
    text
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .toLowerCase()
      .replace(/&/g, ' and ')
      .replace(/['’]/g, '')
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'uncategorized'
  );
}

export function computeSeriesSlug(seriesName: string): string {
  let base = seriesName
    .trim()
    .replace(/^(the|a|an)\s+/i, '')
    .replace(/\bscience\s*(?:&|and)\s*fiction\b/gi, 'science fiction');

  // Strip trailing standalone "magazine"/"mag"
  // when NOT preceded by "the"
  const magSuffix = base.match(/^(.*?)\s+(?:magazine|mag)$/i);
  if (magSuffix && !/\bthe$/i.test(magSuffix[1]) && magSuffix[1].trim().length >= 3) {
    base = magSuffix[1].trim();
  }

  return slugify(base);
}

export function humanizeCollectionId(collectionId: string): string {
  return collectionId
    .replace(/[-_]+/g, ' ')
    .replace(/\bmagazine\b/i, '')
    .trim()
    .replace(/\b\w/g, (c) => c.toUpperCase());
}

function asArray(val: string | string[] | undefined): string[] {
  if (!val) return [];
  return Array.isArray(val) ? val : [val];
}

function asString(val: string | string[] | undefined): string {
  if (!val) return '';
  return Array.isArray(val) ? (val[0] ?? '') : val;
}

export function pickSpecificCollection(collections: string[]): string | null {
  for (const col of collections) {
    const lower = col.toLowerCase().trim();
    if (!lower) continue;
    if (UMBRELLA_COLLECTIONS.has(lower)) continue;
    if (lower.startsWith('folkscanomy_') || lower.startsWith('fav-')) continue;
    return col;
  }
  return null;
}

function parseRawDate(rawDate: string | null): {
  year: number | null;
  month: number | null;
  day: number | null;
  isPlaceholderJan1: boolean;
} {
  if (!rawDate) {
    return { year: null, month: null, day: null, isPlaceholderJan1: false };
  }
  const isoMatch = rawDate.match(/^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?/);
  if (isoMatch) {
    const year = Number(isoMatch[1]);
    const month = isoMatch[2] ? Number(isoMatch[2]) : null;
    const day = isoMatch[3] ? Number(isoMatch[3]) : null;
    if (year >= 1850 && year <= 2030) {
      const validMonth = month && month >= 1 && month <= 12 ? month : null;
      const validDay = day && day >= 1 && day <= 31 ? day : null;
      const isPlaceholderJan1 = validMonth === 1 && validDay === 1;
      return { year, month: validMonth, day: validDay, isPlaceholderJan1 };
    }
  }
  const yearOnly = rawDate.match(/\b(1[89]\d{2}|20[0-2]\d)\b/);
  if (yearOnly) {
    return { year: Number(yearOnly[1]), month: null, day: null, isPlaceholderJan1: false };
  }
  return { year: null, month: null, day: null, isPlaceholderJan1: false };
}

function normalizeTitleForParsing(rawTitle: string): string {
  let title = rawTitle;
  if (title.includes('_') && !title.includes(' ')) {
    title = title.replace(/_+/g, ' ').trim();
  }
  if (!title.includes(' ') && (/(?:1[89]\d{2}|20[0-2]\d)/.test(title) || /[vV]\d+[nNiI]\d+/.test(title))) {
    title = title
      .replace(/([a-z])([A-Z])/g, '$1 $2')
      .replace(/([A-Za-z])(1[89]\d{2}|20[0-2]\d)/g, '$1 $2')
      .replace(/(\d)([vV]\d+[nNiI]\d+)/g, '$1 $2')
      .trim();
  }
  return title;
}

function extractPublicationName(title: string): string {
  const markerPatterns: Array<{ re: RegExp; minIndex?: number }> = [
    { re: /\b[vn](?:ol)?\.?\s*0*\d{1,3}\s*[ni#](?:o|ss|um)?\.?\s*0*\d{1,4}\b/i },
    { re: /\bV\.?\s*0*\d{1,3}\.0*\d{1,4}\b/i },
    { re: /\b[vn]0*\d{1,4}(?:\s*[-/&]\s*[vn]?0*\d{1,4})?(?=\s*[-–—:(]|\s*$)/i },
    { re: /\b(?:Vol(?:ume)?|Tomo|Tome|V)\.?\s*0*\d{1,4}\b/i },
    {
      re: /(?:\b(?:Issue|Iss|No|Nr|N[úu]mero|N[º°]|Heft|Number)\.?\s*[:#]?\s*|\bN\.\s*[:#]?\s*|\bN(?=\d)|#\s*)0*\d{1,4}\b/i,
    },
    { re: /\b(1[89]\d{2}|20[0-2]\d)(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])\b/ },
    { re: /\b(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])(1[89]\d{2}|20[0-2]\d)\b/ },
    { re: new RegExp(`\\b(${MONTH_NAMES_ALT})\\.?\\s*[\\/-]\\s*(${MONTH_NAMES_ALT})\\b`, 'i') },
    {
      re: new RegExp(
        `\\b(${MONTH_NAMES_ALT})\\.?(?:\\s+\\d{1,2},?)?(?:\\s*,?\\s*(1[89]\\d{2}|20[0-2]\\d))\\b`,
        'i'
      ),
    },
    { re: new RegExp(`(?:^|[-–—,(])\\s*(${MONTH_NAMES_ALT})\\.?\\b`, 'i') },
    { re: new RegExp(`\\b(${SEASON_NAMES_ALT})\\s*,?\\s*(1[89]\\d{2}|20[0-2]\\d)\\b`, 'i') },
    { re: /\b(1[89]\d{2}|20[0-2]\d)[-_](0[1-9]|1[0-2])\b/ },
    { re: /\b(1[89]\d{2}|20[0-2]\d)\b/ },
    { re: /\s+(?!007\b)0\d{1,3}\b/, minIndex: 3 },
    { re: /\bbuyer'?s\s+guide\b/i },
    { re: /\bannual\b/i },
    { re: /\byearbook\b/i },
    { re: /\bspecial\s*(?:issue|edition)?\b/i },
    { re: /\bsupplemento?\b/i },
  ];

  let earliestIdx = title.length;
  for (const { re, minIndex = 2 } of markerPatterns) {
    const m = title.match(re);
    if (m && m.index !== undefined && m.index >= minIndex && m.index < earliestIdx) {
      earliestIdx = m.index;
    }
  }

  let candidate = title.slice(0, earliestIdx);

  // Clean parenthetical scan/region tags and trailing separators
  candidate = candidate
    .replace(/\([^)]*(?:ocr|scan|usa|uk|cover|pdf|hq|reprint|incomplete|pages)[^)]*\)/gi, ' ')
    .replace(/\[[^\]]*\]/g, ' ')
    .replace(/\(\s*\)/g, ' ')
    .replace(/[\s\-–—,:;|/([\\]+$/g, '')
    .replace(/\s{2,}/g, ' ')
    .trim();

  // Strip safe trailing bare issue number (e.g. "Platypus 89", "wild n wooly 116")
  const trailingNum = candidate.match(/\s+(\d{1,4})$/);
  if (trailingNum && trailingNum.index !== undefined && trailingNum.index >= 5) {
    const num = Number(trailingNum[1]);
    const prefix = candidate.slice(0, trailingNum.index).trim();
    const isYear = num >= 1850 && num <= 2030 && trailingNum[1].length === 4;
    if (!isYear && !PLATFORM_WORD_BEFORE_NUMBER.test(prefix)) {
      candidate = prefix;
    }
  }

  return candidate;
}

export function parseIAItem(item: RawIAItem): ParsedIssue {
  const rawTitle = (asString(item.title) || item.identifier).trim();
  const title = normalizeTitleForParsing(rawTitle);
  const rawDateStr = asString(item.date).trim() || null;
  const collections = asArray(item.collection);
  const iaCollection = pickSpecificCollection(collections);

  const downloads = Number(item.downloads ?? 0) || 0;
  const accessRestricted =
    item['access-restricted-item'] === 'true' ||
    item['access-restricted-item'] === true ||
    collections.some((c) => c === 'inlibrary' || c === 'printdisabled');

  let workingTitle = title;

  // 1. Detect specials
  let isSpecial = false;
  let specialLabel: string | null = null;
  for (const sp of SPECIAL_PATTERNS) {
    if (sp.regex.test(workingTitle)) {
      isSpecial = true;
      specialLabel = sp.label;
      break;
    }
  }

  // 2. Parse 8-digit compact dates: YYYYMMDD or MMDDYYYY
  let titleMonth: number | null = null;
  let titleMonthEnd: number | null = null;
  let titleYear: number | null = null;
  let titleDay: number | null = null;

  const yyyymmdd = workingTitle.match(/\b(1[89]\d{2}|20[0-2]\d)(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])\b/);
  if (yyyymmdd) {
    titleYear = Number(yyyymmdd[1]);
    titleMonth = Number(yyyymmdd[2]);
    titleDay = Number(yyyymmdd[3]);
    workingTitle = workingTitle.replace(yyyymmdd[0], ' ');
  } else {
    const mmddyyyy = workingTitle.match(/\b(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])(1[89]\d{2}|20[0-2]\d)\b/);
    if (mmddyyyy) {
      titleMonth = Number(mmddyyyy[1]);
      titleDay = Number(mmddyyyy[2]);
      titleYear = Number(mmddyyyy[3]);
      workingTitle = workingTitle.replace(mmddyyyy[0], ' ');
    }
  }

  // 3. Parse combined months e.g. "Jul/Aug 1985"
  if (titleMonth === null) {
    const combinedMonthRe = new RegExp(
      `\\b(${MONTH_NAMES_ALT})\\.?\\s*[\\/-]\\s*(${MONTH_NAMES_ALT})\\.?(?:\\s*,?\\s*(1[89]\\d{2}|20[0-2]\\d))?\\b`,
      'i'
    );
    const combinedMatch = workingTitle.match(combinedMonthRe);
    if (combinedMatch) {
      titleMonth = MONTH_MAP[combinedMatch[1].toLowerCase()] ?? null;
      titleMonthEnd = MONTH_MAP[combinedMatch[2].toLowerCase()] ?? null;
      if (combinedMatch[3]) {
        titleYear = Number(combinedMatch[3]);
      }
      workingTitle = workingTitle.replace(combinedMatch[0], ' ');
    }
  }

  // 4. Parse single month + optional day + optional year
  if (titleMonth === null) {
    const monthYearRe = new RegExp(
      `\\b(${MONTH_NAMES_ALT})\\.?(?:\\s+(\\d{1,2}),?)?(?:\\s*,?\\s*(1[89]\\d{2}|20[0-2]\\d))?\\b`,
      'i'
    );
    const mMatch = workingTitle.match(monthYearRe);
    if (mMatch) {
      titleMonth = MONTH_MAP[mMatch[1].toLowerCase()] ?? null;
      if (mMatch[3]) {
        titleYear = Number(mMatch[3]);
      }
      if (mMatch[3] || /[-–—,(]\s*$/.test(workingTitle.slice(0, mMatch.index ?? 0))) {
        workingTitle = workingTitle.replace(mMatch[0], ' ');
      }
    }
  }

  // 5. Parse season if still no month
  if (titleMonth === null) {
    const seasonRe = new RegExp(
      `\\b(${SEASON_NAMES_ALT})(?:\\s*,?\\s*(1[89]\\d{2}|20[0-2]\\d))?\\b`,
      'i'
    );
    const sMatch = workingTitle.match(seasonRe);
    if (sMatch) {
      const season = SEASON_MAP[sMatch[1].toLowerCase()];
      if (season) {
        titleMonth = season.start;
        titleMonthEnd = season.end;
      }
      if (sMatch[2]) {
        titleYear = Number(sMatch[2]);
      }
      workingTitle = workingTitle.replace(sMatch[0], ' ');
    }
  }

  // 6. Parse YYYY-MM, YYYY_MM, or YYYY MM (at end or before delimiter)
  if (titleMonth === null) {
    const ymMatch = workingTitle.match(
      /\b(1[89]\d{2}|20[0-2]\d)(?:[-_](0[1-9]|1[0-2])\b|\s+(0[1-9]|1[0-2])(?=\s*$|\s*[-–—,)(\]]))/
    );
    if (ymMatch) {
      titleYear = Number(ymMatch[1]);
      titleMonth = Number(ymMatch[2] ?? ymMatch[3]);
      workingTitle = workingTitle.replace(ymMatch[0], ' ');
    }
  }

  // Fallback: check identifier for YYYY-MM or YYYY_MM
  if (titleMonth === null) {
    const idYm = item.identifier.match(/(?:^|[^0-9])(1[89]\d{2}|20[0-2]\d)[-_](0[1-9]|1[0-2])(?:[^0-9]|$)/);
    if (idYm) {
      const idYear = Number(idYm[1]);
      if (titleYear === null || titleYear === idYear) {
        titleYear = titleYear ?? idYear;
        titleMonth = Number(idYm[2]);
      }
    }
  }

  // 7. Parse standalone year in title
  if (titleYear === null) {
    const yMatch = workingTitle.match(/\b(1[89]\d{2}|20[0-2]\d)\b/);
    if (yMatch) {
      titleYear = Number(yMatch[1]);
      workingTitle = workingTitle.replace(yMatch[0], ' ');
    }
  }

  // 8. Parse Volume & Issue number
  let volume: number | null = null;
  let issueNumber: number | null = null;
  let issueNumberEnd: number | null = null;

  const compactVolIssue = workingTitle.match(
    /\b[vn](?:ol)?\.?\s*0*(\d{1,3})\s*[ni#](?:o|ss|um)?\.?\s*0*(\d{1,4})(?:\s*[-/&]\s*(?:[ni#]\.?\s*)?0*(\d{1,4}))?\b/i
  );
  const dotVolIssue = !compactVolIssue
    ? workingTitle.match(/\bV\.?\s*0*(\d{1,3})\.0*(\d{1,4})\b/i)
    : null;

  if (compactVolIssue) {
    volume = Number(compactVolIssue[1]);
    issueNumber = Number(compactVolIssue[2]);
    if (compactVolIssue[3]) issueNumberEnd = Number(compactVolIssue[3]);
  } else if (dotVolIssue) {
    volume = Number(dotVolIssue[1]);
    issueNumber = Number(dotVolIssue[2]);
  } else {
    const volMatch = workingTitle.match(/\b(?:Vol(?:ume)?|Tomo|Tome|V)\.?\s*0*(\d{1,4})\b/i);
    if (volMatch) {
      volume = Number(volMatch[1]);
    }

    const issueMatch = workingTitle.match(
      /(?:\b(?:Issue|Iss|No|Nr|N[úu]mero|N[º°]|Heft|Number)\.?\s*[:#]?\s*|\bN\.\s*[:#]?\s*|\bN(?=\d)|#\s*)0*(\d{1,4})(?:\s*[-/&]\s*0*(\d{1,4}))?\b/i
    );
    if (issueMatch) {
      const candidate = Number(issueMatch[1]);
      if (!(candidate >= 1900 && candidate <= 2030 && issueMatch[1].length === 4)) {
        issueNumber = candidate;
        if (issueMatch[2]) issueNumberEnd = Number(issueMatch[2]);
      }
    } else {
      const zeroPadded = workingTitle.match(/\s+(?!007\b)0(\d{1,3})\b/);
      if (zeroPadded && zeroPadded.index !== undefined && zeroPadded.index >= 3) {
        issueNumber = Number(zeroPadded[1]);
      } else {
        const trailingNum = workingTitle.trim().match(/\s+(\d{1,4})$/);
        if (trailingNum && trailingNum.index !== undefined && trailingNum.index >= 5) {
          const num = Number(trailingNum[1]);
          const prefix = workingTitle.trim().slice(0, trailingNum.index).trim();
          const isYear = num >= 1850 && num <= 2030 && trailingNum[1].length === 4;
          if (!isYear && !PLATFORM_WORD_BEFORE_NUMBER.test(prefix)) {
            issueNumber = num;
          }
        }
      }
    }
  }

  // Reconcile date from rawDate and title
  const rawParsed = parseRawDate(rawDateStr);
  const pubYear = titleYear ?? rawParsed.year;
  let pubMonth: number | null = null;
  if (titleMonth !== null) {
    pubMonth = titleMonth;
  } else if (rawParsed.month !== null && !rawParsed.isPlaceholderJan1) {
    pubMonth = rawParsed.month;
  } else if (rawParsed.month !== null && rawParsed.isPlaceholderJan1 && titleYear === null) {
    pubMonth = rawParsed.month;
  }

  const pubMonthEnd = titleMonthEnd && titleMonthEnd !== pubMonth ? titleMonthEnd : null;
  const pubDay = titleDay ?? (rawParsed.isPlaceholderJan1 ? null : rawParsed.day);

  // 9. Publication-first series extraction
  const extracted = extractPublicationName(title);
  let seriesName: string;
  let seriesSlug: string;

  if (extracted.length >= 2 && !/^\d+$/.test(extracted)) {
    seriesName = extracted;
    seriesSlug = computeSeriesSlug(extracted);
  } else if (iaCollection) {
    seriesSlug = slugify(iaCollection);
    seriesName = humanizeCollectionId(iaCollection);
  } else {
    seriesName = title;
    seriesSlug = computeSeriesSlug(title);
  }

  const rawPub = asString(item.publisher).trim();
  const publisher = rawPub && rawPub.length <= 60 ? rawPub : null;
  const language = normalizeLanguage(item.language);
  const topics = extractTopics(item.subject, collections);

  return {
    identifier: item.identifier,
    title,
    rawDate: rawDateStr,
    pubYear,
    pubMonth,
    pubMonthEnd,
    pubDay,
    volume,
    issueNumber,
    issueNumberEnd,
    isSpecial,
    specialLabel,
    downloads,
    accessRestricted,
    collections,
    iaCollection,
    seriesSlug,
    seriesName,
    topics,
    language,
    publisher,
  };
}
