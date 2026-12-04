import { Keyboard } from "lucide-react";
import { Modal } from "./Modal";
import { useShortcuts } from "../lib/shortcuts";

export function ShortcutHelpModal() {
  const { bindings, helpOpen, setHelpOpen } = useShortcuts();
  const categories = ["Data Entry", "Form Actions", "Navigation", "General"];

  return (
    <Modal open={helpOpen} onClose={() => setHelpOpen(false)} title="Keyboard Shortcuts Reference" maxWidthClass="max-w-2xl">
      <div className="space-y-4">
        <div className="p-3 rounded-xl bg-brand/10 border border-brand/20 text-xs text-foreground flex items-center gap-2">
          <Keyboard className="w-4 h-4 text-brand shrink-0" />
          <span>
            Press <kbd className="px-1.5 py-0.5 rounded bg-background border border-border font-mono">F1</kbd> anytime for help or customize shortcuts in <strong>Settings</strong>. No shortcut can ever approve or execute AI proposals.
          </span>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {categories.map((cat) => {
            const list = bindings.filter((b) => b.category === cat);
            if (list.length === 0) return null;
            return (
              <div key={cat} className="p-3.5 rounded-xl bg-background/60 border border-border space-y-2">
                <div className="text-xs font-semibold text-brand uppercase tracking-wider">{cat}</div>
                <div className="space-y-1.5">
                  {list.map((b) => (
                    <div key={b.actionId} className="flex items-center justify-between text-xs">
                      <span className="text-foreground">{b.label}</span>
                      <kbd className="px-2 py-0.5 rounded bg-surface border border-border font-mono text-[11px] font-semibold">
                        {b.keys}
                      </kbd>
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </Modal>
  );
}
