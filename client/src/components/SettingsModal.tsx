import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  Clock,
  Database,
  Download,
  Flag,
  HardDrive,
  Loader2,
  RefreshCw,
  Send,
  Settings,
  Trash2,
  X,
} from 'lucide-react';
import {
  api,
  type CacheStats,
  type CatalogPackEntry,
  type CatalogStatus,
} from '../api';
import { Modal } from './Modal';

export type SettingsTab = 'catalog' | 'cache' | 'history';

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
  onHistoryCleared?: () => void;
  initialTab?: SettingsTab;
  catalogStatus?: CatalogStatus | null;
  onStatusChange?: (status: CatalogStatus) => void;
  onCatalogUpdated?: () => void;
}

type BusyPackAction = {
  id: string;
  action: 'install' | 'update' | 'remove';
};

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

function clampLimitMb(raw: string): number {
  const n = Number(raw);
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(10240, Math.round(n)));
}

function isAbortError(err: unknown): boolean {
  return err instanceof DOMException && err.name === 'AbortError';
}

export function SettingsModal({
  open,
  onClose,
  onHistoryCleared,
  initialTab = 'cache',
  catalogStatus,
  onStatusChange,
  onCatalogUpdated,
}: SettingsModalProps) {
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  const prevOpenRef = useRef(false);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [clearing, setClearing] = useState<string | null>(null);

  const [savedCoversLimitMb, setSavedCoversLimitMb] = useState(250);
  const [savedPagesLimitMb, setSavedPagesLimitMb] = useState(250);
  const [coversLimitInput, setCoversLimitInput] = useState('250');
  const [pagesLimitInput, setPagesLimitInput] = useState('250');

  const [stats, setStats] = useState<CacheStats | null>(null);
  const [readingHistoryCount, setReadingHistoryCount] = useState(0);
  const [confirmWipeHistory, setConfirmWipeHistory] = useState(false);
  const [wipingHistory, setWipingHistory] = useState(false);
  const [checkingCatalog, setCheckingCatalog] = useState(false);
  const [updatingCatalog, setUpdatingCatalog] = useState(false);
  const [busyPackAction, setBusyPackAction] = useState<BusyPackAction | null>(null);
  const [confirmRemovePackId, setConfirmRemovePackId] = useState<string | null>(null);
  const [packsList, setPacksList] = useState<CatalogPackEntry[]>([]);
  const [loadingPacks, setLoadingPacks] = useState(false);
  const [remoteError, setRemoteError] = useState<string | null>(null);
  const [reportEndpointInput, setReportEndpointInput] = useState('');
  const [savedReportEndpoint, setSavedReportEndpoint] = useState('');
  const [pendingReportCount, setPendingReportCount] = useState(0);
  const [sentReportCount, setSentReportCount] = useState(0);
  const [savingEndpoint, setSavingEndpoint] = useState(false);
  const [flushingReports, setFlushingReports] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const coversLimitMb = clampLimitMb(coversLimitInput);
  const pagesLimitMb = clampLimitMb(pagesLimitInput);
  const hasUnsavedCacheChanges =
    coversLimitMb !== savedCoversLimitMb || pagesLimitMb !== savedPagesLimitMb;

  useEffect(() => {
    if (open && !prevOpenRef.current) {
      setActiveTab(initialTab);
    }
    prevOpenRef.current = open;
  }, [open, initialTab]);

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setMessage(null);
    setConfirmWipeHistory(false);
    setConfirmRemovePackId(null);
    api
      .getSettings(controller.signal)
      .then((res) => {
        if (controller.signal.aborted) return;
        setSavedCoversLimitMb(res.cache.coversLimitMb);
        setSavedPagesLimitMb(res.cache.pagesLimitMb);
        setCoversLimitInput(String(res.cache.coversLimitMb));
        setPagesLimitInput(String(res.cache.pagesLimitMb));
        setStats(res.cacheStats);
        setReadingHistoryCount(res.readingHistoryCount ?? 0);
      })
      .catch((err) => {
        if (!controller.signal.aborted && !isAbortError(err)) {
          setError(err instanceof Error ? err.message : 'Unable to load settings');
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [open]);

  const refreshPacks = useCallback(async (includeRemote = true, signal?: AbortSignal) => {
    setLoadingPacks(true);
    setRemoteError(null);
    try {
      const res = await api.getCatalogPacks(includeRemote, signal);
      if (signal?.aborted) return [];
      const nextPacks: CatalogPackEntry[] =
        res.packs && res.packs.length > 0
          ? res.packs
          : res.installed.map((p) => ({
              id: p.id,
              label: p.label,
              description: p.description,
              defaultInstalled: p.defaultInstalled,
              categories: p.categories,
              installed: true,
              installedVersion: p.version,
              remoteVersion: p.version ?? '',
              updateAvailable: false,
              issueCount: p.issueCount,
              seriesCount: p.seriesCount,
              uncompressedBytes: p.dbSizeBytes,
              compressedBytes: p.dbSizeBytes,
            }));
      setPacksList(nextPacks);
      if (res.remoteError) {
        setRemoteError(res.remoteError);
      }
      return nextPacks;
    } catch (err) {
      if (signal?.aborted || isAbortError(err)) return [];
      setRemoteError(err instanceof Error ? err.message : 'Unable to load catalog packs');
      return [];
    } finally {
      if (!signal?.aborted) setLoadingPacks(false);
    }
  }, []);

  const refreshReportsMeta = useCallback(async (signal?: AbortSignal) => {
    try {
      const res = await api.getCatalogReports(signal);
      if (signal?.aborted) return;
      setReportEndpointInput(res.endpoint);
      setSavedReportEndpoint(res.endpoint);
      setPendingReportCount(res.pendingCount);
      setSentReportCount(res.sentCount);
    } catch {
      // non-fatal
    }
  }, []);

  useEffect(() => {
    if (!open || activeTab !== 'catalog') return;
    const controller = new AbortController();
    void refreshPacks(true, controller.signal);
    void refreshReportsMeta(controller.signal);
    return () => controller.abort();
  }, [open, activeTab, refreshPacks, refreshReportsMeta]);

  const handleSaveReportEndpoint = async () => {
    setSavingEndpoint(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.updateCatalogSettings({ reportEndpoint: reportEndpointInput.trim() });
      setSavedReportEndpoint(res.reportEndpoint);
      setReportEndpointInput(res.reportEndpoint);
      if (res.reportEndpoint && pendingReportCount > 0) {
        const flushed = await api.flushCatalogReports();
        await refreshReportsMeta();
        setMessage(
          flushed.sent > 0
            ? `Saved report endpoint and sent ${flushed.sent} queued report(s).`
            : 'Saved report endpoint.'
        );
      } else {
        setMessage(
          res.reportEndpoint
            ? 'Saved sorting report endpoint.'
            : 'Cleared sorting report endpoint (reports will stay local).'
        );
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save report endpoint');
    } finally {
      setSavingEndpoint(false);
    }
  };

  const handleFlushReports = async () => {
    setFlushingReports(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.flushCatalogReports();
      await refreshReportsMeta();
      if (!res.endpointConfigured) {
        setError('Set a report endpoint URL first to send queued reports.');
      } else if (res.sent > 0) {
        setMessage(
          `Sent ${res.sent} report(s)${res.failed > 0 ? `, ${res.failed} failed` : ''}.`
        );
      } else if (res.failed > 0) {
        setError(`Failed to send ${res.failed} report(s). Check your endpoint URL or network.`);
      } else {
        setMessage('No pending reports to send.');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to send queued reports');
    } finally {
      setFlushingReports(false);
    }
  };

  const isBusy = updatingCatalog || busyPackAction !== null || wipingHistory;

  const handleCheckCatalog = async () => {
    setCheckingCatalog(true);
    setError(null);
    setMessage(null);
    try {
      const packs = await refreshPacks(true);
      const updates = packs.filter((p) => p.updateAvailable).length;
      const anyInstalled = packs.some((p) => p.installed);
      if (updates > 0) {
        setMessage(`${updates} installed pack update(s) available.`);
      } else if (anyInstalled) {
        setMessage('All installed catalog packs are up to date.');
      } else if (packs.length > 0) {
        setMessage('Catalog packs loaded. Install a pack below to get started.');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Unable to check catalog manifest');
    } finally {
      setCheckingCatalog(false);
    }
  };

  const handleInstallPack = async (packId: string, isUpdate: boolean) => {
    setBusyPackAction({ id: packId, action: isUpdate ? 'update' : 'install' });
    setConfirmRemovePackId(null);
    setError(null);
    setMessage(null);
    try {
      const res = await api.installCatalogPack(packId);
      const next = await api.getCatalogStatus();
      onStatusChange?.(next);
      onCatalogUpdated?.();
      await refreshPacks(true);
      setMessage(
        `${isUpdate ? 'Updated' : 'Installed'} ${packId} (${res.issueCount.toLocaleString()} issues across ${res.seriesCount.toLocaleString()} series).`
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : `Failed to install pack '${packId}'`);
    } finally {
      setBusyPackAction(null);
    }
  };

  const handleRemovePack = async (packId: string) => {
    setBusyPackAction({ id: packId, action: 'remove' });
    setConfirmRemovePackId(null);
    setError(null);
    setMessage(null);
    try {
      await api.removeCatalogPack(packId);
      const next = await api.getCatalogStatus();
      onStatusChange?.(next);
      onCatalogUpdated?.();
      await refreshPacks(true);
      setMessage(
        `Removed '${packId}'. Your reading progress and bookmarks remain saved in user.db.`
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : `Failed to remove pack '${packId}'`);
    } finally {
      setBusyPackAction(null);
    }
  };

  const handleApplyCatalogUpdate = async () => {
    setUpdatingCatalog(true);
    setConfirmRemovePackId(null);
    setError(null);
    setMessage(null);
    try {
      const res = await api.applyCatalogUpdate();
      const next = await api.getCatalogStatus();
      onStatusChange?.(next);
      onCatalogUpdated?.();
      await refreshPacks(true);
      setMessage(
        `Updated ${res.updatedPacks.length} pack(s) (${res.issueCount.toLocaleString()} total issues across ${res.seriesCount.toLocaleString()} series).`
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Catalog update failed');
    } finally {
      setUpdatingCatalog(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.updateSettings({
        cache: { coversLimitMb, pagesLimitMb },
      });
      setSavedCoversLimitMb(res.cache.coversLimitMb);
      setSavedPagesLimitMb(res.cache.pagesLimitMb);
      setCoversLimitInput(String(res.cache.coversLimitMb));
      setPagesLimitInput(String(res.cache.pagesLimitMb));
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
    id: string,
    label: string,
    description: string,
    rawValue: string,
    onChangeRaw: (val: string) => void,
    dirStats: { fileCount: number; totalBytes: number } | undefined,
    target: 'covers' | 'pages'
  ) => {
    const limitMb = clampLimitMb(rawValue);
    const limitBytes = limitMb * 1024 * 1024;
    const usedBytes = dirStats?.totalBytes ?? 0;
    const pct = limitBytes > 0 ? Math.min(100, Math.round((usedBytes / limitBytes) * 100)) : 0;

    return (
      <div className="space-y-3 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
        <div className="flex items-start justify-between gap-3">
          <div>
            <label htmlFor={id} className="text-sm font-medium text-zinc-100">
              {label}
            </label>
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
              id={id}
              type="number"
              aria-label={`${label} limit in MB`}
              min={0}
              max={10240}
              step={50}
              value={rawValue}
              onChange={(e) => onChangeRaw(e.target.value)}
              onBlur={() => onChangeRaw(String(clampLimitMb(rawValue)))}
              className="w-24 rounded-lg border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 font-mono-code text-xs text-zinc-100 outline-none focus:border-amber-500/60"
            />
            <span className="text-xs text-zinc-500">MB</span>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {PRESET_LIMITS_MB.map((p) => (
              <button
                key={p.value}
                type="button"
                onClick={() => onChangeRaw(String(p.value))}
                className={`rounded-md px-2 py-1 text-[11px] font-medium transition ${
                  limitMb === p.value && rawValue.trim() !== ''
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
    <Modal
      open={open}
      onClose={onClose}
      preventClose={isBusy}
      titleId="settings-modal-title"
      maxWidthClass="max-w-lg"
      panelClassName="bg-[#171a21] max-h-[85vh]"
    >
      <div className="shrink-0 p-6 pb-0">
        <div className="flex items-start justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
              <Settings className="h-5 w-5" />
            </div>
            <div>
              <h2 id="settings-modal-title" className="text-lg font-semibold text-zinc-100">
                Settings
              </h2>
              <p className="text-xs text-zinc-400">Configure local storage and app preferences</p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={isBusy}
            aria-label="Close settings"
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200 disabled:opacity-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Category Tabs */}
        <div
          role="tablist"
          aria-label="Settings sections"
          className="mt-5 flex flex-wrap items-center gap-1.5 border-b border-zinc-800 pb-3"
        >
          <button
            type="button"
            role="tab"
            id="settings-tab-catalog"
            aria-selected={activeTab === 'catalog'}
            aria-controls="settings-panel-catalog"
            onClick={() => {
              setActiveTab('catalog');
              setConfirmRemovePackId(null);
              setMessage(null);
              setError(null);
            }}
            className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
              activeTab === 'catalog'
                ? 'bg-zinc-800 text-amber-300'
                : 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'
            }`}
          >
            <Database className="h-3.5 w-3.5" />
            Catalog
          </button>
          <button
            type="button"
            role="tab"
            id="settings-tab-cache"
            aria-selected={activeTab === 'cache'}
            aria-controls="settings-panel-cache"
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
            role="tab"
            id="settings-tab-history"
            aria-selected={activeTab === 'history'}
            aria-controls="settings-panel-history"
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
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 pt-4 pb-6">

        {activeTab === 'catalog' && (
          <div
            role="tabpanel"
            id="settings-panel-catalog"
            aria-labelledby="settings-tab-catalog"
            className="space-y-4"
          >
            <div className="space-y-2 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 text-sm">
              <div className="flex justify-between gap-3">
                <span className="text-zinc-400">Installed Catalog</span>
                <span className="text-right font-mono-code text-zinc-100">
                  {catalogStatus?.installedPacks?.length ?? 0} pack(s) •{' '}
                  {(catalogStatus?.issueCount ?? 0).toLocaleString()} issues •{' '}
                  {(catalogStatus?.seriesCount ?? 0).toLocaleString()} series
                </span>
              </div>
              <div className="flex justify-between gap-3">
                <span className="text-zinc-400">Total Database Size</span>
                <span className="font-mono-code text-zinc-300">
                  {catalogStatus?.dbSizeBytes
                    ? formatBytes(catalogStatus.dbSizeBytes)
                    : 'Not installed'}
                </span>
              </div>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between gap-3">
                <div className="flex items-center gap-2">
                  <h3 className="text-xs font-semibold tracking-wider text-zinc-400 uppercase">
                    Catalog Packs
                  </h3>
                  {loadingPacks && <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-400" />}
                </div>
                <button
                  type="button"
                  onClick={() => void handleCheckCatalog()}
                  disabled={checkingCatalog || updatingCatalog || busyPackAction !== null}
                  className="flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-amber-500/40 hover:text-amber-300 disabled:opacity-50"
                >
                  {checkingCatalog ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="h-3.5 w-3.5" />
                  )}
                  Check for Updates
                </button>
              </div>

              {remoteError && (
                <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-200">
                  Could not reach remote manifest ({remoteError}). Showing locally installed packs.
                </div>
              )}

              {packsList.length === 0 && !loadingPacks ? (
                <div className="rounded-xl border border-dashed border-zinc-800 p-6 text-center text-xs text-zinc-400">
                  No catalog packs found. Click <strong>Check for Updates</strong> to load available
                  packs.
                </div>
              ) : (
                <div className="space-y-2">
                  {packsList.map((pack) => {
                    const isInstallingThis =
                      busyPackAction?.id === pack.id &&
                      (busyPackAction.action === 'install' || busyPackAction.action === 'update');
                    const isRemovingThis =
                      busyPackAction?.id === pack.id && busyPackAction.action === 'remove';
                    const isConfirmingRemove = confirmRemovePackId === pack.id;

                    return (
                      <div
                        key={pack.id}
                        className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-3"
                      >
                        <div className="min-w-0 flex-1 space-y-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-sm font-medium text-zinc-100">{pack.label}</span>
                            {pack.defaultInstalled && (
                              <span className="rounded-full bg-amber-500/15 px-2 py-0.5 text-[10px] font-medium text-amber-300 ring-1 ring-amber-500/30">
                                Recommended
                              </span>
                            )}
                            {pack.installed && !pack.updateAvailable && !pack.retired && (
                              <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300 ring-1 ring-emerald-500/30">
                                Installed
                              </span>
                            )}
                            {pack.retired && (
                              <span className="rounded-full bg-zinc-800 px-2 py-0.5 text-[10px] font-medium text-zinc-400 ring-1 ring-zinc-700">
                                Legacy pack — safe to remove
                              </span>
                            )}
                            {pack.updateAvailable && (
                              <span className="rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-medium text-amber-200 ring-1 ring-amber-500/40">
                                Update available
                              </span>
                            )}
                          </div>
                          <p className="text-xs text-zinc-400">{pack.description}</p>
                          <div className="font-mono-code text-[11px] text-zinc-500">
                            {pack.issueCount.toLocaleString()} issues •{' '}
                            {pack.seriesCount.toLocaleString()} series •{' '}
                            {formatBytes(pack.compressedBytes)}
                          </div>
                        </div>

                        <div className="flex shrink-0 items-center gap-2">
                          {(!pack.installed || pack.updateAvailable) && !isConfirmingRemove && (
                            <button
                              type="button"
                              onClick={() => void handleInstallPack(pack.id, pack.updateAvailable)}
                              disabled={busyPackAction !== null || updatingCatalog}
                              className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-3 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                            >
                              {isInstallingThis ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Download className="h-3.5 w-3.5" />
                              )}
                              {pack.updateAvailable ? 'Update' : 'Install'}
                            </button>
                          )}
                          {pack.installed && !isConfirmingRemove && (
                            <button
                              type="button"
                              onClick={() => setConfirmRemovePackId(pack.id)}
                              disabled={busyPackAction !== null || updatingCatalog}
                              className="flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-300 hover:border-red-500/40 hover:text-red-300 disabled:opacity-50"
                            >
                              {isRemovingThis ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Trash2 className="h-3.5 w-3.5" />
                              )}
                              Remove
                            </button>
                          )}
                          {isConfirmingRemove && (
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                onClick={() => setConfirmRemovePackId(null)}
                                className="rounded-lg border border-zinc-700 bg-zinc-800 px-2.5 py-1.5 text-xs text-zinc-300 hover:bg-zinc-700"
                              >
                                Cancel
                              </button>
                              <button
                                type="button"
                                onClick={() => void handleRemovePack(pack.id)}
                                disabled={busyPackAction !== null || updatingCatalog}
                                className="rounded-lg bg-red-600 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-red-500 disabled:opacity-50"
                              >
                                Confirm
                              </button>
                            </div>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="space-y-2.5 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Flag className="h-3.5 w-3.5 text-amber-400" />
                  <h3 className="text-xs font-semibold tracking-wider text-zinc-300 uppercase">
                    Catalog Sorting Reports
                  </h3>
                </div>
                <span className="font-mono-code text-[11px] text-zinc-400">
                  {sentReportCount} sent • {pendingReportCount} queued
                </span>
              </div>
              <p className="text-[11px] leading-relaxed text-zinc-400">
                Reports are always saved locally in{' '}
                <code className="font-mono-code text-zinc-300">data/sorting-reports.jsonl</code>.
                Add your Cloudflare Worker URL to auto-send them to GitHub Issues.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  type="url"
                  value={reportEndpointInput}
                  onChange={(e) => setReportEndpointInput(e.target.value)}
                  placeholder="https://archivereader-catalog-reports.ouroborosity.workers.dev/report"
                  aria-label="Sorting report endpoint URL"
                  className="min-w-0 flex-1 rounded-lg border border-zinc-800 bg-zinc-950/70 px-3 py-1.5 font-mono-code text-xs text-zinc-100 placeholder-zinc-600 focus:border-amber-500/50 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() => void handleSaveReportEndpoint()}
                  disabled={savingEndpoint || reportEndpointInput.trim() === savedReportEndpoint}
                  className="rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-amber-500/40 hover:text-amber-300 disabled:opacity-50"
                >
                  {savingEndpoint ? 'Saving...' : 'Save'}
                </button>
                {pendingReportCount > 0 && savedReportEndpoint && (
                  <button
                    type="button"
                    onClick={() => void handleFlushReports()}
                    disabled={flushingReports}
                    className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-3 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                  >
                    {flushingReports ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Send className="h-3.5 w-3.5" />
                    )}
                    Send Queued ({pendingReportCount})
                  </button>
                )}
              </div>
            </div>

            <p className="text-xs text-zinc-500">
              Each pack is a read-only SQLite file; reading progress &amp; bookmarks stay safely in{' '}
              <code className="font-mono-code text-zinc-400">user.db</code> even if you remove a
              pack.
            </p>

            {message && (
              <div className="flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                <CheckCircle2 className="h-4 w-4 shrink-0" />
                <span>{message}</span>
              </div>
            )}

            {error && (
              <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {error}
              </div>
            )}

            <div className="flex flex-wrap items-center justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={onClose}
                disabled={isBusy}
                className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
              >
                Close
              </button>
              {packsList.some((p) => p.updateAvailable) && (
                <button
                  type="button"
                  onClick={() => void handleApplyCatalogUpdate()}
                  disabled={updatingCatalog || busyPackAction !== null}
                  className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                >
                  {updatingCatalog ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  {updatingCatalog ? 'Updating Packs...' : 'Update All Installed'}
                </button>
              )}
            </div>
          </div>
        )}

        {activeTab === 'cache' && (
          <div
            role="tabpanel"
            id="settings-panel-cache"
            aria-labelledby="settings-tab-cache"
            className="space-y-4"
          >
            {loading ? (
              <div className="flex items-center justify-center py-10 text-zinc-400">
                <Loader2 className="h-5 w-5 animate-spin text-amber-400" />
              </div>
            ) : (
              <>
                {renderLimitControl(
                  'settings-covers-limit',
                  'Covers Cache',
                  'Thumbnails shown on home and series shelves (LRU eviction)',
                  coversLimitInput,
                  setCoversLimitInput,
                  stats?.covers,
                  'covers'
                )}

                {renderLimitControl(
                  'settings-pages-limit',
                  'Pages Cache',
                  'Full-resolution pages cached while reading (0 MB = stream only)',
                  pagesLimitInput,
                  setPagesLimitInput,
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
                  <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                    {error}
                  </div>
                )}

                <div className="flex items-center justify-between gap-2 pt-1">
                  <div className="text-[11px] text-amber-300">
                    {hasUnsavedCacheChanges ? 'Unsaved cache limit changes' : ''}
                  </div>
                  <div className="flex gap-2">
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
                </div>
              </>
            )}
          </div>
        )}

        {activeTab === 'history' && (
          <div
            role="tabpanel"
            id="settings-panel-history"
            aria-labelledby="settings-tab-history"
            className="space-y-4"
          >
            <div className="space-y-3 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <div className="text-sm font-medium text-zinc-100">
                    Reading History &amp; Progress
                  </div>
                  <div className="text-xs text-zinc-400">
                    {readingHistoryCount === 0
                      ? 'No saved reading history.'
                      : `${readingHistoryCount.toLocaleString()} ${readingHistoryCount === 1 ? 'issue' : 'issues'} currently in Continue Reading history.`}
                  </div>
                </div>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-800/80 pt-3">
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
                            setError(
                              err instanceof Error ? err.message : 'Failed to wipe reading history'
                            );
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
              <div role="alert" className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {error}
              </div>
            )}

            <div className="flex justify-end pt-1">
              <button
                type="button"
                onClick={onClose}
                disabled={wipingHistory}
                className="rounded-lg border border-zinc-800 bg-zinc-900 px-4 py-2 text-xs font-medium text-zinc-300 hover:bg-zinc-800 disabled:opacity-50"
              >
                Close
              </button>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
