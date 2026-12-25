import { useEffect, useId, useState } from 'react';
import { CheckCircle2, ExternalLink, Flag, Loader2, X } from 'lucide-react';
import { api, type SortingReport } from '../api';
import { Modal } from './Modal';

export interface ReportableSeries {
  id: string;
  name: string;
  content_type?: string | null;
  categories?: string | null;
  tags?: string | null;
}

interface ReportCatalogModalProps {
  open: boolean;
  onClose: () => void;
  series: ReportableSeries | null;
  reportedFromPack?: string | null;
  onReported?: (report: SortingReport) => void;
}

export function ReportCatalogModal({
  open,
  onClose,
  series,
  reportedFromPack,
  onReported,
}: ReportCatalogModalProps) {
  const titleId = useId();
  const [note, setNote] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitted, setSubmitted] = useState<{
    report: SortingReport;
    endpointConfigured: boolean;
  } | null>(null);

  useEffect(() => {
    if (!open) return;
    setNote('');
    setError(null);
    setSubmitted(null);
  }, [open, series?.id]);

  if (!series) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await api.submitCatalogReport({
        seriesId: series.id,
        seriesName: series.name,
        reportedFromPack: reportedFromPack || null,
        currentContentType: series.content_type ?? null,
        currentCategories: series.categories ?? null,
        currentTags: series.tags ?? null,
        note: note.trim() || undefined,
      });
      setSubmitted(res);
      onReported?.(res.report);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to submit report.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      titleId={titleId}
      preventClose={submitting}
      maxWidthClass="max-w-md"
      panelClassName="bg-[#171a21]"
    >
      <div className="flex shrink-0 items-start justify-between gap-4 border-b border-zinc-800 p-5 pb-4">
        <div className="flex items-center gap-3">
          <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
            <Flag className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <h2 id={titleId} className="text-base font-semibold text-zinc-100">
              Report Catalog Issue
            </h2>
            <p className="truncate text-xs text-zinc-400">
              {series.name}
              {reportedFromPack && (
                <>
                  {' '}
                  in <span className="font-mono-code text-amber-300">{reportedFromPack}</span>
                </>
              )}
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          disabled={submitting}
          aria-label="Close report dialog"
          className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200 disabled:opacity-50"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <form onSubmit={(e) => void handleSubmit(e)} className="space-y-4 p-5 pt-4">
        {submitted ? (
          <div className="space-y-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4 text-xs text-emerald-200">
            <div className="flex items-start gap-2.5">
              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
              <div className="space-y-1">
                {submitted.report.status === 'sent' ? (
                  <>
                    <div className="font-medium text-emerald-100">Report sent. Thanks!</div>
                    {submitted.report.issueUrl && (
                      <a
                        href={submitted.report.issueUrl}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 text-amber-300 hover:underline"
                      >
                        View tracked GitHub issue
                        <ExternalLink className="h-3 w-3" />
                      </a>
                    )}
                  </>
                ) : submitted.endpointConfigured ? (
                  <>
                    <div className="font-medium text-emerald-100">
                      Saved locally — will retry sending when online.
                    </div>
                    {submitted.report.lastError && (
                      <div className="text-amber-200/90">Reason: {submitted.report.lastError}</div>
                    )}
                  </>
                ) : (
                  <div className="font-medium text-emerald-100">
                    Saved locally (<code className="font-mono-code">data/sorting-reports.jsonl</code>).
                  </div>
                )}
              </div>
            </div>
            <div className="flex justify-end pt-1">
              <button
                type="button"
                onClick={onClose}
                className="rounded-lg bg-zinc-800 px-4 py-1.5 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
              >
                Done
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="space-y-1.5">
              <label htmlFor="report-catalog-note" className="block text-xs font-medium text-zinc-300">
                Optional note
              </label>
              <input
                id="report-catalog-note"
                type="text"
                maxLength={500}
                value={note}
                onChange={(e) => setNote(e.target.value)}
                placeholder="e.g. Wrong catalog, not a magazine, or mixed titles"
                className="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 placeholder-zinc-500 focus:border-amber-500/60 focus:outline-none"
              />
            </div>

            {error && (
              <div
                role="alert"
                className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300"
              >
                {error}
              </div>
            )}

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={onClose}
                disabled={submitting}
                className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={submitting}
                className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
              >
                {submitting ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Flag className="h-3.5 w-3.5" />
                )}
                {submitting ? 'Sending...' : 'Send Report'}
              </button>
            </div>
          </>
        )}
      </form>
    </Modal>
  );
}
