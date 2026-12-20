use crate::packs_config::PacksConfig;
use crate::parser::as_array;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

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
        .filter(|&idx| idx > max_chars / 2)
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
        "videogames" => Some("video games"),
        "cinemamagazinesmisc" => Some("cinema"),
        "pulpmagazinearchive" => Some("pulp fiction"),
        "comics" | "comics_inbox" => Some("comics"),
        "zines" | "fanzines" => Some("zines"),
        "newsletters" | "newsletters_inbox" => Some("newsletters"),
        "catalogs" | "trade_catalogs" | "mail_order_catalogs" | "seed_catalogs" => {
            Some("catalogs")
        }
        "newspapers" | "pub_newspapers" => Some("newspapers"),
        _ => None,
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
}

/// Classifies a series into `(content_type, categories)` using declarative `packs.toml` rules.
pub fn classify_series(input: &SeriesClassificationInput, packs: &PacksConfig) -> (String, Vec<String>) {
    let denom = input.issue_count.max(1) as f64;
    let name_lower = input.series_name.to_lowercase();
    let titles_lower = input.sample_titles.join(" ").to_lowercase();
    let desc_lower = input.sample_descriptions.join(" ").to_lowercase();

    let mut best_pack = packs.pack_by_id("magazines").or_else(|| packs.packs.first());
    let mut best_score = f64::NEG_INFINITY;
    let mut best_priority = i32::MIN;

    for pack in &packs.packs {
        let mut score = 0.0f64;

        for col in &pack.collections {
            let col_lower = col.to_lowercase();
            if let Some(&cnt) = input.collections.get(&col_lower) {
                let ratio = (cnt as f64 / denom).min(1.0);
                // `magazine_rack` and `magazines` are broad umbrellas: give a modest baseline
                // so specialized pulp/zine/comic/newsletter/catalog/newspaper signals override them.
                let weight = match col_lower.as_str() {
                    "magazine_rack" | "magazines" => 2.5,
                    "folkscanomy_computer" | "folkscanomy_electronics" | "folkscanomy_science"
                    | "computermagazines" | "cinemamagazinesmisc" => 4.0,
                    "pulpmagazinearchive" | "pulps" | "comics" | "comics_inbox" | "zines"
                    | "fanzines" | "underground_press" | "newsletters" | "newsletters_inbox"
                    | "catalogs" | "trade_catalogs" | "mail_order_catalogs" | "seed_catalogs"
                    | "newspapers" | "pub_newspapers" => 10.0,
                    _ => 6.0,
                };
                score += weight * (0.4 + 0.6 * ratio);
            }
        }

        for tag in &pack.tags {
            let tag_lower = tag.to_lowercase();
            if let Some(&cnt) = input.tags.get(&tag_lower) {
                let ratio = (cnt as f64 / denom).min(1.0);
                score += 3.5 * (0.4 + 0.6 * ratio);
            }
        }

        for kw in &pack.title_keywords {
            let kw_lower = kw.to_lowercase();
            if contains_term(&name_lower, &kw_lower) {
                score += if pack.id == "magazines" { 1.0 } else { 7.0 };
            } else if contains_term(&titles_lower, &kw_lower) {
                score += if pack.id == "magazines" { 0.5 } else { 3.0 };
            } else if !desc_lower.is_empty() && contains_term(&desc_lower, &kw_lower) {
                score += if pack.id == "magazines" { 0.25 } else { 1.5 };
            }
        }

        // Never let a non-default pack (especially `newspapers`) win with zero matching signals.
        if score <= 0.0 && pack.id != "magazines" {
            continue;
        }

        let better = score > best_score + 0.001
            || ((score - best_score).abs() <= 0.001 && pack.priority > best_priority);
        if better {
            best_score = score;
            best_priority = pack.priority;
            best_pack = Some(pack);
        }
    }

    let Some(winner) = best_pack else {
        return ("magazines".to_string(), vec!["General".to_string()]);
    };

    let categories = classify_categories(input, winner, &name_lower, &titles_lower, &desc_lower);
    (winner.id.clone(), categories)
}

fn classify_categories(
    input: &SeriesClassificationInput,
    pack: &crate::packs_config::PackConfig,
    name_lower: &str,
    titles_lower: &str,
    desc_lower: &str,
) -> Vec<String> {
    let mut scores: Vec<(&str, f64)> = Vec::new();

    for cat in &pack.categories {
        if cat.eq_ignore_ascii_case("General") {
            continue;
        }
        let Some(keywords) = pack.category_rules.get(cat) else {
            continue;
        };
        let mut score = 0.0f64;
        for kw in keywords {
            let kw_lower = kw.to_lowercase();
            if let Some(&cnt) = input.tags.get(&kw_lower) {
                score += 4.0 + (cnt.min(10) as f64) * 0.5;
            }
            if contains_term(name_lower, &kw_lower) {
                score += 3.5;
            } else if contains_term(titles_lower, &kw_lower) {
                score += 1.5;
            }
            if !desc_lower.is_empty() && contains_term(desc_lower, &kw_lower) {
                score += 1.0;
            }
        }
        if score > 0.0 {
            scores.push((cat.as_str(), score));
        }
    }

    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(b.0)));

    let picked: Vec<String> = scores
        .into_iter()
        .take(3)
        .map(|(cat, _)| cat.to_string())
        .collect();

    if picked.is_empty() {
        vec!["General".to_string()]
    } else {
        picked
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
}
