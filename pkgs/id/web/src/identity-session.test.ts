import { afterEach, describe, expect, it, vi } from "vitest";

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
