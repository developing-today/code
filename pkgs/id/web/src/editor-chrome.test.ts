import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  CHROME_COLLAPSED_CLASS,
  CHROME_STORAGE_KEY,
  chromeStateAfter,
  initEditorChrome,
  loadChromePreference,
  saveChromePreference,
} from "./editor-chrome";

// Oracle: #26242 acceptance — on an editor page the chrome collapses to
// a slim bar after idle/pointer-leave, reappears on hover/focus, never
// traps keyboard focus, and the explicit toggle preference persists.

describe("chromeStateAfter (collapse/expand transitions)", () => {
  it("collapses on idle, pointer-leave and focus-out", () => {
    expect(chromeStateAfter("expanded", "idle")).toBe("collapsed");
    expect(chromeStateAfter("expanded", "pointer-leave")).toBe("collapsed");
    expect(chromeStateAfter("expanded", "focus-out")).toBe("collapsed");
  });

  it("expands on pointer-enter and focus-in, from either state", () => {
    expect(chromeStateAfter("collapsed", "pointer-enter")).toBe("expanded");
    expect(chromeStateAfter("collapsed", "focus-in")).toBe("expanded");
    expect(chromeStateAfter("expanded", "pointer-enter")).toBe("expanded");
    expect(chromeStateAfter("expanded", "focus-in")).toBe("expanded");
  });

  it("toggle flips the state", () => {
    expect(chromeStateAfter("expanded", "toggle")).toBe("collapsed");
    expect(chromeStateAfter("collapsed", "toggle")).toBe("expanded");
  });
});

describe("chrome preference persistence", () => {
  it("round-trips through storage under the editor settings key", () => {
    const store = new Map<string, string>();
    const storage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
    };
    saveChromePreference(storage, "collapsed");
    expect(store.get(CHROME_STORAGE_KEY)).toBe("collapsed");
    expect(loadChromePreference(storage)).toBe("collapsed");
    saveChromePreference(storage, "expanded");
    expect(loadChromePreference(storage)).toBe("expanded");
  });

  it("ignores junk values and survives a throwing storage", () => {
    const junk = { getItem: () => "banana" };
    expect(loadChromePreference(junk)).toBeNull();
    const throwing = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    };
    expect(loadChromePreference(throwing)).toBeNull();
    expect(() => saveChromePreference(throwing, "collapsed")).not.toThrow();
    expect(loadChromePreference(null)).toBeNull();
  });
});

function buildPage(): HTMLElement {
  document.body.innerHTML = `
    <div class="editor-page">
      <div class="editor-inline-header" id="editor-header"><button id="hdr-btn">h</button></div>
      <div class="editor-wrapper"><div id="editor"></div></div>
      <div class="editor-inline-footer"><a href="#" id="ftr-link">f</a></div>
    </div>`;
  return document.querySelector(".editor-page") as HTMLElement;
}

describe("initEditorChrome (DOM wiring)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("starts expanded, collapses after the idle delay, expands on hover", () => {
    const page = buildPage();
    const chrome = initEditorChrome(page, { idleMs: 1000 });
    expect(chrome.state).toBe("expanded");
    expect(page.classList.contains(CHROME_COLLAPSED_CLASS)).toBe(false);

    vi.advanceTimersByTime(1000);
    expect(chrome.state).toBe("collapsed");
    expect(page.classList.contains(CHROME_COLLAPSED_CLASS)).toBe(true);
    expect(page.dataset.chromeState).toBe("collapsed");

    page.querySelector(".editor-inline-header")!.dispatchEvent(new Event("pointerenter"));
    expect(chrome.state).toBe("expanded");
    expect(page.classList.contains(CHROME_COLLAPSED_CLASS)).toBe(false);
    chrome.destroy();
  });

  it("never collapses while focus is inside the chrome (no focus trap)", () => {
    const page = buildPage();
    const chrome = initEditorChrome(page, { idleMs: 1000 });
    const hdrBtn = document.getElementById("hdr-btn") as HTMLElement;
    hdrBtn.focus();
    hdrBtn.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    vi.advanceTimersByTime(5000);
    expect(chrome.state).toBe("expanded");
    chrome.destroy();
  });

  it("does not expand collapsed chrome when focus moves inside the editor", () => {
    const page = buildPage();
    const editor = page.querySelector("#editor") as HTMLElement;
    const img = document.createElement("figure");
    img.tabIndex = 0;
    editor.appendChild(img);

    const chrome = initEditorChrome(page, { idleMs: 1000 });
    vi.advanceTimersByTime(1000);
    expect(chrome.state).toBe("collapsed");
    expect(page.classList.contains(CHROME_COLLAPSED_CLASS)).toBe(true);

    img.focus();
    img.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    expect(chrome.state).toBe("collapsed");
    expect(page.classList.contains(CHROME_COLLAPSED_CLASS)).toBe(true);
    chrome.destroy();
  });

  it("Alt+H toggles and persists the explicit preference", () => {
    const page = buildPage();
    const chrome = initEditorChrome(page, { idleMs: 1000 });
    page.dispatchEvent(new KeyboardEvent("keydown", { key: "h", altKey: true, bubbles: true }));
    expect(chrome.state).toBe("collapsed");
    expect(localStorage.getItem(CHROME_STORAGE_KEY)).toBe("collapsed");
    // The persisted preference wins on the next page init.
    chrome.destroy();
    const again = initEditorChrome(page, { idleMs: 1000 });
    expect(again.state).toBe("collapsed");
    again.destroy();
  });

  it("is idempotent per page element", () => {
    const page = buildPage();
    const a = initEditorChrome(page, { idleMs: 1000 });
    const b = initEditorChrome(page, { idleMs: 1000 });
    expect(a).toBe(b);
    a.destroy();
  });
});
