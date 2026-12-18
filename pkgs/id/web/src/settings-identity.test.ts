import { describe, expect, it } from "vitest";
import { clientIdForDisplay } from "./settings-identity";

describe("clientIdForDisplay", () => {
  it("prefers the in-memory identity", () => {
    expect(clientIdForDisplay("abcd1234", "ffff0000")).toBe("abcd1234");
  });

  it("falls back to the persisted identity (stable across navigation)", () => {
    expect(clientIdForDisplay(null, "ffff0000")).toBe("ffff0000");
    expect(clientIdForDisplay(undefined, "ffff0000")).toBe("ffff0000");
  });

  it("never renders a missing or all-zeros id (#1792: 'shows 0s')", () => {
    expect(clientIdForDisplay(null, null)).toBe("Not registered yet");
    expect(clientIdForDisplay("", "")).toBe("Not registered yet");
    expect(clientIdForDisplay("0", null)).toBe("Not registered yet");
    expect(clientIdForDisplay("0000000000000000", null)).toBe("Not registered yet");
  });
});

import {
  EDITOR_PREFERENCES_STORAGE_KEY,
  loadEditorPreferences,
  saveEditorPreferences,
  type EditorPreferences,
} from "./settings-identity";

// Oracle: #26267 acceptance — changing each preference in the settings
// panel takes effect immediately and survives reload; persistence is
// what these tests pin (the panel wiring lives in main.ts).

function mapStorage(initial: Record<string, string> = {}) {
  const store = new Map(Object.entries(initial));
  return {
    store,
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => void store.set(k, v),
  };
}

describe("editor preferences persistence (#26267)", () => {
  it("defaults to wrap on, the custom cursor, and the stored theme", () => {
    const prefs = loadEditorPreferences(mapStorage());
    expect(prefs.wrap).toBe(true);
    expect(prefs.cursor).toBe("custom");
    expect(["sneak", "arch", "mech"]).toContain(prefs.theme);
  });

  it("round-trips a full record through storage (survives reload)", () => {
    const storage = mapStorage();
    const wanted: EditorPreferences = { theme: "mech", wrap: false, cursor: "native" };
    saveEditorPreferences(wanted, storage);
    expect(storage.store.get(EDITOR_PREFERENCES_STORAGE_KEY)).toBe(JSON.stringify(wanted));
    expect(loadEditorPreferences(storage)).toEqual(wanted);
  });

  it("validates each field independently and merges over defaults", () => {
    const storage = mapStorage({
      [EDITOR_PREFERENCES_STORAGE_KEY]: JSON.stringify({
        theme: "banana",
        wrap: false,
        cursor: "blink",
      }),
    });
    const prefs = loadEditorPreferences(storage);
    expect(prefs.wrap).toBe(false); // the one valid field survives
    expect(["sneak", "arch", "mech"]).toContain(prefs.theme);
    expect(prefs.cursor).toBe("custom");
  });

  it("falls back to defaults on corrupt JSON, non-object JSON, and throwing storage", () => {
    const corrupt = mapStorage({ [EDITOR_PREFERENCES_STORAGE_KEY]: "{not json" });
    expect(loadEditorPreferences(corrupt).wrap).toBe(true);
    const scalar = mapStorage({ [EDITOR_PREFERENCES_STORAGE_KEY]: "42" });
    expect(loadEditorPreferences(scalar).wrap).toBe(true);
    const throwing = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    };
    expect(loadEditorPreferences(throwing).cursor).toBe("custom");
    expect(() =>
      saveEditorPreferences({ theme: "arch", wrap: true, cursor: "custom" }, throwing),
    ).not.toThrow();
    expect(loadEditorPreferences(null).wrap).toBe(true);
  });
});
