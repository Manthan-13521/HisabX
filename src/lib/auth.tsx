/**
 * Auth & Theme context — token stored strictly in RAM, synced with Rust backend.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
  type ReactNode,
} from "react";
import { useQueryClient } from "@tanstack/react-query";
import toast from "react-hot-toast";
import {
  ipc,
  setAuthToken,
  setUnauthorizedHandler,
  type AuthSessionInfo,
  type AuthStatusResponse,
  type BusinessProfile,
} from "./ipc";

interface AuthContextValue {
  session: AuthSessionInfo | null;
  status: AuthStatusResponse | null;
  profile: BusinessProfile | null;
  theme: "light" | "dark" | "system";
  loading: boolean;
  login: (username: string, password: string) => Promise<void>;
  logout: () => Promise<void>;
  refreshStatus: () => Promise<void>;
  refreshProfile: () => Promise<void>;
  applyTheme: (next: "light" | "dark" | "system", persist?: boolean) => Promise<void>;
}

const AuthContext = createContext<AuthContextValue | null>(null);

function resolveDomTheme(theme: "light" | "dark" | "system") {
  const root = document.documentElement;
  const prefersDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
  const isDark = theme === "dark" || (theme === "system" && prefersDark);
  root.classList.toggle("dark", isDark);
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<AuthSessionInfo | null>(null);
  const [status, setStatus] = useState<AuthStatusResponse | null>(null);
  const [profile, setProfile] = useState<BusinessProfile | null>(null);
  const [theme, setTheme] = useState<"light" | "dark" | "system">("dark");
  const [loading, setLoading] = useState(true);
  const queryClient = useQueryClient();

  const clearLocalSession = useCallback(() => {
    setAuthToken(null);
    setSession(null);
    setProfile(null);
    queryClient.clear();
  }, [queryClient]);

  useEffect(() => {
    resolveDomTheme(theme);
  }, [theme]);

  const refreshStatus = useCallback(async () => {
    try {
      const s = await ipc.authStatus();
      setStatus(s);
      if (!s.authenticated) {
        clearLocalSession();
      }
    } catch {
      setStatus(null);
    }
  }, [clearLocalSession]);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      clearLocalSession();
      void ipc
        .authStatus()
        .then(setStatus)
        .catch(() => setStatus(null));
      toast.error("Session expired or database changed — please sign in again.");
    });
    return () => setUnauthorizedHandler(null);
  }, [clearLocalSession]);

  const refreshProfile = useCallback(async () => {
    try {
      const p = await ipc.getBusinessProfile();
      setProfile(p);
      setTheme(p.theme);
      resolveDomTheme(p.theme);
    } catch {
      // unauthenticated or error
    }
  }, []);

  useEffect(() => {
    ipc
      .authStatus()
      .then(setStatus)
      .catch(() => setStatus(null))
      .finally(() => setLoading(false));
  }, []);

  const login = useCallback(async (username: string, password: string) => {
    const sess = await ipc.login(username, password);
    setAuthToken(sess.token);
    try {
      const s = await ipc.authStatus(sess.token);
      if (!s.authenticated) throw new Error("Your session expired. Sign in again.");
      const mustChangePassword = sess.mustChangePassword || s.mustChangePassword;
      if (!mustChangePassword) {
        const p = await ipc.getBusinessProfile();
        setProfile(p);
        setTheme(p.theme);
        resolveDomTheme(p.theme);
      }
      setStatus(s);
      setSession({ ...sess, mustChangePassword });
    } catch (err) {
      clearLocalSession();
      throw err;
    }
  }, [clearLocalSession]);

  const logout = useCallback(async () => {
    if (session?.token) {
      try {
        await ipc.logout(session.token);
      } catch {
        // ignore
      }
    }
    clearLocalSession();
    const s = await ipc.authStatus();
    setStatus(s);
  }, [session, clearLocalSession]);

  const applyTheme = useCallback(
    async (next: "light" | "dark" | "system", persist = true) => {
      setTheme(next);
      resolveDomTheme(next);
      if (persist && session) {
        try {
          const updated = await ipc.updateBusinessProfile({ theme: next });
          setProfile(updated);
        } catch {
          // ignore
        }
      }
    },
    [session],
  );

  return (
    <AuthContext.Provider
      value={{
        session,
        status,
        profile,
        theme,
        loading,
        login,
        logout,
        refreshStatus,
        refreshProfile,
        applyTheme,
      }}
    >
      {children}
    </AuthContext.Provider>
  );
}

export function useAuth() {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used inside AuthProvider");
  return ctx;
}
