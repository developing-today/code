import { afterEach, describe, expect, it, vi } from "vitest";
import {
  IDENTITY_EXPIRY_WARNING_WINDOW_MS,
  IDENTITY_REFRESH_INTERVAL_MS,
  IDENTITY_SESSION_TTL_MS,
  isSessionExpired,
  isSessionExpiryWarningDue,
  sessionExpiryMs,
  sessionTimeToExpiryMs,
} from "./identity-session";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  localStorage.clear();
  vi.resetModules();
});

// Oracle: identity_me_handler rejects an invalid token with 401 only.
// Other failures must not create a new client or lose the active name.
describe("browser identity session", () => {
  it.each([403, 404, 429, 500, 503])("preserves the active identity on HTTP %i", async (status) => {
    const { ensureIdentity, saveIdentity } = await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    const fetch = vi.fn().mockResolvedValue({ ok: false, status });
    vi.stubGlobal("fetch", fetch);
    expect(await ensureIdentity()).toEqual({ token: "t1", clientId: "c1", name: "Lee" });
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("replaces an expired identity on an explicit 401", async () => {
    const { ensureIdentity, saveIdentity } = await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    const fetch = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, status: 401 })
      .mockResolvedValueOnce({
        ok: true,
        json: async () => ({ token: "t2", client_id: "c2", name: null }),
      });
    vi.stubGlobal("fetch", fetch);
    expect(await ensureIdentity()).toEqual({ token: "t2", clientId: "c2", name: null });
    expect(localStorage.getItem("id_identity_token")).toBe("t2");
    expect(localStorage.getItem("id_identity_client_id")).toBe("c2");
    expect(localStorage.getItem("id_identity_name")).toBeNull();
  });

  it("registers once and keeps a complete session with unavailable storage", async () => {
    const { ensureIdentity, getStoredIdentity, needsRefresh, isTemporaryIdentity } = await import("./identity-session");
    const fetch = vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ token: "t1", client_id: "c1", name: "Lee" }),
    });
    vi.stubGlobal("localStorage", {
      getItem() {
        throw new DOMException("Storage denied", "SecurityError");
      },
    });
    vi.stubGlobal("fetch", fetch);
    expect(await ensureIdentity()).toEqual({ token: "t1", clientId: "c1", name: "Lee" });
    expect(getStoredIdentity()).toEqual({ token: "t1", clientId: "c1", name: "Lee" });
    expect(needsRefresh()).toBe(false);
    expect(isTemporaryIdentity()).toBe(true);
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("never persists an old token paired with a new client when a write fails", async () => {
    const { saveIdentity, getStoredIdentity } = await import("./identity-session");
    saveIdentity("old", "A", "Lee");
    const storage = localStorage;
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => storage.getItem(key),
      removeItem: (key: string) => storage.removeItem(key),
      setItem(key: string, value: string) {
        if (key === "id_identity_token") throw new DOMException("Full", "QuotaExceededError");
        storage.setItem(key, value);
      },
    });
    saveIdentity("new", "B", null);
    expect(getStoredIdentity()).toEqual({ token: "new", clientId: "B", name: null });
    expect(storage.getItem("id_identity_token")).toBeNull();
  });

  it("distinguishes a failed name removal from a confirmed anonymous name", async () => {
    const { saveIdentity, getStoredIdentity, updateDisplayName } = await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    const fetch = vi
      .fn()
      .mockResolvedValueOnce({ ok: false, status: 500 })
      .mockResolvedValueOnce({
        ok: true,
        json: async () => ({ name: null }),
      });
    vi.stubGlobal("fetch", fetch);
    expect(await updateDisplayName("t1", null)).toBeNull();
    expect(getStoredIdentity()?.name).toBe("Lee");
    expect(await updateDisplayName("t1", null)).toEqual({ name: null });
    expect(getStoredIdentity()?.name).toBeNull();
  });
});

// Oracle: the server token lifetime (identity.rs, 30 days from the
// token's creation, reset by every successful validation). The stored
// refreshed-at stamp is written when a fresh token is saved, so expiry
// is stamp + TTL and the warning window is its final stretch.
describe("session expiry warning window", () => {
  const refreshedAt = 1_700_000_000_000;
  const expiry = refreshedAt + IDENTITY_SESSION_TTL_MS;

  it("derives the expiry instant from the refreshed-at stamp", () => {
    expect(sessionExpiryMs(refreshedAt)).toBe(expiry);
    expect(sessionExpiryMs(null)).toBeNull();
    expect(sessionTimeToExpiryMs(refreshedAt, refreshedAt)).toBe(IDENTITY_SESSION_TTL_MS);
    expect(sessionTimeToExpiryMs(expiry, refreshedAt)).toBe(0);
    expect(sessionTimeToExpiryMs(expiry + 1, refreshedAt)).toBe(-1);
  });

  it("does not warn when the session is not near expiry", () => {
    expect(isSessionExpiryWarningDue(refreshedAt, refreshedAt)).toBe(false);
    expect(isSessionExpiryWarningDue(expiry - IDENTITY_EXPIRY_WARNING_WINDOW_MS - 1, refreshedAt)).toBe(false);
  });

  it("warns from the window boundary until expiry, and not after", () => {
    expect(isSessionExpiryWarningDue(expiry - IDENTITY_EXPIRY_WARNING_WINDOW_MS, refreshedAt)).toBe(true);
    expect(isSessionExpiryWarningDue(expiry - 1, refreshedAt)).toBe(true);
    expect(isSessionExpiryWarningDue(expiry, refreshedAt)).toBe(false);
    expect(isSessionExpiryWarningDue(expiry + 60_000, refreshedAt)).toBe(false);
  });

  it("never warns without a usable stamp", () => {
    expect(isSessionExpiryWarningDue(expiry - 1, null)).toBe(false);
    expect(isSessionExpiryWarningDue(expiry - 1, Number.NaN)).toBe(false);
  });

  it("reads the stored stamp for the combined status", async () => {
    const { saveIdentity, sessionExpiryStatus } = await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    const status = sessionExpiryStatus(Date.now());
    expect(status.expiresAtMs).not.toBeNull();
    expect(status.timeToExpiryMs).toBeGreaterThan(IDENTITY_SESSION_TTL_MS - 60_000);
    expect(status.warningDue).toBe(false);
  });

  it("refreshSession revalidates through the existing flow without navigation", async () => {
    const { refreshSession, saveIdentity } = await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    const fetch = vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ token: "t2", client_id: "c1", name: "Lee" }),
    });
    vi.stubGlobal("fetch", fetch);
    expect(await refreshSession()).toEqual({ token: "t2", clientId: "c1", name: "Lee" });
    expect(localStorage.getItem("id_identity_token")).toBe("t2");
  });

  it("rejects non-positive refreshed-at stamps and non-finite clocks", () => {
    expect(IDENTITY_REFRESH_INTERVAL_MS).toBe(24 * 60 * 60 * 1000);
    expect(sessionExpiryMs(0)).toBeNull();
    expect(sessionExpiryMs(-1)).toBeNull();
    expect(sessionExpiryMs(Number.NEGATIVE_INFINITY)).toBeNull();
    expect(sessionTimeToExpiryMs(Number.NaN, refreshedAt)).toBeNull();
    expect(sessionTimeToExpiryMs(Number.POSITIVE_INFINITY, refreshedAt)).toBeNull();
    expect(isSessionExpired(expiry - 1, refreshedAt)).toBe(false);
    expect(isSessionExpired(expiry, refreshedAt)).toBe(true);
    expect(isSessionExpired(expiry + 1, refreshedAt)).toBe(true);
    expect(isSessionExpired(expiry, null)).toBe(false);
    expect(isSessionExpired(Number.NaN, refreshedAt)).toBe(false);
  });

  it("clearStoredIdentity clears both localStorage and restricted-WebView fallback state", async () => {
    const { clearStoredIdentity, getStoredIdentity, isTemporaryIdentity, saveIdentity, storedRefreshedAtMs } =
      await import("./identity-session");
    saveIdentity("t1", "c1", "Lee");
    expect(getStoredIdentity()).toEqual({ token: "t1", clientId: "c1", name: "Lee" });
    clearStoredIdentity();
    expect(getStoredIdentity()).toBeNull();
    expect(storedRefreshedAtMs()).toBeNull();
    expect(localStorage.getItem("id_identity_token")).toBeNull();
    expect(localStorage.getItem("id_identity_client_id")).toBeNull();
    expect(localStorage.getItem("id_identity_name")).toBeNull();
    expect(localStorage.getItem("id_identity_refreshed_at")).toBeNull();

    vi.stubGlobal("localStorage", {
      getItem() {
        throw new DOMException("Storage denied", "SecurityError");
      },
      setItem() {
        throw new DOMException("Storage denied", "SecurityError");
      },
      removeItem() {
        throw new DOMException("Storage denied", "SecurityError");
      },
    });
    saveIdentity("t2", "c2", "Temp");
    expect(isTemporaryIdentity()).toBe(true);
    clearStoredIdentity();
    expect(isTemporaryIdentity()).toBe(false);
    expect(getStoredIdentity()).toBeNull();
  });

  it("retries /api/identity/me once on timeout and preserves stored identity", async () => {
    vi.useFakeTimers();
    try {
      const { ensureIdentity, saveIdentity } = await import("./identity-session");
      saveIdentity("t1", "c1", "Lee");
      const fetchMock = vi.fn(
        (_input: RequestInfo | URL, init?: RequestInit) =>
          new Promise<Response>((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
          }),
      );
      vi.stubGlobal("fetch", fetchMock);
      const pending = ensureIdentity();
      await vi.advanceTimersByTimeAsync(20_000);
      expect(await pending).toEqual({ token: "t1", clientId: "c1", name: "Lee" });
      expect(fetchMock).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("never retries POST /api/identity/register or /api/identity/name on timeout", async () => {
    vi.useFakeTimers();
    try {
      const { ensureIdentity, saveIdentity, getStoredIdentity, updateDisplayName } = await import("./identity-session");
      const fetchMock = vi.fn(
        (_input: RequestInfo | URL, init?: RequestInit) =>
          new Promise<Response>((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
          }),
      );
      vi.stubGlobal("fetch", fetchMock);
      const regPending = ensureIdentity();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(await regPending).toBeNull();
      expect(fetchMock).toHaveBeenCalledTimes(1);

      saveIdentity("t1", "c1", "Lee");
      const namePending = updateDisplayName("t1", "Kim");
      await vi.advanceTimersByTimeAsync(10_000);
      expect(await namePending).toBeNull();
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(getStoredIdentity()?.name).toBe("Lee");
    } finally {
      vi.useRealTimers();
    }
  });
});
