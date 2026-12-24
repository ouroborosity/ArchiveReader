import { useEffect, useId } from 'react';
import { X } from 'lucide-react';
import { Modal } from '../Modal';

interface ShortcutHelpModalProps {
  open: boolean;
  onClose: () => void;
}

const SHORTCUTS: Array<{ keys: string; desc: string }> = [
  { keys: '← / →', desc: 'Previous / Next page (reversed in RTL)' },
  { keys: 'Space / Shift+Space', desc: 'Next / Previous page' },
  { keys: 'Home / End', desc: 'Jump to first / last page' },
  { keys: 'PageUp / PageDown', desc: 'Previous / Next page' },
  { keys: 'D', desc: 'Toggle Spread / Single view' },
  { keys: 'S', desc: 'Toggle Vertical Scroll view' },
  { keys: 'C', desc: 'Toggle Cover Solo offset' },
  { keys: 'R', desc: 'Toggle Right-to-Left (RTL) reading' },
  { keys: '+ / - / 0', desc: 'Zoom in / Zoom out / Reset zoom' },
  { keys: 'B', desc: 'Toggle bookmark on current page' },
  { keys: 'F', desc: 'Toggle fullscreen' },
  { keys: '?', desc: 'Toggle this shortcut guide' },
  { keys: 'Esc', desc: 'Close overlays or exit fullscreen' },
];

export function ShortcutHelpModal({ open, onClose }: ShortcutHelpModalProps) {
  const titleId = useId();

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === '?') {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  return (
    <Modal
      open={open}
      onClose={onClose}
      titleId={titleId}
      maxWidthClass="max-w-md"
      panelClassName="bg-[#171a21] p-5"
    >
      <div className="flex items-center justify-between border-b border-zinc-800 pb-3">
        <h2 id={titleId} className="text-base font-semibold text-zinc-100">
          Keyboard Shortcuts
        </h2>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close shortcuts guide"
          className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
        >
          <X className="h-4 w-4" />
        </button>
      </div>
      <div className="mt-3 space-y-2 overflow-y-auto pr-1">
        {SHORTCUTS.map((s) => (
          <div key={s.keys} className="flex items-center justify-between gap-3 text-xs">
            <span className="text-zinc-300">{s.desc}</span>
            <kbd className="shrink-0 rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 font-mono-code text-[11px] text-amber-300">
              {s.keys}
            </kbd>
          </div>
        ))}
      </div>
    </Modal>
  );
}
