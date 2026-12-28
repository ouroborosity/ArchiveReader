import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
  Flag,
  HelpCircle,
  Layers,
  Loader2,
  Lock,
  Play,
  Search,
  SlidersHorizontal,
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
import { Modal } from './Modal';
import { ReportCatalogModal } from './ReportCatalogModal';

interface SeriesPageProps {
  seriesId: string;
  nameHint?: string;
  reportedFromPack?: string | null;
  showGaps: boolean;
  onShowGapsChange: (show: boolean) => void;
  onBack: () => void;
  onOpenReader: (identifier: string, magazineName?: string) => void;
}

function isAbortError(err: unknown): boolean {
  return err instanceof DOMException && err.name === 'AbortError';
}

function matchesIssueQuery(issue: Issue, q: string): boolean {
  if (!q) return true;
  const hay = [
    issue.title,
    issue.identifier,
    issue.pub_year ? String(issue.pub_year) : '',
    issue.issue_number ? `#${issue.issue_number} ${issue.issue_number}` : '',
    issue.volume ? `vol ${issue.volume} ${issue.volume}` : '',
    issue.special_label ?? '',
  ]
    .join(' ')
    .toLowerCase();
  return hay.includes(q);
}

export function SeriesPage({
  seriesId,
  nameHint,
  reportedFromPack,
  showGaps,
  onShowGapsChange,
  onBack,
  onOpenReader,
}: SeriesPageProps) {
  const [series, setSeries] = useState<Series | null>(null);
  const [timeline, setTimeline] = useState<SeriesTimeline | null>(null);
  const [progressMap, setProgressMap] = useState<
    Record<string, { currentPage: number; totalPages: number }>
  >({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [mutating, setMutating] = useState(false);

  const [hideRestricted, setHideRestricted] = useState(false);
  const [loadingGuide, setLoadingGuide] = useState(false);
  const [unmatchedOpen, setUnmatchedOpen] = useState(false);
  const [issueFilter, setIssueFilter] = useState('');
  const [guideExpanded, setGuideExpanded] = useState(false);
  const [optionsOpen, setOptionsOpen] = useState(false);
  const [activeYear, setActiveYear] = useState<number | null>(null);

  // Wiki guide modal state
  const [wikiModalOpen, setWikiModalOpen] = useState(false);
  const [reportModalOpen, setReportModalOpen] = useState(false);
  const [alreadyReported, setAlreadyReported] = useState(false);
  const [wikiQuery, setWikiQuery] = useState('');
  const [wikiCandidates, setWikiCandidates] = useState<Array<{ title: string; snippet: string }>>([]);
  const [wikiSearching, setWikiSearching] = useState(false);
  const [wikiSearched, setWikiSearched] = useState(false);
  const [wikiError, setWikiError] = useState<string | null>(null);

  // Scan switcher popover state
  const [scanPicker, setScanPicker] = useState<{ label: string; scans: Issue[] } | null>(null);

  // Issue date/number editor modal state
  const [editingIssue, setEditingIssue] = useState<Issue | null>(null);
  const [editYear, setEditYear] = useState('');
  const [editMonth, setEditMonth] = useState('');
  const [editVolume, setEditVolume] = useState('');
  const [editIssueNum, setEditIssueNum] = useState('');
  const [editSpecial, setEditSpecial] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);

  const loadRequestIdRef = useRef(0);
  const loadAbortRef = useRef<AbortController | null>(null);
  const prevSeriesIdRef = useRef(seriesId);
  const coverageScrollRef = useRef<HTMLDivElement | null>(null);

  const seriesName = series?.name;
  const openIssue = useCallback(
    (identifier: string) => onOpenReader(identifier, seriesName),
    [onOpenReader, seriesName]
  );

  const loadDetail = useCallback(async () => {
    loadAbortRef.current?.abort();
    const controller = new AbortController();
    loadAbortRef.current = controller;
    const reqId = ++loadRequestIdRef.current;

    setLoading(true);
    setError(null);
    try {
      const res = await api.getSeriesDetail(seriesId, hideRestricted, nameHint, controller.signal);
      if (reqId !== loadRequestIdRef.current || controller.signal.aborted) return;
      setSeries(res.series);
      setTimeline(res.timeline);
      setProgressMap(res.progressMap);
      if (res.series.wiki_status === 'pending') {
        setLoadingGuide(true);
        api
          .getSeriesGuide(res.series.id, controller.signal)
          .then((g) => {
            if (reqId === loadRequestIdRef.current && !controller.signal.aborted) {
              setSeries(g.series);
            }
          })
          .catch(() => {})
          .finally(() => {
            if (reqId === loadRequestIdRef.current && !controller.signal.aborted) {
              setLoadingGuide(false);
            }
          });
      } else {
        setLoadingGuide(false);
      }
    } catch (err) {
      if (reqId !== loadRequestIdRef.current || controller.signal.aborted || isAbortError(err)) {
        return;
      }
      setError(err instanceof Error ? err.message : 'Failed to load magazine');
    } finally {
      if (reqId === loadRequestIdRef.current && !controller.signal.aborted) {
        setLoading(false);
      }
    }
  }, [seriesId, hideRestricted, nameHint]);

  // Clear stale series/timeline when navigating to a different series
  useEffect(() => {
    if (prevSeriesIdRef.current !== seriesId) {
      prevSeriesIdRef.current = seriesId;
      setSeries(null);
      setTimeline(null);
      setProgressMap({});
      setIssueFilter('');
      setGuideExpanded(false);
      setOptionsOpen(false);
      setActiveYear(null);
      setActionError(null);
      setScanPicker(null);
      setEditingIssue(null);
      setWikiModalOpen(false);
      setReportModalOpen(false);
      setAlreadyReported(false);
    }
  }, [seriesId]);

  useEffect(() => {
    const controller = new AbortController();
    void api
      .getCatalogReports(controller.signal)
      .then((res) => {
        if (!controller.signal.aborted) {
          setAlreadyReported(res.reportedSeriesIds.includes(seriesId));
        }
      })
      .catch(() => {});
    return () => controller.abort();
  }, [seriesId]);

  useEffect(() => {
    void loadDetail();
    return () => {
      loadRequestIdRef.current += 1;
      loadAbortRef.current?.abort();
    };
  }, [loadDetail]);

  // Lock body scroll & handle Escape when the mobile Options sheet is open.
  useEffect(() => {
    if (!optionsOpen) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setOptionsOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.body.style.overflow = prevOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [optionsOpen]);

  // Track which year section is in view so the sticky coverage map highlights it.
  useEffect(() => {
    if (!timeline || timeline.effectiveMode !== 'calendar' || timeline.coverage.length <= 1) {
      return;
    }
    if (typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(
      (entries) => {
        let bestYear: number | null = null;
        let bestTop = Infinity;
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const raw = entry.target.id.replace('year-', '');
          const y = Number(raw);
          if (!Number.isInteger(y)) continue;
          if (entry.boundingClientRect.top < bestTop) {
            bestTop = entry.boundingClientRect.top;
            bestYear = y;
          }
        }
        if (bestYear !== null) {
          setActiveYear(bestYear);
        }
      },
      { rootMargin: '-110px 0px -65% 0px', threshold: 0 }
    );
    for (const yr of timeline.years) {
      const el = document.getElementById(`year-${yr.year}`);
      if (el) observer.observe(el);
    }
    return () => observer.disconnect();
  }, [timeline, showGaps]);

  const handleSettingChange = async (patch: { cadence?: Cadence; timeline_mode?: TimelineMode }) => {
    if (!series || mutating) return;
    setMutating(true);
    setActionError(null);
    try {
      await api.updateSeriesSettings(series.id, patch);
      await loadDetail();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : 'Failed to update shelf layout.');
    } finally {
      setMutating(false);
    }
  };

  const handleWikiSearch = async () => {
    if (!series || !wikiQuery.trim() || wikiSearching) return;
    setWikiSearching(true);
    setWikiSearched(false);
    setWikiError(null);
    try {
      const res = await api.searchWiki(series.id, wikiQuery.trim());
      setWikiCandidates(res.candidates);
      setWikiSearched(true);
    } catch (err) {
      setWikiError(err instanceof Error ? err.message : 'Wikipedia search failed.');
    } finally {
      setWikiSearching(false);
    }
  };

  const handleAssignWiki = async (title: string) => {
    if (!series || mutating) return;
    setMutating(true);
    setWikiError(null);
    setActionError(null);
    try {
      await api.updateSeriesWiki(series.id, { action: 'assign', title });
      setWikiModalOpen(false);
      await loadDetail();
    } catch (err) {
      setWikiError(err instanceof Error ? err.message : 'Failed to link Wikipedia guide.');
    } finally {
      setMutating(false);
    }
  };

  const handleUnlinkWiki = async () => {
    if (!series || mutating) return;
    setMutating(true);
    setWikiError(null);
    setActionError(null);
    try {
      await api.updateSeriesWiki(series.id, { action: 'unlink' });
      setWikiModalOpen(false);
      await loadDetail();
    } catch (err) {
      setWikiError(err instanceof Error ? err.message : 'Failed to unlink Wikipedia guide.');
    } finally {
      setMutating(false);
    }
  };

  const openIssueEditor = useCallback((issue: Issue) => {
    setEditingIssue(issue);
    setEditYear(issue.pub_year ? String(issue.pub_year) : '');
    setEditMonth(issue.pub_month ? String(issue.pub_month) : '');
    setEditVolume(issue.volume ? String(issue.volume) : '');
    setEditIssueNum(issue.issue_number ? String(issue.issue_number) : '');
    setEditSpecial(issue.is_special === 1);
    setEditError(null);
  }, []);

  const saveIssueEditor = async () => {
    if (!editingIssue || mutating) return;
    setEditError(null);

    const parsedYear = editYear.trim() ? Number(editYear) : null;
    if (parsedYear !== null && (!Number.isInteger(parsedYear) || parsedYear < 1700 || parsedYear > 2100)) {
      setEditError('Year must be a whole number between 1700 and 2100.');
      return;
    }

    const parsedMonth = editMonth.trim() ? Number(editMonth) : null;
    if (parsedMonth !== null && (!Number.isInteger(parsedMonth) || parsedMonth < 1 || parsedMonth > 12)) {
      setEditError('Month must be between 1 and 12.');
      return;
    }

    const parsedVolume = editVolume.trim() ? Number(editVolume) : null;
    if (parsedVolume !== null && (!Number.isInteger(parsedVolume) || parsedVolume < 0)) {
      setEditError('Volume must be a non-negative integer.');
      return;
    }

    const parsedIssueNum = editIssueNum.trim() ? Number(editIssueNum) : null;
    if (parsedIssueNum !== null && (!Number.isInteger(parsedIssueNum) || parsedIssueNum < 0)) {
      setEditError('Issue number must be a non-negative integer.');
      return;
    }

    setMutating(true);
    setActionError(null);
    try {
      await api.updateIssueOverride(editingIssue.identifier, {
        pub_year: parsedYear,
        pub_month: parsedMonth,
        volume: parsedVolume,
        issue_number: parsedIssueNum,
        is_special: editSpecial,
      });
      setEditingIssue(null);
      await loadDetail();
    } catch (err) {
      setEditError(err instanceof Error ? err.message : 'Failed to save issue placement.');
    } finally {
      setMutating(false);
    }
  };

  const primaryCta = useMemo(() => {
    if (!timeline) return null;
    const allIssues: Issue[] = [];
    for (const yr of timeline.years) {
      if (yr.type !== 'year') continue;
      if (yr.dailyMonths) {
        for (const dm of yr.dailyMonths) {
          for (const d of dm.days) {
            if (d.status === 'available') allIssues.push(d.primary);
          }
        }
      } else {
        for (const slot of yr.slots) {
          if (slot.status === 'available') allIssues.push(slot.primary);
        }
      }
      for (const iss of yr.specials) allIssues.push(iss);
      for (const entry of yr.undatedInYear) allIssues.push(entry.primary);
    }
    for (const slot of timeline.sequentialSlots) {
      if (slot.type === 'available') allIssues.push(slot.primary);
    }
    for (const iss of timeline.unmatched) allIssues.push(iss);

    const resumable = allIssues.find((iss) => Boolean(progressMap[iss.identifier]));
    if (resumable) {
      const prog = progressMap[resumable.identifier];
      return {
        identifier: resumable.identifier,
        label: prog ? `Resume (p.${prog.currentPage + 1})` : 'Resume Reading',
      };
    }
    const first = allIssues.find((iss) => iss.access_restricted !== 1) ?? allIssues[0];
    if (first) {
      return {
        identifier: first.identifier,
        label: 'Start Reading',
      };
    }
    return null;
  }, [timeline, progressMap]);

  const normalizedFilter = issueFilter.trim().toLowerCase();

  const handleJumpToYear = (year: number) => {
    const el = document.getElementById(`year-${year}`);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
      return;
    }
    // Missing years are hidden when showGaps is false; enable gaps so the user can see/jump to it
    if (!showGaps) {
      onShowGapsChange(true);
      requestAnimationFrame(() => {
        document.getElementById(`year-${year}`)?.scrollIntoView({ behavior: 'smooth', block: 'start' });
      });
    }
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
          type="button"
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
    <main className="safe-pb-8 safe-px-4 sm:safe-px-6 mx-auto max-w-7xl space-y-3 py-3 sm:space-y-6 sm:py-6">
      {/* Top Breadcrumb (desktop; mobile back button lives in TopBar) */}
      <div className="hidden flex-wrap items-center justify-between gap-3 sm:flex">
        <button
          type="button"
          onClick={onBack}
          className="flex min-h-9 items-center gap-1.5 text-xs font-medium text-zinc-400 transition hover:text-amber-300"
        >
          <ArrowLeft className="h-4 w-4" />
          Back to Magazine Shelves
        </button>
      </div>

      {actionError && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-200"
        >
          <span className="flex items-center gap-2">
            <AlertCircle className="h-4 w-4 shrink-0 text-red-400" />
            {actionError}
          </span>
          <button
            type="button"
            onClick={() => setActionError(null)}
            aria-label="Dismiss error"
            className="rounded p-1 text-red-300 hover:bg-red-500/20"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {/* Wikipedia Magazine Guide Header */}
      <section className="rounded-2xl border border-zinc-800/90 bg-[#171a21] p-3.5 shadow-xl shadow-black/20 sm:p-6">
        <div className="flex flex-row gap-3.5 sm:gap-6">
          {/* Cover / Thumbnail */}
          <div className="shrink-0">
            {series.cover_identifier || series.wiki_thumbnail ? (
              <div className="h-28 w-20 overflow-hidden rounded-lg bg-zinc-900 shadow-lg ring-1 ring-zinc-700/60 sm:h-52 sm:w-38 sm:rounded-xl">
                <CoverImage
                  src={
                    series.cover_identifier
                      ? coverUrl(series.cover_identifier)
                      : series.wiki_thumbnail!
                  }
                  alt={series.name}
                  className="h-full w-full object-cover"
                  iconClassName="h-7 w-7 text-zinc-700 sm:h-10 sm:w-10"
                />
              </div>
            ) : (
              <div className="flex h-28 w-20 items-center justify-center rounded-lg bg-zinc-900 text-zinc-700 ring-1 ring-zinc-800 sm:h-52 sm:w-38 sm:rounded-xl">
                <BookOpen className="h-7 w-7 sm:h-10 sm:w-10" />
              </div>
            )}
          </div>

          <div className="min-w-0 flex-1 space-y-2 sm:space-y-4">
            <div className="flex flex-wrap items-start justify-between gap-2 sm:gap-3">
              <div className="min-w-0">
                <h1 className="font-serif-display text-2xl leading-tight tracking-wide text-zinc-50 sm:text-4xl">
                  {series.name}
                </h1>
                <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-zinc-400 sm:mt-1.5 sm:text-xs">
                  <span className="rounded-md bg-amber-500/15 px-1.5 py-0.5 font-mono-code font-medium text-amber-300 ring-1 ring-amber-500/30 sm:px-2">
                    {timeline.totalIssues} {timeline.totalIssues === 1 ? 'issue' : 'issues'}
                  </span>
                  {series.first_year && (
                    <span>
                      {series.first_year}–{series.last_year ?? series.first_year}
                    </span>
                  )}
                  {timeline.restrictedCount > 0 && (
                    <span className="hidden text-zinc-500 sm:inline">
                      • {timeline.restrictedCount} borrow-only
                    </span>
                  )}
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {primaryCta && (
                  <button
                    type="button"
                    onClick={() => openIssue(primaryCta.identifier)}
                    className="flex min-h-8 items-center gap-1.5 rounded-lg bg-amber-500 px-3 py-1 text-xs font-semibold text-zinc-950 transition hover:bg-amber-400 sm:min-h-9 sm:px-3.5 sm:py-1.5"
                  >
                    <Play className="h-3 w-3 fill-current sm:h-3.5 sm:w-3.5" />
                    {primaryCta.label}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setWikiQuery(series.name);
                    setWikiCandidates([]);
                    setWikiSearched(false);
                    setWikiError(null);
                    setWikiModalOpen(true);
                  }}
                  className="hidden min-h-9 items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 py-1.5 text-xs text-zinc-400 hover:border-zinc-700 hover:text-zinc-200 sm:flex"
                >
                  <Edit3 className="h-3.5 w-3.5" />
                  {series.wiki_status === 'matched' ? 'Change Guide' : 'Link Wikipedia Guide'}
                </button>
                <button
                  type="button"
                  onClick={() => setReportModalOpen(true)}
                  className={`hidden min-h-9 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs transition sm:flex ${
                    alreadyReported
                      ? 'border-amber-500/40 bg-amber-500/15 text-amber-300 hover:bg-amber-500/20'
                      : 'border-zinc-800 bg-zinc-900/80 text-zinc-400 hover:border-amber-500/40 hover:text-amber-300'
                  }`}
                >
                  <Flag className="h-3.5 w-3.5" />
                  {alreadyReported ? 'Catalog Reported' : 'Wrong Catalog?'}
                </button>
              </div>
            </div>

            {/* Wikipedia Summary or IA Description (clamped on mobile with toggle) */}
            {loadingGuide ? (
              <div className="flex items-center gap-2 text-xs text-zinc-400">
                <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-400" />
                Loading magazine guide...
              </div>
            ) : series.wiki_status === 'matched' && series.wiki_summary ? (
              <div className="space-y-2 sm:space-y-3">
                <p
                  className={`text-xs leading-relaxed text-zinc-300 sm:text-sm ${
                    guideExpanded ? '' : 'line-clamp-2 sm:line-clamp-none'
                  }`}
                >
                  {series.wiki_summary}
                </p>
                <div className={`${guideExpanded ? 'block' : 'hidden sm:block'} space-y-2.5 sm:space-y-3`}>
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
                    <div className="flex flex-wrap items-center gap-2 text-[11px] text-zinc-500">
                      <a
                        href={series.wiki_url}
                        target="_blank"
                        rel="noopener noreferrer"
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
                              rel="noopener noreferrer"
                              className="underline decoration-zinc-600 hover:text-zinc-300"
                            >
                              CC BY-SA 4.0
                            </a>
                            ) &amp; Wikidata (
                            <a
                              href="https://creativecommons.org/publicdomain/zero/1.0/"
                              target="_blank"
                              rel="noopener noreferrer"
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
              </div>
            ) : series.description ? (
              <p
                className={`text-xs leading-relaxed text-zinc-400 sm:text-sm ${
                  guideExpanded ? '' : 'line-clamp-2 sm:line-clamp-none'
                }`}
              >
                {series.description}
              </p>
            ) : (
              <p className="hidden text-xs italic text-zinc-500 sm:block">
                No Wikipedia magazine guide matched automatically. Click &ldquo;Link Wikipedia
                Guide&rdquo; to attach one manually.
              </p>
            )}

            {/* Mobile expand/collapse toggle for guide details & secondary actions */}
            <div className="sm:hidden">
              <button
                type="button"
                aria-expanded={guideExpanded}
                onClick={() => setGuideExpanded((v) => !v)}
                className="flex items-center gap-1 text-[11px] font-medium text-amber-400/90 hover:text-amber-300"
              >
                <span>{guideExpanded ? 'Less info' : 'More info'}</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${guideExpanded ? 'rotate-180' : ''}`}
                />
              </button>
              {guideExpanded && (
                <div className="mt-2.5 flex flex-wrap items-center gap-2 border-t border-zinc-800/70 pt-2.5">
                  <button
                    type="button"
                    onClick={() => {
                      setWikiQuery(series.name);
                      setWikiCandidates([]);
                      setWikiSearched(false);
                      setWikiError(null);
                      setWikiModalOpen(true);
                    }}
                    className="flex min-h-8 items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900/80 px-2.5 py-1 text-xs text-zinc-300 hover:border-zinc-700 hover:text-zinc-100"
                  >
                    <Edit3 className="h-3.5 w-3.5" />
                    {series.wiki_status === 'matched' ? 'Change Guide' : 'Link Guide'}
                  </button>
                  <button
                    type="button"
                    onClick={() => setReportModalOpen(true)}
                    className={`flex min-h-8 items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs transition ${
                      alreadyReported
                        ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                        : 'border-zinc-800 bg-zinc-900/80 text-zinc-300 hover:border-amber-500/40 hover:text-amber-300'
                    }`}
                  >
                    <Flag className="h-3.5 w-3.5" />
                    {alreadyReported ? 'Catalog Reported' : 'Wrong Catalog?'}
                  </button>
                </div>
              )}
            </div>
          </div>
        </div>
      </section>

      {/* Shelf Controls (compact single row on mobile; full inline bar on sm+) */}
      <section className="flex items-center justify-between gap-2 rounded-xl border border-zinc-800/80 bg-[#171a21]/70 px-3 py-2 sm:flex-wrap sm:gap-3 sm:px-4 sm:py-3">
        <div className="flex min-w-0 flex-1 items-center gap-2 text-xs sm:flex-wrap sm:gap-3">
          <div className="hidden items-center gap-1.5 sm:flex">
            <Calendar className="h-3.5 w-3.5 text-zinc-400" />
            <span className="text-zinc-400">Layout:</span>
            <select
              aria-label="Timeline layout mode"
              value={series.timeline_mode}
              disabled={mutating}
              onChange={(e) =>
                void handleSettingChange({ timeline_mode: e.target.value as TimelineMode })
              }
              className="rounded-md border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-200 outline-none disabled:opacity-50"
            >
              <option value="auto">Auto ({timeline.effectiveMode})</option>
              <option value="calendar">Calendar Grid</option>
              <option value="sequential">Issue Number</option>
            </select>
          </div>

          {timeline.effectiveMode === 'calendar' && (
            <div className="hidden items-center gap-1.5 sm:flex">
              <span className="text-zinc-400">Cadence:</span>
              <select
                aria-label="Publication cadence"
                value={series.cadence}
                disabled={mutating}
                onChange={(e) => void handleSettingChange({ cadence: e.target.value as Cadence })}
                className="rounded-md border border-zinc-700 bg-zinc-900 px-2 py-1 text-zinc-200 outline-none disabled:opacity-50"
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

          <div className="relative flex min-w-0 flex-1 items-center sm:flex-none">
            <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-zinc-500" />
            <input
              type="text"
              aria-label="Filter issues in this series"
              value={issueFilter}
              onChange={(e) => setIssueFilter(e.target.value)}
              placeholder="Filter issues..."
              className="min-h-9 w-full rounded-md border border-zinc-700 bg-zinc-900 py-1 pr-7 pl-8 text-xs text-zinc-200 placeholder-zinc-500 outline-none focus:border-amber-500 sm:min-h-0 sm:w-48"
            />
            {issueFilter && (
              <button
                type="button"
                aria-label="Clear issue filter"
                onClick={() => setIssueFilter('')}
                className="absolute right-1.5 rounded p-0.5 text-zinc-500 hover:text-zinc-200"
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>
        </div>

        {/* Mobile Options trigger */}
        <button
          type="button"
          aria-label="Shelf options"
          aria-expanded={optionsOpen}
          onClick={() => setOptionsOpen(true)}
          className="flex min-h-9 shrink-0 items-center gap-1.5 rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-zinc-300 transition hover:border-zinc-700 hover:text-amber-300 sm:hidden"
        >
          <SlidersHorizontal className="h-3.5 w-3.5 text-amber-400" />
          <span>Options</span>
        </button>

        {/* Desktop inline toggles */}
        <div className="hidden flex-wrap items-center gap-2 text-xs sm:flex">
          <button
            type="button"
            aria-pressed={showGaps}
            onClick={() => onShowGapsChange(!showGaps)}
            className={`flex min-h-9 items-center gap-1.5 rounded-lg border px-3 py-1.5 font-medium transition sm:min-h-0 ${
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
              type="button"
              aria-pressed={hideRestricted}
              onClick={() => setHideRestricted((v) => !v)}
              className={`flex min-h-9 items-center gap-1.5 rounded-lg border px-3 py-1.5 font-medium transition sm:min-h-0 ${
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

      {/* Mobile Options Bottom Sheet */}
      {optionsOpen && (
        <>
          <button
            type="button"
            tabIndex={-1}
            aria-label="Close options"
            onClick={() => setOptionsOpen(false)}
            className="fixed inset-0 z-40 bg-black/60 backdrop-blur-[1px] sm:hidden"
          />
          <div
            role="region"
            aria-label="Shelf options"
            className="fixed right-0 bottom-0 left-0 z-50 rounded-t-2xl border-t border-zinc-800 bg-[#14171d] px-4 pt-3 pb-6 shadow-2xl shadow-black/80 sm:hidden"
          >
            <div className="mx-auto mb-2.5 h-1 w-9 rounded-full bg-zinc-700" aria-hidden="true" />
            <div className="mb-3 flex items-center justify-between">
              <h2 className="text-xs font-semibold tracking-wider text-zinc-300 uppercase">
                Shelf Options
              </h2>
              <button
                type="button"
                aria-label="Close options"
                onClick={() => setOptionsOpen(false)}
                className="rounded-md p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-3 text-xs">
              <div className="space-y-1">
                <label htmlFor="mobile-layout-select" className="block text-[11px] font-medium text-zinc-400">
                  Layout
                </label>
                <select
                  id="mobile-layout-select"
                  aria-label="Timeline layout mode"
                  value={series.timeline_mode}
                  disabled={mutating}
                  onChange={(e) =>
                    void handleSettingChange({ timeline_mode: e.target.value as TimelineMode })
                  }
                  className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 disabled:opacity-50"
                >
                  <option value="auto">Auto ({timeline.effectiveMode})</option>
                  <option value="calendar">Calendar Grid</option>
                  <option value="sequential">Issue Number</option>
                </select>
              </div>
              {timeline.effectiveMode === 'calendar' && (
                <div className="space-y-1">
                  <label htmlFor="mobile-cadence-select" className="block text-[11px] font-medium text-zinc-400">
                    Cadence
                  </label>
                  <select
                    id="mobile-cadence-select"
                    aria-label="Publication cadence"
                    value={series.cadence}
                    disabled={mutating}
                    onChange={(e) => void handleSettingChange({ cadence: e.target.value as Cadence })}
                    className="min-h-10 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-1.5 text-sm text-zinc-200 outline-none focus:border-amber-500 disabled:opacity-50"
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
              <div className="flex flex-col gap-2 pt-1">
                <button
                  type="button"
                  aria-pressed={showGaps}
                  onClick={() => onShowGapsChange(!showGaps)}
                  className={`flex min-h-10 items-center justify-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition ${
                    showGaps
                      ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                      : 'border-zinc-800 bg-zinc-900 text-zinc-300'
                  }`}
                >
                  {showGaps ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
                  {showGaps ? 'Showing Missing Gaps' : 'Missing Gaps Hidden'}
                </button>
                {timeline.restrictedCount > 0 && (
                  <button
                    type="button"
                    aria-pressed={hideRestricted}
                    onClick={() => setHideRestricted((v) => !v)}
                    className={`flex min-h-10 items-center justify-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition ${
                      hideRestricted
                        ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                        : 'border-zinc-800 bg-zinc-900 text-zinc-300'
                    }`}
                  >
                    <Lock className="h-3.5 w-3.5" />
                    {hideRestricted ? 'Borrow-Only Hidden' : 'Hide Borrow-Only'}
                  </button>
                )}
              </div>
            </div>
          </div>
        </>
      )}

      {/* Sticky Chronological Coverage Map */}
      {timeline.coverage.length > 1 && (
        <div
          aria-label="Chronological timeline"
          className="sticky top-[52px] z-20 -mx-4 border-y border-zinc-800/80 bg-[#0f1115]/95 px-4 py-1.5 backdrop-blur-md sm:static sm:mx-0 sm:rounded-xl sm:border sm:bg-[#171a21]/80 sm:px-4 sm:py-3"
        >
          <div className="mb-2 hidden items-center justify-between text-xs text-zinc-400 sm:flex">
            <span className="font-medium">Chronological Coverage Map (click a year to jump)</span>
            <span className="text-[11px] text-zinc-500">
              Brighter = fuller year • Empty = missing year
            </span>
          </div>
          <div
            ref={coverageScrollRef}
            className="no-scrollbar-mobile flex items-end gap-1 overflow-x-auto pb-0.5 sm:pb-1"
          >
            {timeline.coverage.map((pt) => {
              const isActive = activeYear === pt.year;
              return (
                <button
                  key={pt.year}
                  type="button"
                  onClick={() => {
                    setActiveYear(pt.year);
                    handleJumpToYear(pt.year);
                  }}
                  title={`${pt.year}: ${pt.available}/${pt.expected} slots`}
                  aria-label={`Jump to year ${pt.year} (${pt.available} of ${pt.expected} available)`}
                  aria-current={isActive ? 'true' : undefined}
                  className="group flex min-w-[22px] flex-1 flex-col items-center gap-0.5 sm:gap-1"
                >
                  <div
                    className={`flex h-5 w-full items-end rounded-sm p-0.5 ring-1 transition sm:h-7 ${
                      isActive
                        ? 'bg-amber-500/15 ring-amber-400'
                        : 'bg-zinc-900/90 ring-zinc-800/80 group-hover:ring-amber-500/50'
                    }`}
                  >
                    <div
                      className={`w-full rounded-xs transition ${
                        pt.available === 0
                          ? 'bg-transparent'
                          : isActive
                          ? 'bg-amber-300'
                          : pt.ratio >= 0.8
                          ? 'bg-amber-400'
                          : pt.ratio >= 0.4
                          ? 'bg-amber-500/65'
                          : 'bg-amber-600/40'
                      }`}
                      style={{
                        height: pt.available === 0 ? '0%' : `${Math.max(18, Math.round(pt.ratio * 100))}%`,
                      }}
                    />
                  </div>
                  <span
                    className={`font-mono-code text-[9px] transition ${
                      isActive ? 'font-semibold text-amber-300' : 'text-zinc-500 group-hover:text-amber-300'
                    }`}
                  >
                    {String(pt.year).slice(2)}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* Chronological Calendar Shelf */}
      {timeline.effectiveMode === 'calendar' && (
        <section className="space-y-8">
          {timeline.years.map((yr) => {
            if (yr.type === 'missing_year') {
              if (!showGaps || normalizedFilter) return null;
              return (
                <div
                  key={`missing-${yr.year}`}
                  id={`year-${yr.year}`}
                  className="flex scroll-mt-28 items-center gap-3 rounded-xl border border-dashed border-zinc-800/90 bg-zinc-900/25 px-4 py-3 text-xs text-zinc-500 sm:scroll-mt-20"
                >
                  <span className="font-mono-code font-semibold text-zinc-400">{yr.year}</span>
                  <span className="h-px flex-1 bg-zinc-800/80" />
                  <span>No issues archived for {yr.year}</span>
                </div>
              );
            }

            const visibleSlots = (
              showGaps && !normalizedFilter
                ? yr.slots
                : yr.slots.filter((s) => s.status === 'available')
            ).filter((s) =>
              s.status === 'available' ? matchesIssueQuery(s.primary, normalizedFilter) : true
            );

            const filteredSpecials = yr.specials.filter((iss) =>
              matchesIssueQuery(iss, normalizedFilter)
            );
            const filteredUndated = yr.undatedInYear.filter((entry) =>
              matchesIssueQuery(entry.primary, normalizedFilter)
            );
            const hasMatchingDaily =
              yr.dailyMonths?.some((dm) =>
                dm.days.some(
                  (d) => d.status === 'available' && matchesIssueQuery(d.primary, normalizedFilter)
                )
              ) ?? false;

            if (
              normalizedFilter &&
              visibleSlots.length === 0 &&
              filteredSpecials.length === 0 &&
              filteredUndated.length === 0 &&
              !hasMatchingDaily
            ) {
              return null;
            }

            return (
              <div
                key={yr.year}
                id={`year-${yr.year}`}
                style={{ contentVisibility: 'auto', containIntrinsicSize: '0 400px' }}
                className="scroll-mt-28 space-y-4 sm:scroll-mt-20"
              >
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

                            const dimmed =
                              normalizedFilter && !matchesIssueQuery(d.primary, normalizedFilter);
                            const prog = progressMap[d.primary.identifier];
                            const hasProgress = Boolean(prog && prog.currentPage > 0);
                            const isRestricted = d.primary.access_restricted === 1;

                            return (
                              <button
                                key={`d-${dm.month}-${d.day}`}
                                type="button"
                                title={`${d.primary.title}${d.scans.length > 1 ? ` (${d.scans.length} scans)` : ''}${isRestricted ? ' — Borrow-only' : ''}${hasProgress ? ` — p.${prog!.currentPage + 1}` : ''}`}
                                aria-label={`${dm.label} ${d.day}, ${d.primary.title}${hasProgress ? `, page ${prog!.currentPage + 1}` : ''}`}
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
                                className={`relative flex h-9 items-center justify-center rounded font-mono-code text-[11px] font-semibold transition sm:h-7 ${
                                  isRestricted
                                    ? 'bg-zinc-700 text-zinc-200 hover:bg-zinc-600'
                                    : hasProgress
                                    ? 'bg-emerald-500/85 text-zinc-950 hover:bg-emerald-400'
                                    : 'bg-amber-500/85 text-zinc-950 hover:bg-amber-400'
                                } ${dimmed ? 'opacity-25' : ''}`}
                              >
                                {d.day}
                                {d.scans.length > 1 && (
                                  <span className="absolute -right-0.5 -top-0.5 h-1.5 w-1.5 rounded-full bg-white ring-1 ring-zinc-950" />
                                )}
                                {isRestricted && (
                                  <Lock className="absolute bottom-0.5 right-0.5 h-2 w-2 text-amber-300" />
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
                            <div className="mt-1 text-[10px] text-zinc-500">Combined issue</div>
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
                          onPickScan={
                            slot.scans.length > 1
                              ? () => setScanPicker({ label: slot.label, scans: slot.scans })
                              : undefined
                          }
                          onEdit={openIssueEditor}
                        />
                      );
                    })}
                  </div>
                )}

                {/* Specials or Undated-in-year */}
                {(filteredSpecials.length > 0 || filteredUndated.length > 0) && (
                  <div className="pt-2">
                    <div className="mb-2.5 flex items-center gap-1.5 text-xs font-medium text-zinc-400">
                      <Sparkles className="h-3.5 w-3.5 text-amber-400" />
                      Specials &amp; Month-Unspecified ({yr.year})
                    </div>
                    <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
                      {filteredSpecials.map((iss) => (
                        <IssueCard
                          key={iss.identifier}
                          issue={iss}
                          label={iss.special_label ?? String(yr.year)}
                          scans={[iss]}
                          progress={progressMap[iss.identifier]}
                          onOpenReader={openIssue}
                          onEdit={openIssueEditor}
                        />
                      ))}
                      {filteredUndated.map((entry) => (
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
                          onEdit={openIssueEditor}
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
        <section
          style={{ contentVisibility: 'auto', containIntrinsicSize: '0 600px' }}
          className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6"
        >
          {timeline.sequentialSlots.map((slot, idx) => {
            if (slot.type === 'missing_issue') {
              if (!showGaps || normalizedFilter) return null;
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
              if (!showGaps || normalizedFilter) return null;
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
            if (normalizedFilter && !matchesIssueQuery(slot.primary, normalizedFilter)) {
              return null;
            }
            return (
              <IssueCard
                key={slot.primary.identifier}
                issue={slot.primary}
                label={`Issue #${slot.issueNumber}`}
                scans={slot.scans}
                progress={progressMap[slot.primary.identifier]}
                onOpenReader={openIssue}
                onPickScan={
                  slot.scans.length > 1
                    ? () => setScanPicker({ label: `Issue #${slot.issueNumber}`, scans: slot.scans })
                    : undefined
                }
                onEdit={openIssueEditor}
              />
            );
          })}
        </section>
      )}

      {/* Undated / Unmatched Tray */}
      {timeline.unmatched.length > 0 && (
        <section className="rounded-xl border border-zinc-800 bg-[#171a21]/80">
          <button
            type="button"
            aria-expanded={unmatchedOpen}
            onClick={() => setUnmatchedOpen((v) => !v)}
            className="flex w-full items-center justify-between px-4 py-3 text-left text-sm font-medium text-zinc-300 hover:text-white"
          >
            <span className="flex flex-wrap items-center gap-2">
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
              {timeline.unmatched
                .filter((iss) => matchesIssueQuery(iss, normalizedFilter))
                .map((iss) => (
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
                        type="button"
                        onClick={() => openIssueEditor(iss)}
                        className="min-h-8 rounded bg-zinc-800 px-2 py-1 text-[11px] text-amber-300 hover:bg-amber-500 hover:text-zinc-950"
                      >
                        Tag Date
                      </button>
                      <button
                        type="button"
                        onClick={() => openIssue(iss.identifier)}
                        className="min-h-8 rounded border border-zinc-700 px-2 py-1 text-[11px] text-zinc-300 hover:text-white"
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
      <Modal
        open={scanPicker !== null}
        onClose={() => setScanPicker(null)}
        titleId="scan-picker-modal-title"
        maxWidthClass="max-w-md"
        panelClassName="bg-[#171a21]"
      >
        {scanPicker && (
          <div className="flex min-h-0 flex-1 flex-col p-5">
            <div className="flex shrink-0 items-center justify-between gap-3">
              <h3 id="scan-picker-modal-title" className="truncate text-base font-semibold text-zinc-100">
                Available Scans ({scanPicker.scans.length}) — {scanPicker.label}
              </h3>
              <button
                type="button"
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
                    type="button"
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
        )}
      </Modal>

      {/* Issue Date / Number Override Modal */}
      <Modal
        open={editingIssue !== null}
        onClose={() => setEditingIssue(null)}
        preventClose={mutating}
        titleId="edit-issue-modal-title"
        maxWidthClass="max-w-md"
        panelClassName="bg-[#171a21]"
      >
        {editingIssue && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void saveIssueEditor();
            }}
            className="min-h-0 flex-1 space-y-4 overflow-y-auto p-5"
          >
            <div className="flex items-center justify-between gap-3">
              <h3 id="edit-issue-modal-title" className="text-base font-semibold text-zinc-100">
                Edit Issue Placement
              </h3>
              <button
                type="button"
                disabled={mutating}
                onClick={() => setEditingIssue(null)}
                aria-label="Close"
                className="rounded p-1 text-zinc-400 hover:bg-zinc-800 disabled:opacity-50"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <p className="truncate text-xs text-zinc-400">{editingIssue.title}</p>

            <div className="grid grid-cols-2 gap-3 text-xs">
              <label className="space-y-1">
                <span className="text-zinc-400">Year (1700–2100)</span>
                <input
                  type="number"
                  min={1700}
                  max={2100}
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
                  min={0}
                  value={editVolume}
                  onChange={(e) => setEditVolume(e.target.value)}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
              <label className="space-y-1">
                <span className="text-zinc-400">Issue #</span>
                <input
                  type="number"
                  min={0}
                  value={editIssueNum}
                  onChange={(e) => setEditIssueNum(e.target.value)}
                  className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-zinc-100"
                />
              </label>
            </div>

            <label className="flex items-center gap-2 text-xs text-zinc-300">
              <input
                type="checkbox"
                checked={editSpecial}
                onChange={(e) => setEditSpecial(e.target.checked)}
                className="rounded border-zinc-700 bg-zinc-900 accent-amber-500"
              />
              Mark as Special / Annual Issue
            </label>

            {editError && (
              <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {editError}
              </div>
            )}

            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={mutating}
                onClick={() => setEditingIssue(null)}
                className="rounded-lg px-3 py-1.5 text-xs text-zinc-400 hover:bg-zinc-800 disabled:opacity-50"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={mutating}
                className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
              >
                {mutating && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                Save Placement
              </button>
            </div>
          </form>
        )}
      </Modal>

      {/* Wikipedia Guide Matcher Modal */}
      <Modal
        open={wikiModalOpen}
        onClose={() => setWikiModalOpen(false)}
        preventClose={mutating}
        titleId="wiki-guide-modal-title"
        maxWidthClass="max-w-lg"
        panelClassName="bg-[#171a21]"
      >
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-5">
          <div className="flex items-center justify-between gap-3">
            <h3 id="wiki-guide-modal-title" className="text-base font-semibold text-zinc-100">
              Wikipedia Magazine Guide
            </h3>
            <button
              type="button"
              disabled={mutating}
              onClick={() => setWikiModalOpen(false)}
              aria-label="Close"
              className="rounded p-1 text-zinc-400 hover:bg-zinc-800 disabled:opacity-50"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleWikiSearch();
            }}
            className="flex gap-2"
          >
            <input
              type="text"
              aria-label="Search Wikipedia articles"
              value={wikiQuery}
              onChange={(e) => setWikiQuery(e.target.value)}
              placeholder="Search Wikipedia articles..."
              className="flex-1 rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 text-sm text-zinc-100 outline-none focus:border-amber-500"
            />
            <button
              type="submit"
              disabled={wikiSearching || mutating}
              className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
            >
              {wikiSearching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Search className="h-3.5 w-3.5" />
              )}
              Search
            </button>
          </form>

          {wikiError && (
            <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
              {wikiError}
            </div>
          )}

          <div className="max-h-72 space-y-2 overflow-y-auto">
            {wikiSearched && !wikiSearching && wikiCandidates.length === 0 ? (
              <p className="rounded-xl border border-dashed border-zinc-800 px-4 py-6 text-center text-xs text-zinc-400">
                No Wikipedia results found for &ldquo;{wikiQuery.trim()}&rdquo;.
              </p>
            ) : (
              wikiCandidates.map((c) => (
                <button
                  key={c.title}
                  type="button"
                  disabled={mutating}
                  onClick={() => void handleAssignWiki(c.title)}
                  className="w-full rounded-xl border border-zinc-800 bg-zinc-900/60 p-3 text-left hover:border-amber-500/50 disabled:opacity-50"
                >
                  <div className="text-sm font-medium text-amber-300">{c.title}</div>
                  <div className="mt-1 line-clamp-2 text-xs text-zinc-400">{c.snippet}</div>
                </button>
              ))
            )}
          </div>

          {series.wiki_status === 'matched' && (
            <div className="flex justify-between border-t border-zinc-800 pt-3">
              <button
                type="button"
                disabled={mutating}
                onClick={() => void handleUnlinkWiki()}
                className="flex items-center gap-1.5 text-xs text-red-400 hover:text-red-300 disabled:opacity-50"
              >
                <Unlink className="h-3.5 w-3.5" />
                Unlink Guide
              </button>
            </div>
          )}
        </div>
      </Modal>

      <ReportCatalogModal
        open={reportModalOpen}
        onClose={() => setReportModalOpen(false)}
        series={series}
        reportedFromPack={reportedFromPack ?? null}
        onReported={() => setAlreadyReported(true)}
      />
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

const IssueCard = memo(function IssueCard({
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
  onEdit: (issue: Issue) => void;
}) {
  const pct =
    progress && progress.totalPages > 0
      ? Math.min(100, Math.round(((progress.currentPage + 1) / progress.totalPages) * 100))
      : 0;

  const displayTitle =
    issue.volume || issue.issue_number
      ? [
          issue.volume ? `Vol. ${issue.volume}` : null,
          issue.issue_number ? `No. ${issue.issue_number}` : null,
        ]
          .filter(Boolean)
          .join(' ')
      : issue.title;

  return (
    <div className="group relative flex flex-col overflow-hidden rounded-xl border border-zinc-800/90 bg-[#171a21] transition hover:-translate-y-0.5 hover:border-amber-500/50 hover:shadow-lg hover:shadow-black/40">
      <button
        type="button"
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
        <button
          type="button"
          onClick={() => onOpenReader(issue.identifier)}
          className="line-clamp-2 text-left text-xs font-medium text-zinc-200 hover:text-amber-300"
          title={issue.title}
        >
          {displayTitle}
        </button>

        <div className="mt-2 flex items-center justify-between gap-1 text-[10px] text-zinc-500">
          {scans.length > 1 && onPickScan ? (
            <button
              type="button"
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
            type="button"
            onClick={() => onEdit(issue)}
            title="Edit date / issue number"
            aria-label={`Edit placement for ${issue.title}`}
            className="rounded p-1.5 text-zinc-400 opacity-80 transition hover:bg-zinc-800 hover:text-zinc-200 focus-visible:opacity-100 sm:text-zinc-500 sm:opacity-0 sm:group-hover:opacity-100"
          >
            <Edit3 className="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>
  );
});
