use archive_core::rate_limit::{fetch_with_retry, RetryOptions};
use archive_core::types::WikiFacts;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const USER_AGENT: &str = archive_core::USER_AGENT;

static MAGAZINE_QIDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "Q41298",
        "Q1002697",
        "Q11032",
        "Q1092563",
        "Q5633421",
        "Q737498",
        "Q1700470",
        "Q1631107",
        "Q49850",
        "Q13420675",
        "Q1110794",
        "Q1153191",
    ])
});
static TIME_YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[+-]?(\d{4})").unwrap());
static HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static MULTI_SPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static PAREN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^)]*\)\s*").unwrap());
static MAG_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+magazine$").unwrap());
static MAG_RACK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)magazine_rack").unwrap());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiGuideResult {
    pub title: String,
    pub summary: String,
    pub url: String,
    pub thumbnail: Option<String>,
    pub wikidata_id: Option<String>,
    pub facts: WikiFacts,
}

#[derive(Debug, Clone, Default)]
pub struct MagazineGuideContext {
    pub ia_collection: Option<String>,
    pub cover_identifier: Option<String>,
    pub issue_count: i64,
    pub first_year: Option<i64>,
    pub last_year: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WikiSearchCandidate {
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Deserialize)]
struct WikiSummaryResponse {
    title: String,
    description: Option<String>,
    extract: Option<String>,
    wikibase_item: Option<String>,
    thumbnail: Option<WikiThumb>,
    content_urls: Option<WikiContentUrls>,
}

#[derive(Debug, Deserialize)]
struct WikiThumb {
    source: String,
}

#[derive(Debug, Deserialize)]
struct WikiContentUrls {
    desktop: Option<WikiDesktopUrl>,
}

#[derive(Debug, Deserialize)]
struct WikiDesktopUrl {
    page: Option<String>,
}

async fn fetch_json<T: serde::de::DeserializeOwned>(client: &Client, url: &str) -> Option<T> {
    let res = fetch_with_retry(
        client,
        url,
        |c, u| {
            c.get(u)
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/json")
        },
        RetryOptions {
            timeout_ms: Some(12_000),
            ..Default::default()
        },
    )
    .await
    .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.json::<T>().await.ok()
}

async fn fetch_wiki_summary(
    client: &Client,
    page_title: &str,
    lang: &str,
) -> Option<WikiSummaryResponse> {
    let underscored = MULTI_SPACE_RE.replace_all(page_title, "_");
    let slug = urlencoding::encode(&underscored);
    let url = format!("https://{lang}.wikipedia.org/api/rest_v1/page/summary/{slug}");
    fetch_json(client, &url).await
}

fn is_likely_magazine_summary(summary: &WikiSummaryResponse) -> bool {
    let desc = summary.description.as_deref().unwrap_or("").to_lowercase();
    let extract_prefix: String = summary
        .extract
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(300)
        .collect::<String>()
        .to_lowercase();

    desc.contains("magazine")
        || desc.contains("periodical")
        || desc.contains("journal")
        || desc.contains("newspaper")
        || desc.contains("zine")
        || extract_prefix.contains("magazine")
        || extract_prefix.contains("periodical")
}

async fn extract_facts_from_wikidata_entity(
    client: &Client,
    entity: &serde_json::Value,
) -> (bool, WikiFacts) {
    let claims = entity.get("claims");

    let get_entity_ids = |prop: &str| -> Vec<String> {
        let Some(list) = claims.and_then(|c| c.get(prop)).and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|c| {
                c.get("mainsnak")
                    .and_then(|m| m.get("datavalue"))
                    .and_then(|d| d.get("value"))
                    .and_then(|v| v.get("id"))
                    .and_then(|id| id.as_str())
                    .map(ToString::to_string)
            })
            .collect()
    };

    let get_time_year = |prop: &str| -> Option<String> {
        let list = claims
            .and_then(|c| c.get(prop))
            .and_then(|v| v.as_array())?;
        for c in list {
            if let Some(t) = c
                .get("mainsnak")
                .and_then(|m| m.get("datavalue"))
                .and_then(|d| d.get("value"))
                .and_then(|v| v.get("time"))
                .and_then(|t| t.as_str())
            {
                if let Some(caps) = TIME_YEAR_RE.captures(t) {
                    return Some(caps[1].to_string());
                }
            }
        }
        None
    };

    let get_string = |prop: &str| -> Option<String> {
        let list = claims
            .and_then(|c| c.get(prop))
            .and_then(|v| v.as_array())?;
        for c in list {
            if let Some(s) = c
                .get("mainsnak")
                .and_then(|m| m.get("datavalue"))
                .and_then(|d| d.get("value"))
                .and_then(|v| v.as_str())
            {
                return Some(s.to_string());
            }
        }
        None
    };

    let instance_ids = get_entity_ids("P31");
    let is_periodical = instance_ids
        .iter()
        .any(|id| MAGAZINE_QIDS.contains(id.as_str()));

    let publisher_ids = get_entity_ids("P123");
    let country_ids = get_entity_ids("P495");
    let freq_ids = get_entity_ids("P2896");
    let mut genre_ids = get_entity_ids("P136");
    genre_ids.extend(get_entity_ids("P921"));
    let lang_ids = get_entity_ids("P407");
    let prev_ids = get_entity_ids("P155");
    let next_ids = get_entity_ids("P156");

    let mut seen = HashSet::new();
    let mut all_linked = Vec::new();
    for id in publisher_ids
        .iter()
        .chain(&country_ids)
        .chain(&freq_ids)
        .chain(&genre_ids)
        .chain(&lang_ids)
        .chain(&prev_ids)
        .chain(&next_ids)
    {
        if seen.insert(id.clone()) {
            all_linked.push(id.clone());
            if all_linked.len() >= 40 {
                break;
            }
        }
    }

    let mut label_map: HashMap<String, String> = HashMap::new();
    if !all_linked.is_empty() {
        let labels_url = format!(
            "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=labels&languages=en&format=json",
            all_linked.join("|")
        );
        if let Some(labels_data) = fetch_json::<serde_json::Value>(client, &labels_url).await {
            if let Some(entities) = labels_data.get("entities").and_then(|e| e.as_object()) {
                for (id, ent) in entities {
                    if let Some(lbl) = ent
                        .get("labels")
                        .and_then(|l| l.get("en"))
                        .and_then(|e| e.get("value"))
                        .and_then(|v| v.as_str())
                    {
                        label_map.insert(id.clone(), lbl.to_string());
                    }
                }
            }
        }
    }

    let resolve = |ids: &[String], limit: usize| -> Vec<String> {
        ids.iter()
            .filter_map(|id| label_map.get(id).cloned())
            .take(limit)
            .collect()
    };

    let facts = WikiFacts {
        publisher: Some(resolve(&publisher_ids, 3)),
        country: Some(resolve(&country_ids, 2)),
        inception: get_time_year("P571"),
        dissolved: get_time_year("P576"),
        frequency: resolve(&freq_ids, 1).into_iter().next(),
        genre: Some(resolve(&genre_ids, 4)),
        issn: get_string("P236"),
        language: resolve(&lang_ids, 1).into_iter().next(),
        preceded_by: Some(resolve(&prev_ids, 2)),
        succeeded_by: Some(resolve(&next_ids, 2)),
        source: None,
    };

    (is_periodical, facts)
}

async fn fetch_wikidata_facts(client: &Client, qid: &str) -> (bool, WikiFacts) {
    let url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=claims&format=json",
        urlencoding::encode(qid)
    );
    let Some(data) = fetch_json::<serde_json::Value>(client, &url).await else {
        return (false, WikiFacts::default());
    };
    let Some(entity) = data.get("entities").and_then(|e| e.get(qid)) else {
        return (false, WikiFacts::default());
    };
    if entity.get("claims").is_none() {
        return (false, WikiFacts::default());
    }
    extract_facts_from_wikidata_entity(client, entity).await
}

pub async fn search_wikipedia_candidates(client: &Client, query: &str) -> Vec<WikiSearchCandidate> {
    let url = format!(
        "https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=6&format=json",
        urlencoding::encode(query)
    );
    #[derive(Deserialize)]
    struct SearchHit {
        title: String,
        snippet: String,
    }
    #[derive(Deserialize)]
    struct QueryBody {
        search: Option<Vec<SearchHit>>,
    }
    #[derive(Deserialize)]
    struct Resp {
        query: Option<QueryBody>,
    }
    let Some(data) = fetch_json::<Resp>(client, &url).await else {
        return Vec::new();
    };
    data.query
        .and_then(|q| q.search)
        .unwrap_or_default()
        .into_iter()
        .map(|s| WikiSearchCandidate {
            title: s.title,
            snippet: HTML_TAG_RE.replace_all(&s.snippet, "").into_owned(),
        })
        .collect()
}

pub async fn fetch_wikipedia_by_title(client: &Client, title: &str) -> Option<WikiGuideResult> {
    let summary = fetch_wiki_summary(client, title, "en").await?;
    let extract = summary.extract.clone()?;
    if extract.is_empty() {
        return None;
    }

    let mut facts = WikiFacts {
        source: Some("wikipedia".to_string()),
        ..Default::default()
    };
    if let Some(ref qid) = summary.wikibase_item {
        let (_, mut wd_facts) = fetch_wikidata_facts(client, qid).await;
        wd_facts.source = Some("wikipedia".to_string());
        facts = wd_facts;
    }

    let fallback_url = format!(
        "https://en.wikipedia.org/wiki/{}",
        urlencoding::encode(&MULTI_SPACE_RE.replace_all(&summary.title, "_"))
    );
    let url = summary
        .content_urls
        .and_then(|c| c.desktop)
        .and_then(|d| d.page)
        .unwrap_or(fallback_url);

    Some(WikiGuideResult {
        title: summary.title,
        summary: extract,
        url,
        thumbnail: summary.thumbnail.map(|t| t.source),
        wikidata_id: summary.wikibase_item,
        facts,
    })
}

async fn try_wikidata_multilingual(client: &Client, series_name: &str) -> Option<WikiGuideResult> {
    let search_url = format!(
        "https://www.wikidata.org/w/api.php?action=wbsearchentities&search={}&language=en&limit=5&format=json",
        urlencoding::encode(series_name)
    );
    let search_data = fetch_json::<serde_json::Value>(client, &search_url).await?;
    let qids: Vec<String> = search_data
        .get("search")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.get("id")
                        .and_then(|id| id.as_str())
                        .map(ToString::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    if qids.is_empty() {
        return None;
    }

    let ent_url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=claims|labels|descriptions|sitelinks&format=json",
        qids.join("|")
    );
    let ent_data = fetch_json::<serde_json::Value>(client, &ent_url).await?;
    let entities = ent_data.get("entities")?;

    for qid in qids {
        let Some(ent) = entities.get(&qid) else {
            continue;
        };
        let en_desc = ent
            .get("descriptions")
            .and_then(|d| d.get("en"))
            .and_then(|e| e.get("value"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let has_periodical_p31 = ent
            .get("claims")
            .and_then(|c| c.get("P31"))
            .and_then(|p| p.as_array())
            .is_some_and(|arr| {
                arr.iter().any(|claim| {
                    claim
                        .get("mainsnak")
                        .and_then(|m| m.get("datavalue"))
                        .and_then(|d| d.get("value"))
                        .and_then(|v| v.get("id"))
                        .and_then(|id| id.as_str())
                        .is_some_and(|id| MAGAZINE_QIDS.contains(id))
                })
            });
        let looks_like_periodical = has_periodical_p31
            || en_desc.contains("magazine")
            || en_desc.contains("newspaper")
            || en_desc.contains("periodical")
            || en_desc.contains("gazette")
            || en_desc.contains("journal");
        if !looks_like_periodical {
            continue;
        }
        let (_is_periodical, mut facts) = extract_facts_from_wikidata_entity(client, ent).await;

        let sitelinks = ent.get("sitelinks");
        for lang in ["en", "es", "fr", "it", "de", "pt", "nl", "ja"] {
            let link_title = sitelinks
                .and_then(|s| s.get(format!("{lang}wiki")))
                .and_then(|l| l.get("title"))
                .and_then(|t| t.as_str());
            let Some(link_title) = link_title else {
                continue;
            };
            if let Some(sum) = fetch_wiki_summary(client, link_title, lang).await {
                if let Some(extract) = sum.extract.filter(|s| !s.is_empty()) {
                    let fallback_url = format!(
                        "https://{lang}.wikipedia.org/wiki/{}",
                        urlencoding::encode(&MULTI_SPACE_RE.replace_all(&sum.title, "_"))
                    );
                    let url = sum
                        .content_urls
                        .and_then(|c| c.desktop)
                        .and_then(|d| d.page)
                        .unwrap_or(fallback_url);
                    facts.source = Some("wikidata".to_string());
                    return Some(WikiGuideResult {
                        title: sum.title,
                        summary: extract,
                        url,
                        thumbnail: sum.thumbnail.map(|t| t.source),
                        wikidata_id: Some(qid),
                        facts,
                    });
                }
            }
        }

        let label = ent
            .get("labels")
            .and_then(|l| {
                l.get("en").and_then(|v| v.get("value")).or_else(|| {
                    l.as_object()
                        .and_then(|m| m.values().next())
                        .and_then(|v| v.get("value"))
                })
            })
            .and_then(|v| v.as_str())
            .unwrap_or(series_name)
            .to_string();
        let desc = ent
            .get("descriptions")
            .and_then(|d| {
                d.get("en").and_then(|v| v.get("value")).or_else(|| {
                    d.as_object()
                        .and_then(|m| m.values().next())
                        .and_then(|v| v.get("value"))
                })
            })
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        if desc.is_some()
            || facts.publisher.as_ref().is_some_and(|p| !p.is_empty())
            || facts.country.as_ref().is_some_and(|c| !c.is_empty())
        {
            facts.source = Some("wikidata".to_string());
            let summary = match desc {
                Some(d) => format!("{label} — {d}."),
                None => format!("{label} is a periodical cataloged on Wikidata."),
            };
            return Some(WikiGuideResult {
                title: label,
                summary,
                url: format!("https://www.wikidata.org/wiki/{qid}"),
                thumbnail: None,
                wikidata_id: Some(qid),
                facts,
            });
        }
    }

    None
}

fn as_str_array(val: Option<&serde_json::Value>) -> Vec<String> {
    match val {
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(ToString::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

async fn fetch_archive_or_synthesized_guide(
    client: &Client,
    series_name: &str,
    context: &MagazineGuideContext,
) -> WikiGuideResult {
    let target_id = context
        .ia_collection
        .as_deref()
        .or(context.cover_identifier.as_deref());
    let mut ia_desc = String::new();
    let mut publishers: Vec<String> = Vec::new();
    let mut subjects: Vec<String> = Vec::new();
    let mut language: Option<String> = None;

    if let Some(tid) = target_id {
        let url = format!("https://archive.org/metadata/{}", urlencoding::encode(tid));
        if let Some(meta) = fetch_json::<serde_json::Value>(client, &url).await {
            if let Some(m) = meta.get("metadata") {
                if let Some(raw_desc) = as_str_array(m.get("description")).into_iter().next() {
                    let stripped = HTML_TAG_RE.replace_all(&raw_desc, " ");
                    ia_desc = MULTI_SPACE_RE
                        .replace_all(&stripped, " ")
                        .trim()
                        .to_string();
                }
                publishers = as_str_array(m.get("publisher"))
                    .into_iter()
                    .chain(as_str_array(m.get("creator")))
                    .take(2)
                    .collect();
                subjects = as_str_array(m.get("subject"))
                    .into_iter()
                    .flat_map(|s| {
                        s.split([';', ','])
                            .map(|p| p.trim().to_string())
                            .collect::<Vec<_>>()
                    })
                    .filter(|s| {
                        let len = s.chars().count();
                        (2..=40).contains(&len) && !MAG_RACK_RE.is_match(s)
                    })
                    .take(4)
                    .collect();
                language = as_str_array(m.get("language")).into_iter().next();
            }
        }
    }

    let details_url = match target_id {
        Some(tid) => format!("https://archive.org/details/{}", urlencoding::encode(tid)),
        None => "https://archive.org/details/magazine_rack".to_string(),
    };

    if ia_desc.chars().count() >= 40 {
        let trimmed_desc = if ia_desc.chars().count() > 520 {
            let cut: String = ia_desc.chars().take(517).collect();
            format!("{cut}...")
        } else {
            ia_desc
        };
        return WikiGuideResult {
            title: series_name.to_string(),
            summary: trimmed_desc,
            url: details_url,
            thumbnail: None,
            wikidata_id: None,
            facts: WikiFacts {
                publisher: Some(publishers),
                genre: Some(subjects),
                language,
                source: Some("archive".to_string()),
                ..Default::default()
            },
        };
    }

    let count = context.issue_count;
    let span = match (context.first_year, context.last_year) {
        (Some(fy), Some(ly)) if ly != fy => format!("spanning {fy}–{ly}"),
        (Some(fy), _) => format!("from {fy}"),
        _ => String::new(),
    };
    let mut parts = vec![format!(
        "{} is a publication archived in Internet Archive's Magazine Rack with {} {}{}.",
        series_name,
        count,
        if count == 1 { "issue" } else { "issues" },
        if span.is_empty() {
            String::new()
        } else {
            format!(" {span}")
        }
    )];
    if !publishers.is_empty() {
        parts.push(format!("Published by {}.", publishers.join(", ")));
    }
    if !subjects.is_empty() {
        parts.push(format!("Topics include {}.", subjects.join(", ")));
    }

    WikiGuideResult {
        title: series_name.to_string(),
        summary: parts.join(" "),
        url: details_url,
        thumbnail: None,
        wikidata_id: None,
        facts: WikiFacts {
            publisher: Some(publishers),
            genre: Some(subjects),
            language,
            source: Some("synthesized".to_string()),
            ..Default::default()
        },
    }
}

pub async fn fetch_magazine_guide(
    client: &Client,
    series_name: &str,
    context: &MagazineGuideContext,
) -> WikiGuideResult {
    let clean_name = PAREN_RE.replace_all(series_name, " ").trim().to_string();
    let base_without_mag = MAG_END_RE.replace(&clean_name, "").trim().to_string();

    let mut seen = HashSet::new();
    let mut direct_candidates = Vec::new();
    for c in [
        format!("{base_without_mag} (magazine)"),
        clean_name.clone(),
        format!("{base_without_mag} magazine"),
    ] {
        if seen.insert(c.clone()) {
            direct_candidates.push(c);
        }
    }

    for candidate in direct_candidates {
        let Some(summary) = fetch_wiki_summary(client, &candidate, "en").await else {
            continue;
        };
        let Some(ref extract) = summary.extract else {
            continue;
        };
        if extract.is_empty() {
            continue;
        }
        let fallback_url = format!(
            "https://en.wikipedia.org/wiki/{}",
            urlencoding::encode(&MULTI_SPACE_RE.replace_all(&summary.title, "_"))
        );
        let url = summary
            .content_urls
            .as_ref()
            .and_then(|c| c.desktop.as_ref())
            .and_then(|d| d.page.as_ref())
            .cloned()
            .unwrap_or(fallback_url);

        if let Some(ref qid) = summary.wikibase_item {
            let (is_per, mut wd_facts) = fetch_wikidata_facts(client, qid).await;
            if is_per || is_likely_magazine_summary(&summary) {
                wd_facts.source = Some("wikipedia".to_string());
                return WikiGuideResult {
                    title: summary.title,
                    summary: extract.clone(),
                    url,
                    thumbnail: summary.thumbnail.map(|t| t.source),
                    wikidata_id: Some(qid.clone()),
                    facts: wd_facts,
                };
            }
        } else if is_likely_magazine_summary(&summary) {
            return WikiGuideResult {
                title: summary.title,
                summary: extract.clone(),
                url,
                thumbnail: summary.thumbnail.map(|t| t.source),
                wikidata_id: None,
                facts: WikiFacts {
                    source: Some("wikipedia".to_string()),
                    ..Default::default()
                },
            };
        }
    }

    let search_hits =
        search_wikipedia_candidates(client, &format!("{base_without_mag} magazine")).await;
    for hit in search_hits.into_iter().take(3) {
        let Some(summary) = fetch_wiki_summary(client, &hit.title, "en").await else {
            continue;
        };
        let Some(ref extract) = summary.extract else {
            continue;
        };
        if extract.is_empty() {
            continue;
        }
        if let Some(ref qid) = summary.wikibase_item {
            let (is_per, mut wd_facts) = fetch_wikidata_facts(client, qid).await;
            if is_per || is_likely_magazine_summary(&summary) {
                let fallback_url = format!(
                    "https://en.wikipedia.org/wiki/{}",
                    urlencoding::encode(&MULTI_SPACE_RE.replace_all(&summary.title, "_"))
                );
                let url = summary
                    .content_urls
                    .as_ref()
                    .and_then(|c| c.desktop.as_ref())
                    .and_then(|d| d.page.as_ref())
                    .cloned()
                    .unwrap_or(fallback_url);
                wd_facts.source = Some("wikipedia".to_string());
                return WikiGuideResult {
                    title: summary.title,
                    summary: extract.clone(),
                    url,
                    thumbnail: summary.thumbnail.map(|t| t.source),
                    wikidata_id: Some(qid.clone()),
                    facts: wd_facts,
                };
            }
        }
    }

    if let Some(wd_guide) = try_wikidata_multilingual(client, &clean_name).await {
        return wd_guide;
    }

    fetch_archive_or_synthesized_guide(client, series_name, context).await
}
