use crate::packs_config::PacksConfig;
use crate::parser::as_array;
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

pub const MAX_ISSUE_DESCRIPTION_CHARS: usize = 360;
pub const MAX_ISSUE_TAGS: usize = 30;
pub const MAX_SERIES_TAGS: usize = 40;

static HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static MULTI_WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

static NOISE_TAGS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "magazine",
        "magazines",
        "weekly",
        "monthly",
        "biweekly",
        "bimonthly",
        "quarterly",
        "annual",
        "periodical",
        "periodicals",
        "revista",
        "revistas",
        "youtube",
        "video",
        "videos",
        "gameplay",
        "magazine_rack",
        "magazine rack",
        "texts",
        "opensource",
        "community",
        "inlibrary",
        "printdisabled",
        "additional_collections",
        "internetarchivebooks",
        "americana",
        "pdf",
        "scan",
        "scans",
        "ocr",
        "english",
        "spanish",
        "french",
        "german",
        "italian",
        "portuguese",
        "dutch",
        "japanese",
        "russian",
        "chinese",
        "polish",
        "swedish",
        "eng",
        "spa",
        "fre",
        "ger",
        "ita",
    ])
});

static DOMAIN_KEYWORDS: &[&str] = &[
    "science fiction",
    "pulp fiction",
    "weird tales",
    "weird fiction",
    "detective fiction",
    "short stories",
    "space opera",
    "role-playing games",
    "video games",
    "comic books",
    "graphic novel",
    "user group",
    "amateur radio",
    "ham radio",
    "mail order",
    "price list",
    "trade catalog",
    "seed catalog",
    "official gazette",
    "diario oficial",
    "boletin oficial",
    "newspaper",
    "fanzine",
    "fanzines",
    "newsletter",
    "newsletters",
    "bulletin",
    "catalog",
    "catalogs",
    "catalogue",
    "brochure",
    "flyer",
    "zines",
    "comics",
    "manga",
    "superhero",
    "superheroes",
    "cyberpunk",
    "computers",
    "computing",
    "electronics",
    "radio",
    "astronomy",
    "physics",
    "chemistry",
    "biology",
    "robotics",
    "aviation",
    "automotive",
    "motorcycles",
    "photography",
    "architecture",
    "cooking",
    "gardening",
    "woodworking",
    "punk",
    "hardcore",
    "anarchism",
    "horror",
    "fantasy",
    "mystery",
    "detective",
    "western",
    "romance",
    "thriller",
    "cinema",
    "movies",
    "music",
    "history",
    "sports",
    "fashion",
    "nintendo",
    "playstation",
    "sega",
    "amiga",
    "atari",
    "commodore",
    "macintosh",
    "linux",
    "unix",
];

pub fn clean_and_truncate_description(
    raw: Option<&serde_json::Value>,
    max_chars: usize,
) -> Option<String> {
    let parts = as_array(raw);
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join(" ");
    let stripped = HTML_TAG_RE.replace_all(&joined, " ");
    let collapsed = MULTI_WS_RE.replace_all(&stripped, " ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        return Some(trimmed.to_string());
    }
    let mut end_byte = trimmed.len();
    for (i, (byte_idx, _)) in trimmed.char_indices().enumerate() {
        if i == max_chars {
            end_byte = byte_idx;
            break;
        }
    }
    let slice = &trimmed[..end_byte];
    let cut = slice
        .rfind(' ')
        .filter(|&idx| idx > slice.len() / 2)
        .unwrap_or(slice.len());
    Some(slice[..cut].trim().to_string())
}

fn synonym_fold(tag: &str) -> &str {
    match tag {
        "sci-fi" | "scifi" | "sf" | "sci fi" | "science-fiction" => "science fiction",
        "pc" | "microcomputer" | "microcomputers" | "personal computer" | "personal computers" => {
            "computers"
        }
        "videogame" | "videogames" | "video game" | "computer game" | "computer games" => {
            "video games"
        }
        "comic" | "comic book" | "comic books" | "comix" => "comics",
        "fanzine" | "fanzines" | "zine" | "minizine" | "mini-zine" => "zines",
        "pulp" | "pulp magazine" | "pulp magazines" | "pulps" => "pulp fiction",
        "catalogue" | "catalogues" | "catalog" => "catalogs",
        "newsletter" => "newsletters",
        "bulletin" => "bulletins",
        "short story" | "short-story" | "short-stories" => "short stories",
        "rpg" | "roleplaying" | "role-playing" | "role playing games" => "role-playing games",
        "superhero" => "superheroes",
        "newspaper" => "newspapers",
        "hi-fi" | "hi fi" => "hifi",
        "users group" => "user group",
        _ => tag,
    }
}

fn collection_default_tag(col: &str) -> Option<&'static str> {
    match col {
        "computermagazines" | "folkscanomy_computer" | "retrocomputing" => Some("computers"),
        "folkscanomy_electronics" => Some("electronics"),
        "folkscanomy_science" => Some("science"),
        "videogames" | "gamemagazines" | "videogamemagazines" => Some("video games"),
        "cinemamagazines" | "cinemamagazinesmisc" => Some("cinema"),
        "newsmagazines" => Some("news"),
        "politicalmagazines" | "politicalmagazinesmisc" => Some("politics"),
        "artmagazines" => Some("art"),
        "lifestylemagazines" | "lifestylemagazines_misc" | "travelmagazines" => Some("lifestyle"),
        "pulpmagazinearchive" => Some("pulp fiction"),
        "comics" | "comics_inbox" => Some("comics"),
        "zines" | "fanzines" => Some("zines"),
        "newsletters" | "newsletters_inbox" => Some("newsletters"),
        "catalogs" | "trade_catalogs" | "mail_order_catalogs" | "seed_catalogs" => Some("catalogs"),
        "newspapers" | "pub_newspapers" => Some("newspapers"),
        _ => None,
    }
}

/// Maps curated Internet Archive genre collections to `(weight, target_categories)`
/// across packs so existing staged catalogs benefit immediately on reclassify.
/// Broad collections (`newsmagazines`, `travelmagazines`, `lifestylemagazines`) get a
/// moderate weight so title/tag signals (e.g. "Technology" in MIT Technology Review)
/// remain strong alongside them.
fn collection_categories(col_lower: &str) -> (f64, &'static [&'static str]) {
    match col_lower {
        "computermagazines"
        | "computermagazinesmisc"
        | "commodoremagazines"
        | "applemagazines"
        | "computermagazinesfrench"
        | "computernewsletters"
        | "computernewsletters-misc"
        | "apple-newsletters"
        | "atari-newsletters"
        | "ti-99-newsletters"
        | "folkscanomy_computer"
        | "retrocomputing" => (
            10.0,
            &[
                "Computers & Tech",
                "Computing & User Groups",
                "Computers & Software",
            ],
        ),
        "gamemagazines"
        | "videogamemagazines"
        | "videogamemagazinesmisc"
        | "chinesegamemagazines"
        | "videogames"
        | "diplomacyzines" => (10.0, &["Video Games", "Gaming & Tech"]),
        "sciencemagazines" | "sciencemagazines_misc" | "folkscanomy_science" => {
            (10.0, &["Science & Mechanics", "Science & Academic"])
        }
        "electronicsmagazines"
        | "radiomagazines"
        | "radiomagazinesmisc"
        | "folkscanomy_electronics" => (10.0, &["Electronics & Radio", "Electronics & Audio"]),
        "cinemamagazines"
        | "cinemamagazinesmisc"
        | "videomagazines"
        | "photoplaymagazine"
        | "modernscreen"
        | "classichollywood" => (10.0, &["Movies & TV"]),
        "musicmagazines" | "musicmagazinesmisc" | "misczinespunk" => {
            (10.0, &["Music & Audio", "Music & Punk"])
        }
        "artmagazines"
        | "artmagazines_misc"
        | "photographymagazinesmisc"
        | "fashionmagazines"
        | "usmodernist"
        | "buildingtechnologyheritagelibrary" => {
            (10.0, &["Art & Design", "Art & Comics", "Arts & Culture"])
        }
        "artcatalogs" => (10.0, &["Books & Media", "Art & Design"]),
        "transportationmagazines" | "transportationmagazinesmisc" | "automotive-brochures" => {
            (10.0, &["Cars & Aviation", "Automotive & Parts"])
        }
        "internationaltoolcataloglibrary" => (10.0, &["Tools & Hardware"]),
        "europeannurserycatalogues" => (10.0, &["Home & Garden"]),
        "sportsmagazines"
        | "sportsmagazines_misc"
        | "prosportsmediaguides"
        | "wrestlingmagazinesmisc"
        | "outdoormagazines" => (10.0, &["Sports & Outdoors"]),
        "historymagazines"
        | "historymagazinesmisc"
        | "writingmagazines"
        | "writingmagazinesmisc"
        | "regional_culture_magazines" => (8.0, &["History & Literature", "Personal & Literary"]),
        "militarymagazines_misc" => (8.0, &["History & Literature", "News & Politics"]),
        "humor_magazines" | "humormagazines_misc" => (8.0, &["Humor & Satire"]),
        "kidmagazines" | "kidmagazinesmisc" => (10.0, &["Kids & Youth"]),
        "faithmagazines" => (10.0, &["Faith & Religion"]),
        "politicalmagazines"
        | "politicalmagazinesmisc"
        | "misczinesanarchism"
        | "zines_various_anarchism"
        | "zines_various_socialism"
        | "zines_various_antifascism"
        | "zinesmiscskinhead"
        | "attac_zines" => (10.0, &["News & Politics", "Politics & Activism"]),
        "newsletter-koho-kami" => (10.0, &["Community & Local"]),
        "businessmagazines" | "businessmagazines_misc" => {
            (8.0, &["News & Politics", "Business & Trade"])
        }
        "newsmagazines" => (6.0, &["News & Politics"]),
        "cookingmiscellaneous" | "riviste-cucina" | "househomemagazinesmisc" => {
            (10.0, &["Lifestyle & Hobbies"])
        }
        "lifestylemagazines"
        | "lifestylemagazines_misc"
        | "travelmagazines"
        | "travelmagazinesmisc"
        | "hobbymagazines"
        | "mischobbymagazines"
        | "healthandfitnessmagazines" => (6.0, &["Lifestyle & Hobbies", "Clubs & Hobbies"]),
        "webcomicuniverse" | "comic_fanzines" => (8.0, &["Indie & Underground"]),
        "fawcett-comics" | "ace-comics" => (10.0, &["Superheroes"]),
        "dutchcomicbooks" => (10.0, &["International"]),
        "animemangamagazines" | "miscanimemangamagazines" => (10.0, &["Anime Magazines"]),
        "manga_dojinshi" => (10.0, &["Doujinshi & Indie"]),
        "pulp_misc_sf"
        | "sfmagazines"
        | "luchadores_del_espacio"
        | "bolsilibros_la_conquista_del_espacio"
        | "espacio_el_mundo_futuro"
        | "heroes_del_espacio" => (10.0, &["Science Fiction"]),
        "pulp_misc_adventure" => (10.0, &["Adventure & Action"]),
        "pulp_misc_mystery" => (10.0, &["Mystery & Detective"]),
        "pulp_misc_western" => (10.0, &["Western"]),
        "pulp_misc_horror" => (10.0, &["Horror & Supernatural"]),
        _ => (0.0, &[]),
    }
}

pub fn normalize_tag(raw: &str) -> Option<String> {
    let lower = raw.to_lowercase();
    let collapsed = MULTI_WS_RE.replace_all(&lower, " ");
    let trimmed = collapsed
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | ':' | '"' | '\'' | '(' | ')' | '[' | ']'));
    let char_len = trimmed.chars().count();
    if !(2..=48).contains(&char_len) {
        return None;
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if NOISE_TAGS.contains(trimmed) || trimmed.contains("magazine_rack") {
        return None;
    }
    let folded = synonym_fold(trimmed);
    if NOISE_TAGS.contains(folded) {
        return None;
    }
    Some(folded.to_string())
}

/// Lowercases text and strips Unicode combining diacritical marks so accented
/// titles (e.g. "Boletín Oficial") match ASCII rules ("boletin oficial").
pub fn fold_diacritics(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.nfd() {
        if !is_combining_mark(ch) {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

fn contains_term(haystack_lower: &str, needle_lower: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle_lower) {
        let abs = start + pos;
        let end = abs + needle_lower.len();
        let before_ok = abs == 0
            || !haystack_lower[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let after_ok = end == haystack_lower.len()
            || !haystack_lower[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = abs + needle_lower.len();
    }
    false
}

pub fn normalize_issue_tags(
    raw_subject: Option<&serde_json::Value>,
    collections: &[String],
    title: &str,
    description: Option<&str>,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for col in collections {
        if let Some(tag) = collection_default_tag(col.to_lowercase().trim()) {
            if seen.insert(tag.to_string()) {
                out.push(tag.to_string());
            }
        }
    }

    for subj in as_array(raw_subject) {
        for part in subj.split([';', ',', '|']) {
            if let Some(norm) = normalize_tag(part) {
                if seen.insert(norm.clone()) {
                    out.push(norm);
                    if out.len() >= MAX_ISSUE_TAGS {
                        return out;
                    }
                }
            }
        }
    }

    let mut text = title.to_lowercase();
    if let Some(desc) = description {
        text.push(' ');
        text.push_str(&desc.to_lowercase());
    }
    for kw in DOMAIN_KEYWORDS {
        if contains_term(&text, kw) {
            if let Some(norm) = normalize_tag(kw) {
                if seen.insert(norm.clone()) {
                    out.push(norm);
                    if out.len() >= MAX_ISSUE_TAGS {
                        return out;
                    }
                }
            }
        }
    }

    out
}

#[derive(Debug, Default)]
pub struct SeriesClassificationInput {
    pub series_name: String,
    pub collections: HashMap<String, usize>,
    pub tags: HashMap<String, usize>,
    pub sample_titles: Vec<String>,
    pub sample_descriptions: Vec<String>,
    pub issue_count: usize,
    pub tagged_issue_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackScoreBreakdown {
    pub pack_id: String,
    pub total: f64,
    pub collection_score: f64,
    pub tag_score: f64,
    pub title_score: f64,
    pub desc_score: f64,
    pub penalty_score: f64,
    pub hits: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryScoreBreakdown {
    pub category: String,
    pub score: f64,
    pub selected: bool,
    pub hits: Vec<String>,
}

fn collection_weight(col_lower: &str) -> f64 {
    match col_lower {
        "magazine_rack" | "magazine_rack_misc" | "magazines" => 2.5,
        "folkscanomy_computer"
        | "folkscanomy_electronics"
        | "folkscanomy_science"
        | "computermagazines"
        | "cinemamagazinesmisc"
        | "newsmagazines" => 4.0,
        // Curated genre-specific IA magazine collections are strong, reliable signals
        // and should outweigh noisy umbrella uploads like `zines_inbox` or `newsletters`.
        "cinemamagazines"
        | "photoplaymagazine"
        | "modernscreen"
        | "classichollywood"
        | "videomagazines"
        | "gamemagazines"
        | "videogamemagazines"
        | "videogamemagazinesmisc"
        | "chinesegamemagazines"
        | "computermagazinesmisc"
        | "commodoremagazines"
        | "applemagazines"
        | "computermagazinesfrench"
        | "sciencemagazines"
        | "sciencemagazines_misc"
        | "electronicsmagazines"
        | "radiomagazines"
        | "radiomagazinesmisc"
        | "musicmagazines"
        | "musicmagazinesmisc"
        | "sportsmagazines"
        | "sportsmagazines_misc"
        | "prosportsmediaguides"
        | "wrestlingmagazinesmisc"
        | "transportationmagazines"
        | "transportationmagazinesmisc"
        | "businessmagazines"
        | "businessmagazines_misc"
        | "politicalmagazines"
        | "politicalmagazinesmisc"
        | "faithmagazines"
        | "lifestylemagazines"
        | "lifestylemagazines_misc"
        | "cookingmiscellaneous"
        | "riviste-cucina"
        | "househomemagazinesmisc"
        | "hobbymagazines"
        | "mischobbymagazines"
        | "outdoormagazines"
        | "healthandfitnessmagazines"
        | "writingmagazines"
        | "writingmagazinesmisc"
        | "historymagazines"
        | "historymagazinesmisc"
        | "militarymagazines_misc"
        | "regional_culture_magazines"
        | "kidmagazines"
        | "kidmagazinesmisc"
        | "travelmagazines"
        | "travelmagazinesmisc"
        | "artmagazines"
        | "artmagazines_misc"
        | "photographymagazinesmisc"
        | "fashionmagazines" => 11.0,
        // Moderate weight so comic-satire titles (Cracked, MAD) can still win `comics` via title rules.
        "humor_magazines" | "humormagazines_misc" => 4.0,
        "sfmagazines" => 6.0,
        "manga_novels" => 14.0,
        "manga_library"
        | "manga_unsorted"
        | "manga_dojinshi"
        | "animemangamagazines"
        | "miscanimemangamagazines" => 11.0,
        "pulpmagazinearchive"
        | "pulps"
        | "pulp_misc_sf"
        | "pulp_misc_mystery"
        | "pulp_misc_western"
        | "pulp_misc_horror"
        | "comics"
        | "comics_inbox"
        | "webcomicuniverse"
        | "dutchcomicbooks"
        | "comic_fanzines"
        | "zines"
        | "fanzines"
        | "underground_press"
        | "misczinesanarchism"
        | "zines_various_anarchism"
        | "zines_various_socialism"
        | "zines_various_antifascism"
        | "zinesmiscskinhead"
        | "attac_zines"
        | "misczinespunk"
        | "diplomacyzines"
        | "newsletters"
        | "newsletters_inbox"
        | "computernewsletters"
        | "computernewsletters-misc"
        | "apple-newsletters"
        | "atari-newsletters"
        | "ti-99-newsletters"
        | "ufonewsletters"
        | "catalogs"
        | "trade_catalogs"
        | "mail_order_catalogs"
        | "seed_catalogs"
        | "jpn-brochures"
        | "newspapers"
        | "pub_newspapers" => 10.0,
        _ => 6.0,
    }
}

/// Computes a smooth, ratio-sensitive multiplier in `[0.0, 1.0]`.
/// Unlike the old `0.4 + 0.6 * ratio` floor (which gave 40% weight to a single
/// noisy issue out of 100), sparse matches contribute proportionally less while
/// single-issue series with `ratio == 1.0` still get full credit.
fn ratio_multiplier(count: usize, total: usize) -> f64 {
    let denom = total.max(1) as f64;
    let ratio = (count as f64 / denom).min(1.0);
    if total >= 5 && ratio < 0.05 {
        return 0.0;
    }
    ratio.sqrt().min(1.0) * 0.5 + ratio * 0.5
}

struct CompiledPack {
    id: String,
    priority: i32,
    is_default: bool,
    collections: Vec<String>,
    exclude_collections: Vec<String>,
    tags: Vec<String>,
    title_keywords: Vec<String>,
    weak_title_keywords: Vec<String>,
    exclude_keywords: Vec<String>,
    category_rules: Vec<(String, Vec<String>)>,
}

/// Pre-folded `PacksConfig` rules so bulk series classification avoids repeating
/// Unicode NFD normalization and lowercasing per series.
pub struct CompiledPacksConfig {
    packs: Vec<CompiledPack>,
    default_idx: Option<usize>,
}

impl CompiledPacksConfig {
    pub fn compile(cfg: &PacksConfig) -> Self {
        let mut packs = Vec::with_capacity(cfg.packs.len());
        let mut default_idx = None;
        for (i, p) in cfg.packs.iter().enumerate() {
            let is_default = p.id == "magazines";
            if is_default {
                default_idx = Some(i);
            }
            let mut category_rules = Vec::new();
            for cat in &p.categories {
                if cat.eq_ignore_ascii_case("General") {
                    continue;
                }
                if let Some(kws) = p.category_rules.get(cat) {
                    category_rules.push((
                        cat.clone(),
                        kws.iter().map(|k| fold_diacritics(k)).collect(),
                    ));
                }
            }
            packs.push(CompiledPack {
                id: p.id.clone(),
                priority: p.priority,
                is_default,
                collections: p.collections.iter().map(|c| c.to_lowercase()).collect(),
                exclude_collections: p
                    .exclude_collections
                    .iter()
                    .map(|c| c.to_lowercase())
                    .collect(),
                tags: p.tags.iter().map(|t| fold_diacritics(t)).collect(),
                title_keywords: p
                    .title_keywords
                    .iter()
                    .map(|k| fold_diacritics(k))
                    .collect(),
                weak_title_keywords: p
                    .weak_title_keywords
                    .iter()
                    .map(|k| fold_diacritics(k))
                    .collect(),
                exclude_keywords: p
                    .exclude_keywords
                    .iter()
                    .map(|k| fold_diacritics(k))
                    .collect(),
                category_rules,
            });
        }
        if default_idx.is_none() && !packs.is_empty() {
            default_idx = Some(0);
        }
        Self { packs, default_idx }
    }
}

/// Classifies a series using precompiled rules and returns
/// `(winning_pack_id, categories, sorted_pack_breakdowns, category_breakdowns)`.
pub fn classify_series_full_compiled(
    input: &SeriesClassificationInput,
    compiled: &CompiledPacksConfig,
) -> (
    String,
    Vec<String>,
    Vec<PackScoreBreakdown>,
    Vec<CategoryScoreBreakdown>,
) {
    let name_norm = fold_diacritics(&input.series_name);
    let titles_norm: Vec<String> = input
        .sample_titles
        .iter()
        .map(|t| fold_diacritics(t))
        .collect();
    let descs_norm: Vec<String> = input
        .sample_descriptions
        .iter()
        .map(|d| fold_diacritics(d))
        .collect();
    let title_denom = titles_norm.len().max(1) as f64;
    let desc_denom = descs_norm.len().max(1) as f64;

    let mut folded_tags: HashMap<String, usize> = HashMap::with_capacity(input.tags.len());
    for (k, &v) in &input.tags {
        *folded_tags.entry(fold_diacritics(k)).or_insert(0) += v;
    }

    let mut best_pack = compiled.default_idx.and_then(|idx| compiled.packs.get(idx));
    let mut best_score = f64::NEG_INFINITY;
    let mut best_priority = i32::MIN;
    let mut breakdowns: Vec<PackScoreBreakdown> = Vec::with_capacity(compiled.packs.len());

    for pack in &compiled.packs {
        let mut collection_score = 0.0f64;
        let mut tag_score = 0.0f64;
        let mut title_score = 0.0f64;
        let mut desc_score = 0.0f64;
        let mut penalty_score = 0.0f64;
        let mut hits: Vec<String> = Vec::new();
        let is_default_pack = pack.is_default;

        for col_lower in &pack.collections {
            if let Some(&cnt) = input.collections.get(col_lower) {
                let mult = ratio_multiplier(cnt, input.issue_count);
                if mult > 0.0 {
                    let add = collection_weight(col_lower) * mult;
                    collection_score += add;
                    hits.push(format!(
                        "col:{col_lower}({cnt}/{},{add:.2})",
                        input.issue_count.max(1)
                    ));
                }
            }
        }

        for col_lower in &pack.exclude_collections {
            if let Some(&cnt) = input.collections.get(col_lower) {
                let mult = ratio_multiplier(cnt, input.issue_count);
                if mult > 0.0 {
                    let pen = 10.0 * mult;
                    penalty_score -= pen;
                    hits.push(format!("ex_col:{col_lower}(-{pen:.2})"));
                }
            }
        }

        for tag_norm in &pack.tags {
            if let Some(&cnt) = folded_tags.get(tag_norm) {
                let mult = ratio_multiplier(cnt, input.issue_count);
                if mult > 0.0 {
                    let add = 3.5 * mult;
                    tag_score += add;
                    hits.push(format!(
                        "tag:{tag_norm}({cnt}/{},{add:.2})",
                        input.issue_count.max(1)
                    ));
                }
            }
        }

        for kw_norm in &pack.title_keywords {
            if contains_term(&name_norm, kw_norm) {
                let add = if is_default_pack { 1.5 } else { 7.0 };
                title_score += add;
                hits.push(format!("name:{kw_norm}(+{add:.2})"));
            } else if !titles_norm.is_empty() {
                let matched = titles_norm
                    .iter()
                    .filter(|t| contains_term(t, kw_norm))
                    .count();
                if matched > 0 {
                    let frac = matched as f64 / title_denom;
                    // Ignore isolated 1-off supplement/annual titles inside large series.
                    if titles_norm.len() < 3 || frac >= 0.25 {
                        let base = if is_default_pack { 0.8 } else { 3.5 };
                        let add = base * frac;
                        title_score += add;
                        hits.push(format!(
                            "title:{kw_norm}({matched}/{},+{add:.2})",
                            titles_norm.len()
                        ));
                    }
                }
            }
            if !descs_norm.is_empty() {
                let matched = descs_norm
                    .iter()
                    .filter(|d| contains_term(d, kw_norm))
                    .count();
                if matched > 0 {
                    let frac = matched as f64 / desc_denom;
                    if descs_norm.len() < 3 || frac >= 0.25 {
                        let base = if is_default_pack { 0.4 } else { 1.5 };
                        let add = base * frac;
                        desc_score += add;
                        hits.push(format!(
                            "desc:{kw_norm}({matched}/{},+{add:.2})",
                            descs_norm.len()
                        ));
                    }
                }
            }
        }

        // Weak keywords provide gentle reinforcement without hijacking a series on their own.
        for kw_norm in &pack.weak_title_keywords {
            if contains_term(&name_norm, kw_norm) {
                let add = if is_default_pack { 0.5 } else { 1.5 };
                title_score += add;
                hits.push(format!("weak_name:{kw_norm}(+{add:.2})"));
            } else if !titles_norm.is_empty() {
                let matched = titles_norm
                    .iter()
                    .filter(|t| contains_term(t, kw_norm))
                    .count();
                let frac = matched as f64 / title_denom;
                if matched > 0 && frac >= 0.5 {
                    let add = (if is_default_pack { 0.25 } else { 0.75 }) * frac;
                    title_score += add;
                    hits.push(format!(
                        "weak_title:{kw_norm}({matched}/{},+{add:.2})",
                        titles_norm.len()
                    ));
                }
            }
        }

        for kw_norm in &pack.exclude_keywords {
            if contains_term(&name_norm, kw_norm) {
                penalty_score -= 6.0;
                hits.push(format!("ex_name:{kw_norm}(-6.00)"));
            } else if !titles_norm.is_empty() {
                let matched = titles_norm
                    .iter()
                    .filter(|t| contains_term(t, kw_norm))
                    .count();
                let frac = matched as f64 / title_denom;
                if matched > 0 && frac >= 0.5 {
                    let pen = 4.0 * frac;
                    penalty_score -= pen;
                    hits.push(format!(
                        "ex_title:{kw_norm}({matched}/{},-{pen:.2})",
                        titles_norm.len()
                    ));
                }
            }
        }

        let total = collection_score + tag_score + title_score + desc_score + penalty_score;

        // A non-default pack should not steal from `magazines` solely on weak hints.
        let eligible = is_default_pack
            || (total > 0.0
                && (collection_score > 0.0
                    || tag_score > 0.0
                    || title_score >= 3.0
                    || desc_score >= 1.5));

        breakdowns.push(PackScoreBreakdown {
            pack_id: pack.id.clone(),
            total,
            collection_score,
            tag_score,
            title_score,
            desc_score,
            penalty_score,
            hits,
        });

        if !eligible {
            continue;
        }

        let better = total > best_score + 0.001
            || ((total - best_score).abs() <= 0.001 && pack.priority > best_priority);
        if better {
            best_score = total;
            best_priority = pack.priority;
            best_pack = Some(pack);
        }
    }

    breakdowns.sort_by(|a, b| {
        b.total
            .partial_cmp(&a.total)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.pack_id.cmp(&b.pack_id))
    });

    let Some(winner) = best_pack else {
        return (
            "magazines".to_string(),
            vec!["General".to_string()],
            breakdowns,
            Vec::new(),
        );
    };

    let tag_denom = if input.tagged_issue_count > 0 {
        input.tagged_issue_count
    } else {
        input.issue_count
    };
    let (categories, category_breakdowns) = classify_categories_detailed_compiled(
        &input.collections,
        &folded_tags,
        input.issue_count,
        tag_denom,
        winner,
        &name_norm,
        &titles_norm,
        &descs_norm,
    );
    (
        winner.id.clone(),
        categories,
        breakdowns,
        category_breakdowns,
    )
}

/// Classifies a series using precompiled rules and returns
/// `(winning_pack_id, categories, sorted_pack_breakdowns)`.
pub fn classify_series_detailed_compiled(
    input: &SeriesClassificationInput,
    compiled: &CompiledPacksConfig,
) -> (String, Vec<String>, Vec<PackScoreBreakdown>) {
    let (pack_id, categories, breakdowns, _) = classify_series_full_compiled(input, compiled);
    (pack_id, categories, breakdowns)
}

/// Classifies a series and returns `(winning_pack_id, categories, sorted_pack_breakdowns)`.
#[cfg(test)]
pub fn classify_series_detailed(
    input: &SeriesClassificationInput,
    packs: &PacksConfig,
) -> (String, Vec<String>, Vec<PackScoreBreakdown>) {
    let compiled = CompiledPacksConfig::compile(packs);
    classify_series_detailed_compiled(input, &compiled)
}

/// Classifies a series into `(content_type, categories)` using precompiled rules.
pub fn classify_series_compiled(
    input: &SeriesClassificationInput,
    compiled: &CompiledPacksConfig,
) -> (String, Vec<String>) {
    let (pack_id, categories, _) = classify_series_detailed_compiled(input, compiled);
    (pack_id, categories)
}

/// Classifies a series into `(content_type, categories)` using declarative `packs.toml` rules.
#[cfg(test)]
pub fn classify_series(
    input: &SeriesClassificationInput,
    packs: &PacksConfig,
) -> (String, Vec<String>) {
    let compiled = CompiledPacksConfig::compile(packs);
    classify_series_compiled(input, &compiled)
}

#[allow(clippy::too_many_arguments)]
fn classify_categories_detailed_compiled(
    collections: &HashMap<String, usize>,
    folded_tags: &HashMap<String, usize>,
    issue_count: usize,
    tag_denom: usize,
    pack: &CompiledPack,
    name_norm: &str,
    titles_norm: &[String],
    descs_norm: &[String],
) -> (Vec<String>, Vec<CategoryScoreBreakdown>) {
    let mut scores: Vec<(&str, f64, Vec<String>)> = Vec::new();
    let title_denom = titles_norm.len().max(1) as f64;
    let desc_denom = descs_norm.len().max(1) as f64;

    for (cat, keywords) in &pack.category_rules {
        let mut score = 0.0f64;
        let mut hits: Vec<String> = Vec::new();

        for (col_lower, &cnt) in collections {
            let (col_weight, target_cats) = collection_categories(col_lower);
            if col_weight > 0.0 && target_cats.iter().any(|c| c.eq_ignore_ascii_case(cat)) {
                let mult = ratio_multiplier(cnt, issue_count);
                if mult > 0.0 {
                    let add = col_weight * mult;
                    score += add;
                    hits.push(format!(
                        "col:{col_lower}({cnt}/{},+{add:.2})",
                        issue_count.max(1)
                    ));
                }
            }
        }

        for kw_norm in keywords {
            if let Some(&cnt) = folded_tags.get(kw_norm) {
                let mult = ratio_multiplier(cnt, tag_denom);
                if mult > 0.0 {
                    let add = 9.0 * mult;
                    score += add;
                    hits.push(format!(
                        "tag:{kw_norm}({cnt}/{},+{add:.2})",
                        tag_denom.max(1)
                    ));
                }
            }
            if contains_term(name_norm, kw_norm) {
                score += 5.5;
                hits.push(format!("name:{kw_norm}(+5.5)"));
            } else if !titles_norm.is_empty() {
                let matched = titles_norm
                    .iter()
                    .filter(|t| contains_term(t, kw_norm))
                    .count();
                if matched > 0 {
                    let frac = matched as f64 / title_denom;
                    if titles_norm.len() < 3 || frac >= 0.25 {
                        let add = 2.5 * frac;
                        score += add;
                        hits.push(format!(
                            "title:{kw_norm}({matched}/{},+{add:.2})",
                            titles_norm.len()
                        ));
                    }
                }
            }
            if !descs_norm.is_empty() {
                let matched = descs_norm
                    .iter()
                    .filter(|d| contains_term(d, kw_norm))
                    .count();
                if matched > 0 {
                    let frac = matched as f64 / desc_denom;
                    if descs_norm.len() < 3 || frac >= 0.25 {
                        let add = 1.5 * frac;
                        score += add;
                        hits.push(format!(
                            "desc:{kw_norm}({matched}/{},+{add:.2})",
                            descs_norm.len()
                        ));
                    }
                }
            }
        }
        if score > 0.0 {
            scores.push((cat.as_str(), score, hits));
        }
    }

    scores.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(b.0))
    });

    let top_score = scores.first().map(|s| s.1).unwrap_or(0.0);
    let mut picked: Vec<String> = Vec::new();
    let mut breakdowns: Vec<CategoryScoreBreakdown> = Vec::with_capacity(scores.len());
    for (idx, (cat, score, hits)) in scores.into_iter().enumerate() {
        let selected = if idx == 0 {
            score >= 1.5
        } else if idx < 3 {
            score >= 3.0 && score >= top_score * 0.35
        } else {
            false
        };
        if selected {
            picked.push(cat.to_string());
        }
        breakdowns.push(CategoryScoreBreakdown {
            category: cat.to_string(),
            score: (score * 100.0).round() / 100.0,
            selected,
            hits,
        });
    }

    if picked.is_empty() {
        (vec!["General".to_string()], breakdowns)
    } else {
        (picked, breakdowns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_synonyms_strips_noise_and_exceeds_old_five_tag_cap() {
        let subj = json!(
            "sci-fi; pc; magazine; youtube; gameplay; comic books; fanzine; pulp; short story; astronomy; robotics"
        );
        let tags = normalize_issue_tags(
            Some(&subj),
            &["magazine_rack".into(), "pulpmagazinearchive".into()],
            "Amazing Stories: Weird Tales",
            Some("A classic <b>short stories</b> issue with space opera."),
        );
        assert!(tags.contains(&"science fiction".to_string()));
        assert!(tags.contains(&"computers".to_string()));
        assert!(tags.contains(&"comics".to_string()));
        assert!(tags.contains(&"zines".to_string()));
        assert!(tags.contains(&"pulp fiction".to_string()));
        assert!(tags.contains(&"short stories".to_string()));
        assert!(tags.contains(&"space opera".to_string()));
        assert!(!tags.contains(&"magazine".to_string()));
        assert!(!tags.contains(&"youtube".to_string()));
        assert!(!tags.contains(&"gameplay".to_string()));
        assert!(!tags.contains(&"magazine_rack".to_string()));
        assert!(tags.len() > 5);
    }

    #[test]
    fn strips_html_and_truncates_description() {
        let long = format!("<p>Intro</p> {}", "word ".repeat(120));
        let cleaned = clean_and_truncate_description(Some(&json!(long)), 360).unwrap();
        assert!(!cleaned.contains("<p>"));
        assert!(cleaned.chars().count() <= 360);
        assert!(cleaned.starts_with("Intro word"));
    }

    #[test]
    fn classifies_pulp_inside_magazine_rack_and_newspaper_separately() {
        let cfg = PacksConfig::load_default().unwrap();

        let pulp = SeriesClassificationInput {
            series_name: "Astounding Science Fiction".into(),
            collections: HashMap::from([
                ("magazine_rack".into(), 10),
                ("pulpmagazinearchive".into(), 10),
            ]),
            tags: HashMap::from([
                ("pulp fiction".into(), 10),
                ("science fiction".into(), 10),
                ("short stories".into(), 8),
            ]),
            sample_titles: vec!["Astounding Science Fiction Vol 1".into()],
            issue_count: 10,
            ..Default::default()
        };
        let (pack_id, cats) = classify_series(&pulp, &cfg);
        assert_eq!(pack_id, "pulps");
        assert!(cats.contains(&"Science Fiction".to_string()));

        let paper = SeriesClassificationInput {
            series_name: "Diario Oficial Uruguay".into(),
            collections: HashMap::from([("magazine_rack".into(), 10)]),
            tags: HashMap::from([("diario oficial".into(), 10)]),
            sample_titles: vec!["Diario Oficial Uruguay 1990-01-01".into()],
            issue_count: 10,
            ..Default::default()
        };
        let (paper_pack, paper_cats) = classify_series(&paper, &cfg);
        assert_eq!(paper_pack, "newspapers");
        assert_eq!(paper_cats, vec!["General".to_string()]);
    }

    #[test]
    fn folds_diacritics_for_non_ascii_titles() {
        let cfg = PacksConfig::load_default().unwrap();
        let boletin = SeriesClassificationInput {
            series_name: "Boletín Oficial de la República Argentina.".into(),
            sample_titles: vec![
                "Boletín Oficial de la República Argentina. 1893 1ra sección".into(),
            ],
            issue_count: 50,
            ..Default::default()
        };
        let (pack_id, _) = classify_series(&boletin, &cfg);
        assert_eq!(pack_id, "newspapers");

        let bollettino = SeriesClassificationInput {
            series_name: "Bollettino Ufficiale - Reg. Friuli Venezia Giulia".into(),
            collections: HashMap::from([("newsletters".into(), 50), ("magazine_rack".into(), 50)]),
            tags: HashMap::from([
                ("bollettino ufficiale".into(), 50),
                ("newsletters".into(), 50),
            ]),
            sample_titles: vec!["Bollettino Ufficiale 2020".into()],
            issue_count: 50,
            ..Default::default()
        };
        assert_eq!(classify_series(&bollettino, &cfg).0, "newspapers");

        let am_cine = SeriesClassificationInput {
            series_name: "American Cinematographer".into(),
            collections: HashMap::from([
                ("cinemamagazines".into(), 50),
                ("magazine_rack".into(), 50),
                ("newsletters".into(), 38),
            ]),
            tags: HashMap::from([("newsletters".into(), 38)]),
            sample_titles: vec!["American Cinematographer 1990-01".into()],
            issue_count: 50,
            ..Default::default()
        };
        assert_eq!(classify_series(&am_cine, &cfg).0, "magazines");
    }

    #[test]
    fn weak_keywords_and_sparse_noise_do_not_steal_magazines() {
        let cfg = PacksConfig::load_default().unwrap();

        let retro_gamer = SeriesClassificationInput {
            series_name: "Retro Gamer".into(),
            sample_titles: vec![
                "Retro Gamer 01".into(),
                "Retro Gamer 02".into(),
                "Retro Gamer 03".into(),
                "Retro Gamer 04".into(),
                "Retro Gamer 05".into(),
                "Retro Gamer Annual Vol 1".into(),
            ],
            tags: HashMap::from([("comics".into(), 1)]), // 1/100 noisy tag
            issue_count: 100,
            ..Default::default()
        };
        assert_eq!(classify_series(&retro_gamer, &cfg).0, "magazines");

        for (name, sample) in [
            ("DIY Information", "DIY Information 1990-01"),
            (
                "Engadget DISTRO Magazine",
                "Engadget DISTRO Magazine Issue 1",
            ),
            (
                "Paranormal Underground Magazine",
                "Paranormal Underground Magazine Vol 2",
            ),
            ("Literary Digest, The", "Literary Digest, The (1897-01-02)"),
        ] {
            let inp = SeriesClassificationInput {
                series_name: name.into(),
                sample_titles: vec![sample.into()],
                issue_count: 10,
                ..Default::default()
            };
            assert_eq!(classify_series(&inp, &cfg).0, "magazines", "series: {name}");
        }
    }

    #[test]
    fn detailed_breakdown_reports_scores_and_hits() {
        let cfg = PacksConfig::load_default().unwrap();
        let inp = SeriesClassificationInput {
            series_name: "Weird Tales".into(),
            collections: HashMap::from([("pulpmagazinearchive".into(), 10)]),
            sample_titles: vec!["Weird Tales 1936-01".into()],
            issue_count: 10,
            ..Default::default()
        };
        let (winner, _cats, breakdown) = classify_series_detailed(&inp, &cfg);
        assert_eq!(winner, "pulps");
        assert_eq!(breakdown[0].pack_id, "pulps");
        assert!(breakdown[0].collection_score > 0.0);
        assert!(!breakdown[0].hits.is_empty());
    }

    #[test]
    fn suppresses_stray_category_tags_and_excludes_manga_novels() {
        let cfg = PacksConfig::load_default().unwrap();

        let time_like = SeriesClassificationInput {
            series_name: "Time".into(),
            collections: HashMap::from([
                ("magazine_rack".into(), 2000),
                ("newsmagazines".into(), 1990),
            ]),
            tags: HashMap::from([
                ("news".into(), 42),
                ("video games".into(), 4),
                ("nintendo".into(), 2),
                ("gaming".into(), 1),
            ]),
            sample_titles: vec!["Time Magazine 1999".into()],
            issue_count: 2000,
            tagged_issue_count: 400,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&time_like, &cfg);
        assert_eq!(pack, "magazines");
        assert!(cats.contains(&"News & Politics".to_string()));
        assert!(!cats.contains(&"Video Games".to_string()));

        let light_novel = SeriesClassificationInput {
            series_name: "Mushoku Tensei".into(),
            collections: HashMap::from([
                ("comics".into(), 154),
                ("manga_library".into(), 154),
                ("manga_novels".into(), 152),
            ]),
            tags: HashMap::from([("comics".into(), 154)]),
            sample_titles: vec!["Mushoku Tensei - Volume 01 [Baka-Tsuki]".into()],
            issue_count: 154,
            tagged_issue_count: 154,
            ..Default::default()
        };
        assert_eq!(classify_series(&light_novel, &cfg).0, "books");
    }

    #[test]
    fn classifies_generalized_collection_and_non_english_rules() {
        let cfg = PacksConfig::load_default().unwrap();

        // Catalogs: nursery, tools, automotive, Japanese brochures
        let nursery = SeriesClassificationInput {
            series_name: "Catalogue General".into(),
            collections: HashMap::from([("europeannurserycatalogues".into(), 20)]),
            tags: HashMap::from([
                ("catalogs".into(), 20),
                ("nursery stock catalogs".into(), 20),
            ]),
            issue_count: 20,
            tagged_issue_count: 20,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&nursery, &cfg);
        assert_eq!(pack, "catalogs");
        assert!(cats.contains(&"Home & Garden".to_string()));

        let tools = SeriesClassificationInput {
            series_name: "Je fais tout".into(),
            collections: HashMap::from([("internationaltoolcataloglibrary".into(), 50)]),
            tags: HashMap::from([("catalogs".into(), 50), ("outils à bois".into(), 40)]),
            issue_count: 50,
            tagged_issue_count: 50,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&tools, &cfg);
        assert_eq!(pack, "catalogs");
        assert!(cats.contains(&"Tools & Hardware".to_string()));

        let auto_brochure = SeriesClassificationInput {
            series_name: "1974 Model Line".into(),
            collections: HashMap::from([("automotive-brochures".into(), 10)]),
            tags: HashMap::from([("catalogs".into(), 10), ("car brochure".into(), 10)]),
            issue_count: 10,
            tagged_issue_count: 10,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&auto_brochure, &cfg);
        assert_eq!(pack, "catalogs");
        assert!(cats.contains(&"Automotive & Parts".to_string()));

        // Zines: socialism/communism/antifascism
        let socialist = SeriesClassificationInput {
            series_name: "Militant".into(),
            collections: HashMap::from([("zines_inbox".into(), 100)]),
            tags: HashMap::from([("zines".into(), 100), ("socialism".into(), 100)]),
            issue_count: 100,
            tagged_issue_count: 100,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&socialist, &cfg);
        assert_eq!(pack, "zines");
        assert!(cats.contains(&"Politics & Activism".to_string()));

        // Comics: webcomicuniverse -> Indie & Underground, Turkish/Polish synonyms -> International
        let webcomic = SeriesClassificationInput {
            series_name: "Random Strip".into(),
            collections: HashMap::from([("webcomicuniverse".into(), 15)]),
            tags: HashMap::from([("comics".into(), 15)]),
            issue_count: 15,
            tagged_issue_count: 15,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&webcomic, &cfg);
        assert_eq!(pack, "comics");
        assert!(cats.contains(&"Indie & Underground".to_string()));

        let intl_comic = SeriesClassificationInput {
            series_name: "Milliyet Çocuk".into(),
            collections: HashMap::from([("comics".into(), 40)]),
            tags: HashMap::from([("comics".into(), 40), ("çizgi roman".into(), 30)]),
            issue_count: 40,
            tagged_issue_count: 40,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&intl_comic, &cfg);
        assert_eq!(pack, "comics");
        assert!(cats.contains(&"International".to_string()));

        // Pulps -> Magazines rescue for movie fan magazines
        let photoplay = SeriesClassificationInput {
            series_name: "Photoplay".into(),
            collections: HashMap::from([
                ("photoplaymagazine".into(), 300),
                ("pulpmagazinearchive".into(), 300),
            ]),
            tags: HashMap::from([("pulp fiction".into(), 300), ("cinema".into(), 250)]),
            issue_count: 300,
            tagged_issue_count: 300,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&photoplay, &cfg);
        assert_eq!(pack, "magazines");
        assert!(cats.contains(&"Movies & TV".to_string()));

        // Pulps: Spanish sci-fi bolsilibros collection
        let es_sf = SeriesClassificationInput {
            series_name: "La Saga de los Aznar".into(),
            collections: HashMap::from([
                ("pulps".into(), 30),
                ("luchadores_del_espacio".into(), 30),
            ]),
            tags: HashMap::from([("pulp fiction".into(), 30), ("ciencia ficción".into(), 30)]),
            issue_count: 30,
            tagged_issue_count: 30,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&es_sf, &cfg);
        assert_eq!(pack, "pulps");
        assert!(cats.contains(&"Science Fiction".to_string()));

        // Newsletters: municipal bulletin collection
        let kami = SeriesClassificationInput {
            series_name: "Koho Kami".into(),
            collections: HashMap::from([
                ("newsletters".into(), 20),
                ("newsletter-koho-kami".into(), 20),
            ]),
            tags: HashMap::from([("newsletters".into(), 20)]),
            issue_count: 20,
            tagged_issue_count: 20,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&kami, &cfg);
        assert_eq!(pack, "newsletters");
        assert!(cats.contains(&"Community & Local".to_string()));

        // Newsstand: cooking & Romanian sports titles
        let sportul = SeriesClassificationInput {
            series_name: "Sportul".into(),
            issue_count: 500,
            ..Default::default()
        };
        let (pack, cats) = classify_series(&sportul, &cfg);
        assert_eq!(pack, "magazines");
        assert!(cats.contains(&"Sports & Outdoors".to_string()));
    }
}
