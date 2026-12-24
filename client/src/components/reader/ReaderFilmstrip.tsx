import { useEffect, useRef } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { ReaderManifest } from '../../api';

interface ReaderFilmstripProps {
  identifier: string;
  manifest: ReaderManifest;
  visiblePages: number[];
  currentPage: number;
  onSelectPage: (pageIdx: number) => void;
}

export function ReaderFilmstrip({
  identifier,
  manifest,
  visiblePages,
  currentPage,
  onSelectPage,
}: ReaderFilmstripProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: manifest.pageCount,
    getScrollElement: () => scrollRef.current,
    horizontal: true,
    estimateSize: () => 68,
    overscan: 6,
  });

  useEffect(() => {
    if (manifest.pageCount <= 0) return;
    virtualizer.scrollToIndex(Math.max(0, Math.min(currentPage, manifest.pageCount - 1)), {
      align: 'center',
    });
  }, [currentPage, manifest.pageCount, virtualizer]);

  return (
    <div
      ref={scrollRef}
      aria-label="Page thumbnails"
      className="safe-px-4 shrink-0 overflow-x-auto border-t border-zinc-800 bg-[#111318] py-2.5"
    >
      <div
        className="relative h-[104px]"
        style={{ width: `${virtualizer.getTotalSize()}px` }}
      >
        {virtualizer.getVirtualItems().map((vItem) => {
          const p = manifest.pages[vItem.index];
          if (!p) return null;
          const active = visiblePages.includes(p.index) || currentPage === p.index;
          return (
            <button
              key={p.index}
              type="button"
              onClick={() => onSelectPage(p.index)}
              aria-label={`Go to page ${p.index + 1}`}
              aria-current={active ? 'page' : undefined}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: `${vItem.size - 8}px`,
                transform: `translateX(${vItem.start}px)`,
              }}
              className={`rounded-md p-0.5 transition ${
                active ? 'ring-2 ring-amber-400' : 'opacity-65 hover:opacity-100'
              }`}
            >
              <img
                src={`/api/reader/${encodeURIComponent(identifier)}/page/${p.index}?w=180`}
                alt={`Thumb ${p.index + 1}`}
                loading="lazy"
                decoding="async"
                className="h-20 w-14 rounded-xs bg-zinc-900 object-cover"
              />
              <div className="mt-0.5 text-center font-mono-code text-[10px] text-zinc-400">
                {p.index + 1}
              </div>
            </button>
          );
        })}
      </div>
    </div>
  );
}
