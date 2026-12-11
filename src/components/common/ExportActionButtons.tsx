import { useState } from "react";
import { FileSpreadsheet, FileText } from "lucide-react";
import toast from "react-hot-toast";
import { parseIpcError, type ExportResult } from "../../lib/ipc";
import { runTrackedExport } from "../../lib/downloads";
import {
  releaseGlobalExport,
  tryAcquireGlobalExport,
  useGlobalExportActive,
} from "../../lib/exportLock";

interface ExportActionButtonsProps {
  onExport: (kind: "xlsx" | "pdf") => Promise<ExportResult>;
  xlsxLabel?: string;
  pdfLabel?: string;
  compact?: boolean;
  onError?: (msg: string) => void;
}

export function ExportActionButtons({
  onExport,
  xlsxLabel = "Export Excel",
  pdfLabel = "Export PDF",
  compact = false,
  onError,
}: ExportActionButtonsProps) {
  const [exporting, setExporting] = useState<"xlsx" | "pdf" | null>(null);
  const globalExporting = useGlobalExportActive();

  const handleClick = async (kind: "xlsx" | "pdf") => {
    if (exporting || globalExporting) return;
    if (!tryAcquireGlobalExport()) {
      toast.error("Another export is already in progress. Please wait.");
      return;
    }
    setExporting(kind);
    try {
      const label = kind === "xlsx" ? "Excel Report" : "PDF Report";
      const res = await runTrackedExport(label, () => onExport(kind), (r) => r);
      toast.success(`Exported ${res.filename}`);
    } catch (err) {
      const msg = parseIpcError(err);
      if (onError) onError(msg);
      toast.error(msg);
    } finally {
      setExporting(null);
      releaseGlobalExport();
    }
  };

  const cls = compact
    ? "inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-surface border border-border hover:bg-surface-hover text-xs disabled:opacity-50"
    : "flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-surface border border-border hover:bg-surface-hover text-sm disabled:opacity-50";

  return (
    <>
      <button
        type="button"
        disabled={exporting !== null || globalExporting}
        onClick={() => void handleClick("xlsx")}
        className={cls}
      >
        <FileSpreadsheet className="w-4 h-4 text-emerald-400" />
        {exporting === "xlsx" ? "Exporting..." : xlsxLabel}
      </button>
      <button
        type="button"
        disabled={exporting !== null || globalExporting}
        onClick={() => void handleClick("pdf")}
        className={cls}
      >
        <FileText className="w-4 h-4 text-rose-400" />
        {exporting === "pdf" ? "Exporting..." : pdfLabel}
      </button>
    </>
  );
}
