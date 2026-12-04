import { useEffect, useRef, useState, type ReactNode } from "react";
import { X } from "lucide-react";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  maxWidthClass?: string;
  children: ReactNode;
}

export function Modal({ open, onClose, title, maxWidthClass = "max-w-lg", children }: ModalProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const dirtyRef = useRef(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  const attemptClose = () => {
    if (dirtyRef.current && !confirmDiscard) {
      setConfirmDiscard(true);
      return;
    }
    dirtyRef.current = false;
    setConfirmDiscard(false);
    onCloseRef.current();
  };
  const attemptCloseRef = useRef(attemptClose);
  attemptCloseRef.current = attemptClose;

  useEffect(() => {
    if (!open) {
      dirtyRef.current = false;
      setConfirmDiscard(false);
      return;
    }

    const focusTimer = window.setTimeout(() => {
      const el = boxRef.current;
      if (!el) return;
      if (el.contains(document.activeElement)) return;
      const target =
        el.querySelector<HTMLElement>("[data-autofocus='true']") ||
        el.querySelector<HTMLElement>(
          "input:not([type='hidden']):not([disabled]), select:not([disabled]), textarea:not([disabled])"
        );
      target?.focus();
    }, 20);

    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        attemptCloseRef.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(focusTimer);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-4"
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div
        ref={boxRef}
        onInput={() => {
          dirtyRef.current = true;
          setConfirmDiscard(false);
        }}
        onSubmit={() => {
          dirtyRef.current = false;
          setConfirmDiscard(false);
        }}
        className={`w-full ${maxWidthClass} bg-surface border border-border rounded-2xl shadow-2xl overflow-hidden max-h-[90vh] flex flex-col`}
      >
        <div className="flex items-center justify-between px-5 py-4 border-b border-border">
          <h2 className="text-lg font-semibold text-foreground">{title}</h2>
          <button
            type="button"
            onClick={attemptClose}
            aria-label="Close modal"
            title="Close (Esc)"
            className="p-1.5 rounded-lg text-muted hover:text-foreground hover:bg-surface-hover"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        {confirmDiscard && (
          <div className="px-5 py-2.5 bg-amber-500/15 border-b border-amber-500/30 flex items-center justify-between gap-2 text-xs">
            <span className="text-amber-300 font-medium">Unsaved changes — close without saving?</span>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setConfirmDiscard(false)}
                className="px-2.5 py-1 rounded-lg bg-surface border border-border text-foreground"
              >
                Keep Editing
              </button>
              <button
                type="button"
                onClick={() => {
                  dirtyRef.current = false;
                  setConfirmDiscard(false);
                  onClose();
                }}
                className="px-2.5 py-1 rounded-lg bg-rose-600 text-white font-medium"
              >
                Discard
              </button>
            </div>
          </div>
        )}
        <div className="p-5 overflow-y-auto custom-scrollbar">{children}</div>
      </div>
    </div>
  );
}
