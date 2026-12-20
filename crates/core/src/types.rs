use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cadence {
    Auto,
    Daily,
    Weekly,
    Biweekly,
    Monthly,
    Bimonthly,
    Quarterly,
    Annual,
    Sequential,
}

impl Cadence {
    pub fn as_str(&self) -> &'static str {
        match self {
            Cadence::Auto => "auto",
            Cadence::Daily => "daily",
            Cadence::Weekly => "weekly",
            Cadence::Biweekly => "biweekly",
            Cadence::Monthly => "monthly",
            Cadence::Bimonthly => "bimonthly",
            Cadence::Quarterly => "quarterly",
            Cadence::Annual => "annual",
            Cadence::Sequential => "sequential",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "daily" => Cadence::Daily,
            "weekly" => Cadence::Weekly,
            "biweekly" => Cadence::Biweekly,
            "monthly" => Cadence::Monthly,
            "bimonthly" => Cadence::Bimonthly,
            "quarterly" => Cadence::Quarterly,
            "annual" => Cadence::Annual,
            "sequential" => Cadence::Sequential,
            _ => Cadence::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimelineMode {
    Auto,
    Calendar,
    Sequential,
}

impl TimelineMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            TimelineMode::Auto => "auto",
            TimelineMode::Calendar => "calendar",
            TimelineMode::Sequential => "sequential",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "calendar" => TimelineMode::Calendar,
            "sequential" => TimelineMode::Sequential,
            _ => TimelineMode::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WikiStatus {
    Pending,
    Matched,
    NotFound,
    Unlinked,
}

impl WikiStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            WikiStatus::Pending => "pending",
            WikiStatus::Matched => "matched",
            WikiStatus::NotFound => "not_found",
            WikiStatus::Unlinked => "unlinked",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "matched" => WikiStatus::Matched,
            "not_found" => WikiStatus::NotFound,
            "unlinked" => WikiStatus::Unlinked,
            _ => WikiStatus::Pending,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inception: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dissolved: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preceded_by: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub succeeded_by: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeriesRow {
    pub id: String,
    pub name: String,
    pub sort_name: String,
    pub ia_collection: Option<String>,
    pub description: Option<String>,
    pub cover_identifier: Option<String>,
    pub issue_count: i64,
    pub first_year: Option<i64>,
    pub last_year: Option<i64>,
    pub cadence: String,
    pub timeline_mode: String,
    pub wiki_title: Option<String>,
    pub wiki_summary: Option<String>,
    pub wiki_url: Option<String>,
    pub wiki_thumbnail: Option<String>,
    pub wiki_wikidata_id: Option<String>,
    pub wiki_facts_json: Option<String>,
    pub wiki_status: String,
    pub wiki_fetched_at: Option<i64>,
    pub content_type: Option<String>,
    pub categories: Option<String>,
    pub tags: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub total_downloads: i64,
    pub open_issue_count: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueRow {
    pub identifier: String,
    pub series_id: String,
    pub title: String,
    pub raw_date: Option<String>,
    pub pub_year: Option<i64>,
    pub pub_month: Option<i64>,
    pub pub_month_end: Option<i64>,
    pub pub_day: Option<i64>,
    pub volume: Option<i64>,
    pub issue_number: Option<i64>,
    pub issue_number_end: Option<i64>,
    pub is_special: i64,
    pub special_label: Option<String>,
    pub downloads: i64,
    pub access_restricted: i64,
    pub collections_json: String,
    pub user_override: i64,
    pub tags: Option<String>,
    pub description: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingProgressRow {
    pub identifier: String,
    pub current_page: i64,
    pub total_pages: i64,
    pub bookmarks_json: String,
    pub last_read_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RawIAItem {
    pub identifier: String,
    #[serde(default)]
    pub title: Option<serde_json::Value>,
    #[serde(default)]
    pub date: Option<serde_json::Value>,
    #[serde(default)]
    pub collection: Option<serde_json::Value>,
    #[serde(default)]
    pub downloads: Option<serde_json::Value>,
    #[serde(rename = "access-restricted-item", default)]
    pub access_restricted_item: Option<serde_json::Value>,
    #[serde(default)]
    pub subject: Option<serde_json::Value>,
    #[serde(default)]
    pub language: Option<serde_json::Value>,
    #[serde(default)]
    pub publisher: Option<serde_json::Value>,
    #[serde(default)]
    pub description: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedIssue {
    pub identifier: String,
    pub title: String,
    pub raw_date: Option<String>,
    pub pub_year: Option<i64>,
    pub pub_month: Option<i64>,
    pub pub_month_end: Option<i64>,
    pub pub_day: Option<i64>,
    pub volume: Option<i64>,
    pub issue_number: Option<i64>,
    pub issue_number_end: Option<i64>,
    pub is_special: bool,
    pub special_label: Option<String>,
    pub downloads: i64,
    pub access_restricted: bool,
    pub collections: Vec<String>,
    pub ia_collection: Option<String>,
    pub series_slug: String,
    pub series_name: String,
    pub content_type: Option<String>,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
}
