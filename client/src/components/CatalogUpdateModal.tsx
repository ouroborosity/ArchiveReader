import { useEffect, useState } from 'react';
import { CheckCircle2, Database, Download, Loader2, RefreshCw, X } from 'lucide-react';
import { api, type CatalogStatus, type RemoteCatalogManifest } from '../api';

interface CatalogUpdateModalProps {
  open: boolean;
  onClose: () => void;
  status: CatalogStatus | null;
  onStatusChange: (status: CatalogStatus) => void;
  onCatalogUpdated: () => void;
}

export function CatalogUpdateModal({
  open,
  onClose,
  status,
  onStatusChange,
  onCatalogUpdated,
}: CatalogUpdateModalProps) {
  const [manifestUrl, setManifestUrl] = useState(status?.manifestUrl ?? '');
  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [remoteInfo, setRemoteInfo] = useState<{
    remote: RemoteCatalogManifest;
    updateAvailable: boolean;
  } | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (status?.manifestUrl) setManifestUrl(status.manifestUrl);
  }, [status?.manifestUrl]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const handleCheck = async () => {
    setChecking(true);
    setError(null);
    setMessage(null);
    try {
      await api.saveCatalogSettings(manifestUrl);
      const res = await api.checkCatalogUpdate(manifestUrl);
      setRemoteInfo({ remote: res.remote, updateAvailable: res.updateAvailable });
      if (!res.updateAvailable) {
        setMessage('Your catalog is already up to date.');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Unable to check catalog manifest');
    } finally {
      setChecking(false);
    }
  };

  const handleApplyUpdate = async () => {
    setUpdating(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.applyCatalogUpdate(manifestUrl);
      const next = await api.getCatalogStatus();
      onStatusChange(next);
      onCatalogUpdated();
      setRemoteInfo(null);
      setMessage(
        `Updated catalog to ${res.version.slice(0, 10)} (${res.issueCount.toLocaleString()} issues across ${res.seriesCount.toLocaleString()} magazines).`
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Catalog update failed');
    } finally {
      setUpdating(false);
    }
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
              <Database className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold text-zinc-100">Magazine Catalog</h2>
              <p className="text-xs text-zinc-400">
                Read-only catalog snapshot • reading progress &amp; bookmarks stay in{' '}
                <code className="font-mono-code text-zinc-300">user.db</code>
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-5 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4 space-y-2.5 text-sm">
          <div className="flex justify-between">
            <span className="text-zinc-400">Installed Catalog</span>
            <span className="font-mono-code text-zinc-100">
              {(status?.issueCount ?? 0).toLocaleString()} issues •{' '}
              {(status?.seriesCount ?? 0).toLocaleString()} magazines
            </span>
          </div>
          <div className="flex justify-between">
            <span className="text-zinc-400">Database Size</span>
            <span className="font-mono-code text-zinc-300">
              {status?.dbSizeBytes ? `${(status.dbSizeBytes / (1024 * 1024)).toFixed(1)} MB` : 'Not installed'}
            </span>
          </div>
          <div className="flex justify-between">
            <span className="text-zinc-400">Snapshot Version</span>
            <span className="font-mono-code text-zinc-300">
              {status?.version ? status.version.slice(0, 10) : status?.lastFullSyncDate ?? 'Local'}
            </span>
          </div>
        </div>

        <div className="mt-4 space-y-1.5">
          <label className="block text-xs font-medium text-zinc-400">
            Catalog Manifest URL (or local path)
          </label>
          <input
            type="text"
            value={manifestUrl}
            onChange={(e) => setManifestUrl(e.target.value)}
            placeholder="https://github.com/ouroborosity/ArchiveReader/releases/download/catalog-latest/catalog-manifest.json"
            className="w-full rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 font-mono-code text-xs text-zinc-100 outline-none focus:border-amber-500"
          />
        </div>

        {remoteInfo && remoteInfo.updateAvailable && (
          <div className="mt-4 rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 text-xs text-amber-200 space-y-1">
            <div className="font-semibold text-amber-300">
              New catalog snapshot available ({remoteInfo.remote.version.slice(0, 10)})
            </div>
            <div>
              {remoteInfo.remote.issueCount.toLocaleString()} issues •{' '}
              {remoteInfo.remote.seriesCount.toLocaleString()} magazines •{' '}
              {(remoteInfo.remote.compressedBytes / (1024 * 1024)).toFixed(1)} MB download
            </div>
          </div>
        )}

        {message && (
          <div className="mt-4 flex items-center gap-2 rounded-lg border border-emerald-500/25 bg-emerald-500/10 p-3 text-xs text-emerald-300">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>{message}</span>
          </div>
        )}

        {error && (
          <div className="mt-4 rounded-lg border border-red-500/20 bg-red-500/10 p-3 text-xs text-red-300">
            {error}
          </div>
        )}

        <div className="mt-5 flex flex-wrap items-center justify-end gap-2">
          <button
            onClick={onClose}
            className="rounded-lg px-4 py-2 text-sm font-medium text-zinc-300 hover:bg-zinc-800"
          >
            Close
          </button>
          <button
            onClick={handleCheck}
            disabled={checking || updating}
            className="flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3.5 py-2 text-xs font-medium text-zinc-200 hover:border-amber-500/40 hover:text-amber-300 disabled:opacity-50"
          >
            {checking ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />}
            Check for Update
          </button>
          {remoteInfo?.updateAvailable && (
            <button
              onClick={handleApplyUpdate}
              disabled={updating}
              className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
            >
              {updating ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Download className="h-3.5 w-3.5" />}
              {updating ? 'Updating Catalog...' : 'Download & Update'}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
