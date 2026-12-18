const IGNORED_CODES = new Set([
  'und',
  'zxx',
  'mul',
  'mis',
  'qaa',
  'none',
  'unknown',
  'n/a',
]);

const LANGUAGE_MAP: Record<string, string> = {
  // English
  eng: 'English',
  en: 'English',
  english: 'English',
  // Spanish
  spa: 'Spanish',
  es: 'Spanish',
  spanish: 'Spanish',
  español: 'Spanish',
  // French
  fre: 'French',
  fra: 'French',
  fr: 'French',
  french: 'French',
  français: 'French',
  // Italian
  ita: 'Italian',
  it: 'Italian',
  italian: 'Italian',
  italiano: 'Italian',
  // German
  ger: 'German',
  deu: 'German',
  de: 'German',
  german: 'German',
  deutsch: 'German',
  // Portuguese
  por: 'Portuguese',
  pt: 'Portuguese',
  portuguese: 'Portuguese',
  português: 'Portuguese',
  // Dutch
  dut: 'Dutch',
  nld: 'Dutch',
  nl: 'Dutch',
  dutch: 'Dutch',
  nederlands: 'Dutch',
  // Russian
  rus: 'Russian',
  ru: 'Russian',
  russian: 'Russian',
  // Japanese
  jpn: 'Japanese',
  ja: 'Japanese',
  japanese: 'Japanese',
  // Chinese
  chi: 'Chinese',
  zho: 'Chinese',
  zh: 'Chinese',
  chinese: 'Chinese',
  // Korean
  kor: 'Korean',
  ko: 'Korean',
  korean: 'Korean',
  // Polish
  pol: 'Polish',
  pl: 'Polish',
  polish: 'Polish',
  // Swedish
  swe: 'Swedish',
  sv: 'Swedish',
  swedish: 'Swedish',
  // Norwegian
  nor: 'Norwegian',
  nob: 'Norwegian',
  nno: 'Norwegian',
  no: 'Norwegian',
  norwegian: 'Norwegian',
  // Danish
  dan: 'Danish',
  da: 'Danish',
  danish: 'Danish',
  // Finnish
  fin: 'Finnish',
  fi: 'Finnish',
  finnish: 'Finnish',
  // Hungarian
  hun: 'Hungarian',
  hu: 'Hungarian',
  hungarian: 'Hungarian',
  // Czech
  cze: 'Czech',
  ces: 'Czech',
  cs: 'Czech',
  czech: 'Czech',
  // Slovak
  slo: 'Slovak',
  slk: 'Slovak',
  sk: 'Slovak',
  slovak: 'Slovak',
  // Romanian
  rum: 'Romanian',
  ron: 'Romanian',
  ro: 'Romanian',
  romanian: 'Romanian',
  // Greek
  gre: 'Greek',
  ell: 'Greek',
  el: 'Greek',
  greek: 'Greek',
  // Turkish
  tur: 'Turkish',
  tr: 'Turkish',
  turkish: 'Turkish',
  // Croatian / Serbian / Bosnian / Slovenian
  scr: 'Croatian',
  hrv: 'Croatian',
  hr: 'Croatian',
  croatian: 'Croatian',
  scc: 'Serbian',
  srp: 'Serbian',
  sr: 'Serbian',
  serbian: 'Serbian',
  bos: 'Bosnian',
  bs: 'Bosnian',
  slv: 'Slovenian',
  sl: 'Slovenian',
  // Ukrainian / Bulgarian / Belarusian
  ukr: 'Ukrainian',
  uk: 'Ukrainian',
  bul: 'Bulgarian',
  bg: 'Bulgarian',
  bel: 'Belarusian',
  be: 'Belarusian',
  // Baltic
  lit: 'Lithuanian',
  lt: 'Lithuanian',
  lav: 'Latvian',
  lv: 'Latvian',
  est: 'Estonian',
  et: 'Estonian',
  // Other European
  alb: 'Albanian',
  sqi: 'Albanian',
  sq: 'Albanian',
  arm: 'Armenian',
  hye: 'Armenian',
  hy: 'Armenian',
  baq: 'Basque',
  eus: 'Basque',
  eu: 'Basque',
  cat: 'Catalan',
  ca: 'Catalan',
  glg: 'Galician',
  gl: 'Galician',
  geo: 'Georgian',
  kat: 'Georgian',
  ka: 'Georgian',
  ice: 'Icelandic',
  isl: 'Icelandic',
  is: 'Icelandic',
  gle: 'Irish',
  ga: 'Irish',
  lat: 'Latin',
  la: 'Latin',
  mac: 'Macedonian',
  mkd: 'Macedonian',
  mk: 'Macedonian',
  mlt: 'Maltese',
  mt: 'Maltese',
  wel: 'Welsh',
  cym: 'Welsh',
  cy: 'Welsh',
  yid: 'Yiddish',
  yi: 'Yiddish',
  epo: 'Esperanto',
  eo: 'Esperanto',
  // Middle East & Africa
  ara: 'Arabic',
  ar: 'Arabic',
  arabic: 'Arabic',
  heb: 'Hebrew',
  he: 'Hebrew',
  hebrew: 'Hebrew',
  per: 'Persian',
  fas: 'Persian',
  fa: 'Persian',
  persian: 'Persian',
  amh: 'Amharic',
  am: 'Amharic',
  afr: 'Afrikaans',
  af: 'Afrikaans',
  swa: 'Swahili',
  sw: 'Swahili',
  // South Asia
  tam: 'Tamil',
  ta: 'Tamil',
  tamil: 'Tamil',
  hin: 'Hindi',
  hi: 'Hindi',
  hindi: 'Hindi',
  urd: 'Urdu',
  ur: 'Urdu',
  urdu: 'Urdu',
  ben: 'Bengali',
  bn: 'Bengali',
  bengali: 'Bengali',
  guj: 'Gujarati',
  gu: 'Gujarati',
  gujarati: 'Gujarati',
  mar: 'Marathi',
  mr: 'Marathi',
  kan: 'Kannada',
  kn: 'Kannada',
  mal: 'Malayalam',
  ml: 'Malayalam',
  pan: 'Punjabi',
  pa: 'Punjabi',
  ori: 'Odia',
  or: 'Odia',
  asm: 'Assamese',
  as: 'Assamese',
  san: 'Sanskrit',
  sa: 'Sanskrit',
  tel: 'Telugu',
  te: 'Telugu',
  nep: 'Nepali',
  ne: 'Nepali',
  sin: 'Sinhala',
  si: 'Sinhala',
  // Southeast & East & Central Asia
  ind: 'Indonesian',
  id: 'Indonesian',
  indonesian: 'Indonesian',
  may: 'Malay',
  msa: 'Malay',
  ms: 'Malay',
  tgl: 'Tagalog',
  fil: 'Tagalog',
  tl: 'Tagalog',
  hil: 'Hiligaynon',
  vie: 'Vietnamese',
  vi: 'Vietnamese',
  tha: 'Thai',
  th: 'Thai',
  bur: 'Burmese',
  mya: 'Burmese',
  my: 'Burmese',
  khm: 'Khmer',
  km: 'Khmer',
  lao: 'Lao',
  lo: 'Lao',
  tib: 'Tibetan',
  bod: 'Tibetan',
  bo: 'Tibetan',
  aze: 'Azerbaijani',
  az: 'Azerbaijani',
  kaz: 'Kazakh',
  kk: 'Kazakh',
  uzb: 'Uzbek',
  uz: 'Uzbek',
  mon: 'Mongolian',
  mn: 'Mongolian',
};

const displayNames =
  typeof Intl !== 'undefined' && typeof Intl.DisplayNames === 'function'
    ? new Intl.DisplayNames(['en'], { type: 'language' })
    : null;

export function normalizeLanguage(raw?: string | null): string | null {
  if (!raw) return null;
  let clean = raw
    .trim()
    .toLowerCase()
    .replace(/\s*\([^)]*\)\s*/g, '')
    .replace(/-(?:handwritten|ocr)$/i, '')
    .trim();

  if (!clean || IGNORED_CODES.has(clean)) {
    return null;
  }

  const mapped = LANGUAGE_MAP[clean];
  if (mapped) return mapped;

  if (/^[a-z]{2,3}$/.test(clean) && displayNames) {
    try {
      const resolved = displayNames.of(clean);
      if (resolved && resolved.toLowerCase() !== clean) {
        return resolved;
      }
    } catch {
      // ignore invalid ISO code
    }
  }

  if (clean.length >= 3) {
    return clean[0].toUpperCase() + clean.slice(1);
  }

  return null;
}
