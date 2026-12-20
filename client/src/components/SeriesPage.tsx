import { useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowLeft,
  BookOpen,
  Calendar,
  ChevronDown,
  ChevronRight,
  Edit3,
  ExternalLink,
  Eye,
  EyeOff,
  HelpCircle,
  Layers,
  Loader2,
  Lock,
  Merge,
  Search,
  Sparkles,
  Unlink,
  X,
} from 'lucide-react';
import {
  api,
  coverUrl,
  type Cadence,
  type Issue,
  type Series,
  type SeriesTimeline,
  type TimelineMode,
} from '../api';

import { CoverImage } from './CoverImage';

interface SeriesPageProps {
  seriesId: string;
  nameHint?: string;
  onBack: () => void;
  onOpenReader: (identifier: string, magazineName?: string) => void;
}

export function SeriesPage({ seriesId, nameHint, onBack, onOpenReader }: SeriesPageProps) {
  const openIssue = (identifier: string) => onOpenReader(identifier, series?.name);
  const [series, setSeries] = useState<Series | null>(null);
  const [timeline, setTimeline] = useState<SeriesTimeline | null>(null);
  const [progressMap, setProgressMap] = useState<
    Record<string, { currentPage: number; totalPages: number }>
  >({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [showGaps, setShowGaps] = useState(true);
  const [hideRestricted, setHideRestricted] = useState(false);
  const [loadingGuide, setLoadingGuide] = useState(false);
  const [unmatchedOpen, setUnmatchedOpen] = useState(false);

  // Merge split titles state
  const [mergeCandidates, setMergeCandidates] = useState<Series[]>([]);
  const [mergeOpen, setMergeOpen] = useState(false);
  const [selectedMergeIds, setSelectedMergeIds] = useState<string[]>([]);
  const [merging, setMerging] = useState(false);

  // Wiki guide modal state
  const [wikiModalOpen, setWikiModalOpen] = useState(false);
  const [wikiQuery, setWikiQuery] = useState('');
  const [wikiCandidates, setWikiCandidates] = useState<Array<{ title: string; snippet: string }>>([]);
  const [wikiSearching, setWikiSearching] = useState(false);

  // Scan switcher popover state
  const [scanPicker, setScanPicker] = useState<{ label: string; scans: Issue[] } | null>(null);

  // Issue date/number editor modal state
  const [editingIssue, setEditingIssue] = useState<Issue | null>(null);
  const [editYear, setEditYear] = useState('');
  const [editMonth, setEditMonth] = useState('');
  const [editVolume, setEditVolume] = useState('');
  const [editIssueNum, setEditIssueNum] = useState('');
  const [editSpecial, setEditSpecial] = useState(false);

  const loadRequestIdRef = useRef(0);

  const loadDetail = async () => {
    const reqId = ++loadRequestIdRef.current;
    setLoading(true);
    setError(null);
    try {
      const res = await api.getSeriesDetail(seriesId, hideRestricted, nameHint);
      if (reqId !== loadRequestIdRef.current) return;
      setSeries(res.series);
      setTimeline(res.timeline);
      setProgressMap(res.progressMap);
      if (res.series.wiki_status === 'pending') {
        setLoadingGuide(true);
        api
          .getSeriesGuide(res.series.id)
          .then((g) => {
            if (reqId === loadRequestIdRef.current) setSeries(g.series);
          })
          .catch(() => {})
          .finally(() => {
            if (reqId === loadRequestIdRef.current) setLoadingGuide(false);
          });
      } else {
        setLoadingGuide(false);
      }
      api
        .getMergeCandidates(res.series.id)
        .then((m) => {
          if (reqId === loadRequestIdRef.current) setMergeCandidates(m.candidates);
        })
        .catch(() => {
          if (reqId === loadRequestIdRef.current) setMergeCandidates([]);
        });
    } catch (err) {
      if (reqId !== loadRequestIdRef.current) return;
      setError(err instanceof Error ? err.message : 'Failed to load magazine');
    } finally {
      if (reqId === loadRequestIdRef.current) setLoading(false);
    }
  };

  useEffect(() => {
    void loadDetail();
    return () => {
      loadRequestIdRef.current += 1;
    };
  }, [seriesId, nameHint, hideRestricted]);

  useEffect(() => {
    if (!scanPicker && !editingIssue && !wikiModalOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (scanPicker) setScanPicker(null);
        else if (editingIssue) setEditingIssue(null);
        else if (wikiModalOpen) setWikiModalOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [scanPicker, editingIssue, wikiModalOpen]);

  const handleSettingChange = async (patch: { cadence?: Cadence; timeline_mode?: TimelineMode }) => {
    if (!series) return;
    await api.updateSeriesSettings(series.id, patch);
    await loadDetail();
  };

  const handleWikiSearch = async () => {
    if (!series || !wikiQuery.trim()) return;
    setWikiSearching(true);
    try {
      const res = await api.searchWiki(series.id, wikiQuery.trim());
      setWikiCandidates(res.candidates);
    } finally {
      setWikiSearching(false);
    }
  };

  const handleAssignWiki = async (title: string) => {
    if (!series) return;
    await api.updateSeriesWiki(series.id, { action: 'assign', title });
    setWikiModalOpen(false);
    await loadDetail();
  };

  const handleUnlinkWiki = async () => {
    if (!series) return;
    await api.updateSeriesWiki(series.id, { action: 'unlink' });
    setWikiModalOpen(false);
    await loadDetail();
  };

  const handleMergeSelected = async () => {
    if (!series || selectedMergeIds.length === 0) return;
    setMerging(true);
    try {
      await api.mergeSeries(series.id, selectedMergeIds);
      setSelectedMergeIds([]);
      setMergeOpen(false);
      await loadDetail();
    } finally {
      setMerging(false);
    }
  };

  const openIssueEditor = (issue: Issue) => {
    setEditingIssue(issue);
    setEditYear(issue.pub_year ? String(issue.pub_year) : '');
    setEditMonth(issue.pub_month ? String(issue.pub_month) : '');
    setEditVolume(issue.volume ? String(issue.volume) : '');
    setEditIssueNum(issue.issue_number ? String(issue.issue_number) : '');
    setEditSpecial(issue.is_special === 1);
  };

  const saveIssueEditor = async () => {
    if (!editingIssue) return;
    await api.updateIssueOverride(editingIssue.identifier, {
      pub_year: editYear ? Number(editYear) : null,
      pub_month: editMonth ? Number(editMonth) : null,
      volume: editVolume ? Number(editVolume) : null,
      issue_number: editIssueNum ? Number(editIssueNum) : null,
      is_special: editSpecial,
    });
    setEditingIssue(null);
    await loadDetail();
  };

  if (loading && !series) {
    return (
      <div className="mx-auto flex max-w-7xl items-center justify-center px-6 py-24 text-zinc-400">
        <Loader2 className="mr-2.5 h-5 w-5 animate-spin text-amber-400" />
        Organizing chronological shelf &amp; fetching Wikipedia guide...
      </div>
    );
  }

  if (error || !series || !timeline) {
    return (
      <div className="mx-auto max-w-3xl px-6 py-16 text-center">
        <AlertCircle className="mx-auto h-10 w-10 text-red-400" />
        <h2 className="mt-3 text-lg font-medium text-zinc-100">{error ?? 'Shelf not found'}</h2>
        <button
          onClick={onBack}
          className="mt-5 rounded-lg bg-zinc-800 px-4 py-2 text-sm text-zinc-200 hover:bg-zinc-700"
        >
          Back to Shelves
        </button>
      </div>
    );
  }

  const facts = series.wikiFacts;
  const runYears =
    facts?.inception || facts?.dissolved
      ? `${facts.inception ?? '?'}–${facts.dissolved ?? 'present'}`
      : series.first_year
      ? `${series.first_year}–${series.last_year ?? series.first_year}`
      : null;

  return (
    <main className="safe-bottom safe-x mx-auto max-w-7xl px-4 py-6 sm:px-6 space-y-8">
      {/* Top Breadcrumb */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <button
          onClick={onBack}
          className="flex items-center gap-1.5 text-xs font-medium text-zinc-400 transition hover:text-amber-300"
        >
          <ArrowLeft className="h-4 w-4" />
          Back to Magazine Shelves
        </button>
      </div>

      {/* Wikipedia Magazine Guide Header */}
      <section className="rounded-2xl border border-zinc-800/90 bg-[#171a21] p-6 shadow-xl shadow-black/20">
        <div className="flex flex-col gap-6 md:flex-row">
          {/* Cover / Thumbnail */}
          <div className="shrink-0">
            {series.cover_identifier || series.wiki_thumbnail ? (
              <div className="h-52 w-38 overflow-hidden rounded-xl bg-zinc-900 shadow-lg ring-1 ring-zinc-700/60">
                <CoverImage
                  src={
                    series.cover_identifier
                      ? coverUrl(series.cover_identifier)
                      : series.wiki_thumbnail!
                  }
                  alt={series.name}
                  className="h-full w-full object-cover"
                  iconClassName="h-10 w-10 text-zinc-700"
                />
              </div>
            ) : (
              <div className="flex h-52 w-38 items-center justify-center rounded-xl bg-zinc-900 text-zinc-700 ring-1 ring-zinc-800">
                <BookOpen className="h-10 w-10" />
              </div>
            )}
          </div>

          <div className="min-w-0 flex-1 space-y-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <h1 className="font-serif-display text-3xl sm:text-4xl tracking-wide text-zinc-50">
                  {series.name}
                </h1>
                <div className="mt-1.5 flex flex-wrap items-center gap-2 text-xs text-zinc-400">
                  <span className="rounded-md bg-amber-500/15 px-2 py-0.5 font-mono-code font-medium text-amber-300 ring-1 ring-amber-500/30">
                    {timeline.totalIssues} archived {timeline.totalIssues === 1 ? 'issue' : 'issues'}
                  </span>
                  {series.first_year && (
                    <span>
                      Archive span: {series.first_year}–{series.last_year ?? series.first_year}
                    </span>
                  )}
                  {timeline.restrictedCount > 0 && (
                    <span className="text-zinc-500">
                      • {timeline.restrictedCount} borrow-only
                    </span>
                  )}
                </div>
              </div>

              <button
                onClick={() => {
                  setWikiQuery(series.name);
                  setWikiCandidates([]);
                  setWikiModalOpen(true);
                }}
                className="flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 py-1.5 text-xs text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
              >
                <Edit3 className="h-3.5 w-3.5" />
                {series.wiki_status === 'matched' ? 'Change Guide' : 'Link Wikipedia Guide'}
              </button>
            </div>

            {/* Wikipedia Summary or IA Description */}
            {loadingGuide ? (
              <div className="flex items-center gap-2 text-xs text-zinc-400">
                <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-400" />
                Loading magazine guide...
              </div>
            ) : series.wiki_status === 'matched' && series.wiki_summary ? (
              <div className="space-y-3">
                <p className="text-sm leading-relaxed text-zinc-300">{series.wiki_summary}</p>
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  {runYears && <FactPill label="Published" value={runYears} />}
                  {facts?.frequency && <FactPill label="Frequency" value={facts.frequency} />}
                  {facts?.publisher && facts.publisher.length > 0 && (
                    <FactPill label="Publisher" value={facts.publisher.join(', ')} />
                  )}
                  {facts?.country && facts.country.length > 0 && (
                    <FactPill label="Country" value={facts.country.join(', ')} />
                  )}
                  {facts?.language && <FactPill label="Language" value={facts.language} />}
                  {facts?.genre && facts.genre.length > 0 && (
                    <FactPill label="Topics" value={facts.genre.join(', ')} />
                  )}
                  {facts?.precededBy && facts.precededBy.length > 0 && (
                    <FactPill label="Preceded by" value={facts.precededBy.join(', ')} />
                  )}
                  {facts?.succeededBy && facts.succeededBy.length > 0 && (
                    <FactPill label="Succeeded by" value={facts.succeededBy.join(', ')} />
                  )}
                </div>
                {series.wiki_url && (
                  <div className="flex items-center gap-2 text-[11px] text-zinc-500">
                    <a
                      href={series.wiki_url}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                    >
                      {facts?.source === 'wikidata'
                        ? `Wikidata / Wikipedia: ${series.wiki_title}`
                        : facts?.source === 'archive'
                        ? 'Internet Archive Record'
                        : facts?.source === 'synthesized'
                        ? 'View on Internet Archive'
                        : `Wikipedia: ${series.wiki_title}`}
                      <ExternalLink className="h-3 w-3" />
                    </a>
                    <span>
                      •{' '}
                      {facts?.source === 'archive' ? (
                        'Source: Internet Archive Metadata'
                      ) : facts?.source === 'synthesized' ? (
                        'Source: Archive Summary'
                      ) : (
                        <>
                          Text via Wikipedia (
                          <a
                            href="https://creativecommons.org/licenses/by-sa/4.0/"
                            target="_blank"
                            rel="noreferrer"
                            className="underline decoration-zinc-600 hover:text-zinc-300"
                          >
                            CC BY-SA 4.0
                          </a>
                          ) &amp; Wikidata (
                          <a
                            href="https://creativecommons.org/publicdomain/zero/1.0/"
                            target="_blank"
                            rel="noreferrer"
                            className="underline decoration-zinc-600 hover:text-zinc-300"
                          >
                            CC0
                          </a>
                          )
                        </>
                      )}
                    </span>
                  </div>
                )}
              </div>
            ) : series.description ? (
              <p className="text-sm leading-relaxed text-zinc-400">{series.description}</p>
            ) : (
              <p className="text-xs italic text-zinc-500">
                No Wikipedia magazine guide matched automatically. Click &ldquo;Link Wikipedia Guide&rdquo; to attach one manually.
              </p>
            )}
          </div>
        </div>

        {/* Coverage Minimap Bar */}
        {timeline.coverage.length > 1 && (
          <div className="mt-6 border-t border-zinc-800/80 pt-4">
            <div className="mb-2 flex items-center justify-between text-xs text-zinc-400">
              <span className="font-medium">Chronological Coverage Map (click a year to jump)</span>
              <span className="text-[11px] text-zinc-500">
                Brighter = fuller year • Empty = missing year
              </span>
            </div>
            <div className="flex items-end gap-1 overflow-x-auto pb-1">
              {timeline.coverage.map((pt) => (
                <button
                  key={pt.year}
                  onClick={() => {
                    document
                      .getElementById(`year-${pt.year}`)
                      ?.scrollIntoView({ behavior: 'smooth', block: 'start' });
                  }}
                  title={`${pt.year}: ${pt.available}/${pt.expected} slots`}
                  className="group flex min-w-[22px] flex-1 flex-col items-center gap-1"
                >
                  <div className="flex h-7 w-full items-end rounded-sm bg-zinc-900/90 p-0.5 ring-1 ring-zinc-800/80 group-hover:ring-amber-500/50">
                    <div
                      className={`w-full rounded-xs transition ${
                        pt.available === 0
                          ? 'bg-transparent'
                          : pt.ratio >= 0.8
                          ? 'bg-amber-400'
                          : pt.ratio >= 0.4
                          ? 'bg-amber-500/65'
                          : 'bg-amber-600/40'
                      }`}
                      style={{ height: pt.available === 0 ? '0%' : `${Math.max(18, Math.round(pt.ratio * 100))}%` }}
                    />
                  </div>
                  <span className="font-mono-code text-[9px] text-zinc-500 group-hover:text-amber-300">
                    {String(pt.year).slice(2)}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}
      </section>

      {/* Possible Split Titles (1-Click Merge) */}
      {mergeCandidates.length > 0 && (
        <section className="rounded-xl border border-zinc-800/80 bg-[#171a21]/60">
          <button
            onClick={() => setMergeOpen((v) => !v)}
            className="flex w-full items-center justify-between px-4 py-2.5 text-left text-xs font-medium text-zinc-300 hover:text-white"
          >
            <span className="flex items-center gap-2">
              <Merge className="h-3.5 w-3.5 text-amber-400" />
              Possible split titles ({mergeCandidates.length})
              <span className="font-normal text-zinc-500">
                — Combine alternate-titled entries of this magazine into one timeline
              </span>
            </span>
            {mergeOpen ? (
              <ChevronDown className="h-4 w-4 text-zinc-500" />
            ) : (
              <ChevronRight className="h-4 w-4 text-zinc-500" />
            )}
          </button>

          {mergeOpen && (
            <div className="border-t border-zinc-800/80 p-4 space-y-3">
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
                {mergeCandidates.map((cand) => {
                  const checked = selectedMergeIds.includes(cand.id);
                  return (
                    <label
                      key={cand.id}
                      className={`flex cursor-pointer items-center gap-3 rounded-lg border p-2.5 transition ${
                        checked
                          ? 'border-amber-500/60 bg-amber-500/10'
                          : 'border-zinc-800 bg-zinc-900/60 hover:border-zinc-700'
                      }`}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() =>
                          setSelectedMergeIds((prev) =>
                            prev.includes(cand.id)
                              ? prev.filter((x) => x !== cand.id)
                              : [...prev, cand.id]
                          )
                        }
                        className="rounded border-zinc-700 bg-zinc-900 accent-amber-500"
                      />
                      {cand.cover_identifier && (
                        <div className="h-12 w-9 shrink-0 overflow-hidden rounded bg-zinc-900">
                          <CoverImage
                            src={coverUrl(cand.cover_identifier)}
                            alt={cand.name}
                            className="h-full w-full object-cover"
                            iconClassName="h-4 w-4 text-zinc-700"
                          />
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-xs font-medium text-zinc-200">{cand.name}</div>
                        <div className="mt-0.5 text-[11px] text-zinc-500">
                          {cand.issue_count} {cand.issue_count === 1 ? 'issue' : 'issues'}
                          {cand.first_year ? ` • ${cand.first_year}${cand.last_year && cand.last_year !== cand.first_year ? `–${cand.last_year}` : ''}` : ''}
                        </div>
                      </div>
                    </label>
                  );
                })}
              </div>

              <div className="flex items-center justify-end gap-2">
                <button
                  onClick={handleMergeSelected}
                  disabled={selectedMergeIds.length === 0 || merging}
                  className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-40"
                >
                  {merging ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Merge className="h-3.5 w-3.5" />
                  )}
                  Merge Selected into {series.name}
                </button>
              </div>
            </div>
          )}
        </section>
      )}

      {/* Shelf Controls */}
      <section className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800/80 bg-[#171a21]/70 px-4 py-3">
        <div className="flex flex-wrap items-center gap-3 text-xs">
          <div className="flex items-center gap-1.5">
            <Calendar className="h-3.5 w-3.5 text-zinc-400" />
            <span className="text-zinc-400">Layout:</span>
            <select
              value={series.timeline_mode}
              onChange={(e) => handleSettingChange({ timeline_mode: e.target.value as TimelineMode })}
              className="rounded-md border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-200 outline-none"
            >
              <option value="auto">Auto ({timeline.effectiveMode})</option>
              <option value="calendar">Calendar Grid</option>
              <option value="sequential">Issue Number</option>
            </select>
          </div>

          {timeline.effectiveMode === 'calendar' && (
            <div className="flex items-center gap-1.5">
              <span className="text-zinc-400">Cadence:</span>
              <select
                value={series.cadence}
                onChange={(e) => handleSettingChange({ cadence: e.target.value as Cadence })}
                className="rounded-md border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-200 outline-none"
              >
                <option value="auto">Auto ({timeline.effectiveCadence})</option>
                <option value="daily">Daily (365/yr)</option>
                <option value="weekly">Weekly (52/yr)</option>
                <option value="biweekly">Bi-weekly (26/yr)</option>
                <option value="monthly">Monthly (12/yr)</option>
                <option value="bimonthly">Bi-monthly (6/yr)</option>
                <option value="quarterly">Quarterly (4/yr)</option>
                <option value="annual">Annual (1/yr)</option>
              </select>
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          <button
            onClick={() => setShowGaps((v) => !v)}
            className={`flex items-center gap-1.5 rounded-lg border px-3 py-1.5 font-medium transition ${
              showGaps
                ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200'
            }`}
          >
            {showGaps ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
            {showGaps ? 'Showing Missing Gaps' : 'Missing Gaps Hidden'}
          </button>

          {timeline.restrictedCount > 0 && (
            <button
              onClick={() => setHideRestricted((v) => !v)}
              className={`flex items-center gap-1.5 rounded-lg border px-3 py-1.5 font-medium transition ${
                hideRestricted
                  ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                  : 'border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200'
              }`}
            >
              <Lock className="h-3.5 w-3.5" />
              {hideRestricted ? 'Borrow-Only Hidden' : 'Hide Borrow-Only'}
            </button>
          )}
        </div>
      </section>

      {/* Chronological Calendar Shelf */}
      {timeline.effectiveMode === 'calendar' && (
        <section className="space-y-8">
          {timeline.years.map((yr) => {
            if (yr.type === 'missing_year') {
              if (!showGaps) return null;
              return (
                <div
                  key={`missing-${yr.year}`}
                  id={`year-${yr.year}`}
                  className="flex items-center gap-3 rounded-xl border border-dashed border-zinc-800/90 bg-zinc-900/25 px-4 py-3 text-xs text-zinc-500"
                >
                  <span className="font-mono-code font-semibold text-zinc-400">{yr.year}</span>
                  <span className="h-px flex-1 bg-zinc-800/80" />
                  <span>No issues archived for {yr.year}</span>
                </div>
              );
            }

            const visibleSlots = showGaps
              ? yr.slots
              : yr.slots.filter((s) => s.status === 'available');

            return (
              <div key={yr.year} id={`year-${yr.year}`} className="scroll-mt-20 space-y-4">
                <div className="flex items-center justify-between border-b border-zinc-800/80 pb-2">
                  <div className="flex items-baseline gap-3">
                    <h2 className="font-serif-display text-2xl text-zinc-100">{yr.year}</h2>
                    <span className="font-mono-code text-xs text-zinc-400">
                      {yr.availableCount} / {yr.expectedCount} issues
                    </span>
                  </div>
                </div>

                {yr.dailyMonths ? (
                  <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                    {yr.dailyMonths.map((dm) => (
                      <div
                        key={`dm-${yr.year}-${dm.month}`}
                        className="rounded-xl border border-zinc-800/90 bg-[#171a21] p-3.5"
                      >
                        <div className="mb-2.5 flex items-center justify-between text-xs">
                          <span className="font-semibold text-zinc-200">{dm.label}</span>
                          <span className="font-mono-code text-[11px] text-zinc-500">
                            {dm.availableCount}/{dm.daysInMonth}
                          </span>
                        </div>
                        <div className="grid grid-cols-7 gap-1">
                          {dm.days.map((d) => {
                            if (d.status === 'missing') {
                              return (
                                <div
                                  key={`d-${dm.month}-${d.day}`}
                                  title={`${dm.label} ${d.day} — Not in archive`}
                                  className={`flex h-9 items-center justify-center rounded font-mono-code text-[11px] sm:h-7 ${
                                    showGaps
                                      ? 'border border-dashed border-zinc-800/90 bg-zinc-900/40 text-zinc-600'
                                      : 'text-zinc-800'
                                  }`}
                                >
                                  {showGaps ? d.day : '·'}
                                </div>
                              );
                            }

                            return (
                              <button
                                key={`d-${dm.month}-${d.day}`}
                                title={`${d.primary.title}${d.scans.length > 1 ? ` (${d.scans.length} scans)` : ''}`}
                                onClick={() => {
                                  if (d.scans.length > 1) {
                                    setScanPicker({
                                      label: `${dm.label} ${d.day}`,
                                      scans: d.scans,
                                    });
                                  } else {
                                    openIssue(d.primary.identifier);
                                  }
                                }}
                                className="relative flex h-9 items-center justify-center rounded bg-amber-500/85 font-mono-code text-[11px] font-semibold text-zinc-950 transition hover:bg-amber-400 sm:h-7"
                              >
                                {d.day}
                                {d.scans.length > 1 && (
                                  <span className="absolute -right-0.5 -top-0.5 h-1.5 w-1.5 rounded-full bg-white ring-1 ring-zinc-950" />
                                )}
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
                    {visibleSlots.map((slot) => {
                      if (slot.status === 'missing') {
                        return (
                          <div
                            key={`m-${yr.year}-${slot.slotIndex}`}
                            className="flex aspect-[3/4] flex-col items-center justify-center rounded-xl border border-dashed border-zinc-800 bg-zinc-900/20 p-3 text-center"
                          >
                            <div className="text-xs font-medium text-zinc-500">{slot.label}</div>
                            <div className="mt-1 rounded bg-zinc-900 px-2 py-0.5 text-[10px] text-zinc-600">
                              Not in archive
                            </div>
                          </div>
                        );
                      }

                      if (slot.status === 'covered') {
                        return (
                          <div
                            key={`c-${yr.year}-${slot.slotIndex}`}
                            className="flex aspect-[3/4] flex-col items-center justify-center rounded-xl border border-zinc-800/60 bg-zinc-900/35 p-3 text-center"
                          >
                            <div className="text-xs font-medium text-zinc-400">{slot.label}</div>
                            <div className="mt-1 text-[10px] text-zinc-500">
                              Combined issue
                            </div>
                          </div>
                        );
                      }

                      return (
                        <IssueCard
                          key={slot.primary.identifier}
                          issue={slot.primary}
                          label={slot.label}
                          scans={slot.scans}
                          progress={progressMap[slot.primary.identifier]}
                          onOpenReader={openIssue}
                          onPickScan={() => setScanPicker({ label: slot.label, scans: slot.scans })}
                          onEdit={() => openIssueEditor(slot.primary)}
                        />
                      );
                    })}
                  </div>
                )}

                {/* Specials or Undated-in-year */}
                {(yr.specials.length > 0 || yr.undatedInYear.length > 0) && (
                  <div className="pt-2">
                    <div className="mb-2.5 flex items-center gap-1.5 text-xs font-medium text-zinc-400">
                      <Sparkles className="h-3.5 w-3.5 text-amber-400" />
                      Specials &amp; Month-Unspecified ({yr.year})
                    </div>
                    <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
                      {yr.specials.map((iss) => (
                        <IssueCard
                          key={iss.identifier}
                          issue={iss}
                          label={iss.special_label ?? String(yr.year)}
                          scans={[iss]}
                          progress={progressMap[iss.identifier]}
                          onOpenReader={openIssue}
                          onEdit={() => openIssueEditor(iss)}
                        />
                      ))}
                      {yr.undatedInYear.map((entry) => (
                        <IssueCard
                          key={entry.primary.identifier}
                          issue={entry.primary}
                          label={String(yr.year)}
                          scans={entry.scans}
                          progress={progressMap[entry.primary.identifier]}
                          onOpenReader={openIssue}
                          onPickScan={
                            entry.scans.length > 1
                              ? () =>
                                  setScanPicker({
                                    label: `${yr.year} (Vol. ${entry.primary.volume ?? '?'} No. ${entry.primary.issue_number ?? '?'})`,
                                    scans: entry.scans,
                                  })
                              : undefined
                          }
                          onEdit={() => openIssueEditor(entry.primary)}
                        />
                      ))}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </section>
      )}

      {/* Sequential Shelf */}
      {timeline.effectiveMode === 'sequential' && (
        <section className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
          {timeline.sequentialSlots.map((slot, idx) => {
            if (slot.type === 'missing_issue') {
              if (!showGaps) return null;
              return (
                <div
                  key={`seq-m-${slot.issueNumber}`}
                  className="flex aspect-[3/4] flex-col items-center justify-center rounded-xl border border-dashed border-zinc-800 bg-zinc-900/20 p-3 text-center"
                >
                  <div className="font-mono-code text-sm font-medium text-zinc-500">
                    #{slot.issueNumber}
                  </div>
                  <div className="mt-1 text-[10px] text-zinc-600">Missing</div>
                </div>
              );
            }
            if (slot.type === 'missing_range') {
              if (!showGaps) return null;
              return (
                <div
                  key={`seq-r-${idx}`}
                  className="flex aspect-[3/4] flex-col items-center justify-center rounded-xl border border-dashed border-zinc-800 bg-zinc-900/20 p-3 text-center"
                >
                  <div className="font-mono-code text-xs font-semibold text-zinc-400">
                    #{slot.from}–#{slot.to}
                  </div>
                  <div className="mt-1 text-[11px] text-zinc-500">{slot.count} issues missing</div>
                </div>
              );
            }
            return (
              <IssueCard
                key={slot.primary.identifier}
                issue={slot.primary}
                label={`Issue #${slot.issueNumber}`}
                scans={slot.scans}
                progress={progressMap[slot.primary.identifier]}
                onOpenReader={openIssue}
                onPickScan={() =>
                  setScanPicker({ label: `Issue #${slot.issueNumber}`, scans: slot.scans })
                }
                onEdit={() => openIssueEditor(slot.primary)}
              />
            );
          })}
        </section>
      )}

      {/* Undated / Unmatched Tray */}
      {timeline.unmatched.length > 0 && (
        <section className="rounded-xl border border-zinc-800 bg-[#171a21]/80">
          <button
            onClick={() => setUnmatchedOpen((v) => !v)}
            className="flex w-full items-center justify-between px-4 py-3 text-left text-sm font-medium text-zinc-300 hover:text-white"
          >
            <span className="flex items-center gap-2">
              <HelpCircle className="h-4 w-4 text-amber-400" />
              Undated / Unmatched Issues ({timeline.unmatched.length})
              <span className="text-xs font-normal text-zinc-500">
                — Assign a year &amp; month to snap them onto the timeline
              </span>
            </span>
            {unmatchedOpen ? (
              <ChevronDown className="h-4 w-4 text-zinc-500" />
            ) : (
              <ChevronRight className="h-4 w-4 text-zinc-500" />
            )}
          </button>

          {unmatchedOpen && (
            <div className="grid grid-cols-1 gap-2 border-t border-zinc-800 p-4 sm:grid-cols-2 lg:grid-cols-3">
              {timeline.unmatched.map((iss) => (
                <div
                  key={iss.identifier}
                  className="flex items-center justify-between gap-3 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-zinc-200">{iss.title}</div>
                    <div className="truncate font-mono-code text-[10px] text-zinc-500">
                      {iss.identifier}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    <button
                      onClick={() => openIssueEditor(iss)}
                      className="rounded bg-zinc-800 px-2 py-1 text-[11px] text-amber-300 hover:bg-amber-500 hover:text-zinc-950"
                    >
                      Tag Date
                    </button>
                    <button
                      onClick={() => openIssue(iss.identifier)}
                      className="rounded border border-zinc-700 px-2 py-1 text-[11px] text-zinc-300 hover:text-white"
                    >
                      Read
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      )}

      {/* Duplicate Scan Picker Modal */}
      {scanPicker && (
        <div
          onClick={() => setScanPicker(null)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex max-h-[90dvh] w-full max-w-md flex-col rounded-2xl border border-zinc-800 bg-[#171a21] p-5 shadow-2xl"
          >
            <div className="flex shrink-0 items-center justify-between gap-3">
              <h3 className="truncate text-base font-semibold text-zinc-100">
                Available Scans ({scanPicker.scans.length}) — {scanPicker.label}
              </h3>
              <button
                onClick={() => setScanPicker(null)}
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
                aria-label="Close"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="mt-4 min-h-0 flex-1 space-y-2 overflow-y-auto pr-1">
              {[...scanPicker.scans]
                .sort((a, b) => {
                  if (a.pub_day !== null && b.pub_day !== null && a.pub_day !== b.pub_day) {
                    return a.pub_day - b.pub_day;
                  }
                  return b.downloads - a.downloads;
                })
                .map((scan) => (
                  <button
                    key={scan.identifier}
                    onClick={() => {
                      setScanPicker(null);
                      openIssue(scan.identifier);
                    }}
                    className="flex w-full items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-900/70 p-3 text-left hover:border-amber-500/50"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-sm font-medium text-zinc-100">{scan.title}</div>
                      <div className="mt-0.5 font-mono-code text-[11px] text-zinc-500">
                        {scan.identifier} • {scan.downloads.toLocaleString()} downloads
                      </div>
                    </div>
                    <span className="shrink-0 rounded-md bg-amber-500/15 px-2.5 py-1 text-xs font-medium text-amber-300">
                      Read
                    </span>
                  </button>
                ))}
            </div>
          </div>
        </div>
      )}

      {/* Issue Date / Number Override Modal */}
      {editingIssue && (
        <div
          onClick={() => setEditingIssue(null)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="max-h-[90dvh] w-full max-w-md overflow-y-auto rounded-2xl border border-zinc-800 bg-[#171a21] p-5 shadow-2xl"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-base font-semibold text-zinc-100">Edit Issue Placement</h3>
              <button
                onClick={() => setEditingIssue(null)}
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <p className="mt-1 truncate text-xs text-zinc-400">{editingIssue.title}</p>

            <div className="mt-4 grid grid-cols-2 gap-3 text-xs">
              <label className="space-y-1">
                <span className="text-zinc-400">Year</span>
                <input
                  type="number"
                  value={editYear}
                  onChange={(e) => setEditYear(e.target.value)}
                  placeholder="1984"
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
              <label className="space-y-1">
                <span className="text-zinc-400">Month (1–12)</span>
                <input
                  type="number"
                  min={1}
                  max={12}
                  value={editMonth}
                  onChange={(e) => setEditMonth(e.target.value)}
                  placeholder="5"
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
              <label className="space-y-1">
                <span className="text-zinc-400">Volume</span>
                <input
                  type="number"
                  value={editVolume}
                  onChange={(e) => setEditVolume(e.target.value)}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
              <label className="space-y-1">
                <span className="text-zinc-400">Issue #</span>
                <input
                  type="number"
                  value={editIssueNum}
                  onChange={(e) => setEditIssueNum(e.target.value)}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
            </div>

            <label className="mt-3 flex items-center gap-2 text-xs text-zinc-300">
              <input
                type="checkbox"
                checked={editSpecial}
                onChange={(e) => setEditSpecial(e.target.checked)}
                className="rounded border-zinc-700 bg-zinc-900 accent-amber-500"
              />
              Mark as Special / Annual Issue
            </label>

            <div className="mt-5 flex justify-end gap-2">
              <button
                onClick={() => setEditingIssue(null)}
                className="rounded-lg px-3 py-1.5 text-xs text-zinc-400 hover:bg-zinc-800"
              >
                Cancel
              </button>
              <button
                onClick={saveIssueEditor}
                className="rounded-lg bg-amber-500 px-4 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400"
              >
                Save Placement
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Wikipedia Guide Matcher Modal */}
      {wikiModalOpen && (
        <div
          onClick={() => setWikiModalOpen(false)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="max-h-[90dvh] w-full max-w-lg overflow-y-auto rounded-2xl border border-zinc-800 bg-[#171a21] p-5 shadow-2xl"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-base font-semibold text-zinc-100">
                Wikipedia Magazine Guide
              </h3>
              <button
                onClick={() => setWikiModalOpen(false)}
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="mt-4 flex gap-2">
              <input
                type="text"
                value={wikiQuery}
                onChange={(e) => setWikiQuery(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && void handleWikiSearch()}
                placeholder="Search Wikipedia articles..."
                className="flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-sm text-zinc-100 outline-none focus:border-amber-500"
              />
              <button
                onClick={handleWikiSearch}
                disabled={wikiSearching}
                className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400"
              >
                {wikiSearching ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Search className="h-3.5 w-3.5" />
                )}
                Search
              </button>
            </div>

            <div className="mt-4 max-h-72 space-y-2 overflow-y-auto">
              {wikiCandidates.map((c) => (
                <button
                  key={c.title}
                  onClick={() => void handleAssignWiki(c.title)}
                  className="w-full rounded-xl border border-zinc-800 bg-zinc-900/60 p-3 text-left hover:border-amber-500/50"
                >
                  <div className="text-sm font-medium text-amber-300">{c.title}</div>
                  <div className="mt-1 line-clamp-2 text-xs text-zinc-400">{c.snippet}</div>
                </button>
              ))}
            </div>

            {series.wiki_status === 'matched' && (
              <div className="mt-4 flex justify-between border-t border-zinc-800 pt-3">
                <button
                  onClick={handleUnlinkWiki}
                  className="flex items-center gap-1.5 text-xs text-red-400 hover:text-red-300"
                >
                  <Unlink className="h-3.5 w-3.5" />
                  Unlink Guide
                </button>
              </div>
            )}
          </div>
        </div>
      )}
    </main>
  );
}

function FactPill({ label, value }: { label: string; value: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 py-1">
      <span className="text-zinc-500">{label}:</span>
      <span className="font-medium text-zinc-200">{value}</span>
    </span>
  );
}

function IssueCard({
  issue,
  label,
  scans,
  progress,
  onOpenReader,
  onPickScan,
  onEdit,
}: {
  issue: Issue;
  label: string;
  scans: Issue[];
  progress?: { currentPage: number; totalPages: number };
  onOpenReader: (identifier: string) => void;
  onPickScan?: () => void;
  onEdit: () => void;
}) {
  const pct =
    progress && progress.totalPages > 0
      ? Math.min(100, Math.round(((progress.currentPage + 1) / progress.totalPages) * 100))
      : 0;

  return (
    <div className="group relative flex flex-col overflow-hidden rounded-xl border border-zinc-800/90 bg-[#171a21] transition hover:-translate-y-0.5 hover:border-amber-500/50 hover:shadow-lg hover:shadow-black/40">
      <button
        onClick={() => onOpenReader(issue.identifier)}
        className="relative aspect-[3/4] w-full overflow-hidden bg-zinc-900 text-left"
      >
        <CoverImage
          src={coverUrl(issue.identifier)}
          alt={issue.title}
          className="h-full w-full object-cover transition duration-300 group-hover:scale-105"
          iconClassName="h-8 w-8 text-zinc-700"
        />

        {/* Top badges */}
        <div className="absolute inset-x-2 top-2 flex items-start justify-between gap-1">
          <span className="rounded bg-black/75 px-1.5 py-0.5 font-mono-code text-[10px] font-medium text-zinc-100 backdrop-blur-xs">
            {label}
          </span>
          {issue.access_restricted === 1 && (
            <span
              title="Borrow-only on Archive.org"
              className="rounded bg-zinc-950/85 p-1 text-amber-400"
            >
              <Lock className="h-3 w-3" />
            </span>
          )}
        </div>

        {/* Reading progress bar */}
        {pct > 0 && (
          <div className="absolute inset-x-0 bottom-0 h-1 bg-zinc-900/90">
            <div className="h-full bg-amber-500" style={{ width: `${pct}%` }} />
          </div>
        )}
      </button>

      <div className="flex flex-1 flex-col justify-between p-2.5">
        <div className="line-clamp-2 text-xs font-medium text-zinc-200" title={issue.title}>
          {issue.volume || issue.issue_number
            ? [
                issue.volume ? `Vol. ${issue.volume}` : null,
                issue.issue_number ? `No. ${issue.issue_number}` : null,
              ]
                .filter(Boolean)
                .join(' ')
            : issue.title}
        </div>

        <div className="mt-2 flex items-center justify-between gap-1 text-[10px] text-zinc-500">
          {scans.length > 1 && onPickScan ? (
            <button
              onClick={onPickScan}
              className="flex items-center gap-1 rounded bg-zinc-800 px-1.5 py-0.5 text-amber-300 hover:bg-zinc-700"
            >
              <Layers className="h-2.5 w-2.5" />
              {scans.length} scans
            </button>
          ) : (
            <span />
          )}
          <button
            onClick={onEdit}
            title="Edit date / issue number"
            className="rounded p-1.5 text-zinc-400 opacity-80 transition hover:bg-zinc-800 hover:text-zinc-200 sm:text-zinc-500 sm:opacity-0 sm:group-hover:opacity-100"
          >
            <Edit3 className="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>
  );
}
