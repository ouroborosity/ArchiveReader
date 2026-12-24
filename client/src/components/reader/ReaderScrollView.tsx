import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { AlertCircle } from 'lucide-react';
import type { ReaderManifest } from '../../api';

export interface ReaderScrollViewHandle {
  scrollToPage: (pageIdx: number) => void;
}

interface ReaderScrollViewProps {
  identifier: string;
  manifest: ReaderManifest;
  zoom: number;
  requestedWidth: number;
  initialPage: number;
  onActivePageChange: (pageIdx: number) => void;
  onToggleChrome: () => void;
}

export const ReaderScrollView = forwardRef<ReaderScrollViewHandle, ReaderScrollViewProps>(
  function ReaderScrollView(
    {
      identifier,
      manifest,
      zoom,
      requestedWidth,
      initialPage,
      onActivePageChange,
      onToggleChrome,
    },
    ref
  ) {
    const scrollElRef = useRef<HTMLDivElement | null>(null);
    const [failedMap, setFailedMap] = useState<Record<number, number>>({});
    const [retryMap, setRetryMap] = useState<Record<number, number>>({});
    const didInitialScrollRef = useRef(false);

    const virtualizer = useVirtualizer({
      count: manifest.pageCount,
      getScrollElement: () => scrollElRef.current,
      estimateSize: (idx) => {
        const p = manifest.pages[idx];
        const ratio = p && p.width > 0 && p.height > 0 ? p.height / p.width : 1.33;
        const baseW = Math.min(896, typeof window !== 'undefined' ? window.innerWidth - 32 : 800);
        return Math.round(baseW * zoom * ratio) + 40;
      },
      overscan: 3,
    });

    useEffect(() => {
      virtualizer.measure();
    }, [zoom, virtualizer]);

    useEffect(() => {
      if (didInitialScrollRef.current || manifest.pageCount <= 0) return;
      didInitialScrollRef.current = true;
      if (initialPage > 0) {
        virtualizer.scrollToIndex(Math.min(initialPage, manifest.pageCount - 1), {
          align: 'start',
        });
      }
    }, [initialPage, manifest.pageCount, virtualizer]);

    useImperativeHandle(ref, () => ({
      scrollToPage: (pageIdx: number) => {
        if (manifest.pageCount <= 0) return;
        virtualizer.scrollToIndex(Math.max(0, Math.min(pageIdx, manifest.pageCount - 1)), {
          align: 'start',
        });
      },
    }));

    // Track the topmost visible virtualized page as active reading progress.
    const virtualItems = virtualizer.getVirtualItems();
    const lastReportedRef = useRef(initialPage);
    useEffect(() => {
      const el = scrollElRef.current;
      if (!el || virtualItems.length === 0) return;
      const centerY = el.scrollTop + el.clientHeight * 0.35;
      let activeIdx = virtualItems[0]?.index ?? 0;
      for (const item of virtualItems) {
        if (item.start <= centerY && item.end >= centerY) {
          activeIdx = item.index;
          break;
        }
      }
      if (activeIdx !== lastReportedRef.current) {
        lastReportedRef.current = activeIdx;
        onActivePageChange(activeIdx);
      }
    }, [virtualItems, onActivePageChange]);

    return (
      <div
        ref={scrollElRef}
        className="flex-1 overflow-auto px-3 py-4 sm:px-4 sm:py-6"
        onClick={(e) => {
          if ((e.target as Element).closest?.('button, a')) return;
          onToggleChrome();
        }}
      >
        <div
          className="relative mx-auto"
          style={{
            height: `${virtualizer.getTotalSize()}px`,
            width: zoom > 1 ? `${Math.round(zoom * 100)}%` : '100%',
            maxWidth: zoom > 1 ? 'none' : '56rem',
          }}
        >
          {virtualItems.map((vItem) => {
            const p = manifest.pages[vItem.index];
            if (!p) return null;
            const retryNonce = retryMap[p.index] ?? 0;
            const hasFailed = failedMap[p.index] === retryNonce && failedMap[p.index] !== undefined;
            const src = `/api/reader/${encodeURIComponent(identifier)}/page/${p.index}?w=${requestedWidth}${
              retryNonce > 0 ? `&r=${retryNonce}` : ''
            }`;
            return (
              <div
                key={p.index}
                data-index={vItem.index}
                ref={virtualizer.measureElement}
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: '100%',
                  transform: `translateY(${vItem.start}px)`,
                }}
                className="pb-4 text-center"
              >
                {hasFailed ? (
                  <div
                    style={{
                      aspectRatio:
                        p.width > 0 && p.height > 0 ? `${p.width} / ${p.height}` : '3 / 4',
                    }}
                    className="mx-auto flex w-full max-w-4xl flex-col items-center justify-center gap-3 rounded border border-zinc-800 bg-zinc-900/90 px-6 text-xs text-zinc-400"
                  >
                    <AlertCircle className="h-6 w-6 text-amber-400" />
                    <span>Page {p.index + 1} failed to load</span>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setRetryMap((prev) => ({ ...prev, [p.index]: (prev[p.index] ?? 0) + 1 }));
                      }}
                      className="rounded-md bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
                    >
                      Retry
                    </button>
                  </div>
                ) : (
                  <img
                    src={src}
                    alt={p.label}
                    decoding="async"
                    onError={() => setFailedMap((prev) => ({ ...prev, [p.index]: retryNonce }))}
                    style={{
                      width: zoom < 1 ? `${Math.round(zoom * 100)}%` : '100%',
                      aspectRatio:
                        p.width > 0 && p.height > 0 ? `${p.width} / ${p.height}` : '3 / 4',
                    }}
                    className="mx-auto rounded bg-zinc-900 shadow-2xl"
                  />
                )}
                <div className="mt-1 font-mono-code text-[11px] text-zinc-500">
                  Page {p.index + 1}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    );
  }
);
