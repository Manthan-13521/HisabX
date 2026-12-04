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
import {
  ipc,
  setAuthToken,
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

  useEffect(() => {
    resolveDomTheme(theme);
  }, [theme]);

  const refreshStatus = useCallback(async () => {
    try {
      const s = await ipc.authStatus();
      setStatus(s);
    } catch {
      setStatus(null);
    }
  }, []);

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
    setSession(sess);
    const [s, p] = await Promise.all([
      ipc.authStatus(sess.token),
      ipc.getBusinessProfile(),
    ]);
    setStatus(s);
    setProfile(p);
    setTheme(p.theme);
    resolveDomTheme(p.theme);
  }, []);

  const queryClient = useQueryClient();
  const logout = useCallback(async () => {
    if (session?.token) {
      try {
        await ipc.logout(session.token);
      } catch {
        // ignore
      }
    }
    setAuthToken(null);
    setSession(null);
    setProfile(null);
    queryClient.clear();
    const s = await ipc.authStatus();
    setStatus(s);
  }, [session, queryClient]);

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
