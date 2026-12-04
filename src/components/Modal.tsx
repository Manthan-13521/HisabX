import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { X } from "lucide-react";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  maxWidthClass?: string;
  children: ReactNode;
}

export function Modal({ open, onClose, title, maxWidthClass = "max-w-lg", children }: ModalProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const warnId = useId();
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
    const dlg = dialogRef.current;
    if (!dlg) return;

    if (open) {
      if (typeof dlg.showModal === "function" && !dlg.open) {
        dlg.showModal();
      }
      const focusTimer = window.setTimeout(() => {
        if (dlg.contains(document.activeElement) && document.activeElement !== dlg) return;
        const target =
          dlg.querySelector<HTMLElement>("[autofocus], [data-autofocus='true']") ||
          dlg.querySelector<HTMLElement>(
            "input:not([type='hidden']):not([disabled]), select:not([disabled]), textarea:not([disabled])"
          );
        target?.focus();
      }, 15);
      return () => window.clearTimeout(focusTimer);
    } else {
      dirtyRef.current = false;
      setConfirmDiscard(false);
      if (typeof dlg.close === "function" && dlg.open) {
        dlg.close();
      }
    }
  }, [open]);

  if (!open) return null;

  return (
    <dialog
      ref={dialogRef}
      open={typeof HTMLDialogElement === "undefined" ? true : undefined}
      aria-labelledby={titleId}
      closedby={confirmDiscard ? "none" : "closerequest"}
      onCancel={(e) => {
        e.preventDefault();
        attemptCloseRef.current();
      }}
      onInput={() => {
        dirtyRef.current = true;
        setConfirmDiscard(false);
      }}
      onSubmit={() => {
        dirtyRef.current = false;
        setConfirmDiscard(false);
      }}
      className={`m-auto w-[calc(100%-2rem)] ${maxWidthClass} bg-surface border border-border rounded-2xl shadow-2xl overflow-hidden max-h-[90vh] flex flex-col p-0 text-foreground backdrop:bg-black/60 backdrop:backdrop-blur-sm`}
    >
      <div className="flex items-center justify-between px-5 py-4 border-b border-border shrink-0">
        <h2 id={titleId} className="text-lg font-semibold text-foreground">
          {title}
        </h2>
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
        <div
          id={warnId}
          className="px-5 py-2.5 bg-amber-500/15 border-b border-amber-500/30 flex items-center justify-between gap-2 text-xs shrink-0"
        >
          <span className="text-amber-300 font-medium">Unsaved changes — close without saving?</span>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => {
                dirtyRef.current = false;
                setConfirmDiscard(false);
                onClose();
              }}
              aria-describedby={warnId}
              className="px-2.5 py-1 rounded-lg bg-rose-600 text-white font-medium"
            >
              Discard
            </button>
            <button
              type="button"
              onClick={() => setConfirmDiscard(false)}
              className="px-2.5 py-1 rounded-lg bg-surface border border-border text-foreground"
            >
              Keep Editing
            </button>
          </div>
        </div>
      )}
      <div className="p-5 overflow-y-auto custom-scrollbar flex-1">{children}</div>
    </dialog>
  );
}
