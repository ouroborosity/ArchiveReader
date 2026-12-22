import { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Download,
  ExternalLink,
  Info,
  Loader2,
  RefreshCw,
  X,
} from 'lucide-react';
import { api, type AppUpdateInfo } from '../api';

interface AboutModalProps {
  open: boolean;
  onClose: () => void;
  appVersion: string | null;
  appUpdate?: AppUpdateInfo | null;
  onAppUpdateChange?: (info: AppUpdateInfo) => void;
}

export function AboutModal({
  open,
  onClose,
  appVersion,
  appUpdate,
  onAppUpdateChange,
}: AboutModalProps) {
  const [checkingAppUpdate, setCheckingAppUpdate] = useState(false);
  const [installingAppUpdate, setInstallingAppUpdate] = useState(false);
  const [restartingApp, setRestartingApp] = useState(false);
  const [appUpdateMessage, setAppUpdateMessage] = useState<string | null>(null);
  const [appUpdateError, setAppUpdateError] = useState<string | null>(null);
  const [localAppUpdate, setLocalAppUpdate] = useState<AppUpdateInfo | null>(appUpdate ?? null);

  useEffect(() => {
    setLocalAppUpdate(appUpdate ?? null);
  }, [appUpdate]);

  useEffect(() => {
    if (!open) return;
    setAppUpdateMessage(null);
    setAppUpdateError(null);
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

  const displayVersion = appVersion ?? localAppUpdate?.currentVersion ?? null;

  const handleCheckAppUpdate = async () => {
    setCheckingAppUpdate(true);
    setAppUpdateError(null);
    setAppUpdateMessage(null);
    try {
      const res = await api.checkAppUpdate(true);
      setLocalAppUpdate(res);
      onAppUpdateChange?.(res);
      if (!res.updateAvailable) {
        setAppUpdateMessage(`You're running the latest version (v${res.currentVersion}).`);
      }
    } catch (err) {
      setAppUpdateError(err instanceof Error ? err.message : 'Unable to check for app updates');
    } finally {
      setCheckingAppUpdate(false);
    }
  };

  const handleInstallAppUpdate = async () => {
    setInstallingAppUpdate(true);
    setAppUpdateError(null);
    setAppUpdateMessage(null);
    try {
      await api.installAppUpdate();
      setRestartingApp(true);
      setAppUpdateMessage('Update downloaded. Restarting ArchiveReader...');
    } catch (err) {
      setAppUpdateError(err instanceof Error ? err.message : 'Failed to install update');
      setInstallingAppUpdate(false);
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/70 p-4 pt-6 backdrop-blur-sm sm:pt-[8vh]"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="About and Legal"
        onClick={(e) => e.stopPropagation()}
        className="flex max-h-[85vh] w-full max-w-lg flex-col rounded-2xl border border-zinc-800 bg-[#171a21] shadow-2xl"
      >
        <div className="flex shrink-0 items-start justify-between gap-4 border-b border-zinc-800 p-6 pb-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
              <Info className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-lg font-semibold text-zinc-100">About &amp; Legal</h2>
              <p className="text-xs text-zinc-400">Version info, updates, and attribution</p>
            </div>
          </div>
          <button
            onClick={onClose}
            aria-label="Close about dialog"
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-6 pt-4">
          <div className="flex items-center justify-between rounded-xl border border-zinc-800/80 bg-zinc-900/60 px-4 py-3 text-xs">
            <span className="font-medium text-zinc-200">ArchiveReader</span>
            <span className="rounded-md bg-amber-500/15 px-2 py-0.5 font-mono-code font-medium text-amber-300 ring-1 ring-amber-500/30">
              {displayVersion ? `v${displayVersion}` : 'Local build'}
            </span>
          </div>

          <div className="space-y-3 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="text-sm font-medium text-zinc-100">App Updates</div>
                <div className="text-xs text-zinc-400">
                  {localAppUpdate?.updateAvailable
                    ? `Version v${localAppUpdate.latestVersion} is available (installed: v${localAppUpdate.currentVersion}).`
                    : localAppUpdate
                      ? `Up to date on v${localAppUpdate.currentVersion}.`
                      : 'Check GitHub Releases for a newer version.'}
                </div>
              </div>
              <button
                type="button"
                onClick={() => void handleCheckAppUpdate()}
                disabled={checkingAppUpdate || installingAppUpdate || restartingApp}
                className="flex shrink-0 items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1.5 text-xs font-medium text-zinc-200 hover:border-amber-500/40 hover:text-amber-300 disabled:opacity-50"
              >
                {checkingAppUpdate ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" />
                )}
                Check Now
              </button>
            </div>

            {localAppUpdate?.updateAvailable && (
              <div className="flex flex-wrap items-center gap-2 pt-0.5">
                {localAppUpdate.canSelfUpdate ? (
                  <>
                    <button
                      type="button"
                      onClick={() => void handleInstallAppUpdate()}
                      disabled={installingAppUpdate || restartingApp}
                      className="flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-50"
                    >
                      {installingAppUpdate || restartingApp ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Download className="h-3.5 w-3.5" />
                      )}
                      {restartingApp
                        ? 'Restarting...'
                        : installingAppUpdate
                          ? 'Downloading Update...'
                          : 'Install Update & Restart'}
                    </button>
                    <a
                      href={localAppUpdate.downloadUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800/80 px-3 py-2 text-xs font-medium text-zinc-200 hover:bg-zinc-700"
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      Download ZIP
                    </a>
                  </>
                ) : (
                  <a
                    href={localAppUpdate.downloadUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-3.5 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400"
                  >
                    <Download className="h-3.5 w-3.5" />
                    Download Update (v{localAppUpdate.latestVersion})
                  </a>
                )}
              </div>
            )}

            {appUpdateMessage && (
              <div className="flex items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-300">
                {restartingApp ? (
                  <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
                ) : (
                  <CheckCircle2 className="h-4 w-4 shrink-0" />
                )}
                <span>{appUpdateMessage}</span>
              </div>
            )}

            {appUpdateError && (
              <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {appUpdateError}
              </div>
            )}
          </div>

          <div className="space-y-2 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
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

          <div className="space-y-2.5 rounded-xl border border-zinc-800/80 bg-zinc-900/60 p-4">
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
      </div>
    </div>
  );
}
