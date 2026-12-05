import { beforeEach, expect, test, vi } from "vitest";
import { instrumentInvoke } from "../src/lib/qaIpc";
import type { invoke } from "@tauri-apps/api/core";

beforeEach(() => { delete window.__HISAB_QA_IPC__; });

test("diagnostic IPC preserves rejection and records only structured error code", async () => {
  const error = JSON.stringify({ code: "UNAUTHORIZED", message: "private response text" });
  const original = vi.fn().mockRejectedValue(error) as unknown as typeof invoke;
  await expect(instrumentInvoke(original)("cmd_test", { token: "private-session" })).rejects.toBe(error);
  expect(window.__HISAB_QA_IPC__).toHaveLength(1);
  expect(window.__HISAB_QA_IPC__![0]).toMatchObject({ command: "cmd_test", status: "rejected", code: "UNAUTHORIZED" });
  expect(JSON.stringify(window.__HISAB_QA_IPC__ ?? [])).not.toContain("private-session");
  expect(JSON.stringify(window.__HISAB_QA_IPC__ ?? [])).not.toContain("private response text");
});

test("telemetry digest failure never turns a successful IPC into failure", async () => {
  const value = { privateValue: "synthetic-business-secret" };
  const original = vi.fn().mockResolvedValue(value) as unknown as typeof invoke;
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const digest = vi.spyOn(crypto.subtle, "digest").mockRejectedValue(new Error("test failure"));
  try {
    await expect(instrumentInvoke(original)("cmd_test")).resolves.toBe(value);
    expect(error).toHaveBeenCalledWith("HISAB_QA_IPC_TELEMETRY_FAILURE");
    expect(JSON.stringify(window.__HISAB_QA_IPC__ ?? [])).not.toContain("synthetic-business-secret");
  } finally { digest.mockRestore(); error.mockRestore(); }
});

test("diagnostic successful response records only type and digest", async () => {
  const value = { token: "synthetic-private-token", amountPaise: 12550 };
  const original = vi.fn().mockResolvedValue(value) as unknown as typeof invoke;
  const digest = vi.spyOn(crypto.subtle, "digest").mockResolvedValue(new Uint8Array(32).buffer);
  try {
    await expect(instrumentInvoke(original)("cmd_test", { password: "synthetic-password" })).resolves.toBe(value);
    expect(window.__HISAB_QA_IPC__![0]).toMatchObject({ command: "cmd_test", status: "resolved", responseType: "object", responseSha256: "00".repeat(32) });
    const logged = JSON.stringify(window.__HISAB_QA_IPC__);
    expect(logged).not.toContain("synthetic-private-token");
    expect(logged).not.toContain("synthetic-password");
    expect(logged).not.toContain("12550");
  } finally { digest.mockRestore(); }
});
