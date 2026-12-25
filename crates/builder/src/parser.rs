use crate::classify::{
    clean_and_truncate_description, normalize_issue_tags, MAX_ISSUE_DESCRIPTION_CHARS,
};
use crate::subpacks_config::is_junk_bucket_series_id;
use archive_core::language::normalize_language;
use archive_core::types::{ParsedIssue, RawIAItem};
use chrono::Datelike;
use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

fn max_valid_year() -> i64 {
    (chrono::Utc::now().year() as i64) + 2
}

enum MarkerPattern {
    Std(Regex),
    Fancy(FancyRegex),
}

impl MarkerPattern {
    fn find_start(&self, text: &str) -> Option<usize> {
        match self {
            MarkerPattern::Std(re) => re.find(text).map(|m| m.start()),
            MarkerPattern::Fancy(re) => re.find(text).ok().flatten().map(|m| m.start()),
        }
    }
}

static UMBRELLA_COLLECTIONS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "magazine_rack",
        "texts",
        "folkscanomy",
        "folkscanomy_electronics",
        "folkscanomy_computer",
        "folkscanomy_science",
        "computermagazines",
        "additional_collections",
        "opensource",
        "community",
        "inlibrary",
        "printdisabled",
        "internetarchivebooks",
        "americana",
        "periodicals",
        "magazines",
        "pulpmagazinearchive",
        "comics",
        "comics_inbox",
        "zines",
        "newsletters_inbox",
        "newsletters",
        "catalogs",
        "magazine_contributions",
        "retrocomputing",
        "videogames",
        "computer_history",
        "scanning_center",
        "toronto",
        "bostonpubliclibrary",
        "library_of_congress",
        "cinemamagazinesmisc",
        "magazine_packs",
        "magazine_rack_misc",
        "fanzines",
        "underground_press",
        "bulletins",
        "trade_catalogs",
        "mail_order_catalogs",
        "seed_catalogs",
        "newspapers",
        "pub_newspapers",
        "newsmagazines",
        "manga_novels",
    ])
});

static MONTH_MAP: LazyLock<HashMap<&'static str, i64>> = LazyLock::new(|| {
    HashMap::from([
        // English
        ("jan", 1),
        ("january", 1),
        ("feb", 2),
        ("february", 2),
        ("mar", 3),
        ("march", 3),
        ("apr", 4),
        ("april", 4),
        ("may", 5),
        ("jun", 6),
        ("june", 6),
        ("jul", 7),
        ("july", 7),
        ("aug", 8),
        ("august", 8),
        ("sep", 9),
        ("sept", 9),
        ("september", 9),
        ("oct", 10),
        ("october", 10),
        ("nov", 11),
        ("november", 11),
        ("dec", 12),
        ("december", 12),
        // Spanish
        ("enero", 1),
        ("ene", 1),
        ("febrero", 2),
        ("marzo", 3),
        ("abril", 4),
        ("abr", 4),
        ("mayo", 5),
        ("junio", 6),
        ("julio", 7),
        ("agosto", 8),
        ("ago", 8),
        ("septiembre", 9),
        ("setiembre", 9),
        ("octubre", 10),
        ("noviembre", 11),
        ("diciembre", 12),
        ("dic", 12),
        // French
        ("janvier", 1),
        ("janv", 1),
        ("fevrier", 2),
        ("février", 2),
        ("fevr", 2),
        ("févr", 2),
        ("mars", 3),
        ("avril", 4),
        ("avr", 4),
        ("mai", 5),
        ("juin", 6),
        ("juillet", 7),
        ("juil", 7),
        ("aout", 8),
        ("août", 8),
        ("septembre", 9),
        ("octobre", 10),
        ("novembre", 11),
        ("decembre", 12),
        ("décembre", 12),
        // Italian
        ("gennaio", 1),
        ("gen", 1),
        ("febbraio", 2),
        ("aprile", 4),
        ("maggio", 5),
        ("giugno", 6),
        ("giu", 6),
        ("luglio", 7),
        ("lug", 7),
        ("ottobre", 10),
        ("ott", 10),
        ("dicembre", 12),
        // German
        ("januar", 1),
        ("februar", 2),
        ("maerz", 3),
        ("märz", 3),
        ("juni", 6),
        ("juli", 7),
        ("oktober", 10),
        ("okt", 10),
        ("dezember", 12),
        ("dez", 12),
    ])
});

static MONTH_NAMES_ALT: LazyLock<String> = LazyLock::new(|| {
    let mut keys: Vec<&str> = MONTH_MAP
        .keys()
        .copied()
        .filter(|k| !k.contains('_'))
        .collect();
    keys.sort_by_key(|a| std::cmp::Reverse(a.chars().count()));
    keys.join("|")
});

const SEASON_NAMES_ALT: &str = "spring|summer|fall|autumn|winter";

fn season_range(s: &str) -> Option<(i64, i64)> {
    match s {
        "spring" => Some((3, 5)),
        "summer" => Some((6, 8)),
        "fall" | "autumn" => Some((9, 11)),
        "winter" => Some((12, 12)),
        _ => None,
    }
}

static SPECIAL_PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (
            Regex::new(r"(?i)\bbuyer'?s\s+guide\b").unwrap(),
            "Buyer's Guide",
        ),
        (Regex::new(r"(?i)\bannual\b").unwrap(), "Annual"),
        (Regex::new(r"(?i)\byearbook\b").unwrap(), "Yearbook"),
        (
            Regex::new(r"(?i)\bspecial\s*(?:issue|edition)?\b").unwrap(),
            "Special",
        ),
        (Regex::new(r"(?i)\bsupplemento?\b").unwrap(), "Supplement"),
        (
            Regex::new(r"(?i)\bholiday\s*(?:issue|special|guide)?\b").unwrap(),
            "Holiday",
        ),
        (Regex::new(r"(?i)\balmanac\b").unwrap(), "Almanac"),
        (Regex::new(r"(?i)\bhandbook\b").unwrap(), "Handbook"),
        (Regex::new(r"(?i)\bindex\b").unwrap(), "Index"),
    ]
});

static PLATFORM_WORD_BEFORE_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:commodore|nintendo|atari|windows|zzap|xbox|playstation|os|mac|pc)$")
        .unwrap()
});

static MARKER_PATTERNS: LazyLock<Vec<(MarkerPattern, usize)>> = LazyLock::new(|| {
    let m = &*MONTH_NAMES_ALT;
    let s = SEASON_NAMES_ALT;
    vec![
        (MarkerPattern::Std(Regex::new(r"(?i)\b[vn](?:ol)?\.?\s*0*\d{1,3}\s*[ni#](?:o|ss|um)?\.?\s*0*\d{1,4}\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\bV\.?\s*0*\d{1,3}\.0*\d{1,4}\b").unwrap()), 2),
        (MarkerPattern::Fancy(FancyRegex::new(r"(?i)\b[vn]0*\d{1,4}(?:\s*[-/&]\s*[vn]?0*\d{1,4})?(?=\s*[-–—:(]|\s*$)").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\b(?:Vol(?:ume)?|Tomo|Tome|V)\.?\s*0*\d{1,4}\b").unwrap()), 2),
        (MarkerPattern::Fancy(FancyRegex::new(r"(?i)(?:\b(?:Issue|Iss|No|Nr|N[úu]mero|N[º°]|Heft|Number)\.?\s*[:#]?\s*|\bN\.\s*[:#]?\s*|\bN(?=\d)|#\s*)0*\d{1,4}\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)(?:№\s*|вып(?:уск)?\.?\s*)0*\d{1,4}").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"\b(1[89]\d{2}|20\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"\b(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])(1[89]\d{2}|20\d{2})\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(&format!(r"(?i)\b({m})\.?\s*[\/-]\s*({m})\b")).unwrap()), 2),
        (MarkerPattern::Std(Regex::new(&format!(r"(?i)\b({m})\.?(?:\s+\d{{1,2}},?)?(?:\s*,?\s*(1[89]\d{{2}}|20\d{{2}}))\b")).unwrap()), 2),
        (MarkerPattern::Std(Regex::new(&format!(r"(?i)(?:^|[-–—,(])\s*({m})\.?\b")).unwrap()), 2),
        (MarkerPattern::Std(Regex::new(&format!(r"(?i)\b({s})\s*,?\s*(1[89]\d{{2}}|20\d{{2}})\b")).unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"\b(1[89]\d{2}|20\d{2})[-_](0[1-9]|1[0-2])\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"\b(1[89]\d{2}|20\d{2})\b").unwrap()), 2),
        (MarkerPattern::Fancy(FancyRegex::new(r"\s+(?!007\b)0\d{1,3}\b").unwrap()), 3),
        (MarkerPattern::Std(Regex::new(r"(?i)\bbuyer'?s\s+guide\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\bannual\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\byearbook\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\bspecial\s*(?:issue|edition)?\b").unwrap()), 2),
        (MarkerPattern::Std(Regex::new(r"(?i)\bsupplemento?\b").unwrap()), 2),
    ]
});

static PAREN_SCAN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\([^)]*(?:ocr|scan|usa|uk|cover|pdf|hq|reprint|incomplete|pages)[^)]*\)")
        .unwrap()
});
static BRACKET_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());
static EMPTY_PAREN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(\s*\)").unwrap());
static TRAILING_SEP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\s\-–—,:;|/(\[\\]+$").unwrap());
static MULTI_SPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static TRAILING_NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+(\d{1,4})$").unwrap());

static ISO_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?").unwrap());
static YEAR_ONLY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(1[89]\d{2}|20\d{2})\b").unwrap());
static COMPACT_VN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[vV]\d+[nNiI]\d+").unwrap());
static CAMEL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z])([A-Z])").unwrap());
static ALPHA_YEAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([A-Za-z])(1[89]\d{2}|20\d{2})").unwrap());
static DIGIT_VN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d)([vV]\d+[nNiI]\d+)").unwrap());

static YYYYMMDD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(1[89]\d{2}|20\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])\b").unwrap()
});
static MMDDYYYY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])(1[89]\d{2}|20\d{2})\b").unwrap()
});
static COMBINED_MONTH_RE: LazyLock<Regex> = LazyLock::new(|| {
    let m = &*MONTH_NAMES_ALT;
    Regex::new(&format!(
        r"(?i)\b({m})\.?\s*[\/-]\s*({m})\.?(?:\s*,?\s*(1[89]\d{{2}}|20\d{{2}}))?\b"
    ))
    .unwrap()
});
static MONTH_YEAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    let m = &*MONTH_NAMES_ALT;
    Regex::new(&format!(
        r"(?i)\b({m})\.?(?:\s+(\d{{1,2}}),?)?(?:\s*,?\s*(1[89]\d{{2}}|20\d{{2}}))?\b"
    ))
    .unwrap()
});
static SEASON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)\b({SEASON_NAMES_ALT})(?:\s*,?\s*(1[89]\d{{2}}|20\d{{2}}))?\b"
    ))
    .unwrap()
});
static YM_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(
        r"\b(1[89]\d{2}|20\d{2})(?:[-_](0[1-9]|1[0-2])\b|\s+(0[1-9]|1[0-2])(?=\s*$|\s*[-–—,)(\]]))",
    )
    .unwrap()
});
static ID_YM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^0-9])(1[89]\d{2}|20\d{2})[-_](0[1-9]|1[0-2])(?:[^0-9]|$)").unwrap()
});
static COMPACT_VOL_ISSUE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[vn](?:ol)?\.?\s*0*(\d{1,3})\s*[ni#](?:o|ss|um)?\.?\s*0*(\d{1,4})(?:\s*[-/&]\s*(?:[ni#]\.?\s*)?0*(\d{1,4}))?\b").unwrap()
});
static DOT_VOL_ISSUE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bV\.?\s*0*(\d{1,3})\.0*(\d{1,4})\b").unwrap());
static VOL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:Vol(?:ume)?|Tomo|Tome|V)\.?\s*0*(\d{1,4})\b").unwrap());
static ISSUE_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(r"(?i)(?:\b(?:Issue|Iss|No|Nr|N[úu]mero|N[º°]|Heft|Number)\.?\s*[:#]?\s*|\bN\.\s*[:#]?\s*|\bN(?=\d)|#\s*)0*(\d{1,4})(?:\s*[-/&]\s*0*(\d{1,4}))?\b").unwrap()
});
static ZERO_PADDED_RE: LazyLock<FancyRegex> =
    LazyLock::new(|| FancyRegex::new(r"\s+(?!007\b)0(\d{1,3})\b").unwrap());
static PREFIX_SEP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-–—,(]\s*$").unwrap());

static LEAD_ARTICLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:the|a|an)\s+").unwrap());
static SCI_FI_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bscience\s*(?:&|and)\s*fiction\b").unwrap());
static MAG_SUFFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(.*?)\s+(?:magazine|mag)$").unwrap());
static ENDS_WITH_THE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bthe$").unwrap());
static NON_ALNUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
static EDGE_DASH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-+|-+$").unwrap());
static MAG_WORD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bmagazine\b").unwrap());
static DIGITS_ONLY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+$").unwrap());
static REGION_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*\((?:uk|us|usa|au|aus|ca|can|eu|intl|international)\)\s*$").unwrap()
});
static INTL_ABBR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bint'?l\.?\b").unwrap());

pub fn as_array(val: Option<&serde_json::Value>) -> Vec<String> {
    match val {
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn as_string(val: Option<&serde_json::Value>) -> String {
    match val {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(arr)) => arr
            .first()
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

pub fn slugify(text: &str) -> String {
    let decomposed: String = text
        .nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect();
    let lower = decomposed
        .to_lowercase()
        .replace('&', " and ")
        .replace(['\'', '’'], "");
    let dashed = NON_ALNUM_RE.replace_all(&lower, "-");
    let trimmed = EDGE_DASH_RE.replace_all(&dashed, "");

    let has_non_ascii_alpha = text.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    let ascii_alpha_count = trimmed.chars().filter(|c| c.is_ascii_alphabetic()).count();

    if !trimmed.is_empty() && (!has_non_ascii_alpha || ascii_alpha_count >= 3) {
        return trimmed.to_string();
    }

    if has_non_ascii_alpha {
        let mut unicode_key = String::new();
        let mut prev_dash = true;
        for ch in text.nfc() {
            if ch.is_alphanumeric() {
                for lc in ch.to_lowercase() {
                    unicode_key.push(lc);
                }
                prev_dash = false;
            } else if !prev_dash {
                unicode_key.push('-');
                prev_dash = true;
            }
        }
        let unicode_key = unicode_key.trim_matches('-');
        if !unicode_key.is_empty() {
            let hash = hex::encode(Sha256::digest(unicode_key.as_bytes()));
            return format!("intl-{}", &hash[..12]);
        }
    }

    if trimmed.is_empty() {
        "uncategorized".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn compute_series_slug(series_name: &str) -> String {
    let trimmed = series_name.trim();
    let no_region = REGION_SUFFIX_RE.replace(trimmed, "");
    let no_article = LEAD_ARTICLE_RE.replace(no_region.trim(), "");
    let normalized_abbr = INTL_ABBR_RE.replace_all(&no_article, "international");
    let mut base = SCI_FI_RE
        .replace_all(&normalized_abbr, "science fiction")
        .to_string();

    if let Some(caps) = MAG_SUFFIX_RE.captures(&base) {
        let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if !ENDS_WITH_THE_RE.is_match(prefix) && prefix.trim().chars().count() >= 3 {
            base = prefix.trim().to_string();
        }
    }

    slugify(&base)
}

pub fn humanize_collection_id(collection_id: &str) -> String {
    let spaced = collection_id.replace(['-', '_'], " ");
    let no_mag = MAG_WORD_RE.replace(&spaced, "");
    let trimmed = no_mag.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_word_boundary = true;
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() {
            if prev_word_boundary {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
            } else {
                out.push(ch);
            }
            prev_word_boundary = false;
        } else {
            out.push(ch);
            prev_word_boundary = true;
        }
    }
    out
}

pub fn pick_specific_collection(collections: &[String]) -> Option<String> {
    for col in collections {
        let lower = col.to_lowercase();
        let lower = lower.trim();
        if lower.is_empty() {
            continue;
        }
        if UMBRELLA_COLLECTIONS.contains(lower) {
            continue;
        }
        if lower.starts_with("folkscanomy_") || lower.starts_with("fav-") {
            continue;
        }
        return Some(col.clone());
    }
    None
}

fn parse_raw_date(raw_date: Option<&str>) -> (Option<i64>, Option<i64>, Option<i64>, bool) {
    let Some(raw_date) = raw_date else {
        return (None, None, None, false);
    };
    if let Some(caps) = ISO_DATE_RE.captures(raw_date) {
        let year: i64 = caps
            .get(1)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0);
        let month: Option<i64> = caps.get(2).and_then(|m| m.as_str().parse().ok());
        let day: Option<i64> = caps.get(3).and_then(|m| m.as_str().parse().ok());
        if (1850..=max_valid_year()).contains(&year) {
            let valid_month = month.filter(|&m| (1..=12).contains(&m));
            let valid_day = day.filter(|&d| (1..=31).contains(&d));
            let is_placeholder_jan1 = valid_month == Some(1) && valid_day == Some(1);
            return (Some(year), valid_month, valid_day, is_placeholder_jan1);
        }
    }
    if let Some(caps) = YEAR_ONLY_RE.captures(raw_date) {
        if let Some(y) = caps
            .get(1)
            .and_then(|m| m.as_str().parse::<i64>().ok())
            .filter(|&y| (1850..=max_valid_year()).contains(&y))
        {
            return (Some(y), None, None, false);
        }
    }
    (None, None, None, false)
}

fn normalize_title_for_parsing(raw_title: &str) -> String {
    let mut title = raw_title.to_string();
    if title.contains('_') && !title.contains(' ') {
        title = title
            .split('_')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    if !title.contains(' ') && (YEAR_ONLY_RE.is_match(&title) || COMPACT_VN_RE.is_match(&title)) {
        let s1 = CAMEL_RE.replace_all(&title, "$1 $2");
        let s2 = ALPHA_YEAR_RE.replace_all(&s1, "$1 $2");
        let s3 = DIGIT_VN_RE.replace_all(&s2, "$1 $2");
        title = s3.trim().to_string();
    }
    title
}

fn extract_publication_name(title: &str) -> String {
    let mut earliest_idx = title.len();
    for (re, min_index) in MARKER_PATTERNS.iter() {
        if let Some(start) = re.find_start(title) {
            let char_idx = title[..start].chars().count();
            if char_idx >= *min_index && start < earliest_idx {
                earliest_idx = start;
            }
        }
    }

    let slice = &title[..earliest_idx];
    let c1 = PAREN_SCAN_RE.replace_all(slice, " ");
    let c2 = BRACKET_RE.replace_all(&c1, " ");
    let c3 = EMPTY_PAREN_RE.replace_all(&c2, " ");
    let c4 = TRAILING_SEP_RE.replace_all(&c3, "");
    let c5 = MULTI_SPACE_RE.replace_all(&c4, " ");
    let mut candidate = c5.trim().to_string();

    if let Some(m) = TRAILING_NUM_RE.captures(&candidate) {
        let whole = m.get(0).unwrap();
        let char_idx = candidate[..whole.start()].chars().count();
        if char_idx >= 5 {
            let num_str = m.get(1).unwrap().as_str();
            let num: i64 = num_str.parse().unwrap_or(0);
            let prefix = candidate[..whole.start()].trim();
            let is_year = (1850..=2030).contains(&num) && num_str.len() == 4;
            if !is_year && !PLATFORM_WORD_BEFORE_NUMBER.is_match(prefix) {
                candidate = prefix.to_string();
            }
        }
    }

    candidate
}

pub fn parse_ia_item(item: &RawIAItem) -> ParsedIssue {
    let raw_t = as_string(item.title.as_ref());
    let raw_title = if raw_t.trim().is_empty() {
        item.identifier.trim().to_string()
    } else {
        raw_t.trim().to_string()
    };
    let title = normalize_title_for_parsing(&raw_title);
    let raw_date_s = as_string(item.date.as_ref()).trim().to_string();
    let raw_date_str = if raw_date_s.is_empty() {
        None
    } else {
        Some(raw_date_s)
    };
    let collections = as_array(item.collection.as_ref());
    let ia_collection = pick_specific_collection(&collections);

    let downloads = match item.downloads.as_ref() {
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(serde_json::Value::String(s)) => s.parse::<i64>().unwrap_or(0),
        _ => 0,
    };

    let access_restricted = matches!(
        item.access_restricted_item.as_ref(),
        Some(serde_json::Value::Bool(true))
    ) || matches!(
        item.access_restricted_item.as_ref(),
        Some(serde_json::Value::String(s)) if s == "true"
    ) || collections
        .iter()
        .any(|c| c == "inlibrary" || c == "printdisabled");

    let mut working_title = title.clone();

    // 1. Detect specials
    let mut is_special = false;
    let mut special_label: Option<String> = None;
    for (re, label) in SPECIAL_PATTERNS.iter() {
        if re.is_match(&working_title) {
            is_special = true;
            special_label = Some((*label).to_string());
            break;
        }
    }

    // 2. Parse 8-digit compact dates: YYYYMMDD or MMDDYYYY
    let mut title_month: Option<i64> = None;
    let mut title_month_end: Option<i64> = None;
    let mut title_year: Option<i64> = None;
    let mut title_day: Option<i64> = None;

    if let Some(caps) = YYYYMMDD_RE.captures(&working_title) {
        title_year = caps.get(1).and_then(|m| m.as_str().parse().ok());
        title_month = caps.get(2).and_then(|m| m.as_str().parse().ok());
        title_day = caps.get(3).and_then(|m| m.as_str().parse().ok());
        let whole = caps.get(0).unwrap().as_str();
        working_title = working_title.replacen(whole, " ", 1);
    } else if let Some(caps) = MMDDYYYY_RE.captures(&working_title) {
        title_month = caps.get(1).and_then(|m| m.as_str().parse().ok());
        title_day = caps.get(2).and_then(|m| m.as_str().parse().ok());
        title_year = caps.get(3).and_then(|m| m.as_str().parse().ok());
        let whole = caps.get(0).unwrap().as_str();
        working_title = working_title.replacen(whole, " ", 1);
    }

    // 3. Parse combined months e.g. "Jul/Aug 1985"
    if title_month.is_none() {
        if let Some(caps) = COMBINED_MONTH_RE.captures(&working_title) {
            let m1 = caps
                .get(1)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            let m2 = caps
                .get(2)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            title_month = MONTH_MAP.get(m1.as_str()).copied();
            title_month_end = MONTH_MAP.get(m2.as_str()).copied();
            if let Some(y) = caps.get(3).and_then(|m| m.as_str().parse().ok()) {
                title_year = Some(y);
            }
            let whole = caps.get(0).unwrap().as_str();
            working_title = working_title.replacen(whole, " ", 1);
        }
    }

    // 4. Parse single month + optional day + optional year
    // Guard against bare words in titles ("Next Gen", "Mars Attacks", "March of Science", "Years Ago").
    if title_month.is_none() {
        if let Some(caps) = MONTH_YEAR_RE.captures(&working_title) {
            let whole_m = caps.get(0).unwrap();
            let prefix = &working_title[..whole_m.start()];
            let has_year = caps
                .get(3)
                .and_then(|m| m.as_str().parse::<i64>().ok())
                .filter(|&y| (1850..=max_valid_year()).contains(&y));
            let has_day = caps.get(2).is_some();
            let has_sep_prefix = PREFIX_SEP_RE.is_match(prefix);
            let has_day_prefix = prefix
                .trim_end()
                .rsplit_once(|c: char| !c.is_ascii_digit())
                .map(|(_, d)| d)
                .unwrap_or(prefix.trim_end())
                .parse::<i64>()
                .is_ok_and(|d| (1..=31).contains(&d));
            let is_end_of_title = working_title[whole_m.end()..].trim().is_empty();
            if has_year.is_some()
                || has_day
                || ((has_sep_prefix || has_day_prefix) && is_end_of_title)
            {
                let m1 = caps
                    .get(1)
                    .map(|m| m.as_str().to_lowercase())
                    .unwrap_or_default();
                title_month = MONTH_MAP.get(m1.as_str()).copied();
                if let Some(y) = has_year {
                    title_year = Some(y);
                }
                if has_year.is_some() || has_sep_prefix {
                    let whole = whole_m.as_str();
                    working_title = working_title.replacen(whole, " ", 1);
                }
            }
        }
    }

    // 5. Parse season if still no month
    if title_month.is_none() {
        if let Some(caps) = SEASON_RE.captures(&working_title) {
            let s1 = caps
                .get(1)
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            if let Some((start, end)) = season_range(&s1) {
                title_month = Some(start);
                title_month_end = Some(end);
            }
            if let Some(y) = caps.get(2).and_then(|m| m.as_str().parse().ok()) {
                title_year = Some(y);
            }
            let whole = caps.get(0).unwrap().as_str();
            working_title = working_title.replacen(whole, " ", 1);
        }
    }

    // 6. Parse YYYY-MM, YYYY_MM, or YYYY MM
    if title_month.is_none() {
        if let Ok(Some(caps)) = YM_RE.captures(&working_title) {
            title_year = caps.get(1).and_then(|m| m.as_str().parse().ok());
            title_month = caps
                .get(2)
                .or_else(|| caps.get(3))
                .and_then(|m| m.as_str().parse().ok());
            let whole = caps.get(0).unwrap().as_str();
            working_title = working_title.replacen(whole, " ", 1);
        }
    }

    // Fallback: check identifier for YYYY-MM or YYYY_MM
    if title_month.is_none() {
        if let Some(caps) = ID_YM_RE.captures(&item.identifier) {
            if let Some(id_year) = caps.get(1).and_then(|m| m.as_str().parse::<i64>().ok()) {
                if title_year.is_none() || title_year == Some(id_year) {
                    if title_year.is_none() {
                        title_year = Some(id_year);
                    }
                    title_month = caps.get(2).and_then(|m| m.as_str().parse().ok());
                }
            }
        }
    }

    // 7. Parse standalone year in title
    if title_year.is_none() {
        if let Some(caps) = YEAR_ONLY_RE.captures(&working_title) {
            if let Some(y) = caps
                .get(1)
                .and_then(|m| m.as_str().parse::<i64>().ok())
                .filter(|&y| (1850..=max_valid_year()).contains(&y))
            {
                title_year = Some(y);
                let whole = caps.get(0).unwrap().as_str();
                working_title = working_title.replacen(whole, " ", 1);
            }
        }
    }

    // 8. Parse Volume & Issue number
    let mut volume: Option<i64> = None;
    let mut issue_number: Option<i64> = None;
    let mut issue_number_end: Option<i64> = None;

    if let Some(caps) = COMPACT_VOL_ISSUE_RE.captures(&working_title) {
        volume = caps.get(1).and_then(|m| m.as_str().parse().ok());
        issue_number = caps.get(2).and_then(|m| m.as_str().parse().ok());
        issue_number_end = caps.get(3).and_then(|m| m.as_str().parse().ok());
    } else if let Some(caps) = DOT_VOL_ISSUE_RE.captures(&working_title) {
        volume = caps.get(1).and_then(|m| m.as_str().parse().ok());
        issue_number = caps.get(2).and_then(|m| m.as_str().parse().ok());
    } else {
        if let Some(caps) = VOL_RE.captures(&working_title) {
            volume = caps.get(1).and_then(|m| m.as_str().parse().ok());
        }

        if let Ok(Some(caps)) = ISSUE_RE.captures(&working_title) {
            if let Some(m1) = caps.get(1) {
                let candidate: i64 = m1.as_str().parse().unwrap_or(0);
                if !((1900..=max_valid_year()).contains(&candidate) && m1.as_str().len() == 4) {
                    issue_number = Some(candidate);
                    issue_number_end = caps.get(2).and_then(|m| m.as_str().parse().ok());
                }
            }
        } else if let Ok(Some(caps)) = ZERO_PADDED_RE.captures(&working_title) {
            let whole = caps.get(0).unwrap();
            let char_idx = working_title[..whole.start()].chars().count();
            if char_idx >= 3 {
                issue_number = caps.get(1).and_then(|m| m.as_str().parse().ok());
            }
        } else {
            let trimmed_work = working_title.trim();
            if let Some(caps) = TRAILING_NUM_RE.captures(trimmed_work) {
                let whole = caps.get(0).unwrap();
                let char_idx = trimmed_work[..whole.start()].chars().count();
                if char_idx >= 5 {
                    let num_str = caps.get(1).unwrap().as_str();
                    let num: i64 = num_str.parse().unwrap_or(0);
                    let prefix = trimmed_work[..whole.start()].trim();
                    let is_year = (1850..=max_valid_year()).contains(&num) && num_str.len() == 4;
                    if !is_year && !PLATFORM_WORD_BEFORE_NUMBER.is_match(prefix) {
                        issue_number = Some(num);
                    }
                }
            }
        }
    }

    // Reconcile date from rawDate and title
    let (raw_year, raw_month, raw_day, is_placeholder_jan1) =
        parse_raw_date(raw_date_str.as_deref());
    let pub_year = title_year.or(raw_year);
    let mut pub_month: Option<i64> = None;
    if title_month.is_some() {
        pub_month = title_month;
    } else if raw_month.is_some() && (!is_placeholder_jan1 || title_year.is_none()) {
        pub_month = raw_month;
    }

    let pub_month_end = title_month_end.filter(|&m| Some(m) != pub_month);
    let pub_day = title_day.or(if is_placeholder_jan1 { None } else { raw_day });

    // 9. Publication-first series extraction (guarding against generic mega-buckets)
    let extracted = extract_publication_name(&title);
    let extracted_slug = if extracted.chars().count() >= 2 && !DIGITS_ONLY_RE.is_match(&extracted) {
        Some(compute_series_slug(&extracted))
    } else {
        None
    };

    let (series_name, series_slug) = match extracted_slug {
        Some(slug) if !is_junk_bucket_series_id(&slug) => (extracted, slug),
        _ => {
            let from_collection = ia_collection.as_ref().and_then(|col| {
                let col_slug = slugify(col);
                (!is_junk_bucket_series_id(&col_slug))
                    .then(|| (humanize_collection_id(col), col_slug))
            });
            if let Some(pair) = from_collection {
                pair
            } else {
                let id_title =
                    normalize_title_for_parsing(&item.identifier.replace(['_', '-'], " "));
                let id_name = extract_publication_name(&id_title);
                let id_slug = compute_series_slug(&id_name);
                if !is_junk_bucket_series_id(&id_slug) {
                    (id_name, id_slug)
                } else {
                    (title.clone(), format!("item-{}", slugify(&item.identifier)))
                }
            }
        }
    };

    let raw_pub = as_string(item.publisher.as_ref()).trim().to_string();
    let publisher = if !raw_pub.is_empty() && raw_pub.chars().count() <= 60 {
        Some(raw_pub)
    } else {
        None
    };

    let first_lang = as_array(item.language.as_ref()).into_iter().next();
    let language = normalize_language(first_lang.as_deref());
    let description =
        clean_and_truncate_description(item.description.as_ref(), MAX_ISSUE_DESCRIPTION_CHARS);
    let tags = normalize_issue_tags(
        item.subject.as_ref(),
        &collections,
        &title,
        description.as_deref(),
    );

    ParsedIssue {
        identifier: item.identifier.clone(),
        title,
        raw_date: raw_date_str,
        pub_year,
        pub_month,
        pub_month_end,
        pub_day,
        volume,
        issue_number,
        issue_number_end,
        is_special,
        special_label,
        downloads,
        access_restricted,
        collections,
        ia_collection,
        series_slug,
        series_name,
        content_type: None,
        categories: Vec::new(),
        tags,
        description,
        language,
        publisher,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_umbrella_collections_including_cinemamagazinesmisc() {
        let cols: Vec<String> = [
            "magazine_rack",
            "texts",
            "cinemamagazinesmisc",
            "byte-magazine",
            "fav-user123",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            pick_specific_collection(&cols).as_deref(),
            Some("byte-magazine")
        );
    }

    #[test]
    fn extracts_star_trek_out_of_cinemamagazinesmisc() {
        let a = parse_ia_item(&RawIAItem {
            identifier: "star-trek-mag-v01i04".into(),
            title: Some(json!(
                "Star Trek: The Magazine - Volume 1 Issue 04 (August 1999)"
            )),
            date: Some(json!("1999-08-01")),
            collection: Some(json!(["cinemamagazinesmisc", "magazine_rack"])),
            ..Default::default()
        });
        let b = parse_ia_item(&RawIAItem {
            identifier: "star-trek-mag-v02i01".into(),
            title: Some(json!("Star Trek - The Magazine Vol 2 No 1 May 2000")),
            collection: Some(json!(["cinemamagazinesmisc", "magazine_rack"])),
            ..Default::default()
        });
        assert_eq!(a.series_slug, "star-trek-the-magazine");
        assert_eq!(b.series_slug, "star-trek-the-magazine");
        assert_eq!(a.pub_year, Some(1999));
        assert_eq!(a.pub_month, Some(8));
        assert_eq!(a.volume, Some(1));
        assert_eq!(a.issue_number, Some(4));
    }

    #[test]
    fn extracts_fangoria_out_of_cinemamagazinesmisc() {
        let parsed = parse_ia_item(&RawIAItem {
            identifier: "fangoria-042".into(),
            title: Some(json!("Fangoria #042 (1985-02) [Scan]")),
            collection: Some(json!(["cinemamagazinesmisc", "magazine_rack"])),
            ..Default::default()
        });
        assert_eq!(parsed.series_slug, "fangoria");
        assert_eq!(parsed.series_name, "Fangoria");
        assert_eq!(parsed.issue_number, Some(42));
        assert_eq!(parsed.pub_year, Some(1985));
        assert_eq!(parsed.pub_month, Some(2));
    }

    #[test]
    fn merges_byte_magazine_variants() {
        let a = parse_ia_item(&RawIAItem {
            identifier: "byte-magazine-1975-09".into(),
            title: Some(json!(
                "Byte Magazine Volume 00 Number 01 - The Worlds Greatest Toy"
            )),
            date: Some(json!("1975-09-01")),
            collection: Some(json!(["magazine_rack", "byte-magazine"])),
            ..Default::default()
        });
        let b = parse_ia_item(&RawIAItem {
            identifier: "byte-magazine-1984-05".into(),
            title: Some(json!("BYTE Vol. 9 No. 5 (May 1984)")),
            date: Some(json!("1984-05-01")),
            collection: Some(json!(["magazine_rack", "byte-magazine"])),
            downloads: Some(json!(4200)),
            ..Default::default()
        });
        assert_eq!(a.series_slug, "byte");
        assert_eq!(b.series_slug, "byte");
        assert_eq!(b.pub_year, Some(1984));
        assert_eq!(b.pub_month, Some(5));
        assert_eq!(b.volume, Some(9));
        assert_eq!(b.issue_number, Some(5));
    }

    #[test]
    fn parses_nintendo_power_with_subtitle_stripped() {
        let parsed = parse_ia_item(&RawIAItem {
            identifier: "nintendo-power-045".into(),
            title: Some(json!(
                "Nintendo Power Issue 045 (February 1993) - Addams Family"
            )),
            collection: Some(json!(["magazine_rack"])),
            ..Default::default()
        });
        assert_eq!(parsed.series_slug, "nintendo-power");
        assert_eq!(parsed.series_name, "Nintendo Power");
        assert_eq!(parsed.issue_number, Some(45));
        assert_eq!(parsed.pub_year, Some(1993));
        assert_eq!(parsed.pub_month, Some(2));
    }

    #[test]
    fn parses_combined_months_jul_aug_1985() {
        let parsed = parse_ia_item(&RawIAItem {
            identifier: "compute-1985-07".into(),
            title: Some(json!("Compute! Magazine Issue 62 - Jul/Aug 1985")),
            date: Some(json!("1985-01-01")),
            collection: Some(json!(["magazine_rack", "compute-magazine"])),
            ..Default::default()
        });
        assert_eq!(parsed.series_slug, "compute");
        assert_eq!(parsed.pub_year, Some(1985));
        assert_eq!(parsed.pub_month, Some(7));
        assert_eq!(parsed.pub_month_end, Some(8));
        assert_eq!(parsed.issue_number, Some(62));
    }

    #[test]
    fn detects_specials_and_restricted_items() {
        let parsed = parse_ia_item(&RawIAItem {
            identifier: "pc-mag-buyers-guide-1992".into(),
            title: Some(json!("PC Magazine Buyer's Guide 1992")),
            collection: Some(json!(["magazine_rack", "inlibrary"])),
            access_restricted_item: Some(json!("true")),
            ..Default::default()
        });
        assert!(parsed.is_special);
        assert_eq!(parsed.special_label.as_deref(), Some("Buyer's Guide"));
        assert!(parsed.access_restricted);
        assert_eq!(parsed.pub_year, Some(1992));
    }

    #[test]
    fn handles_n18n01_underscores_and_science_fiction_variants() {
        let a = parse_ia_item(&RawIAItem {
            identifier: "asimovs-n18n01".into(),
            title: Some(json!("Asimov's n18n01")),
            date: Some(json!("1994-01-01")),
            ..Default::default()
        });
        assert_eq!(a.series_slug, "asimovs");
        assert_eq!(a.volume, Some(18));
        assert_eq!(a.issue_number, Some(1));

        let b = parse_ia_item(&RawIAItem {
            identifier: "asimovs-n18n04-n05".into(),
            title: Some(json!("Asimov's n18n04&n05")),
            date: Some(json!("1994-04-01")),
            ..Default::default()
        });
        assert_eq!(b.series_slug, "asimovs");
        assert_eq!(b.volume, Some(18));
        assert_eq!(b.issue_number, Some(4));
        assert_eq!(b.issue_number_end, Some(5));

        let c = parse_ia_item(&RawIAItem {
            identifier: "asimovs-n18n12-n13".into(),
            title: Some(json!("Asimov's n18n12&n13")),
            ..Default::default()
        });
        assert_eq!(c.series_slug, "asimovs");
        assert_eq!(c.issue_number, Some(12));
        assert_eq!(c.issue_number_end, Some(13));

        let d = parse_ia_item(&RawIAItem {
            identifier: "asimovs-sf-1995".into(),
            title: Some(json!("Asimov's Science & Fiction 1995")),
            ..Default::default()
        });
        assert_eq!(d.series_slug, "asimovs-science-fiction");

        let e = parse_ia_item(&RawIAItem {
            identifier: "asimovs-underscore".into(),
            title: Some(json!("Asimovs_v18i02_1994_02")),
            ..Default::default()
        });
        assert_eq!(e.series_slug, "asimovs");
        assert_eq!(e.volume, Some(18));
        assert_eq!(e.issue_number, Some(2));
        assert_eq!(e.pub_year, Some(1994));
        assert_eq!(e.pub_month, Some(2));
    }

    #[test]
    fn handles_compact_dates_intl_markers_camelcase_and_trailing_numbers() {
        let bo = parse_ia_item(&RawIAItem {
            identifier: "boletin-19190422".into(),
            title: Some(json!("Boletín Oficial Tarragona 19190422")),
            ..Default::default()
        });
        assert_eq!(bo.series_slug, "boletin-oficial-tarragona");
        assert_eq!(bo.pub_year, Some(1919));
        assert_eq!(bo.pub_month, Some(4));
        assert_eq!(bo.pub_day, Some(22));

        let sci = parse_ia_item(&RawIAItem {
            identifier: "le-scienze-129".into(),
            title: Some(json!("Le Scienze, n. 129")),
            ..Default::default()
        });
        assert_eq!(sci.series_slug, "le-scienze");
        assert_eq!(sci.issue_number, Some(129));

        let diari = parse_ia_item(&RawIAItem {
            identifier: "diari-98".into(),
            title: Some(json!("Diari di cineclub n.98 - Ottobre")),
            ..Default::default()
        });
        assert_eq!(diari.series_slug, "diari-di-cineclub");
        assert_eq!(diari.issue_number, Some(98));
        assert_eq!(diari.pub_month, Some(10));

        let det = parse_ia_item(&RawIAItem {
            identifier: "det-251".into(),
            title: Some(json!("Detective Weekly n251")),
            ..Default::default()
        });
        assert_eq!(det.series_slug, "detective-weekly");
        assert_eq!(det.issue_number, Some(251));

        let zut = parse_ia_item(&RawIAItem {
            identifier: "zutik-286".into(),
            title: Some(json!("Zutik Número: 286 [11 Noviembre")),
            ..Default::default()
        });
        assert_eq!(zut.series_slug, "zutik");
        assert_eq!(zut.issue_number, Some(286));
        assert_eq!(zut.pub_month, Some(11));

        let ind = parse_ia_item(&RawIAItem {
            identifier: "ind-v8".into(),
            title: Some(json!("Industrial Arts Magazine V.8")),
            ..Default::default()
        });
        assert_eq!(ind.series_slug, "industrial-arts");
        assert_eq!(ind.volume, Some(8));

        let husk = parse_ia_item(&RawIAItem {
            identifier: "huskers-v01-12".into(),
            title: Some(json!("Huskers Illustrated V01.12")),
            ..Default::default()
        });
        assert_eq!(husk.series_slug, "huskers-illustrated");
        assert_eq!(husk.volume, Some(1));
        assert_eq!(husk.issue_number, Some(12));

        let sa = parse_ia_item(&RawIAItem {
            identifier: "sci-am-1878".into(),
            title: Some(json!("ScientificAmerican1878v038n14")),
            ..Default::default()
        });
        assert_eq!(sa.series_slug, "scientific-american");
        assert_eq!(sa.pub_year, Some(1878));
        assert_eq!(sa.volume, Some(38));
        assert_eq!(sa.issue_number, Some(14));

        let st = parse_ia_item(&RawIAItem {
            identifier: "st-starships-062".into(),
            title: Some(json!(
                "Star Trek: The Official Starships Collection 062 VOTH RESEARCH"
            )),
            ..Default::default()
        });
        assert_eq!(
            st.series_slug,
            "star-trek-the-official-starships-collection"
        );
        assert_eq!(st.issue_number, Some(62));

        let plat = parse_ia_item(&RawIAItem {
            identifier: "platypus-89".into(),
            title: Some(json!("Platypus 89")),
            ..Default::default()
        });
        assert_eq!(plat.series_slug, "platypus");
        assert_eq!(plat.issue_number, Some(89));

        let wnw = parse_ia_item(&RawIAItem {
            identifier: "wnw-116".into(),
            title: Some(json!("wild n wooly 116")),
            ..Default::default()
        });
        assert_eq!(wnw.series_slug, "wild-n-wooly");
        assert_eq!(wnw.issue_number, Some(116));

        let fant = parse_ia_item(&RawIAItem {
            identifier: "Fantastic_v12n01_1963-01_Shank-oak".into(),
            title: Some(json!("Fantastic v12n01 (1963 01) (Shank oak)")),
            language: Some(json!("eng")),
            publisher: Some(json!("Ziff-Davis")),
            subject: Some(json!("Science fiction; Pulp")),
            collection: Some(json!(["magazine_rack", "pulpmagazinearchive"])),
            ..Default::default()
        });
        assert_eq!(fant.series_slug, "fantastic");
        assert_eq!(fant.pub_year, Some(1963));
        assert_eq!(fant.pub_month, Some(1));
        assert_eq!(fant.volume, Some(12));
        assert_eq!(fant.issue_number, Some(1));
        assert_eq!(fant.language.as_deref(), Some("English"));
        assert_eq!(fant.publisher.as_deref(), Some("Ziff-Davis"));
        assert!(fant.tags.contains(&"pulp fiction".to_string()));
        assert!(fant.tags.contains(&"science fiction".to_string()));
    }

    #[test]
    fn guards_against_bare_month_words_in_titles_and_bounds_years() {
        for title in [
            "Next Gen Issue 12",
            "Mars Attacks #1",
            "March of Science Vol. 3",
            "Years Ago #4",
        ] {
            let parsed = parse_ia_item(&RawIAItem {
                identifier: "test-item".into(),
                title: Some(json!(title)),
                ..Default::default()
            });
            assert_eq!(
                parsed.pub_month, None,
                "unexpected month extracted from title: {title}"
            );
        }

        let with_date = parse_ia_item(&RawIAItem {
            identifier: "byte-2026-03".into(),
            title: Some(json!("Byte March 2026")),
            ..Default::default()
        });
        assert_eq!(with_date.pub_year, Some(2026));
        assert_eq!(with_date.pub_month, Some(3));

        let future_ok = parse_ia_item(&RawIAItem {
            identifier: "future-ok".into(),
            title: Some(json!("Future Mag 2028")),
            ..Default::default()
        });
        assert_eq!(future_ok.pub_year, Some(2028));

        let far_future = parse_ia_item(&RawIAItem {
            identifier: "far-future".into(),
            title: Some(json!("Space Opera 2099")),
            ..Default::default()
        });
        assert_eq!(far_future.pub_year, None);
    }

    #[test]
    fn slugs_non_latin_titles_deterministically_and_avoids_generic_buckets() {
        let krok1 = parse_ia_item(&RawIAItem {
            identifier: "krokodil-1980-01".into(),
            title: Some(json!("«Крокодил» № 1 .")),
            ..Default::default()
        });
        let krok10 = parse_ia_item(&RawIAItem {
            identifier: "krokodil-1980-10".into(),
            title: Some(json!("«Крокодил» № 10 .")),
            ..Default::default()
        });
        assert!(krok1.series_slug.starts_with("intl-"));
        assert_eq!(krok1.series_slug, krok10.series_slug);
        assert_ne!(krok1.series_slug, "1");
        assert_ne!(krok1.series_slug, "uncategorized");

        let anom = parse_ia_item(&RawIAItem {
            identifier: "anomaliya-1".into(),
            title: Some(json!("Аномалия № 1")),
            ..Default::default()
        });
        assert!(anom.series_slug.starts_with("intl-"));
        assert_ne!(anom.series_slug, krok1.series_slug);

        let generic_issue = parse_ia_item(&RawIAItem {
            identifier: "nerdling-zine-01".into(),
            title: Some(json!("ISSUE 1")),
            collection: Some(json!(["magazine_rack", "comics"])),
            ..Default::default()
        });
        assert_ne!(generic_issue.series_slug, "issue");
        assert_eq!(generic_issue.series_slug, "nerdling-zine");
    }
}
