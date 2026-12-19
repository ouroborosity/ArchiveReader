import { useEffect, useState } from 'react';
import { CheckCircle2, Clock, ExternalLink, HardDrive, Info, Loader2, Settings, Trash2, X } from 'lucide-react';
import { api, type CacheStats } from '../api';

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
  onHistoryCleared?: () => void;
}

type SettingsTab = 'cache' | 'history' | 'about';

const PRESET_LIMITS_MB = [
  { value: 0, label: '0 MB' },
  { value: 100, label: '100 MB' },
  { value: 250, label: '250 MB' },
  { value: 500, label: '500 MB' },
  { value: 1024, label: '1 GB' },
];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function SettingsModal({ open, onClose, onHistoryCleared }: SettingsModalProps) {
  const [activeTab, setActiveTab] = useState<SettingsTab>('cache');
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [clearing, setClearing] = useState<string | null>(null);
  const [coversLimitMb, setCoversLimitMb] = useState(250);
  const [pagesLimitMb, setPagesLimitMb] = useState(250);
  const [stats, setStats] = useState<CacheStats | null>(null);
  const [appVersion, setAppVersion] = useState<string | null>(null);
  const [readingHistoryCount, setReadingHistoryCount] = useState(0);
  const [confirmWipeHistory, setConfirmWipeHistory] = useState(false);
  const [wipingHistory, setWipingHistory] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    setMessage(null);
    setConfirmWipeHistory(false);
    api
      .getSettings()
      .then((res) => {
        if (cancelled) return;
        setCoversLimitMb(res.cache.coversLimitMb);
        setPagesLimitMb(res.cache.pagesLimitMb);
        setStats(res.cacheStats);
        setAppVersion(res.appVersion ?? null);
        setReadingHistoryCount(res.readingHistoryCount ?? 0);
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Unable to load settings');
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
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.updateSettings({
        cache: { coversLimitMb, pagesLimitMb },
      });
      setCoversLimitMb(res.cache.coversLimitMb);
      setPagesLimitMb(res.cache.pagesLimitMb);
      setStats(res.cacheStats);
      setMessage('Settings saved and cache limits applied.');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save settings');
    } finally {
      setSaving(false);
    }
  };

  const handleClear = async (target: 'covers' | 'pages' | 'manifests' | 'all') => {
    setClearing(target);
    setError(null);
    setMessage(null);
    try {
      const res = await api.clearCache(target);
      if (target !== 'manifests' && typeof window !== 'undefined' && 'caches' in window) {
        void window.caches
          .keys()
          .then((keys) =>
            Promise.all(keys.filter((k) => k.startsWith('ar-media-')).map((k) => window.caches.delete(k)))
          )
          .catch(() => {});
      }
      setStats(res.cacheStats);
      setMessage(
        res.deletedFiles > 0
          ? `Cleared ${res.deletedFiles.toLocaleString()} cached file(s) (${formatBytes(res.freedBytes)} freed).`
          : 'Cache is already empty.'
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to clear cache');
    } finally {
      setClearing(null);
    }
  };

  const renderLimitControl = (
    label: string,
    description: string,
    limitMb: number,
    onChange: (val: number) => void,
    dirStats: { fileCount: number; totalBytes: number } | undefined,
    target: 'covers' | 'pages'
  ) => {
    const limitBytes = limitMb * 1024 * 1024;
    const usedBytes = dirStats?.totalBytes ?? 0;
    const pct = limitBytes > 0 ? Math.min(100, Math.round((usedBytes / limitBytes) * 100)) : 0;

    return (
      <div className="rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 space-y-3">
        <div className="flex items-start justify-between gap-3">
          <div>
            <div className="text-sm font-medium text-zinc-100">{label}</div>
            <div className="text-xs text-zinc-400">{description}</div>
          </div>
          <button
            type="button"
            onClick={() => void handleClear(target)}
            disabled={clearing !== null}
            className="flex shrink-0 items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-xs font-medium text-zinc-300 hover:bg-zinc-700 hover:text-white disabled:opacity-50"
          >
            {clearing === target ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Trash2 className="h-3.5 w-3.5" />
            )}
            Clear
          </button>
        </div>

        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-xs">
            <span className="font-mono-code text-zinc-300">
              {formatBytes(usedBytes)} ({(dirStats?.fileCount ?? 0).toLocaleString()} files)
            </span>
            <span className="font-mono-code text-zinc-500">
              {limitMb === 0 ? 'Disabled (streaming only)' : `Limit: ${limitMb} MB`}
            </span>
          </div>
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
            <div
              className="h-full rounded-full bg-amber-500 transition-all"
              style={{ width: `${pct}%` }}
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 pt-1">
          <div className="flex items-center gap-1.5">
            <input
              type="number"
              min={0}
              max={10240}
              step={50}
              value={limitMb}
              onChange={(e) => {
                const n = Number(e.target.value);
                onChange(Number.isFinite(n) ? Math.max(0, Math.min(10240, Math.round(n))) : 0);
              }}
              className="w-24 rounded-lg border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 font-mono-code text-xs text-zinc-100 outline-none focus:border-amber-500/60"
            />
            <span className="text-xs text-zinc-500">MB</span>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {PRESET_LIMITS_MB.map((p) => (
              <button
                key={p.value}
                type="button"
                onClick={() => onChange(p.value)}
                className={`rounded-md px-2 py-1 text-[11px] font-medium transition ${
                  limitMb === p.value
                    ? 'bg-amber-500/20 text-amber-300 ring-1 ring-amber-500/40'
                    : 'bg-zinc-800 text-zinc-400 hover:bg-zinc-700 hover:text-zinc-200'
                }`}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="max-h-[85vh] w-full max-w-lg overflow-y-auto rounded-2xl border border-zinc-800 bg-[#171a21] p-6 shadow-2xl"
      >
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
              <Settings className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold text-zinc-100">Settings</h2>
              <p className="text-xs text-zinc-400">Configure local storage and app preferences</p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Category Tabs */}
        <div className="mt-5 flex items-center gap-1.5 border-b border-zinc-800 pb-3">
          <button
            type="button"
            onClick={() => {
              setActiveTab('cache');
              setMessage(null);
              setError(null);
            }}
            className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
              activeTab === 'cache'
                ? 'bg-zinc-800 text-amber-300'
                : 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'
            }`}
          >
            <HardDrive className="h-3.5 w-3.5" />
            Storage &amp; Cache
          </button>
          <button
            type="button"
            onClick={() => {
              setActiveTab('history');
              setConfirmWipeHistory(false);
              setMessage(null);
              setError(null);
            }}
            className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
              activeTab === 'history'
                ? 'bg-zinc-800 text-amber-300'
                : 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'
            }`}
          >
            <Clock className="h-3.5 w-3.5" />
            Reading History
          </button>
          <button
            type="button"
            onClick={() => {
              setActiveTab('about');
              setMessage(null);
              setError(null);
            }}
            className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
              activeTab === 'about'
                ? 'bg-zinc-800 text-amber-300'
                : 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'
            }`}
          >
            <Info className="h-3.5 w-3.5" />
            About &amp; Legal
          </button>
        </div>

        {activeTab === 'cache' && (
          <div className="mt-4 space-y-4">
            {loading ? (
              <div className="flex items-center justify-center py-10 text-zinc-400">
                <Loader2 className="h-5 w-5 animate-spin text-amber-400" />
              </div>
            ) : (
              <>
                {renderLimitControl(
                  'Covers Cache',
                  'Thumbnails shown on home and series shelves (LRU eviction)',
                  coversLimitMb,
                  setCoversLimitMb,
                  stats?.covers,
                  'covers'
                )}

                {renderLimitControl(
                  'Pages Cache',
                  'Full-resolution pages cached while reading (0 MB = stream only)',
                  pagesLimitMb,
                  setPagesLimitMb,
                  stats?.pages,
                  'pages'
                )}

                <div className="flex items-center justify-between rounded-xl border border-zinc-800/80 bg-zinc-900/40 px-4 py-3 text-xs">
                  <div>
                    <div className="font-medium text-zinc-200">Manifests &amp; Total Disk Cache</div>
                    <div className="mt-0.5 font-mono-code text-zinc-400">
                      Manifests: {formatBytes(stats?.manifests.totalBytes ?? 0)} (
                      {(stats?.manifests.fileCount ?? 0).toLocaleString()} files) • Total:{' '}
                      {formatBytes(stats?.totalBytes ?? 0)}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleClear('all')}
                    disabled={clearing !== null}
                    className="flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-zinc-700 disabled:opacity-50"
                  >
                    {clearing === 'all' ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Trash2 className="h-3.5 w-3.5" />
                    )}
                    Clear All
                  </button>
                </div>

                {message && (
                  <div className="flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                    <CheckCircle2 className="h-4 w-4 shrink-0" />
                    <span>{message}</span>
                  </div>
                )}

                {error && (
                  <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                    {error}
                  </div>
                )}

                <div className="flex justify-end gap-2 pt-1">
                  <button
                    type="button"
                    onClick={onClose}
                    className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800"
                  >
                    Close
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleSave()}
                    disabled={saving}
                    className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                  >
                    {saving && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                    Save Settings
                  </button>
                </div>
              </>
            )}
          </div>
        )}

        {activeTab === 'history' && (
          <div className="mt-4 space-y-4">
            <div className="rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 space-y-3">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <div className="text-sm font-medium text-zinc-100">Reading History &amp; Progress</div>
                  <div className="text-xs text-zinc-400">
                    {readingHistoryCount === 0
                      ? 'No saved reading history.'
                      : `${readingHistoryCount.toLocaleString()} ${readingHistoryCount === 1 ? 'issue' : 'issues'} currently in Continue Reading history.`}
                  </div>
                </div>
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-zinc-800/80 pt-3">
                <p className="text-xs text-zinc-400">
                  Wiping reading history clears all saved page positions and bookmarks in{' '}
                  <code className="font-mono-code text-zinc-300">user.db</code>.
                </p>
                {!confirmWipeHistory ? (
                  <button
                    type="button"
                    onClick={() => setConfirmWipeHistory(true)}
                    disabled={readingHistoryCount === 0 || wipingHistory}
                    className="flex shrink-0 items-center gap-1.5 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-1.5 text-xs font-medium text-red-300 hover:bg-red-500/20 disabled:opacity-40"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    Wipe Reading History
                  </button>
                ) : (
                  <div className="flex shrink-0 items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setConfirmWipeHistory(false)}
                      disabled={wipingHistory}
                      className="rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1.5 text-xs text-zinc-300 hover:bg-zinc-700"
                    >
                      Cancel
                    </button>
                    <button
                      type="button"
                      disabled={wipingHistory}
                      onClick={() => {
                        setWipingHistory(true);
                        setError(null);
                        setMessage(null);
                        void api
                          .clearReadingHistory()
                          .then((res) => {
                            setReadingHistoryCount(0);
                            setConfirmWipeHistory(false);
                            setMessage(
                              `Wiped ${res.deletedCount.toLocaleString()} ${res.deletedCount === 1 ? 'entry' : 'entries'} from reading history.`
                            );
                            onHistoryCleared?.();
                          })
                          .catch((err) => {
                            setError(err instanceof Error ? err.message : 'Failed to wipe reading history');
                          })
                          .finally(() => {
                            setWipingHistory(false);
                          });
                      }}
                      className="flex items-center gap-1.5 rounded-lg bg-red-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-red-500 disabled:opacity-50"
                    >
                      {wipingHistory && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                      Confirm Wipe
                    </button>
                  </div>
                )}
              </div>
            </div>

            {message && (
              <div className="flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                <CheckCircle2 className="h-4 w-4 shrink-0" />
                <span>{message}</span>
              </div>
            )}

            {error && (
              <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {error}
              </div>
            )}

            <div className="flex justify-end pt-1">
              <button
                type="button"
                onClick={onClose}
                className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800"
              >
                Close
              </button>
            </div>
          </div>
        )}

        {activeTab === 'about' && (
          <div className="mt-4 space-y-4">
            <div className="flex items-center justify-between rounded-xl border border-zinc-800/80 bg-zinc-900/60 px-4 py-3 text-xs">
              <span className="font-medium text-zinc-200">ArchiveReader</span>
              <span className="rounded-md bg-amber-500/15 px-2 py-0.5 font-mono-code font-medium text-amber-300 ring-1 ring-amber-500/30">
                {appVersion ? `v${appVersion}` : 'Local build'}
              </span>
            </div>

            <div className="rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 space-y-2">
              <div className="text-sm font-medium text-zinc-100">
                Disclaimer &amp; Non-Affiliation
              </div>
              <p className="text-xs leading-relaxed text-zinc-400">
                ArchiveReader is an independent, unofficial client and is not affiliated with or
                endorsed by the Internet Archive or any magazine publisher. ArchiveReader hosts no
                magazine scans or copyrighted media; catalog snapshots contain only bibliographic
                metadata, and all covers and pages are streamed directly from Internet Archive to
                your device.
              </p>
              <p className="text-xs leading-relaxed text-zinc-400">
                Copyright status of items on Internet Archive varies by publication and jurisdiction.
                You are responsible for ensuring your use complies with applicable copyright laws and
                Internet Archive&apos;s Terms of Use.
              </p>
            </div>

            <div className="rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 space-y-2.5">
              <div className="text-sm font-medium text-zinc-100">Content &amp; Attribution</div>
              <ul className="space-y-1.5 text-xs text-zinc-400">
                <li>
                  <a
                    href="https://archive.org/"
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                  >
                    Internet Archive
                    <ExternalLink className="h-3 w-3" />
                  </a>{' '}
                  — Magazine scans &amp; metadata (
                  <code className="font-mono-code text-zinc-300">magazine_rack</code>)
                </li>
                <li>
                  <a
                    href="https://archive.org/about/terms.php"
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                  >
                    Internet Archive Terms &amp; Copyright Policy
                    <ExternalLink className="h-3 w-3" />
                  </a>
                </li>
                <li>
                  <a
                    href="https://creativecommons.org/licenses/by-sa/4.0/"
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                  >
                    Wikipedia (CC BY-SA 4.0)
                    <ExternalLink className="h-3 w-3" />
                  </a>{' '}
                  — Magazine guide summaries
                </li>
                <li>
                  <a
                    href="https://creativecommons.org/publicdomain/zero/1.0/"
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                  >
                    Wikidata (CC0)
                    <ExternalLink className="h-3 w-3" />
                  </a>{' '}
                  — Structured publication facts
                </li>
                <li>
                  <a
                    href="https://github.com/ouroborosity/ArchiveReader"
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-amber-400/90 hover:text-amber-300 hover:underline"
                  >
                    ArchiveReader on GitHub
                    <ExternalLink className="h-3 w-3" />
                  </a>{' '}
                  — Source code (MIT)
                </li>
              </ul>
            </div>

            <div className="flex justify-end pt-1">
              <button
                type="button"
                onClick={onClose}
                className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800"
              >
                Close
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
