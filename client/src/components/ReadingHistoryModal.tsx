import { useEffect, useState } from 'react';
import { Clock, Loader2, X } from 'lucide-react';
import { api, coverUrl, type RecentReadingItem } from '../api';

interface ReadingHistoryModalProps {
  open: boolean;
  onClose: () => void;
  onOpenReader: (identifier: string, magazineName?: string) => void;
  onHistoryChanged: () => void;
}

export function ReadingHistoryModal({
  open,
  onClose,
  onOpenReader,
  onHistoryChanged,
}: ReadingHistoryModalProps) {
  const [items, setItems] = useState<RecentReadingItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    api
      .getRecentReading({ all: true })
      .then((res) => {
        if (!cancelled) setItems(res.recent);
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Unable to load reading history');
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      document.body.style.overflow = prevOverflow;
    };
  }, [open, onClose]);

  if (!open) return null;

  const handleRemove = async (identifier: string) => {
    setRemovingId(identifier);
    setError(null);
    try {
      await api.removeReadingHistoryItem(identifier);
      setItems((prev) => prev.filter((item) => item.identifier !== identifier));
      onHistoryChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to remove item from reading history.');
    } finally {
      setRemovingId(null);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Reading History"
        onClick={(e) => e.stopPropagation()}
        className="flex max-h-[85vh] w-full max-w-2xl flex-col rounded-2xl border border-zinc-800 bg-[#171a21] p-6 shadow-2xl"
      >
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
              <Clock className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold text-zinc-100">Reading History</h2>
              <p className="text-xs text-zinc-400">
                {loading
                  ? 'Loading...'
                  : `${items.length.toLocaleString()} ${items.length === 1 ? 'issue' : 'issues'} in history`}
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
            aria-label="Close reading history"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 flex-1 overflow-y-auto pr-1">
          {loading ? (
            <div className="flex items-center justify-center py-12 text-zinc-400">
              <Loader2 className="h-5 w-5 animate-spin text-amber-400" />
            </div>
          ) : error ? (
            <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-300">
              {error}
            </div>
          ) : items.length === 0 ? (
            <div className="py-12 text-center text-sm text-zinc-400">
              Your reading history is empty.
            </div>
          ) : (
            <div className="space-y-2">
              {items.map((item) => {
                const pct =
                  item.total_pages > 0
                    ? Math.min(100, Math.round(((item.current_page + 1) / item.total_pages) * 100))
                    : 0;
                return (
                  <div
                    key={item.identifier}
                    className="group relative flex items-center gap-3 rounded-xl border border-zinc-800/80 bg-zinc-900/50 p-2.5 transition hover:border-amber-500/40 hover:bg-[#1c2029]"
                  >
                    <button
                      type="button"
                      onClick={() => {
                        onClose();
                        onOpenReader(item.identifier, item.series_name || item.title);
                      }}
                      className="flex min-w-0 flex-1 items-center gap-3.5 text-left"
                    >
                      <img
                        src={coverUrl(item.identifier)}
                        alt={item.title}
                        className="h-16 w-12 shrink-0 rounded-md bg-zinc-900 object-cover ring-1 ring-zinc-800"
                        loading="lazy"
                        decoding="async"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-xs font-medium text-amber-400">
                          {item.series_name}
                        </div>
                        <div className="mt-0.5 truncate text-sm font-medium text-zinc-100 group-hover:text-white">
                          {item.title}
                        </div>
                        <div className="mt-2 flex items-center gap-2">
                          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-zinc-800">
                            <div
                              className="h-full rounded-full bg-amber-500"
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                          <span className="font-mono-code text-[11px] text-zinc-400">
                            {item.total_pages > 0
                              ? `p.${item.current_page + 1} / ${item.total_pages}`
                              : `p.${item.current_page + 1}`}
                          </span>
                        </div>
                      </div>
                    </button>

                    <button
                      type="button"
                      onClick={() => void handleRemove(item.identifier)}
                      disabled={removingId === item.identifier}
                      title="Remove from history"
                      aria-label="Remove from history"
                      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-zinc-500 transition hover:bg-zinc-800 hover:text-zinc-200 disabled:opacity-50"
                    >
                      {removingId === item.identifier ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <X className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
