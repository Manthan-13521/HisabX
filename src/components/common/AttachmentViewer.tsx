import { useEffect, useState } from "react";
import { Download, FileWarning, FileText, Loader2 } from "lucide-react";
import { ipc, parseIpcError, type AttachmentPreviewResponse } from "../../lib/ipc";
import { Modal } from "./Modal";

interface AttachmentViewerProps {
  attachmentId: string | null;
  onClose: () => void;
}

export function AttachmentViewer({ attachmentId, onClose }: AttachmentViewerProps) {
  const [data, setData] = useState<AttachmentPreviewResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!attachmentId) {
      setData(null);
      return;
    }
    setLoading(true);
    setError(null);
    ipc
      .getAttachmentPreview(attachmentId, false)
      .then(setData)
      .catch((e) => setError(parseIpcError(e)))
      .finally(() => setLoading(false));
  }, [attachmentId]);

  const handleDownload = () => {
    if (!data) return;
    const a = document.createElement("a");
    a.href = data.dataUrl;
    // A lossless PNG optimization uses a WebP container. Keep its download
    // extension consistent with the stored MIME type.
    const name = data.info.originalFilename;
    a.download = data.info.mimeType === "image/webp" && !name.toLowerCase().endsWith(".webp")
      ? `${name.replace(/\.[^.]+$/, "") || "attachment"}.webp`
      : name;
    a.click();
  };

  return (
    <Modal open={Boolean(attachmentId)} onClose={onClose} title="Receipt Attachment" maxWidthClass="max-w-2xl">
      {loading && (
        <div className="py-12 flex items-center justify-center gap-2 text-muted">
          <Loader2 className="w-5 h-5 animate-spin" /> Loading attachment...
        </div>
      )}
      {error && <div className="p-4 rounded-xl bg-rose-500/10 text-rose-400 text-sm">{error}</div>}
      {data && !loading && !data.info.fileExists && (
        <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/30 space-y-2 text-xs">
          <div className="flex items-start gap-2.5">
            <FileWarning className="w-5 h-5 text-amber-400 shrink-0 mt-0.5" />
            <div className="space-y-1">
              <div className="font-semibold text-sm text-foreground">
                Attachment file not available on this device
              </div>
              <p className="text-muted">
                This workspace contains preserved transaction and attachment metadata
                {data.info.originalFilename ? (
                  <>
                    {" "}
                    for <span className="font-medium text-foreground">{data.info.originalFilename}</span>
                  </>
                ) : null}
                , but the binary file is not stored locally (for example after restoring a
                database-only cloud backup).
              </p>
              <div className="text-[11px] text-muted pt-1 space-y-0.5 font-mono">
                <div>Size: {(data.info.sizeBytes / 1024).toFixed(1)} KB</div>
                <div className="break-all">SHA-256: {data.info.sha256}</div>
              </div>
            </div>
          </div>
        </div>
      )}
      {data && !loading && data.info.fileExists && (
        <div className="space-y-4">
          <div className="flex items-center justify-between text-xs text-muted">
            <span>
              {data.info.originalFilename} ({(data.info.sizeBytes / 1024).toFixed(1)} KB)
            </span>
            <button
              onClick={handleDownload}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-brand text-white hover:opacity-90"
            >
              <Download className="w-3.5 h-3.5" /> Save Copy
            </button>
          </div>
          {data.info.mimeType.startsWith("image/") ? (
            <img
              src={data.dataUrl}
              alt={data.info.originalFilename}
              className="max-h-[65vh] mx-auto rounded-xl border border-border object-contain"
            />
          ) : data.info.mimeType === "application/pdf" ? (
            <iframe
              src={data.dataUrl}
              title={data.info.originalFilename}
              className="w-full h-[65vh] rounded-xl border border-border bg-white"
            />
          ) : (
            <div className="p-8 text-center text-muted flex flex-col items-center gap-2">
              <FileText className="w-10 h-10" />
              <p>Preview unavailable for {data.info.mimeType}. Use Save Copy above.</p>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}
