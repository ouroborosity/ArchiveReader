export type Cadence =
  | 'auto'
  | 'daily'
  | 'weekly'
  | 'biweekly'
  | 'monthly'
  | 'bimonthly'
  | 'quarterly'
  | 'annual'
  | 'sequential';
export type TimelineMode = 'auto' | 'calendar' | 'sequential';
export type WikiStatus = 'pending' | 'matched' | 'not_found' | 'unlinked';

export interface WikiFacts {
  publisher?: string[];
  country?: string[];
  inception?: string;
  dissolved?: string;
  frequency?: string;
  genre?: string[];
  issn?: string;
  precededBy?: string[];
  succeededBy?: string[];
  language?: string;
  source?: 'wikipedia' | 'wikidata' | 'archive' | 'synthesized';
}

export interface SeriesRow {
  id: string;
  name: string;
  sort_name: string;
  ia_collection: string | null;
  description: string | null;
  cover_identifier: string | null;
  issue_count: number;
  first_year: number | null;
  last_year: number | null;
  cadence: Cadence;
  timeline_mode: TimelineMode;
  wiki_title: string | null;
  wiki_summary: string | null;
  wiki_url: string | null;
  wiki_thumbnail: string | null;
  wiki_wikidata_id: string | null;
  wiki_facts_json: string | null;
  wiki_status: WikiStatus;
  wiki_fetched_at: number | null;
  topics: string | null;
  country: string | null;
  language: string | null;
  publisher: string | null;
  total_downloads: number;
  open_issue_count: number;
  updated_at: number;
}

export interface IssueRow {
  identifier: string;
  series_id: string;
  title: string;
  raw_date: string | null;
  pub_year: number | null;
  pub_month: number | null;
  pub_month_end: number | null;
  pub_day: number | null;
  volume: number | null;
  issue_number: number | null;
  issue_number_end: number | null;
  is_special: number;
  special_label: string | null;
  downloads: number;
  access_restricted: number;
  collections_json: string;
  user_override: number;
  created_at: number;
}

export interface ReadingProgressRow {
  identifier: string;
  current_page: number;
  total_pages: number;
  bookmarks_json: string;
  last_read_at: number;
}

export interface RawIAItem {
  identifier: string;
  title?: string | string[];
  date?: string | string[];
  collection?: string | string[];
  downloads?: number | string;
  'access-restricted-item'?: string | boolean;
  subject?: string | string[];
  language?: string | string[];
  publisher?: string | string[];
}

export interface ParsedIssue {
  identifier: string;
  title: string;
  rawDate: string | null;
  pubYear: number | null;
  pubMonth: number | null;
  pubMonthEnd: number | null;
  pubDay: number | null;
  volume: number | null;
  issueNumber: number | null;
  issueNumberEnd: number | null;
  isSpecial: boolean;
  specialLabel: string | null;
  downloads: number;
  accessRestricted: boolean;
  collections: string[];
  iaCollection: string | null;
  seriesSlug: string;
  seriesName: string;
  topics: string[];
  language: string | null;
  publisher: string | null;
}
