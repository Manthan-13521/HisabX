import { useCloudPhase } from "./useCloudPhase";
import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronRight,
  Cloud,
  CloudDownload,
  CloudUpload,
  HardDrive,
  KeyRound,
  Loader2,
  RefreshCw,
  ShieldCheck,
  Unplug,
} from "lucide-react";
import toast from "react-hot-toast";
import { CloudRecoveryModal } from "./CloudRecoveryModal";
import { MaintenanceStatusBanner } from "../layout/MaintenanceStatusBanner";
import { formatDateTimeDDMMYYYY, ipc, parseIpcError, type CloudProviderStatusView } from "../../lib/ipc";
import { useAuth } from "../../lib/auth";

function formatStorageSize(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 MB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatCloudTs(iso?: string | null): string {
  if (!iso) return "Never";
  return formatDateTimeDDMMYYYY(iso);
}

function StatusBadge({ view }: { view: CloudProviderStatusView }) {
  if (!view.enabled || !view.connected) {
    return (
      <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-surface-hover text-muted">
        Not Connected
      </span>
    );
  }
  if (view.status === "AUTH_EXPIRED") {
    return (
      <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-rose-500/15 text-rose-700 dark:text-rose-400">
        Auth Expired
      </span>
    );
  }
  if (view.status === "ERROR") {
    return (
      <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-amber-500/15 text-amber-800 dark:text-amber-400">
        Retry Pending
      </span>
    );
  }
  if (view.status === "UPLOADING" || view.status === "ROTATING" || view.status === "VERIFYING") {
    return (
      <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-brand/15 text-brand">
        {view.status}
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-medium bg-emerald-500/15 text-emerald-700 dark:text-emerald-400">
      <CheckCircle2 className="w-3 h-3" /> Connected
    </span>
  );
}

export function CloudBackupSection() {
  const qc = useQueryClient();
  const { refreshStatus } = useAuth();

  const [showGoogleSetup, setShowGoogleSetup] = useState(false);
  const [googleClientId, setGoogleClientId] = useState("");
  const [googleClientSecret, setGoogleClientSecret] = useState("");

  const [showR2Setup, setShowR2Setup] = useState(false);
  const [r2AccountId, setR2AccountId] = useState("");
  const [r2BucketName, setR2BucketName] = useState("");
  const [r2AccessKeyId, setR2AccessKeyId] = useState("");
  const [r2SecretKey, setR2SecretKey] = useState("");

  const [recoveryPassword, setRecoveryPassword] = useState("");
  const [recoveryModalOpen, setRecoveryModalOpen] = useState(false);
  const [refreshingStorage, setRefreshingStorage] = useState(false);

  const { data: overview, isLoading: loadingCloud, error: cloudError } = useQuery({
    queryKey: ["cloud-overview"],
    queryFn: () => ipc.getCloudOverview(),
  });

  const { data: storageUsage, isFetching: storageFetching } = useQuery({
    queryKey: ["cloud-storage-usage"],
    queryFn: () => ipc.getCloudStorageUsage(false),
  });

  useEffect(() => {
    if (!overview) return;
    if (overview.googleClientId && !googleClientId) {
      setGoogleClientId(overview.googleClientId);
    }
    if (overview.r2AccountId && !r2AccountId) {
      setR2AccountId(overview.r2AccountId);
    }
    if (overview.r2BucketName && !r2BucketName) {
      setR2BucketName(overview.r2BucketName);
    }
  }, [overview, googleClientId, r2AccountId, r2BucketName]);

  const invalidateCloud = () => {
    void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
    void qc.invalidateQueries({ queryKey: ["cloud-storage-usage"] });
    void qc.invalidateQueries({ queryKey: ["backups-list"] });
  };

  const handleRefreshStorage = async () => {
    if (refreshingStorage) return;
    setRefreshingStorage(true);
    try {
      const fresh = await ipc.getCloudStorageUsage(true);
      qc.setQueryData(["cloud-storage-usage"], fresh);
      void qc.invalidateQueries({ queryKey: ["cloud-overview"] });
      toast.success("Storage usage refreshed");
    } catch (e) {
      toast.error(parseIpcError(e));
    } finally {
      setRefreshingStorage(false);
    }
  };

  const connectGoogleMut = useMutation({
    mutationFn: () =>
      ipc.connectGoogleDrive(
        googleClientId.trim(),
        googleClientSecret.trim() || undefined,
        overview?.googleEndpointOverride || undefined,
      ),
    onSuccess: () => {
      toast.success("Google Drive connected cleanly");
      setShowGoogleSetup(false);
      setGoogleClientSecret("");
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const disconnectGoogleMut = useMutation({
    mutationFn: () => ipc.disconnectGoogleDrive(),
    onSuccess: () => {
      toast.success("Google Drive disconnected");
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const saveR2Mut = useMutation({
    mutationFn: () =>
      ipc.saveAndTestR2({
        accountId: r2AccountId.trim(),
        bucketName: r2BucketName.trim(),
        accessKeyId: r2AccessKeyId.trim(),
        secretAccessKey: r2SecretKey.trim(),
        endpointOverride: overview?.r2EndpointOverride || undefined,
        enabled: true,
      }),
    onSuccess: () => {
      toast.success("Cloudflare R2 verified & connected");
      setShowR2Setup(false);
      setR2SecretKey("");
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const disconnectR2Mut = useMutation({
    mutationFn: () => ipc.disconnectR2(),
    onSuccess: () => {
      toast.success("Cloudflare R2 disconnected");
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const setRecoveryPwMut = useMutation({
    mutationFn: () => ipc.setCloudRecoveryPassword(recoveryPassword),
    onSuccess: () => {
      toast.success("Portable Cloud Recovery Password saved in OS credential vault");
      setRecoveryPassword("");
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const updateScheduleMut = useMutation({
    mutationFn: (vars: { autoCloudEnabled?: boolean; includeAttachments?: boolean }) =>
      ipc.updateCloudSettings(vars),
    onSuccess: (_data, vars) => {
      if (typeof vars.includeAttachments === "boolean") {
        toast.success(
          vars.includeAttachments
            ? "Cloud backups will include attachments from the next backup"
            : "Cloud backups switched to database-only from the next backup",
        );
      } else {
        toast.success("Backup settings updated");
      }
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const backupNowMut = useMutation({
    mutationFn: () => ipc.runCloudBackupNow(),
    onSuccess: (res) => {
      const outcomes = [res.googleResult, res.r2Result].filter(Boolean);
      const okCount = outcomes.filter((o) => o?.success).length;
      const failCount = outcomes.length - okCount;
      if (failCount === 0 && okCount > 0) {
        toast.success(`Encrypted backup uploaded and checked on ${okCount} provider(s)`);
      } else if (okCount > 0 && failCount > 0) {
        toast.error(`Uploaded to ${okCount} provider(s); ${failCount} failed and queued to retry`);
      } else if (failCount > 0) {
        toast.error("Cloud upload failed and queued for retry — existing backups preserved");
      } else {
        toast.success("Cloud backups are already up to date");
      }
      invalidateCloud();
    },
    onError: (e) => toast.error(parseIpcError(e)),
  });

  const backupPhase = useCloudPhase("backup");
  const backingUp = backupNowMut.isPending || Boolean(backupPhase);
  const gd = overview?.googleDrive;
  const r2 = overview?.cloudflareR2;
  const anyConnected = Boolean(gd?.connected || r2?.connected);

  return (
    <div className="p-6 rounded-2xl bg-surface border border-border space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <div className="w-9 h-9 rounded-xl bg-brand/10 text-brand flex items-center justify-center shrink-0">
            <Cloud className="w-4 h-4" />
          </div>
          <div>
            <h2 className="font-semibold text-base text-foreground leading-snug">
              Cloud Backup &amp; Recovery
            </h2>
            <p className="text-xs text-muted">
              Encrypted off-site copies — keeps 2 on Google Drive &amp; 2 on Cloudflare R2.
            </p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={backingUp || !anyConnected}
            onClick={() => backupNowMut.mutate()}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl bg-brand text-white text-xs font-semibold hover:opacity-95 transition disabled:opacity-50"
          >
            {backingUp ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <CloudUpload className="w-3.5 h-3.5" />
            )}
            {backingUp ? backupPhase || "Preparing backup…" : "Back Up Now"}
          </button>
          <button
            type="button"
            disabled={backingUp}
            onClick={() => setRecoveryModalOpen(true)}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover text-xs font-semibold transition"
          >
            <CloudDownload className="w-3.5 h-3.5 text-brand" /> Restore from Cloud
          </button>
        </div>
      </div>

      {/* Prominent warning banner for outdated, auth-expired, missing recovery password, or failed backups */}
      {overview?.outdatedWarning && (
        <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs text-amber-800 dark:text-amber-300 flex items-start gap-2">
          <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-amber-600 dark:text-amber-400" />
          <span>{overview.outdatedWarning}</span>
        </div>
      )}

      {/* Dual Provider Status Cards */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
        {/* Google Drive Card */}
        <div className="p-4 rounded-2xl bg-background border border-border space-y-3 min-w-0">
          <div className="flex items-start justify-between gap-2">
            <div>
              <div className="font-semibold text-sm text-foreground">Google Drive</div>
              <div className="text-xs text-muted">
                {gd?.connected
                  ? `Connected${gd.accountLabel ? ` • ${gd.accountLabel}` : ""}`
                  : "Scope: drive.file (dedicated Hisab folder only)"}
              </div>
            </div>
            {gd && <StatusBadge view={gd} />}
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div className="p-2.5 rounded-xl bg-surface border border-border">
              <div className="text-[11px] text-muted">Last known backups</div>
              <div className="text-lg font-bold text-foreground">
                {loadingCloud ? "Loading…" : cloudError || !gd?.connected || gd.lastError ? "Unknown" : `${gd.activeBackupCount} / ${gd.retentionLimit}`}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-surface border border-border">
              <div className="text-[11px] text-muted">Storage used</div>
              <div className="text-lg font-bold text-foreground">
                {cloudError || !gd?.connected || gd.lastError ? "Unknown" : formatStorageSize(gd.totalBytesUsed)}
              </div>
              {gd?.quotaTotalBytes ? (
                <div className="text-[10px] text-muted">
                  Drive used: {formatStorageSize(gd.quotaUsedBytes ?? 0)} /{" "}
                  {formatStorageSize(gd.quotaTotalBytes)}
                </div>
              ) : null}
            </div>
          </div>

          {gd?.connected && (
            <div className="text-[11px] text-muted space-y-0.5">
              <div>Last synced: {formatCloudTs(gd.lastSuccessAt)}</div>
              <div>
                Next scheduled: {formatCloudTs(gd.nextScheduledAt)} • Est. rotation peak:{" "}
                {formatStorageSize(gd.estimatedRotationPeakBytes)}
              </div>
            </div>
          )}

          {gd?.quotaWarning && (
            <div className="p-2 rounded-lg bg-amber-500/10 border border-amber-500/25 text-[11px] text-amber-800 dark:text-amber-300">
              {gd.quotaWarning}
            </div>
          )}
          {gd?.lastError && (
            <div className="p-2 rounded-lg bg-rose-500/10 border border-rose-500/25 text-[11px] text-rose-700 dark:text-rose-300">
              {gd.lastError}
            </div>
          )}

          {gd && gd.backups.length > 0 && (
            <div className="space-y-1.5 text-xs">
              {gd.backups.slice(0, 2).map((b) => (
                <div
                  key={b.remoteId}
                  className="px-2.5 py-1.5 rounded-xl bg-surface border border-border flex items-center justify-between gap-2"
                >
                  <div className="truncate">
                    <div className="font-medium text-foreground truncate flex items-center gap-1.5">
                      <span>{b.backupId}</span>
                      <span
                        className={`px-1.5 py-0.5 rounded text-[10px] font-medium ${
                          b.attachmentsIncluded === false
                            ? "bg-amber-500/15 text-amber-800 dark:text-amber-300"
                            : "bg-sky-500/15 text-sky-700 dark:text-sky-300"
                        }`}
                      >
                        {b.attachmentsIncluded === false ? "DB only" : "With attachments"}
                      </span>
                    </div>
                    <div className="text-[11px] text-muted">
                      {formatCloudTs(b.createdAt)} • {formatStorageSize(b.ciphertextSizeBytes)}
                    </div>
                  </div>
                  <span className="inline-flex items-center gap-1 text-[11px] text-emerald-700 dark:text-emerald-400 shrink-0">
                    <ShieldCheck className="w-3 h-3" /> Encrypted · Remote listing
                  </span>
                </div>
              ))}
            </div>
          )}

          {(!gd?.connected || gd.status === "AUTH_EXPIRED" || showGoogleSetup) && (
            <form
              onSubmit={(e: FormEvent) => {
                e.preventDefault();
                connectGoogleMut.mutate();
              }}
              className="space-y-2 pt-2 border-t border-border text-xs"
            >
              <input
                type="text"
                required
                value={googleClientId}
                onChange={(e) => setGoogleClientId(e.target.value)}
                placeholder="Google Desktop OAuth Client ID *"
                className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <input
                type="password"
                value={googleClientSecret}
                onChange={(e) => setGoogleClientSecret(e.target.value)}
                placeholder="Client Secret (optional for PKCE Desktop client)"
                className="w-full px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <div className="flex gap-2">
                <button
                  type="submit"
                  disabled={connectGoogleMut.isPending || !googleClientId.trim()}
                  className="px-3 py-1.5 rounded-xl bg-brand text-white font-semibold disabled:opacity-50"
                >
                  {connectGoogleMut.isPending
                    ? "Signing in via Browser..."
                    : gd?.connected
                      ? "Reconnect Google Drive"
                      : "Connect Google Drive"}
                </button>
                {showGoogleSetup && (
                  <button
                    type="button"
                    onClick={() => setShowGoogleSetup(false)}
                    className="px-3 py-1.5 rounded-xl border border-border text-muted"
                  >
                    Cancel
                  </button>
                )}
              </div>
            </form>
          )}

          {gd?.connected && !showGoogleSetup && (
            <div className="flex gap-2 pt-1 text-xs">
              <button
                type="button"
                onClick={() => setShowGoogleSetup(true)}
                className="px-2.5 py-1 rounded-lg border border-border hover:bg-surface-hover text-muted"
              >
                Reconfigure OAuth
              </button>
              <button
                type="button"
                disabled={disconnectGoogleMut.isPending}
                onClick={() => disconnectGoogleMut.mutate()}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-rose-500/10 text-rose-700 dark:text-rose-400 hover:bg-rose-500/20"
              >
                <Unplug className="w-3 h-3" /> Disconnect
              </button>
            </div>
          )}
        </div>

        {/* Cloudflare R2 Card */}
        <div className="p-4 rounded-2xl bg-background border border-border space-y-3 min-w-0">
          <div className="flex items-start justify-between gap-2">
            <div>
              <div className="font-semibold text-sm text-foreground">Cloudflare R2</div>
              <div className="text-xs text-muted">
                {r2?.connected
                  ? `Connected • Bucket: ${overview?.r2BucketName}`
                  : "Private S3-compatible bucket (AES-256-GCM objects)"}
              </div>
            </div>
            {r2 && <StatusBadge view={r2} />}
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div className="p-2.5 rounded-xl bg-surface border border-border">
              <div className="text-[11px] text-muted">Last known backups</div>
              <div className="text-lg font-bold text-foreground">
                {loadingCloud ? "Loading…" : cloudError || !r2?.connected || r2.lastError ? "Unknown" : `${r2.activeBackupCount} / ${r2.retentionLimit}`}
              </div>
            </div>
            <div className="p-2.5 rounded-xl bg-surface border border-border">
              <div className="text-[11px] text-muted">Storage used</div>
              <div className="text-lg font-bold text-foreground">
                {cloudError || !r2?.connected || r2.lastError ? "Unknown" : formatStorageSize(r2.totalBytesUsed)}
              </div>
              <div className="text-[10px] text-muted">10 GB free-tier baseline</div>
            </div>
          </div>

          {r2?.connected && (
            <div className="text-[11px] text-muted space-y-0.5">
              <div>Last synced: {formatCloudTs(r2.lastSuccessAt)}</div>
              <div>
                Next scheduled: {formatCloudTs(r2.nextScheduledAt)} • Est. rotation peak:{" "}
                {formatStorageSize(r2.estimatedRotationPeakBytes)}
              </div>
            </div>
          )}

          {r2?.quotaWarning && (
            <div className="p-2 rounded-lg bg-amber-500/10 border border-amber-500/25 text-[11px] text-amber-800 dark:text-amber-300">
              {r2.quotaWarning}
            </div>
          )}
          {r2?.lastError && (
            <div className="p-2 rounded-lg bg-rose-500/10 border border-rose-500/25 text-[11px] text-rose-700 dark:text-rose-300">
              {r2.lastError}
            </div>
          )}

          {r2 && r2.backups.length > 0 && (
            <div className="space-y-1.5 text-xs">
              {r2.backups.slice(0, 2).map((b) => (
                <div
                  key={b.remoteId}
                  className="px-2.5 py-1.5 rounded-xl bg-surface border border-border flex items-center justify-between gap-2"
                >
                  <div className="truncate">
                    <div className="font-medium text-foreground truncate flex items-center gap-1.5">
                      <span>{b.backupId}</span>
                      <span
                        className={`px-1.5 py-0.5 rounded text-[10px] font-medium ${
                          b.attachmentsIncluded === false
                            ? "bg-amber-500/15 text-amber-800 dark:text-amber-300"
                            : "bg-sky-500/15 text-sky-700 dark:text-sky-300"
                        }`}
                      >
                        {b.attachmentsIncluded === false ? "DB only" : "With attachments"}
                      </span>
                    </div>
                    <div className="text-[11px] text-muted">
                      {formatCloudTs(b.createdAt)} • {formatStorageSize(b.ciphertextSizeBytes)}
                    </div>
                  </div>
                  <span className="inline-flex items-center gap-1 text-[11px] text-emerald-700 dark:text-emerald-400 shrink-0">
                    <ShieldCheck className="w-3 h-3" /> Encrypted · Remote listing
                  </span>
                </div>
              ))}
            </div>
          )}

          {(!r2?.connected || showR2Setup) && (
            <form
              onSubmit={(e: FormEvent) => {
                e.preventDefault();
                saveR2Mut.mutate();
              }}
              className="space-y-2 pt-2 border-t border-border text-xs"
            >
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <input
                  type="text"
                  required
                  value={r2AccountId}
                  onChange={(e) => setR2AccountId(e.target.value)}
                  placeholder="Cloudflare Account ID *"
                  className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <input
                  type="text"
                  required
                  value={r2BucketName}
                  onChange={(e) => setR2BucketName(e.target.value)}
                  placeholder="Bucket Name *"
                  className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <input
                  type="text"
                  required
                  value={r2AccessKeyId}
                  onChange={(e) => setR2AccessKeyId(e.target.value)}
                  placeholder="R2 Access Key ID *"
                  className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
                <input
                  type="password"
                  required
                  value={r2SecretKey}
                  onChange={(e) => setR2SecretKey(e.target.value)}
                  placeholder="R2 Secret Access Key *"
                  className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
                />
              </div>
              <div className="flex gap-2">
                <button
                  type="submit"
                  disabled={saveR2Mut.isPending}
                  className="px-3 py-1.5 rounded-xl bg-brand text-white font-semibold disabled:opacity-50"
                >
                  {saveR2Mut.isPending ? "Testing Connection..." : "Test & Connect R2"}
                </button>
                {showR2Setup && (
                  <button
                    type="button"
                    onClick={() => setShowR2Setup(false)}
                    className="px-3 py-1.5 rounded-xl border border-border text-muted"
                  >
                    Cancel
                  </button>
                )}
              </div>
            </form>
          )}

          {r2?.connected && !showR2Setup && (
            <div className="flex gap-2 pt-1 text-xs">
              <button
                type="button"
                onClick={() => setShowR2Setup(true)}
                className="px-2.5 py-1 rounded-lg border border-border hover:bg-surface-hover text-muted"
              >
                Update Keys
              </button>
              <button
                type="button"
                disabled={disconnectR2Mut.isPending}
                onClick={() => disconnectR2Mut.mutate()}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-rose-500/10 text-rose-700 dark:text-rose-400 hover:bg-rose-500/20"
              >
                <Unplug className="w-3 h-3" /> Disconnect
              </button>
            </div>
          )}

          <details className="settings-disclosure group rounded-lg border border-border/70 bg-surface/40">
            <summary className="px-3 py-2 flex items-center gap-1.5 text-[11px] font-medium text-muted hover:text-foreground">
              <ChevronRight className="w-3.5 h-3.5 transition-transform duration-200 group-open:rotate-90" />
              Billing note
            </summary>
            <div className="px-3 pb-2.5 text-[11px] text-muted border-t border-border-subtle pt-2">
              Provider charges may apply if usage exceeds Cloudflare R2 free-tier allowances (10
              GB/month storage, 1M Class A, 10M Class B requests).
            </div>
          </details>
        </div>
      </div>

      {/* Backup Settings & Portable Encryption Key Setup */}
      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4 pt-1">
        <div className="p-4 rounded-xl bg-background border border-border space-y-3 text-xs min-w-0">
          <div className="flex items-center justify-between gap-2">
            <h3 className="font-semibold text-sm text-foreground">Backup Settings</h3>
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={overview?.autoCloudEnabled ?? true}
                disabled={updateScheduleMut.isPending}
                onChange={(e) =>
                  updateScheduleMut.mutate({ autoCloudEnabled: e.target.checked })
                }
                className="rounded border-input-border accent-brand"
              />
              <span className="text-muted">Auto backup enabled</span>
            </label>
          </div>

          <div className="p-3 rounded-xl bg-surface border border-border space-y-2">
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="font-semibold text-foreground">
                  Include Attachments in Cloud Backups
                </div>
                <div className="text-[11px] text-muted">
                  Include all saved images, documents and receipts.
                </div>
              </div>
              <label className="inline-flex items-center gap-1.5 cursor-pointer shrink-0 pt-0.5">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label="Include Attachments in Cloud Backups"
                  checked={overview?.includeAttachments ?? true}
                  disabled={updateScheduleMut.isPending}
                  onChange={(e) =>
                    updateScheduleMut.mutate({ includeAttachments: e.target.checked })
                  }
                  className="rounded border-input-border accent-brand w-4 h-4"
                />
                <span className="font-semibold text-foreground">
                  {overview?.includeAttachments === false ? "OFF" : "ON"}
                </span>
              </label>
            </div>
            {overview?.includeAttachments === false && (
              <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-800 dark:text-amber-300 flex items-start gap-2">
                <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5 text-amber-600 dark:text-amber-400" />
                <span>
                  Warning: Attachment files and thumbnails will be excluded from new cloud backups
                  (database &amp; attachment references are still backed up). Existing local
                  attachments are never deleted and local backups still include all attachments.
                  Re-enabling later includes all existing committed attachments in the next backup.
                </span>
              </div>
            )}
          </div>

          <details className="settings-disclosure group rounded-xl border border-border bg-surface/50">
            <summary className="px-3 py-2 flex items-center justify-between gap-2 text-[11px] font-medium text-foreground hover:bg-surface-hover/50 rounded-xl">
              <span className="inline-flex items-center gap-1.5">
                <ChevronRight className="w-3.5 h-3.5 text-muted transition-transform duration-200 group-open:rotate-90" />
                Schedule &amp; retention rules
              </span>
              <span className="text-muted">
                {overview?.scheduleCadenceLabel || "Once daily"} · 2 / provider
              </span>
            </summary>
            <div className="px-3 pb-3 pt-2 border-t border-border-subtle space-y-2">
              <div className="divide-y divide-border rounded-lg border border-border bg-background/60">
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Automatic backup</span>
                  <span className="font-semibold text-foreground">
                    {overview?.scheduleCadenceLabel || "Once daily"}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Google Drive retention</span>
                  <span className="font-semibold text-foreground">2 backups</span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Cloudflare R2 retention</span>
                  <span className="font-semibold text-foreground">2 backups</span>
                </div>
              </div>
              <div className="text-[11px] text-muted">
                Runs once daily only when business data or backup settings change. Missed daily backups
                run automatically when Hisab next opens; failed uploads retry independently per provider.
              </div>
            </div>
          </details>
        </div>

        <form
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            setRecoveryPwMut.mutate();
          }}
          className="p-4 rounded-xl bg-background border border-border space-y-2 text-xs min-w-0"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="font-semibold text-foreground inline-flex items-center gap-1.5">
              <KeyRound className="w-3.5 h-3.5 text-brand shrink-0" />
              Portable Cloud Recovery Password
            </span>
            <span
              className={`px-2 py-0.5 rounded-full text-[11px] font-medium shrink-0 ${
                overview?.recoveryKeyConfigured
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-400"
                  : "bg-amber-500/15 text-amber-800 dark:text-amber-400"
              }`}
            >
              {overview?.recoveryKeyConfigured ? "Configured" : "Required"}
            </span>
          </div>
          <div className="flex flex-wrap sm:flex-nowrap gap-2">
            <input
              type="password"
              required
              minLength={8}
              value={recoveryPassword}
              onChange={(e) => setRecoveryPassword(e.target.value)}
              placeholder={
                overview?.recoveryKeyConfigured
                  ? "Enter new recovery password (8+ chars) to rotate..."
                  : "Set recovery password (8+ chars) *"
              }
              className="flex-1 min-w-0 px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
            />
            <button
              type="submit"
              disabled={setRecoveryPwMut.isPending || recoveryPassword.trim().length < 8}
              className="px-3 py-1.5 rounded-xl bg-surface-hover border border-border font-semibold hover:border-brand disabled:opacity-50 shrink-0 whitespace-nowrap"
            >
              Save Key
            </button>
          </div>
          <div className="text-[11px] text-muted">
            Used with AES-256-GCM to encrypt cloud backups. Store a copy safely offline so you can
            recover your business on another computer even if this laptop is lost.
          </div>
        </form>
      </div>

      {/* Live Storage Usage */}
      <div className="p-4 rounded-2xl bg-background border border-border space-y-3 text-xs">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <HardDrive className="w-4 h-4 text-brand" />
            <h3 className="font-semibold text-sm text-foreground">Storage Usage</h3>
            <span className="px-2 py-0.5 rounded-full bg-surface border border-border text-[11px] font-medium text-foreground tabular-nums">
              {formatStorageSize(storageUsage?.totalWithAttachmentsBytes ?? 0)} total
            </span>
          </div>
          <button
            type="button"
            disabled={refreshingStorage || storageFetching}
            onClick={() => void handleRefreshStorage()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl border border-border bg-surface hover:bg-surface-hover text-xs font-medium disabled:opacity-50"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${refreshingStorage || storageFetching ? "animate-spin" : ""}`}
            />
            {refreshingStorage ? "Refreshing..." : "Refresh"}
          </button>
        </div>

        <details className="settings-disclosure group rounded-xl border border-border bg-surface/50">
          <summary className="px-3.5 py-2.5 flex items-center justify-between gap-2 text-xs font-medium text-foreground hover:bg-surface-hover/50 rounded-xl">
            <span className="inline-flex items-center gap-1.5">
              <ChevronRight className="w-3.5 h-3.5 text-muted transition-transform duration-200 group-open:rotate-90" />
              View detailed storage breakdown
            </span>
            <span className="text-[11px] text-muted tabular-nums">
              Last backup: {formatCloudTs(storageUsage?.lastSuccessfulBackupAt)}
            </span>
          </summary>
          <div className="px-3.5 pb-3.5 pt-3 border-t border-border-subtle space-y-3">
            <div className="grid grid-cols-1 xl:grid-cols-2 gap-3">
              <div className="divide-y divide-border rounded-xl border border-border bg-background/60">
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Database</span>
                  <span className="font-medium text-foreground tabular-nums">
                    {formatStorageSize(storageUsage?.databaseBytes ?? 0)}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Attachments</span>
                  <span className="font-medium text-foreground tabular-nums">
                    {formatStorageSize(storageUsage?.attachmentsBytes ?? 0)}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Thumbnails</span>
                  <span className="font-medium text-foreground tabular-nums">
                    {formatStorageSize(storageUsage?.thumbnailsBytes ?? 0)}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-foreground font-semibold">Total data with attachments</span>
                  <span className="font-bold text-foreground tabular-nums">
                    {formatStorageSize(storageUsage?.totalWithAttachmentsBytes ?? 0)}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-foreground font-semibold">Total data without attachments</span>
                  <span className="font-bold text-foreground tabular-nums">
                    {formatStorageSize(storageUsage?.totalWithoutAttachmentsBytes ?? 0)}
                  </span>
                </div>
              </div>

              <div className="divide-y divide-border rounded-xl border border-border bg-background/60">
                <div className="px-3 py-2 flex items-center justify-between gap-2">
                  <span className="text-muted">Latest compressed backup</span>
                  <span className="font-semibold text-foreground inline-flex items-center gap-1.5 tabular-nums">
                    {storageUsage?.latestCompressedBackupBytes != null
                      ? formatStorageSize(storageUsage.latestCompressedBackupBytes)
                      : "None yet"}
                    {storageUsage?.latestCompressedBackupBytes != null &&
                      storageUsage?.latestBackupAttachmentsIncluded != null && (
                        <span className="px-1.5 py-0.5 rounded bg-surface border border-border text-[10px] text-muted">
                          {storageUsage.latestBackupAttachmentsIncluded ? "Full" : "DB only"}
                        </span>
                      )}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Google Drive usage</span>
                  <span className="font-semibold text-foreground tabular-nums">
                    {storageUsage?.googleDriveConnected
                      ? `${formatStorageSize(storageUsage.googleDriveUsageBytes)} (${storageUsage.googleDriveBackupCount} backups)`
                      : "Not connected"}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Cloudflare R2 usage</span>
                  <span className="font-semibold text-foreground tabular-nums">
                    {storageUsage?.cloudflareR2Connected
                      ? `${formatStorageSize(storageUsage.cloudflareR2UsageBytes)} (${storageUsage.cloudflareR2BackupCount} backups)`
                      : "Not connected"}
                  </span>
                </div>
                <div className="px-3 py-2 flex items-center justify-between">
                  <span className="text-muted">Last successful backup</span>
                  <span className="font-medium text-foreground">
                    {formatCloudTs(storageUsage?.lastSuccessfulBackupAt)}
                  </span>
                </div>
              </div>
            </div>
            <div className="text-[11px] text-muted">
              Local totals measure active files on disk before compression (deduplicated blobs counted once).
              Cloud figures reflect verified encrypted <code>.hisab.enc</code> archive sizes.
            </div>
          </div>
        </details>

        <MaintenanceStatusBanner showWhenIdle />
      </div>

      <CloudRecoveryModal
        open={recoveryModalOpen}
        onClose={() => setRecoveryModalOpen(false)}
        mode="authenticated"
        defaultGoogleClientId={overview?.googleClientId || ""}
        defaultGoogleEndpoint={overview?.googleEndpointOverride || ""}
        defaultR2AccountId={overview?.r2AccountId || ""}
        defaultR2BucketName={overview?.r2BucketName || ""}
        defaultR2Endpoint={overview?.r2EndpointOverride || ""}
        googleConnected={Boolean(gd?.connected)}
        r2Connected={Boolean(r2?.connected)}
        onRestored={async () => {
          await refreshStatus();
        }}
      />
    </div>
  );
}
