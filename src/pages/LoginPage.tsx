import { useEffect, useState, type FormEvent } from "react";
import { BookOpenCheck, CloudDownload, Lock, AlertCircle, ShieldAlert, Loader2 } from "lucide-react";
import toast from "react-hot-toast";
import { CloudRecoveryModal } from "../components/backup/CloudRecoveryModal";
import { useAuth } from "../lib/auth";
import { ipc, isUnauthorizedError, parseIpcError } from "../lib/ipc";

export function ReplaceDefaultPinPage() {
  const { logout } = useAuth();
  const [currentPin, setCurrentPin] = useState("");
  const [newPin, setNewPin] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    if (newPin !== confirmation) {
      setError("The new passwords must match.");
      return;
    }
    setError(null);
    setSubmitting(true);
    try {
      await ipc.changePassword(currentPin, newPin);
      await logout();
      toast.success("Password updated. Sign in with your new password.");
    } catch (err) {
      setError(parseIpcError(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <main className="min-h-screen flex items-center justify-center bg-background p-4">
      <form onSubmit={submit} className="w-full max-w-md bg-surface border border-border rounded-3xl p-8 shadow-2xl space-y-4">
        <h1 className="text-2xl font-bold text-foreground">Replace the temporary password</h1>
        <p className="text-sm text-muted">Choose a new PIN or password of at least 6 characters, then sign in again.</p>
        <label className="block text-sm text-muted">
          Current password
          <input type="password" autoComplete="current-password" required value={currentPin}
            onChange={(event) => setCurrentPin(event.target.value)} className="mt-1 w-full px-3 py-2 rounded-xl bg-input border border-input-border text-foreground" />
        </label>
        <label className="block text-sm text-muted">
          New PIN or password
          <input type="password" autoComplete="new-password" required minLength={6} value={newPin}
            onChange={(event) => setNewPin(event.target.value)} className="mt-1 w-full px-3 py-2 rounded-xl bg-input border border-input-border text-foreground" />
        </label>
        <label className="block text-sm text-muted">
          Confirm new PIN or password
          <input type="password" autoComplete="new-password" required value={confirmation}
            onChange={(event) => setConfirmation(event.target.value)} className="mt-1 w-full px-3 py-2 rounded-xl bg-input border border-input-border text-foreground" />
        </label>
        {error && <p role="alert" className="text-sm text-rose-400">{error}</p>}
        <div className="flex justify-end gap-3">
          <button type="button" disabled={submitting} onClick={() => void logout().catch((err) => setError(parseIpcError(err)))}
            className="px-3 py-2 text-sm text-muted disabled:opacity-50">Sign out</button>
          <button type="submit" disabled={submitting} className="px-4 py-2 rounded-xl bg-brand text-white text-sm font-semibold disabled:opacity-50">
            {submitting ? "Updating…" : "Save password"}
          </button>
        </div>
      </form>
    </main>
  );
}

function lockDeadline(err: unknown) {
  try {
    const payload = JSON.parse(err instanceof Error ? err.message : String(err));
    if (payload?.code === "ACCOUNT_LOCKED") return Date.parse(payload.lockedUntil);
  } catch {
    // Other errors may be plain text.
  }
  return 0;
}

function waitLabel(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  return [minutes && `${minutes} min`, rest && `${rest} sec`].filter(Boolean).join(" ");
}

export function LoginPage() {
  const { status, login, refreshStatus } = useAuth();
  const [username, setUsername] = useState("business");
  const [password, setPassword] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [restorePath, setRestorePath] = useState("");
  const [confirmRestoreText, setConfirmRestoreText] = useState("");
  const [restoring, setRestoring] = useState(false);
  const [cloudRecoverOpen, setCloudRecoverOpen] = useState(false);

  const [deadline, setDeadline] = useState(0);
  const [now, setNow] = useState(Date.now);
  const remaining = Math.max(0, Math.ceil((deadline - now) / 1000));

  useEffect(() => {
    if (!deadline) return;
    const tick = () => {
      const time = Date.now();
      setNow(time);
      if (time >= deadline) setDeadline(0);
    };
    const timer = window.setInterval(tick, 1000);
    window.addEventListener("focus", tick);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", tick);
    };
  }, [deadline]);

  const dbBroken = status && !status.dbIntegrityOk;

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (submitting || remaining || dbBroken) return;
    setError(null);
    setSubmitting(true);
    try {
      await login(username, password);
      toast.success("Signed in to Hisab Desktop");
    } catch (err) {
      const until = lockDeadline(err);
      const time = Date.now();
      if (until > time) {
        setPassword("");
        setNow(time);
        setDeadline(until);
      } else {
        setError(isUnauthorizedError(err) ? "Incorrect username or password." : parseIpcError(err));
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleEmergencyRestore = async () => {
    if (!restorePath.trim() || confirmRestoreText.trim() !== "RESTORE") return;
    setRestoring(true);
    try {
      await ipc.restoreBackup(restorePath.trim(), { confirmText: confirmRestoreText.trim() });
      toast.success("Backup verified and restored! You can sign in now.");
      setConfirmRestoreText("");
      await refreshStatus();
    } catch (err) {
      toast.error(parseIpcError(err));
    } finally {
      setRestoring(false);
    }
  };

  return (
    <div className="min-h-screen flex items-center justify-center bg-background p-4">
      <div className="w-full max-w-md bg-surface border border-border rounded-3xl p-8 shadow-2xl space-y-6">
        <div className="text-center space-y-2">
          <div className="inline-flex p-3 rounded-2xl bg-brand/15 text-brand">
            <BookOpenCheck className="w-8 h-8" />
          </div>
          <h1 className="text-2xl font-bold text-foreground">Hisab</h1>
          <p className="text-sm text-muted">Business Accounting, Sales, Payments, Payroll & Invoices</p>
        </div>

        {dbBroken && (
          <div className="p-4 rounded-2xl bg-rose-500/10 border border-rose-500/30 space-y-3 text-sm">
            <div className="flex items-start gap-2 text-rose-400 font-semibold">
              <ShieldAlert className="w-5 h-5 shrink-0 mt-0.5" />
              <div>
                Database Integrity Check Failed
                <p className="font-normal text-xs mt-1 text-rose-300">
                  {status?.dbIntegrityError ||
                    "Corrupted database detected. Auto-overwrite is disabled to protect your data."}
                </p>
              </div>
            </div>
            <div className="space-y-2 pt-1">
              <label htmlFor="emergency-restore-path" className="block text-xs text-muted">
                Restore from verified Hisab backup folder path:
              </label>
              <input
                id="emergency-restore-path"
                type="text"
                value={restorePath}
                onChange={(e) => setRestorePath(e.target.value)}
                placeholder="C:\Users\...\backups\hisab_backup_..."
                className="w-full px-3 py-2 text-xs rounded-xl bg-input border border-input-border text-foreground"
              />
              <input
                id="emergency-restore-confirm"
                type="text"
                value={confirmRestoreText}
                onChange={(e) => setConfirmRestoreText(e.target.value)}
                placeholder="Type RESTORE to confirm"
                className="w-full px-3 py-2 text-xs rounded-xl bg-input border border-input-border text-foreground font-mono"
              />
              <button
                type="button"
                disabled={restoring || !restorePath.trim() || confirmRestoreText.trim() !== "RESTORE"}
                onClick={handleEmergencyRestore}
                className="w-full py-2 rounded-xl bg-rose-600 text-white text-xs font-semibold hover:bg-rose-500 disabled:opacity-50"
              >
                {restoring ? "Verifying & Restoring..." : "Verify & Restore Backup"}
              </button>
            </div>
          </div>
        )}

        {remaining > 0 && (
          <div className="flex items-center gap-3 rounded-2xl border border-rose-500/25 bg-rose-500/10 p-3 text-sm text-rose-800 dark:text-rose-200">
            <span className="rounded-full bg-rose-500/15 p-2">
              <Lock aria-hidden="true" className="size-4" />
            </span>
            <div>
              <p role="alert" className="font-semibold">Too many attempts</p>
              <p role="timer" className="tabular-nums">Try again in {waitLabel(remaining)}</p>
            </div>
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/20 text-rose-400 text-sm flex items-center gap-2"
          >
            <AlertCircle className="w-4 h-4 shrink-0" />
            <span>{error}</span>
          </div>
        )}

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label htmlFor="login-username" className="block text-xs font-medium text-muted mb-1.5">
              Username
            </label>
            <input
              id="login-username"
              name="username"
              type="text"
              autoComplete="username"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              required
              autoFocus
              className="w-full px-3.5 py-2.5 rounded-xl bg-input border border-input-border text-foreground text-sm"
            />
          </div>
          <div>
            <label htmlFor="login-password" className="block text-xs font-medium text-muted mb-1.5">
              Password / PIN
            </label>
            <input
              id="login-password"
              name="password"
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
              placeholder="Enter password"
              className="w-full px-3.5 py-2.5 rounded-xl bg-input border border-input-border text-foreground text-sm"
            />
          </div>
          <button
            type="submit"
            disabled={submitting || remaining > 0 || Boolean(dbBroken)}
            className="w-full py-2.5 rounded-xl bg-brand text-white font-semibold text-sm hover:opacity-90 disabled:opacity-50 flex items-center justify-center gap-2"
          >
            {submitting ? (
              <>
                <Loader2 className="w-4 h-4 animate-spin" /> Authenticating...
              </>
            ) : (
              <>
                <Lock className="w-4 h-4" /> Unlock Hisab Vault
              </>
            )}
          </button>
        </form>

        {status?.canCloudRecoverOnLogin && (
          <div className="pt-1">
            <button
              type="button"
              onClick={() => setCloudRecoverOpen(true)}
              className="w-full py-2 px-3 rounded-xl border border-brand/40 bg-brand/10 hover:bg-brand/20 text-xs font-semibold text-brand inline-flex items-center justify-center gap-1.5"
            >
              <CloudDownload className="w-4 h-4" /> Recover Business from Cloud Backup
            </button>
          </div>
        )}

        <div className="text-center text-xs text-muted pt-2 border-t border-border">
          100% Offline • Encrypted Argon2id Session • Local SQLite WAL
        </div>
      </div>

      <CloudRecoveryModal
        open={cloudRecoverOpen}
        onClose={() => setCloudRecoverOpen(false)}
        mode="login"
        onRestored={async () => {
          await refreshStatus();
        }}
      />
    </div>
  );
}
