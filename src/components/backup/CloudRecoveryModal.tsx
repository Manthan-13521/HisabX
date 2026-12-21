import { useCloudPhase } from "./useCloudPhase";
import { useState, type FormEvent } from "react";
import { CloudDownload, KeyRound, Loader2, ShieldAlert, ShieldCheck } from "lucide-react";
import toast from "react-hot-toast";
import { Modal } from "../common/Modal";
import {
  formatDateTimeDDMMYYYY,
  ipc,
  parseIpcError,
  type CloudProviderKind,
  type CloudRemoteBackup,
} from "../../lib/ipc";

interface CloudRecoveryModalProps {
  open: boolean;
  onClose: () => void;
  mode: "authenticated" | "login";
  defaultGoogleClientId?: string;
  defaultGoogleEndpoint?: string;
  defaultR2AccountId?: string;
  defaultR2BucketName?: string;
  defaultR2Endpoint?: string;
  googleConnected?: boolean;
  r2Connected?: boolean;
  onRestored: () => Promise<void> | void;
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 KB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function CloudRecoveryModal({
  open,
  onClose,
  mode,
  defaultGoogleClientId = "",
  defaultGoogleEndpoint = "",
  defaultR2AccountId = "",
  defaultR2BucketName = "",
  defaultR2Endpoint = "",
  googleConnected = false,
  r2Connected = false,
  onRestored,
}: CloudRecoveryModalProps) {
  const [provider, setProvider] = useState<CloudProviderKind>(
    googleConnected ? "google_drive" : "cloudflare_r2",
  );
  const [googleClientId, setGoogleClientId] = useState(defaultGoogleClientId);
  const [googleClientSecret, setGoogleClientSecret] = useState("");
  const [googleConnectedEmail, setGoogleConnectedEmail] = useState<string | null>(
    googleConnected ? "Connected" : null,
  );

  const [r2AccountId, setR2AccountId] = useState(defaultR2AccountId);
  const [r2BucketName, setR2BucketName] = useState(defaultR2BucketName);
  const [r2AccessKeyId, setR2AccessKeyId] = useState("");
  const [r2SecretKey, setR2SecretKey] = useState("");

  const [discovering, setDiscovering] = useState(false);
  const [connectingGoogle, setConnectingGoogle] = useState(false);
  const [discovered, setDiscovered] = useState<CloudRemoteBackup[]>([]);
  const [selectedBackup, setSelectedBackup] = useState<CloudRemoteBackup | null>(null);

  const [recoveryPassword, setRecoveryPassword] = useState("");
  const [localPin, setLocalPin] = useState("");
  const [confirmText, setConfirmText] = useState("");
  const restorePhase = useCloudPhase("restore");
  const [restoring, setRestoring] = useState(false);

  const buildR2Override = () =>
    r2AccountId.trim() && r2BucketName.trim() && r2AccessKeyId.trim() && r2SecretKey.trim()
      ? {
          accountId: r2AccountId.trim(),
          bucketName: r2BucketName.trim(),
          accessKeyId: r2AccessKeyId.trim(),
          secretAccessKey: r2SecretKey.trim(),
          endpointOverride: defaultR2Endpoint || undefined,
        }
      : undefined;

  const handleConnectGoogleLogin = async () => {
    if (!googleClientId.trim()) {
      toast.error("Enter your Google Desktop OAuth Client ID first");
      return;
    }
    setConnectingGoogle(true);
    try {
      const info = await ipc.loginConnectGoogleDrive(
        googleClientId.trim(),
        googleClientSecret.trim() || undefined,
        defaultGoogleEndpoint || undefined,
      );
      setGoogleConnectedEmail(info.email);
      toast.success(`Google Drive connected (${info.email})`);
    } catch (e) {
      toast.error(parseIpcError(e));
    } finally {
      setConnectingGoogle(false);
    }
  };

  const handleDiscover = async () => {
    setDiscovering(true);
    setSelectedBackup(null);
    try {
      const list =
        mode === "login"
          ? await ipc.loginDiscoverCloudBackups(provider, {
              googleClientId: googleClientId.trim() || undefined,
              googleEndpointOverride: defaultGoogleEndpoint || undefined,
              r2Config: provider === "cloudflare_r2" ? buildR2Override() : undefined,
            })
          : await ipc.discoverCloudBackups(
              provider,
              provider === "cloudflare_r2" ? buildR2Override() : undefined,
              true,
            );
      setDiscovered(list);
      if (list.length === 0) {
        toast.error("No Hisab cloud backups found in the selected provider");
      } else {
        setSelectedBackup(list[0]);
      }
    } catch (e) {
      toast.error(parseIpcError(e));
    } finally {
      setDiscovering(false);
    }
  };

  const handleRestoreSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedBackup) return;
    setRestoring(true);
    try {
      if (mode === "login") {
        await ipc.loginRestoreFromCloud(
          provider,
          selectedBackup,
          recoveryPassword,
          confirmText.trim(),
          {
            googleClientId: googleClientId.trim() || undefined,
            googleEndpointOverride: defaultGoogleEndpoint || undefined,
            r2Config: provider === "cloudflare_r2" ? buildR2Override() : undefined,
          },
        );
      } else {
        await ipc.restoreFromCloud(
          provider,
          selectedBackup,
          recoveryPassword,
          localPin,
          confirmText.trim(),
          provider === "cloudflare_r2" ? buildR2Override() : undefined,
        );
      }
      setRecoveryPassword("");
      setLocalPin("");
      setConfirmText("");
      toast.success("Cloud backup verified, decrypted & restored! Please sign in to continue.");
      await onRestored();
      onClose();
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setRestoring(false);
    }
  };

  const canSubmit =
    Boolean(selectedBackup) &&
    recoveryPassword.trim().length >= 8 &&
    confirmText.trim() === "RESTORE" &&
    (mode === "login" || localPin.trim().length > 0) &&
    !restoring;

  return (
    <Modal
      open={open}
      onClose={() => !restoring && onClose()}
      title="Restore Business from Cloud Backup"
      maxWidthClass="max-w-2xl"
    >
      <form onSubmit={handleRestoreSubmit} className="space-y-4 text-xs">
        <div className="p-3 rounded-xl bg-brand/10 border border-brand/25 text-muted space-y-1">
          <div className="font-semibold text-foreground flex items-center gap-1.5">
            <CloudDownload className="w-4 h-4 text-brand" />
            Disaster Recovery & Cross-Device Restore
          </div>
          <p>
            Connect Google Drive or Cloudflare R2, discover verified encrypted backups, and restore
            your complete database and attachments using your portable Cloud Recovery Password.
            {mode === "authenticated" &&
              " Any existing local data is preserved automatically as a pre-restore snapshot first."}
          </p>
        </div>

        {/* Step 1: Select Cloud Provider */}
        <div className="grid grid-cols-2 gap-2">
          <button
            type="button"
            onClick={() => {
              setProvider("google_drive");
              setDiscovered([]);
              setSelectedBackup(null);
            }}
            className={`px-3 py-2 rounded-xl border font-semibold text-xs ${
              provider === "google_drive"
                ? "border-brand bg-brand/15 text-foreground"
                : "border-border bg-background text-muted"
            }`}
          >
            Google Drive
          </button>
          <button
            type="button"
            onClick={() => {
              setProvider("cloudflare_r2");
              setDiscovered([]);
              setSelectedBackup(null);
            }}
            className={`px-3 py-2 rounded-xl border font-semibold text-xs ${
              provider === "cloudflare_r2"
                ? "border-brand bg-brand/15 text-foreground"
                : "border-border bg-background text-muted"
            }`}
          >
            Cloudflare R2
          </button>
        </div>

        {/* Provider Credentials if Fresh Install / Override */}
        {provider === "google_drive" && (mode === "login" || !googleConnected) && (
          <div className="p-3 rounded-xl bg-background border border-border space-y-2">
            <div className="font-medium text-foreground">
              Connect Google Drive {googleConnectedEmail ? `(${googleConnectedEmail})` : ""}
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <input
                type="text"
                value={googleClientId}
                onChange={(e) => setGoogleClientId(e.target.value)}
                placeholder="Google Desktop OAuth Client ID *"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <input
                type="password"
                value={googleClientSecret}
                onChange={(e) => setGoogleClientSecret(e.target.value)}
                placeholder="Client Secret (if Desktop client requires it)"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
            </div>
            <button
              type="button"
              disabled={connectingGoogle || !googleClientId.trim()}
              onClick={handleConnectGoogleLogin}
              className="px-3 py-1.5 rounded-xl bg-brand text-white font-semibold disabled:opacity-50"
            >
              {connectingGoogle ? "Waiting for Browser Sign-In..." : "Sign in with Google Drive"}
            </button>
          </div>
        )}

        {provider === "cloudflare_r2" && (mode === "login" || !r2Connected) && (
          <div className="p-3 rounded-xl bg-background border border-border space-y-2">
            <div className="font-medium text-foreground">Cloudflare R2 Credentials</div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <input
                type="text"
                value={r2AccountId}
                onChange={(e) => setR2AccountId(e.target.value)}
                placeholder="Cloudflare Account ID *"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <input
                type="text"
                value={r2BucketName}
                onChange={(e) => setR2BucketName(e.target.value)}
                placeholder="Private Bucket Name *"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <input
                type="text"
                value={r2AccessKeyId}
                onChange={(e) => setR2AccessKeyId(e.target.value)}
                placeholder="R2 Access Key ID *"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
              <input
                type="password"
                value={r2SecretKey}
                onChange={(e) => setR2SecretKey(e.target.value)}
                placeholder="R2 Secret Access Key *"
                className="px-3 py-1.5 rounded-xl bg-input border border-input-border text-xs"
              />
            </div>
          </div>
        )}

        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            disabled={discovering}
            onClick={handleDiscover}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl border border-brand/40 bg-brand/15 text-brand font-semibold hover:bg-brand/25 disabled:opacity-50"
          >
            {discovering && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            Discover Cloud Backups
          </button>
          <span className="text-muted">
            {discovered.length > 0
              ? `${discovered.length} verified backup(s) found`
              : "Click Discover to list available backups"}
          </span>
        </div>

        {/* Discovered Backup Selection */}
        {discovered.length > 0 && (
          <div className="space-y-1.5 max-h-40 overflow-y-auto custom-scrollbar">
            {discovered.map((b) => {
              const selected = selectedBackup?.remoteId === b.remoteId;
              return (
                <button
                  key={b.remoteId}
                  type="button"
                  onClick={() => setSelectedBackup(b)}
                  className={`w-full text-left p-2.5 rounded-xl border flex items-center justify-between gap-2 ${
                    selected
                      ? "border-brand bg-brand/10"
                      : "border-border bg-background hover:bg-surface-hover"
                  }`}
                >
                  <div className="truncate">
                    <div className="font-semibold text-foreground truncate flex items-center gap-1.5">
                      <span>{b.businessName || b.businessId} • {b.backupId}</span>
                      <span
                        className={`px-1.5 py-0.5 rounded-md text-[10px] font-medium ${
                          b.attachmentsIncluded === false
                            ? "bg-amber-500/15 text-amber-300"
                            : "bg-sky-500/15 text-sky-300"
                        }`}
                      >
                        {b.attachmentsIncluded === false ? "Database only" : "With attachments"}
                      </span>
                    </div>
                    <div className="text-muted">
                      {formatDateTimeDDMMYYYY(b.createdAt)} •{" "}
                      {formatBytes(b.ciphertextSizeBytes)}
                    </div>
                  </div>
                  <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-400 text-[11px] shrink-0">
                    <ShieldCheck className="w-3 h-3" /> Encrypted · Verified
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {/* Verification & Decryption Inputs */}
        {selectedBackup && (
          <div className="space-y-3 pt-2 border-t border-border">
            <div className="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/30 text-amber-300 flex items-start gap-2">
              <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5" />
              <span>
                Enter your portable Cloud Recovery Password to decrypt{" "}
                <strong>{selectedBackup.backupId}</strong>.
              </span>
            </div>

            {selectedBackup.attachmentsIncluded === false && (
              <div className="p-2.5 rounded-xl bg-surface border border-border text-muted">
                <strong>Database-only backup:</strong> All financial records, balances, and
                attachment references will be restored. Attachment files and thumbnails are excluded
                from this archive; any matching verified local attachment files on this device will
                be preserved.
              </div>
            )}

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <div>
                <label className="block text-muted mb-1 font-medium">
                  <KeyRound className="w-3 h-3 inline mr-1" />
                  Cloud Recovery Password *
                </label>
                <input
                  type="password"
                  required
                  value={recoveryPassword}
                  onChange={(e) => setRecoveryPassword(e.target.value)}
                  placeholder="Enter recovery password"
                  className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                />
              </div>

              {mode === "authenticated" && (
                <div>
                  <label className="block text-muted mb-1 font-medium">
                    Current App PIN / Password *
                  </label>
                  <input
                    type="password"
                    required
                    value={localPin}
                    onChange={(e) => setLocalPin(e.target.value)}
                    placeholder="Current app PIN"
                    className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm"
                  />
                </div>
              )}
            </div>

            <div>
              <label className="block text-muted mb-1 font-medium">
                Type <span className="font-mono font-bold text-foreground">RESTORE</span> to confirm *
              </label>
              <input
                type="text"
                required
                value={confirmText}
                onChange={(e) => setConfirmText(e.target.value)}
                placeholder="Type RESTORE"
                className="w-full px-3 py-2 rounded-xl bg-input border border-input-border text-sm font-mono"
              />
            </div>
          </div>
        )}

        <div className="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onClick={() => !restoring && onClose()}
            disabled={restoring}
            className="px-4 py-2 rounded-xl border border-border bg-background hover:bg-surface-hover font-medium"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={!canSubmit}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl bg-amber-600 hover:bg-amber-500 text-white font-semibold disabled:opacity-50"
          >
            {restoring && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            {restoring ? restorePhase || "Preparing restore…" : "Restore from Cloud"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
