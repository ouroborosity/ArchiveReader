use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

static IGNORED_CODES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| HashSet::from(["und", "zxx", "mul", "mis", "qaa", "none", "unknown", "n/a"]));

static PAREN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^)]*\)\s*").unwrap());
static SUFFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)-(?:handwritten|ocr)$").unwrap());
static ISO_CODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]{2,3}$").unwrap());

fn lookup_language(code: &str) -> Option<&'static str> {
    match code {
        // English
        "eng" | "en" | "english" => Some("English"),
        // Spanish
        "spa" | "es" | "spanish" | "español" => Some("Spanish"),
        // French
        "fre" | "fra" | "fr" | "french" | "français" => Some("French"),
        // Italian
        "ita" | "it" | "italian" | "italiano" => Some("Italian"),
        // German
        "ger" | "deu" | "de" | "german" | "deutsch" => Some("German"),
        // Portuguese
        "por" | "pt" | "portuguese" | "português" => Some("Portuguese"),
        // Dutch
        "dut" | "nld" | "nl" | "dutch" | "nederlands" => Some("Dutch"),
        // Russian
        "rus" | "ru" | "russian" => Some("Russian"),
        // Japanese
        "jpn" | "ja" | "japanese" => Some("Japanese"),
        // Chinese
        "chi" | "zho" | "zh" | "chinese" => Some("Chinese"),
        // Korean
        "kor" | "ko" | "korean" => Some("Korean"),
        // Polish
        "pol" | "pl" | "polish" => Some("Polish"),
        // Swedish
        "swe" | "sv" | "swedish" => Some("Swedish"),
        // Norwegian
        "nor" | "nob" | "nno" | "no" | "norwegian" => Some("Norwegian"),
        // Danish
        "dan" | "da" | "danish" => Some("Danish"),
        // Finnish
        "fin" | "fi" | "finnish" => Some("Finnish"),
        // Hungarian
        "hun" | "hu" | "hungarian" => Some("Hungarian"),
        // Czech
        "cze" | "ces" | "cs" | "czech" => Some("Czech"),
        // Slovak
        "slo" | "slk" | "sk" | "slovak" => Some("Slovak"),
        // Romanian
        "rum" | "ron" | "ro" | "romanian" => Some("Romanian"),
        // Greek
        "gre" | "ell" | "el" | "greek" => Some("Greek"),
        // Turkish
        "tur" | "tr" | "turkish" => Some("Turkish"),
        // Croatian / Serbian / Bosnian / Slovenian
        "scr" | "hrv" | "hr" | "croatian" => Some("Croatian"),
        "scc" | "srp" | "sr" | "serbian" => Some("Serbian"),
        "bos" | "bs" | "bosnian" => Some("Bosnian"),
        "slv" | "sl" | "slovenian" => Some("Slovenian"),
        // Ukrainian / Bulgarian / Belarusian
        "ukr" | "uk" | "ukrainian" => Some("Ukrainian"),
        "bul" | "bg" | "bulgarian" => Some("Bulgarian"),
        "bel" | "be" | "belarusian" => Some("Belarusian"),
        // Baltic
        "lit" | "lt" | "lithuanian" => Some("Lithuanian"),
        "lav" | "lv" | "latvian" => Some("Latvian"),
        "est" | "et" | "estonian" => Some("Estonian"),
        // Other European
        "alb" | "sqi" | "sq" | "albanian" => Some("Albanian"),
        "arm" | "hye" | "hy" | "armenian" => Some("Armenian"),
        "baq" | "eus" | "eu" | "basque" => Some("Basque"),
        "cat" | "ca" | "catalan" => Some("Catalan"),
        "glg" | "gl" | "galician" => Some("Galician"),
        "geo" | "kat" | "ka" | "georgian" => Some("Georgian"),
        "ice" | "isl" | "is" | "icelandic" => Some("Icelandic"),
        "gle" | "ga" | "irish" => Some("Irish"),
        "lat" | "la" | "latin" => Some("Latin"),
        "mac" | "mkd" | "mk" | "macedonian" => Some("Macedonian"),
        "mlt" | "mt" | "maltese" => Some("Maltese"),
        "wel" | "cym" | "cy" | "welsh" => Some("Welsh"),
        "yid" | "yi" | "yiddish" => Some("Yiddish"),
        "epo" | "eo" | "esperanto" => Some("Esperanto"),
        // Middle East & Africa
        "ara" | "ar" | "arabic" => Some("Arabic"),
        "heb" | "he" | "hebrew" => Some("Hebrew"),
        "per" | "fas" | "fa" | "persian" => Some("Persian"),
        "amh" | "am" | "amharic" => Some("Amharic"),
        "afr" | "af" | "afrikaans" => Some("Afrikaans"),
        "swa" | "sw" | "swahili" => Some("Swahili"),
        // South Asia
        "tam" | "ta" | "tamil" => Some("Tamil"),
        "hin" | "hi" | "hindi" => Some("Hindi"),
        "urd" | "ur" | "urdu" => Some("Urdu"),
        "ben" | "bn" | "bengali" => Some("Bengali"),
        "guj" | "gu" | "gujarati" => Some("Gujarati"),
        "mar" | "mr" | "marathi" => Some("Marathi"),
        "kan" | "kn" | "kannada" => Some("Kannada"),
        "mal" | "ml" | "malayalam" => Some("Malayalam"),
        "pan" | "pa" | "punjabi" => Some("Punjabi"),
        "ori" | "or" | "odia" => Some("Odia"),
        "asm" | "as" | "assamese" => Some("Assamese"),
        "san" | "sa" | "sanskrit" => Some("Sanskrit"),
        "tel" | "te" | "telugu" => Some("Telugu"),
        "nep" | "ne" | "nepali" => Some("Nepali"),
        "sin" | "si" | "sinhala" => Some("Sinhala"),
        // Southeast & East & Central Asia
        "ind" | "id" | "indonesian" => Some("Indonesian"),
        "may" | "msa" | "ms" | "malay" => Some("Malay"),
        "tgl" | "fil" | "tl" | "tagalog" => Some("Tagalog"),
        "hil" | "hiligaynon" => Some("Hiligaynon"),
        "vie" | "vi" | "vietnamese" => Some("Vietnamese"),
        "tha" | "th" | "thai" => Some("Thai"),
        "bur" | "mya" | "my" | "burmese" => Some("Burmese"),
        "khm" | "km" | "khmer" => Some("Khmer"),
        "lao" | "lo" => Some("Lao"),
        "tib" | "bod" | "bo" | "tibetan" => Some("Tibetan"),
        "aze" | "az" | "azerbaijani" => Some("Azerbaijani"),
        "kaz" | "kk" | "kazakh" => Some("Kazakh"),
        "uzb" | "uz" | "uzbek" => Some("Uzbek"),
        "mon" | "mn" | "mongolian" => Some("Mongolian"),
        _ => None,
    }
}

pub fn normalize_language(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let step1 = raw.trim().to_lowercase();
    let step2 = PAREN_RE.replace_all(&step1, "");
    let step3 = SUFFIX_RE.replace(&step2, "");
    let clean = step3.trim();

    if clean.is_empty() || IGNORED_CODES.contains(clean) {
        return None;
    }

    if let Some(mapped) = lookup_language(clean) {
        return Some(mapped.to_string());
    }

    if ISO_CODE_RE.is_match(clean) {
        return None;
    }

    if clean.chars().count() >= 3 {
        let mut chars = clean.chars();
        if let Some(first) = chars.next() {
            let capitalized: String = first.to_uppercase().chain(chars).collect();
            return Some(capitalized);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::normalize_language;

    #[test]
    fn maps_3_letter_marc_iso_codes_to_full_names() {
        assert_eq!(normalize_language(Some("Tam")).as_deref(), Some("Tamil"));
        assert_eq!(normalize_language(Some("tur")).as_deref(), Some("Turkish"));
        assert_eq!(normalize_language(Some("Scr")).as_deref(), Some("Croatian"));
        assert_eq!(normalize_language(Some("Scc")).as_deref(), Some("Serbian"));
        assert_eq!(
            normalize_language(Some("Hun")).as_deref(),
            Some("Hungarian")
        );
        assert_eq!(normalize_language(Some("Fin")).as_deref(), Some("Finnish"));
        assert_eq!(normalize_language(Some("Cze")).as_deref(), Some("Czech"));
        assert_eq!(normalize_language(Some("Rum")).as_deref(), Some("Romanian"));
        assert_eq!(normalize_language(Some("Gre")).as_deref(), Some("Greek"));
        assert_eq!(normalize_language(Some("Urd")).as_deref(), Some("Urdu"));
        assert_eq!(normalize_language(Some("Heb")).as_deref(), Some("Hebrew"));
        assert_eq!(normalize_language(Some("Ara")).as_deref(), Some("Arabic"));
    }

    #[test]
    fn strips_suffixes_filters_undetermined_and_resolves_ces() {
        assert_eq!(
            normalize_language(Some("English-handwritten")).as_deref(),
            Some("English")
        );
        assert_eq!(
            normalize_language(Some("french (ocr)")).as_deref(),
            Some("French")
        );
        assert_eq!(normalize_language(Some("und")), None);
        assert_eq!(normalize_language(Some("zxx")), None);
        assert_eq!(normalize_language(Some("mul")), None);
        assert_eq!(normalize_language(Some("")), None);
        assert_eq!(normalize_language(Some("ces")).as_deref(), Some("Czech"));
    }
}
