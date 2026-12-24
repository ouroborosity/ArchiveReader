import { useId } from 'react';
import { Bookmark, Trash2, X } from 'lucide-react';
import { Modal } from '../Modal';

interface ReaderBookmarksDrawerProps {
  open: boolean;
  onClose: () => void;
  bookmarks: number[];
  currentPage: number;
  pageCount: number;
  onJumpToPage: (pageIdx: number) => void;
  onRemoveBookmark: (pageIdx: number) => void;
}

export function ReaderBookmarksDrawer({
  open,
  onClose,
  bookmarks,
  currentPage,
  pageCount,
  onJumpToPage,
  onRemoveBookmark,
}: ReaderBookmarksDrawerProps) {
  const titleId = useId();

  return (
    <Modal
      open={open}
      onClose={onClose}
      titleId={titleId}
      maxWidthClass="max-w-sm"
      panelClassName="bg-[#171a21] p-5"
    >
      <div className="flex items-center justify-between border-b border-zinc-800 pb-3">
        <div className="flex items-center gap-2">
          <Bookmark className="h-4 w-4 text-amber-400" />
          <h2 id={titleId} className="text-base font-semibold text-zinc-100">
            Bookmarks ({bookmarks.length})
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close bookmarks"
          className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="mt-3 max-h-[60dvh] space-y-1.5 overflow-y-auto pr-1">
        {bookmarks.length === 0 ? (
          <p className="py-6 text-center text-xs text-zinc-400">
            No bookmarks yet. Tap the bookmark icon or press <kbd className="rounded bg-zinc-800 px-1.5 py-0.5 font-mono-code text-amber-300">B</kbd> to save a page.
          </p>
        ) : (
          bookmarks.map((pageIdx) => {
            const active = pageIdx === currentPage;
            return (
              <div
                key={pageIdx}
                className={`flex items-center justify-between rounded-lg border px-3 py-2 text-xs ${
                  active
                    ? 'border-amber-500/40 bg-amber-500/15 text-amber-200'
                    : 'border-zinc-800 bg-zinc-900/60 text-zinc-200'
                }`}
              >
                <button
                  type="button"
                  onClick={() => {
                    onJumpToPage(pageIdx);
                    onClose();
                  }}
                  className="flex-1 text-left font-mono-code hover:text-amber-300"
                >
                  Page {pageIdx + 1} of {pageCount}
                </button>
                <button
                  type="button"
                  onClick={() => onRemoveBookmark(pageIdx)}
                  aria-label={`Remove bookmark on page ${pageIdx + 1}`}
                  className="ml-2 rounded p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-red-300"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            );
          })
        )}
      </div>
    </Modal>
  );
}
