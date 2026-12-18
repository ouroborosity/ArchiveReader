use crate::services::cache::{touch_cache_file, CacheKind, CacheManager};
use crate::user_db::UserDb;
use archive_core::paths::AppPaths;
use archive_core::rate_limit::{fetch_with_retry, AsyncSemaphore, RetryOptions};
use regex::Regex;
use reqwest::{redirect::Policy, Client};
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::LazyLock;
use std::time::Duration;

const USER_AGENT: &str = "ArchiveReader/1.0 (https://localhost; local magazine rack reader)";

static SAFE_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9._-]").unwrap());
static JP2_ZIP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)_jp2\.zip$").unwrap());
static PAGE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<page\b([^>]*)>([\s\S]*?)</page>").unwrap());
static LEAF_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\bleafNum=["'](\d+)["']"#).unwrap());
static EXCLUDED_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<addToAccessFormats>\s*false\s*</addToAccessFormats>").unwrap());
static CROP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<cropBox>[\s\S]*?<w>(\d+)</w>[\s\S]*?<h>(\d+)</h>").unwrap()
});
static ORIG_W_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<origWidth>(\d+)</origWidth>").unwrap());
static ORIG_H_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<origHeight>(\d+)</origHeight>").unwrap());
static PAGE_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<pageNumber>([^<]+)</pageNumber>").unwrap());
static MULTI_SPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderPage {
    pub index: usize,
    pub width: i64,
    pub height: i64,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_reader_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookReaderPageOpts {
    pub server: String,
    pub dir: String,
    pub root_id: String,
    pub sub_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderManifest {
    pub identifier: String,
    pub title: String,
    pub page_count: usize,
    pub pages: Vec<ReaderPage>,
}

pub fn encode_iiif_identifier(identifier: &str) -> String {
    urlencoding::encode(identifier).into_owned()
}

fn safe_id(identifier: &str) -> String {
    SAFE_ID_RE.replace_all(identifier, "_").into_owned()
}

fn parse_composite_identifier(identifier: &str) -> Option<(String, String, String)> {
    let slash_idx = identifier.find('/')?;
    if slash_idx == 0 || slash_idx >= identifier.len() - 1 {
        return None;
    }
    let root_id = &identifier[..slash_idx];
    let sub_prefix = &identifier[slash_idx + 1..];
    if root_id.is_empty() || sub_prefix.is_empty() {
        return None;
    }
    let base_name = match sub_prefix.rfind('/') {
        Some(idx) => &sub_prefix[idx + 1..],
        None => sub_prefix,
    };
    if base_name.is_empty() {
        return None;
    }
    Some((
        root_id.to_string(),
        sub_prefix.to_string(),
        base_name.to_string(),
    ))
}

pub fn build_sub_book_service_id(identifier: &str, leaf_num: usize) -> Result<String, String> {
    let (root_id, sub_prefix, base_name) = parse_composite_identifier(identifier)
        .ok_or_else(|| format!("Invalid composite identifier: {identifier}"))?;
    let leaf_str = format!("{leaf_num:04}");
    let jp2_path =
        format!("{root_id}/{sub_prefix}_jp2.zip/{base_name}_jp2/{base_name}_{leaf_str}.jp2");
    Ok(format!(
        "https://iiif.archive.org/image/iiif/3/{}",
        urlencoding::encode(&jp2_path)
    ))
}

pub fn build_book_reader_page_url(opts: &BookReaderPageOpts, leaf_num: usize) -> String {
    let base_name = match opts.sub_prefix.rfind('/') {
        Some(idx) => &opts.sub_prefix[idx + 1..],
        None => &opts.sub_prefix,
    };
    let leaf_str = format!("{leaf_num:04}");
    let zip_path = format!("{}/{}_jp2.zip", opts.dir, opts.sub_prefix);
    let file_path = format!("{base_name}_jp2/{base_name}_{leaf_str}.jp2");
    format!(
        "https://{}/BookReader/BookReaderImages.php?zip={}&file={}&id={}&rotate=0",
        opts.server,
        urlencoding::encode(&zip_path),
        urlencoding::encode(&file_path),
        urlencoding::encode(&opts.root_id)
    )
}

pub fn pick_book_reader_scale(page_width: i64, target_width: i64) -> i64 {
    let pw = if page_width > 0 { page_width } else { 1200 };
    let ratio = (pw as f64) / (target_width.max(150) as f64);
    if ratio >= 6.0 {
        8
    } else if ratio >= 3.0 {
        4
    } else if ratio >= 1.5 {
        2
    } else {
        1
    }
}

pub fn parse_scandata_pages(
    xml: &str,
    identifier: &str,
    book_reader_opts: Option<&BookReaderPageOpts>,
) -> Vec<ReaderPage> {
    struct RawPage {
        leaf_num: usize,
        width: i64,
        height: i64,
        label: Option<String>,
        excluded: bool,
    }

    let mut parsed_pages = Vec::new();
    for caps in PAGE_RE.captures_iter(xml) {
        let attrs = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let body = caps.get(2).map(|m| m.as_str()).unwrap_or("");

        let Some(leaf_caps) = LEAF_NUM_RE.captures(attrs) else {
            continue;
        };
        let Ok(leaf_num) = leaf_caps[1].parse::<usize>() else {
            continue;
        };

        let excluded = EXCLUDED_RE.is_match(body);

        let crop_caps = CROP_RE.captures(body);
        let orig_w_caps = ORIG_W_RE.captures(body);
        let orig_h_caps = ORIG_H_RE.captures(body);

        let width = crop_caps
            .as_ref()
            .and_then(|c| c.get(1))
            .or_else(|| orig_w_caps.as_ref().and_then(|c| c.get(1)))
            .and_then(|m| m.as_str().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(1200);

        let height = crop_caps
            .as_ref()
            .and_then(|c| c.get(2))
            .or_else(|| orig_h_caps.as_ref().and_then(|c| c.get(1)))
            .and_then(|m| m.as_str().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(1600);

        let label = PAGE_NUM_RE
            .captures(body)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|s| !s.is_empty());

        parsed_pages.push(RawPage {
            leaf_num,
            width,
            height,
            label,
            excluded,
        });
    }

    let has_included = parsed_pages.iter().any(|p| !p.excluded);
    let iter: Vec<RawPage> = if has_included {
        parsed_pages.into_iter().filter(|p| !p.excluded).collect()
    } else {
        parsed_pages
    };

    iter.into_iter()
        .enumerate()
        .map(|(idx, p)| ReaderPage {
            index: idx,
            width: p.width,
            height: p.height,
            label: p.label.unwrap_or_else(|| format!("Page {}", idx + 1)),
            service_id: build_sub_book_service_id(identifier, p.leaf_num).ok(),
            book_reader_url: book_reader_opts.map(|o| build_book_reader_page_url(o, p.leaf_num)),
        })
        .collect()
}

pub struct IiifService {
    client: Client,
    cover_semaphore: AsyncSemaphore,
}

impl IiifService {
    pub fn new() -> Self {
        let client = Client::builder()
            .redirect(Policy::limited(10))
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            client,
            cover_semaphore: AsyncSemaphore::new(5),
        }
    }

    async fn fetch_book_reader_opts(
        &self,
        root_id: &str,
        sub_prefix: &str,
    ) -> Option<BookReaderPageOpts> {
        let url = format!(
            "https://archive.org/metadata/{}",
            urlencoding::encode(root_id)
        );
        let res = fetch_with_retry(
            &self.client,
            &url,
            |c, u| {
                c.get(u)
                    .header("User-Agent", USER_AGENT)
                    .header("Accept", "application/json")
            },
            RetryOptions {
                retries: 1,
                timeout_ms: Some(20_000),
                ..Default::default()
            },
        )
        .await
        .ok()?;
        if !res.status().is_success() {
            return None;
        }
        #[derive(Deserialize)]
        struct MetaServerDir {
            server: Option<String>,
            dir: Option<String>,
        }
        let json: MetaServerDir = res.json().await.ok()?;
        match (json.server, json.dir) {
            (Some(server), Some(dir)) if !server.is_empty() && !dir.is_empty() => {
                Some(BookReaderPageOpts {
                    server,
                    dir,
                    root_id: root_id.to_string(),
                    sub_prefix: sub_prefix.to_string(),
                })
            }
            _ => None,
        }
    }

    async fn get_top_level_fallback_manifest(
        &self,
        identifier: &str,
    ) -> Result<Option<ReaderManifest>, String> {
        let url = format!(
            "https://archive.org/metadata/{}",
            urlencoding::encode(identifier)
        );
        let res = fetch_with_retry(
            &self.client,
            &url,
            |c, u| {
                c.get(u)
                    .header("User-Agent", USER_AGENT)
                    .header("Accept", "application/json")
            },
            RetryOptions {
                retries: 1,
                timeout_ms: Some(25_000),
                ..Default::default()
            },
        )
        .await?;
        if !res.status().is_success() {
            return Ok(None);
        }

        #[derive(Deserialize)]
        struct FileItem {
            name: Option<String>,
            format: Option<String>,
            filecount: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct MetaInner {
            title: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct MetaResp {
            server: Option<String>,
            dir: Option<String>,
            metadata: Option<MetaInner>,
            files: Option<Vec<FileItem>>,
        }

        let meta: MetaResp = res.json().await.map_err(|e| e.to_string())?;
        let files = meta.files.unwrap_or_default();
        let jp2_entry = files.iter().find(|f| {
            f.name.as_deref().is_some_and(|n| {
                JP2_ZIP_RE.is_match(n)
                    || f.format.as_deref() == Some("Single Page Processed JP2 ZIP")
            })
        });
        let Some(jp2_entry) = jp2_entry else {
            return Ok(None);
        };
        let Some(ref jp2_name) = jp2_entry.name else {
            return Ok(None);
        };
        let sub_prefix = JP2_ZIP_RE.replace(jp2_name, "").to_string();
        if sub_prefix.is_empty() {
            return Ok(None);
        }
        let base_name = match sub_prefix.rfind('/') {
            Some(i) => &sub_prefix[i + 1..],
            None => &sub_prefix,
        };
        let composite_id = format!("{identifier}/{sub_prefix}");
        let book_reader_opts = match (meta.server, meta.dir) {
            (Some(server), Some(dir)) if !server.is_empty() && !dir.is_empty() => {
                Some(BookReaderPageOpts {
                    server,
                    dir,
                    root_id: identifier.to_string(),
                    sub_prefix: sub_prefix.clone(),
                })
            }
            _ => None,
        };

        let meta_title = meta.metadata.and_then(|m| m.title).and_then(|v| match v {
            serde_json::Value::String(s) => Some(s),
            serde_json::Value::Array(arr) => {
                arr.first().and_then(|x| x.as_str()).map(ToString::to_string)
            }
            _ => None,
        });
        let clean_base = MULTI_SPACE_RE
            .replace_all(&base_name.replace('_', " "), " ")
            .trim()
            .to_string();
        let title = meta_title
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| if clean_base.is_empty() { None } else { Some(clean_base) })
            .unwrap_or_else(|| identifier.to_string());

        let encoded_sub_prefix = sub_prefix
            .split('/')
            .map(|seg| urlencoding::encode(seg).into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let scandata_url = format!(
            "https://archive.org/download/{}/{}_scandata.xml",
            urlencoding::encode(identifier),
            encoded_sub_prefix
        );

        if let Ok(sd_res) = fetch_with_retry(
            &self.client,
            &scandata_url,
            |c, u| c.get(u).header("User-Agent", USER_AGENT),
            RetryOptions {
                retries: 1,
                timeout_ms: Some(25_000),
                ..Default::default()
            },
        )
        .await
        {
            if sd_res.status().is_success() {
                if let Ok(xml) = sd_res.text().await {
                    let pages =
                        parse_scandata_pages(&xml, &composite_id, book_reader_opts.as_ref());
                    if !pages.is_empty() {
                        return Ok(Some(ReaderManifest {
                            identifier: identifier.to_string(),
                            title,
                            page_count: pages.len(),
                            pages,
                        }));
                    }
                }
            }
        }

        let filecount = jp2_entry
            .filecount
            .as_ref()
            .and_then(|v| match v {
                serde_json::Value::Number(n) => n.as_u64(),
                serde_json::Value::String(s) => s.parse::<u64>().ok(),
                _ => None,
            })
            .unwrap_or(0) as usize;

        if filecount > 0 {
            let pages: Vec<ReaderPage> = (0..filecount)
                .map(|idx| ReaderPage {
                    index: idx,
                    width: 1200,
                    height: 1600,
                    label: format!("Page {}", idx + 1),
                    service_id: build_sub_book_service_id(&composite_id, idx).ok(),
                    book_reader_url: book_reader_opts
                        .as_ref()
                        .map(|o| build_book_reader_page_url(o, idx)),
                })
                .collect();
            return Ok(Some(ReaderManifest {
                identifier: identifier.to_string(),
                title,
                page_count: pages.len(),
                pages,
            }));
        }

        Ok(None)
    }

    async fn get_sub_book_manifest(&self, identifier: &str) -> Result<ReaderManifest, String> {
        let (root_id, sub_prefix, base_name) = parse_composite_identifier(identifier)
            .ok_or_else(|| format!("Invalid composite identifier: {identifier}"))?;

        let clean_base = MULTI_SPACE_RE
            .replace_all(&base_name.replace('_', " "), " ")
            .trim()
            .to_string();
        let title = if clean_base.is_empty() {
            identifier.to_string()
        } else {
            clean_base
        };

        let encoded_sub_prefix = sub_prefix
            .split('/')
            .map(|seg| urlencoding::encode(seg).into_owned())
            .collect::<Vec<_>>()
            .join("/");

        let book_reader_opts = if sub_prefix.contains('#') {
            self.fetch_book_reader_opts(&root_id, &sub_prefix).await
        } else {
            None
        };

        let scandata_url = format!(
            "https://archive.org/download/{}/{}_scandata.xml",
            urlencoding::encode(&root_id),
            encoded_sub_prefix
        );

        if let Ok(res) = fetch_with_retry(
            &self.client,
            &scandata_url,
            |c, u| c.get(u).header("User-Agent", USER_AGENT),
            RetryOptions {
                retries: 2,
                timeout_ms: Some(25_000),
                ..Default::default()
            },
        )
        .await
        {
            if res.status().is_success() {
                if let Ok(xml) = res.text().await {
                    let pages =
                        parse_scandata_pages(&xml, identifier, book_reader_opts.as_ref());
                    if !pages.is_empty() {
                        return Ok(ReaderManifest {
                            identifier: identifier.to_string(),
                            title,
                            page_count: pages.len(),
                            pages,
                        });
                    }
                }
            }
        }

        let files_url = format!(
            "https://archive.org/metadata/{}/files",
            urlencoding::encode(&root_id)
        );
        let files_res = fetch_with_retry(
            &self.client,
            &files_url,
            |c, u| {
                c.get(u)
                    .header("User-Agent", USER_AGENT)
                    .header("Accept", "application/json")
            },
            RetryOptions {
                retries: 2,
                timeout_ms: Some(25_000),
                ..Default::default()
            },
        )
        .await?;

        if files_res.status().is_success() {
            #[derive(Deserialize)]
            struct FileEntry {
                name: Option<String>,
                filecount: Option<serde_json::Value>,
            }
            #[derive(Deserialize)]
            struct FilesResp {
                result: Option<Vec<FileEntry>>,
            }
            if let Ok(json) = files_res.json::<FilesResp>().await {
                let target_name = format!("{sub_prefix}_jp2.zip");
                let target_lower = target_name.to_lowercase();
                let entries = json.result.unwrap_or_default();
                let found = entries
                    .iter()
                    .find(|e| e.name.as_deref() == Some(target_name.as_str()))
                    .or_else(|| {
                        entries.iter().find(|e| {
                            e.name
                                .as_deref()
                                .is_some_and(|n| n.to_lowercase() == target_lower)
                        })
                    });
                let filecount = found
                    .and_then(|e| e.filecount.as_ref())
                    .and_then(|v| match v {
                        serde_json::Value::Number(n) => n.as_u64(),
                        serde_json::Value::String(s) => s.parse::<u64>().ok(),
                        _ => None,
                    })
                    .unwrap_or(0) as usize;
                if filecount > 0 {
                    let pages: Vec<ReaderPage> = (0..filecount)
                        .map(|idx| ReaderPage {
                            index: idx,
                            width: 1200,
                            height: 1600,
                            label: format!("Page {}", idx + 1),
                            service_id: build_sub_book_service_id(identifier, idx).ok(),
                            book_reader_url: book_reader_opts
                                .as_ref()
                                .map(|o| build_book_reader_page_url(o, idx)),
                        })
                        .collect();
                    return Ok(ReaderManifest {
                        identifier: identifier.to_string(),
                        title,
                        page_count: pages.len(),
                        pages,
                    });
                }
            }
        }

        Err(format!("Sub-book manifest unavailable for {identifier}"))
    }

    pub async fn get_reader_manifest(
        &self,
        paths: &AppPaths,
        identifier: &str,
    ) -> Result<ReaderManifest, String> {
        let cache_file = paths
            .cache_manifests_dir
            .join(format!("{}.json", safe_id(identifier)));
        if cache_file.exists() {
            if let Ok(raw) = fs::read_to_string(&cache_file) {
                if let Ok(m) = serde_json::from_str::<ReaderManifest>(&raw) {
                    return Ok(m);
                }
            }
        }

        if identifier.contains('/') {
            let manifest = self.get_sub_book_manifest(identifier).await?;
            if let Ok(json) = serde_json::to_string(&manifest) {
                let _ = fs::write(&cache_file, json);
            }
            return Ok(manifest);
        }

        let url = format!(
            "https://iiif.archive.org/iiif/{}/manifest.json",
            encode_iiif_identifier(identifier)
        );
        let res_result = fetch_with_retry(
            &self.client,
            &url,
            |c, u| {
                c.get(u)
                    .header("User-Agent", USER_AGENT)
                    .header("Accept", "application/json")
            },
            RetryOptions {
                retries: 2,
                timeout_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;

        let res = match res_result {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                if let Ok(Some(fallback)) = self.get_top_level_fallback_manifest(identifier).await {
                    if let Ok(json) = serde_json::to_string(&fallback) {
                        let _ = fs::write(&cache_file, json);
                    }
                    return Ok(fallback);
                }
                return Err(format!("IIIF manifest unavailable (HTTP {})", r.status()));
            }
            Err(e) => {
                if let Ok(Some(fallback)) = self.get_top_level_fallback_manifest(identifier).await {
                    if let Ok(json) = serde_json::to_string(&fallback) {
                        let _ = fs::write(&cache_file, json);
                    }
                    return Ok(fallback);
                }
                return Err(e);
            }
        };

        let raw: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
        let v2_canvases = raw
            .get("sequences")
            .and_then(|s| s.get(0))
            .and_then(|s0| s0.get("canvases"))
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        let v3_canvases: Vec<serde_json::Value> = raw
            .get("items")
            .and_then(|i| i.as_array())
            .map(|arr| {
                arr.iter()
                    .filter(|item| {
                        item.get("type").and_then(|t| t.as_str()) == Some("Canvas")
                            || item.get("width").is_some()
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let canvases = if !v2_canvases.is_empty() {
            v2_canvases
        } else {
            v3_canvases
        };

        if canvases.is_empty() {
            return Err("IIIF manifest contained no pages".to_string());
        }

        let title = extract_iiif_label(raw.get("label"))
            .unwrap_or_else(|| identifier.to_string());

        let pages: Vec<ReaderPage> = canvases
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let lbl = extract_iiif_label(c.get("label"))
                    .unwrap_or_else(|| format!("Page {}", idx + 1));
                let service_id = c
                    .get("items")
                    .and_then(|i| i.get(0))
                    .and_then(|i0| i0.get("items"))
                    .and_then(|i| i.get(0))
                    .and_then(|i0| i0.get("body"))
                    .and_then(|b| b.get("service"))
                    .and_then(|s| s.get(0))
                    .and_then(|s0| {
                        s0.get("id")
                            .or_else(|| s0.get("@id"))
                            .and_then(|v| v.as_str())
                            .map(ToString::to_string)
                    });
                let width = c.get("width").and_then(|w| w.as_i64()).unwrap_or(1200);
                let height = c.get("height").and_then(|h| h.as_i64()).unwrap_or(1600);
                ReaderPage {
                    index: idx,
                    width,
                    height,
                    label: lbl,
                    service_id,
                    book_reader_url: None,
                }
            })
            .collect();

        let manifest = ReaderManifest {
            identifier: identifier.to_string(),
            title,
            page_count: pages.len(),
            pages,
        };
        if let Ok(json) = serde_json::to_string(&manifest) {
            let _ = fs::write(&cache_file, json);
        }
        Ok(manifest)
    }

    pub async fn fetch_page_image(
        &self,
        paths: &AppPaths,
        user_db: &UserDb,
        cache: &CacheManager,
        identifier: &str,
        page_index: usize,
        width: i64,
    ) -> Result<(Vec<u8>, String), String> {
        let clamped_width = width.clamp(150, 2800);
        let cache_name = format!("{}_{}_w{}.jpg", safe_id(identifier), page_index, clamped_width);
        let cache_path = paths.cache_pages_dir.join(cache_name);

        if cache_path.exists() {
            touch_cache_file(&cache_path);
            if let Ok(bytes) = fs::read(&cache_path) {
                return Ok((bytes, "image/jpeg".to_string()));
            }
        }

        let mut service_id: Option<String> = None;
        let mut book_reader_url: Option<String> = None;
        let mut page_width = 1200i64;

        if let Ok(manifest) = self.get_reader_manifest(paths, identifier).await {
            if let Some(page_meta) = manifest.pages.get(page_index) {
                service_id = page_meta.service_id.clone();
                book_reader_url = page_meta.book_reader_url.clone();
                if page_meta.width > 0 {
                    page_width = page_meta.width;
                }
            }
        }

        if service_id.is_none() && identifier.contains('/') {
            service_id = build_sub_book_service_id(identifier, page_index).ok();
        }

        let book_reader_full_url = book_reader_url.map(|u| {
            format!(
                "{u}&scale={}",
                pick_book_reader_scale(page_width, clamped_width)
            )
        });

        let service_urls: Vec<String> = if let Some(ref sid) = service_id {
            vec![
                format!("{sid}/full/{clamped_width},/0/default.jpg"),
                format!("{sid}/full/max/0/default.jpg"),
            ]
        } else {
            Vec::new()
        };

        let iiif_id = format!("{}${page_index}", encode_iiif_identifier(identifier));
        let mut urls = Vec::new();
        if service_id.as_deref().is_some_and(|s| s.contains("%23")) && book_reader_full_url.is_some()
        {
            if let Some(br) = book_reader_full_url {
                urls.push(br);
            }
            urls.extend(service_urls);
        } else {
            urls.extend(service_urls);
            if let Some(br) = book_reader_full_url {
                urls.push(br);
            }
        }
        urls.push(format!(
            "https://iiif.archive.org/iiif/{iiif_id}/full/{clamped_width},/0/default.jpg"
        ));
        urls.push(format!(
            "https://iiif.archive.org/iiif/{iiif_id}/full/full/0/default.jpg"
        ));

        for url in urls {
            if let Ok(res) = fetch_with_retry(
                &self.client,
                &url,
                |c, u| c.get(u).header("User-Agent", USER_AGENT),
                RetryOptions {
                    retries: 2,
                    timeout_ms: Some(30_000),
                    ..Default::default()
                },
            )
            .await
            {
                if res.status().is_success() {
                    let ct = res
                        .headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("image/jpeg")
                        .to_string();
                    if let Ok(bytes) = res.bytes().await {
                        let buf = bytes.to_vec();
                        if cache.get_cache_settings(user_db).pages_limit_mb > 0 {
                            let _ = fs::write(&cache_path, &buf);
                            cache.maybe_prune(CacheKind::Pages, user_db, paths);
                        }
                        return Ok((buf, ct));
                    }
                }
            }
        }

        Err(format!("Failed to fetch page {page_index} for {identifier}"))
    }

    pub async fn fetch_cover_image(
        &self,
        paths: &AppPaths,
        user_db: &UserDb,
        cache: &CacheManager,
        identifier: &str,
    ) -> Result<(Vec<u8>, String, bool), String> {
        let is_composite = identifier.contains('/');
        let cache_name = if is_composite {
            format!("{}_sub.jpg", safe_id(identifier))
        } else {
            format!("{}.jpg", safe_id(identifier))
        };
        let cache_path = paths.cache_covers_dir.join(cache_name);
        if cache_path.exists() {
            touch_cache_file(&cache_path);
            if let Ok(bytes) = fs::read(&cache_path) {
                return Ok((bytes, "image/jpeg".to_string(), false));
            }
        }

        if is_composite {
            if let Ok(sid) = build_sub_book_service_id(identifier, 0) {
                let iiif_page0 = format!("{sid}/full/360,/0/default.jpg");
                let res_opt = self
                    .cover_semaphore
                    .run(|| {
                        fetch_with_retry(
                            &self.client,
                            &iiif_page0,
                            |c, u| c.get(u).header("User-Agent", USER_AGENT),
                            RetryOptions {
                                retries: 2,
                                timeout_ms: Some(15_000),
                                ..Default::default()
                            },
                        )
                    })
                    .await;
                if let Ok(res) = res_opt {
                    if res.status().is_success() {
                        let ct = res
                            .headers()
                            .get("content-type")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("image/jpeg")
                            .to_string();
                        if let Ok(bytes) = res.bytes().await {
                            let buf = bytes.to_vec();
                            if cache.get_cache_settings(user_db).covers_limit_mb > 0 {
                                let _ = fs::write(&cache_path, &buf);
                                cache.maybe_prune(CacheKind::Covers, user_db, paths);
                            }
                            return Ok((buf, ct, false));
                        }
                    }
                }
            }

            if let Ok((buf, ct)) = self
                .fetch_page_image(paths, user_db, cache, identifier, 0, 360)
                .await
            {
                if cache.get_cache_settings(user_db).covers_limit_mb > 0 {
                    let _ = fs::write(&cache_path, &buf);
                    cache.maybe_prune(CacheKind::Covers, user_db, paths);
                }
                return Ok((buf, ct, false));
            }
        }

        let root_identifier = identifier.split('/').next().unwrap_or(identifier);
        let root_cache_path = paths
            .cache_covers_dir
            .join(format!("{}.jpg", safe_id(root_identifier)));
        if is_composite && root_cache_path.exists() {
            touch_cache_file(&root_cache_path);
            if let Ok(bytes) = fs::read(&root_cache_path) {
                return Ok((bytes, "image/jpeg".to_string(), true));
            }
        }

        let url = format!(
            "https://archive.org/services/img/{}",
            urlencoding::encode(root_identifier)
        );
        let res = self
            .cover_semaphore
            .run(|| {
                fetch_with_retry(
                    &self.client,
                    &url,
                    |c, u| c.get(u).header("User-Agent", USER_AGENT),
                    RetryOptions {
                        retries: 2,
                        timeout_ms: Some(15_000),
                        ..Default::default()
                    },
                )
            })
            .await?;

        if !res.status().is_success() {
            return Err(format!("Cover unavailable (HTTP {})", res.status()));
        }
        let ct = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_string();
        let buf = res.bytes().await.map_err(|e| e.to_string())?.to_vec();
        if cache.get_cache_settings(user_db).covers_limit_mb > 0 {
            let _ = fs::write(&root_cache_path, &buf);
            cache.maybe_prune(CacheKind::Covers, user_db, paths);
        }
        Ok((buf, ct, is_composite))
    }
}

fn extract_iiif_label(val: Option<&serde_json::Value>) -> Option<String> {
    let val = val?;
    if let Some(s) = val.as_str() {
        return Some(s.to_string());
    }
    if let Some(s) = val.get("@value").and_then(|v| v.as_str()) {
        return Some(s.to_string());
    }
    for key in ["en", "none"] {
        if let Some(v) = val.get(key) {
            if let Some(s) = v.as_str() {
                return Some(s.to_string());
            }
            if let Some(s) = v.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) {
                return Some(s.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_slash_in_composite_pack_identifiers() {
        assert_eq!(
            encode_iiif_identifier("OMNI197908/Best_of_OMNI_1_1980"),
            "OMNI197908%2FBest_of_OMNI_1_1980"
        );
        assert_eq!(encode_iiif_identifier("byte-1984-05"), "byte-1984-05");
    }

    #[test]
    fn builds_sub_book_service_id_urls() {
        assert_eq!(
            build_sub_book_service_id("omni-archive/OMNI_1978_10", 0).unwrap(),
            "https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0000.jp2"
        );
        assert_eq!(
            build_sub_book_service_id("CUAmiga022Dec91/CUAmiga/CUAmiga001-Mar90", 12).unwrap(),
            "https://iiif.archive.org/image/iiif/3/CUAmiga022Dec91%2FCUAmiga%2FCUAmiga001-Mar90_jp2.zip%2FCUAmiga001-Mar90_jp2%2FCUAmiga001-Mar90_0012.jp2"
        );
        assert_eq!(
            build_sub_book_service_id(
                "0-skagboys-irvine-welsh/Serie Mark Renton/1-Trainspotting - Irvine Welsh",
                3
            )
            .unwrap(),
            "https://iiif.archive.org/image/iiif/3/0-skagboys-irvine-welsh%2FSerie%20Mark%20Renton%2F1-Trainspotting%20-%20Irvine%20Welsh_jp2.zip%2F1-Trainspotting%20-%20Irvine%20Welsh_jp2%2F1-Trainspotting%20-%20Irvine%20Welsh_0003.jp2"
        );
    }

    #[test]
    fn parses_scandata_pages_with_dimensions_labels_and_exclusions() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<book>
  <pageData>
    <page leafNum="0">
      <addToAccessFormats>true</addToAccessFormats>
      <origWidth>1262</origWidth>
      <origHeight>1618</origHeight>
      <cropBox><x>0</x><y>0</y><w>1200</w><h>1600</h></cropBox>
    </page>
    <page leafNum="1">
      <addToAccessFormats>false</addToAccessFormats>
      <origWidth>1000</origWidth>
      <origHeight>1400</origHeight>
    </page>
    <page leafNum="2">
      <origWidth>1100</origWidth>
      <origHeight>1500</origHeight>
      <pageNumber>3</pageNumber>
    </page>
  </pageData>
</book>"#;

        let pages = parse_scandata_pages(xml, "omni-archive/OMNI_1978_10", None);
        assert_eq!(pages.len(), 2);
        assert_eq!(
            pages[0],
            ReaderPage {
                index: 0,
                width: 1200,
                height: 1600,
                label: "Page 1".into(),
                service_id: Some("https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0000.jp2".into()),
                book_reader_url: None,
            }
        );
        assert_eq!(
            pages[1],
            ReaderPage {
                index: 1,
                width: 1100,
                height: 1500,
                label: "3".into(),
                service_id: Some("https://iiif.archive.org/image/iiif/3/omni-archive%2FOMNI_1978_10_jp2.zip%2FOMNI_1978_10_jp2%2FOMNI_1978_10_0002.jp2".into()),
                book_reader_url: None,
            }
        );

        let all_false = r#"<book><pageData>
    <page leafNum="0"><addToAccessFormats>false</addToAccessFormats><origWidth>800</origWidth><origHeight>1000</origHeight></page>
    <page leafNum="1"><addToAccessFormats>false</addToAccessFormats><origWidth>820</origWidth><origHeight>1020</origHeight></page>
  </pageData></book>"#;
        let fallback = parse_scandata_pages(all_false, "omni-archive/OMNI_1978_10", None);
        assert_eq!(fallback.len(), 2);
        assert_eq!(fallback[0].width, 800);
        assert_eq!(fallback[1].height, 1020);
    }

    #[test]
    fn builds_bookreader_page_url_and_selects_scale() {
        let url = build_book_reader_page_url(
            &BookReaderPageOpts {
                server: "ia800508.us.archive.org".into(),
                dir: "/19/items/dragon-magazine-220".into(),
                root_id: "dragon-magazine-220".into(),
                sub_prefix: "DragonMagazine#220".into(),
            },
            7,
        );
        assert_eq!(
            url,
            "https://ia800508.us.archive.org/BookReader/BookReaderImages.php?zip=%2F19%2Fitems%2Fdragon-magazine-220%2FDragonMagazine%23220_jp2.zip&file=DragonMagazine%23220_jp2%2FDragonMagazine%23220_0007.jp2&id=dragon-magazine-220&rotate=0"
        );

        assert_eq!(pick_book_reader_scale(2400, 2000), 1);
        assert_eq!(pick_book_reader_scale(2400, 1200), 2);
        assert_eq!(pick_book_reader_scale(2400, 600), 4);
        assert_eq!(pick_book_reader_scale(4800, 600), 8);
    }
}
