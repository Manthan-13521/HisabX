/** Diagnostic build only: record response shape and a digest, never arguments or values. */
import type { invoke as Invoke } from "@tauri-apps/api/core";

type Event = { command: string; status: "resolved" | "rejected"; startedAtMs: number; elapsedMs: number; responseType?: string; responseSha256?: string; code?: string };
declare global { interface Window { __HISAB_QA_IPC__?: Event[] } }

export function instrumentInvoke(original: typeof Invoke): typeof Invoke {
  return async function<T>(command: string, args?: Parameters<typeof Invoke>[1], options?: Parameters<typeof Invoke>[2]): Promise<T> {
    const start = performance.now();
    const startedAtMs = performance.timeOrigin + start;
    const record = (event: Event) => {
      const events = window.__HISAB_QA_IPC__ ??= [];
      events.push(event);
    };
    try {
      const result = await original<T>(command, args, options);
      const event: Event = { command, status: "resolved", startedAtMs, elapsedMs: performance.now() - start, responseType: result === null ? "null" : Array.isArray(result) ? "array" : typeof result };
      // Hashing happens only after a successful response; telemetry errors never change IPC semantics.
      try {
        const encoded = new TextEncoder().encode(JSON.stringify(result) ?? "undefined");
        const hash = await crypto.subtle.digest("SHA-256", encoded);
        event.responseSha256 = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join("");
        record(event);
      } catch { console.error("HISAB_QA_IPC_TELEMETRY_FAILURE"); }
      return result;
    } catch (error) {
      let code = "UNSTRUCTURED_ERROR";
      try { const parsed = JSON.parse(String(error)); if (typeof parsed.code === "string") code = parsed.code; } catch { /* No raw error or credentials recorded. */ }
      try { record({ command, status: "rejected", startedAtMs, elapsedMs: performance.now() - start, code }); }
      catch { console.error("HISAB_QA_IPC_TELEMETRY_FAILURE"); }
      throw error;
    }
  };
}
