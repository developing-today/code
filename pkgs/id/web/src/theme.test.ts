import { afterEach, describe, expect, it, vi } from "vitest";
import { initTheme, setTheme, syncThemeButtons } from "./theme";

function captureThemeKeydownHandler(): (event: KeyboardEvent) => void {
  let handler: ((event: KeyboardEvent) => void) | undefined;
  vi.spyOn(document, "addEventListener").mockImplementation(((
    type: string,
    listener: EventListenerOrEventListenerObject,
  ) => {
    if (type === "keydown") {
      handler = listener as (event: KeyboardEvent) => void;
    }
  }) as typeof document.addEventListener);

  initTheme();
  if (!handler) throw new Error("theme keydown handler was not registered");
  return handler;
}

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
  document.documentElement.removeAttribute("data-theme");
});

describe("initTheme Alt+T shortcut", () => {
  it.each([
    ["t", "normal T"],
    ["†", "macOS Option+T"],
    ["ˇ", "macOS Option+Shift+T"],
    ["T", "Shift/CapsLock T"],
  ])("cycles the theme for %s from physical KeyT (%s)", (key) => {
    const handler = captureThemeKeydownHandler();
    const event = new KeyboardEvent("keydown", {
      key,
      code: "KeyT",
      altKey: true,
      cancelable: true,
    });

    handler(event);

    expect(event.defaultPrevented).toBe(true);
    expect(document.documentElement.getAttribute("data-theme")).toBe("arch");
  });

  it("advances the rendered theme when storage already contains the next theme", () => {
    const handler = captureThemeKeydownHandler();
    expect(document.documentElement.getAttribute("data-theme")).toBe("sneak");

    for (const [stored, expected] of [
      ["arch", "arch"],
      ["sneak", "mech"],
      ["arch", "sneak"],
    ]) {
      localStorage.setItem("id-theme", stored);
      const event = new KeyboardEvent("keydown", { code: "KeyT", altKey: true, cancelable: true });
      handler(event);
      expect(event.defaultPrevented).toBe(true);
      expect(document.documentElement.getAttribute("data-theme")).toBe(expected);
      expect(localStorage.getItem("id-theme")).toBe(expected);
    }
  });

  it("does not intercept plain t without Alt", () => {
    const handler = captureThemeKeydownHandler();
    const event = new KeyboardEvent("keydown", {
      key: "t",
      code: "KeyT",
      cancelable: true,
    });

    handler(event);

    expect(event.defaultPrevented).toBe(false);
    expect(document.documentElement.getAttribute("data-theme")).toBe("sneak");
  });

  it("does not intercept Alt with a different physical key", () => {
    const handler = captureThemeKeydownHandler();
    const event = new KeyboardEvent("keydown", {
      key: "a",
      code: "KeyA",
      altKey: true,
      cancelable: true,
    });

    handler(event);

    expect(event.defaultPrevented).toBe(false);
    expect(document.documentElement.getAttribute("data-theme")).toBe("sneak");
  });
});

// Oracle: the current tab owns its theme. Every group indicates the same
// selection after a storage failure, keyboard change and SPA replacement.
it("keeps controls and the page usable when storage is denied", () => {
  const blocked = () => {
    throw new DOMException("Storage denied", "SecurityError");
  };
  vi.stubGlobal("localStorage", { getItem: blocked, setItem: blocked });
  try {
    const buttons = ["sneak", "arch", "mech"]
      .map((theme) => `<button class="theme-btn" data-theme="${theme}"></button>`)
      .join("");
    document.body.innerHTML = buttons;
    const handler = captureThemeKeydownHandler();
    expect(document.querySelector("[aria-pressed=true]")?.getAttribute("data-theme")).toBe("sneak");
    setTheme("arch");
    document.body.innerHTML = buttons + buttons;
    syncThemeButtons();
    expect(document.querySelectorAll('[data-theme="arch"][aria-pressed=true]')).toHaveLength(2);
    handler(new KeyboardEvent("keydown", { code: "KeyT", altKey: true }));
    expect(document.querySelectorAll('[data-theme="mech"][aria-pressed=true]')).toHaveLength(2);
    expect(document.querySelectorAll("[aria-pressed=false]")).toHaveLength(4);
  } finally {
    document.body.replaceChildren();
    vi.unstubAllGlobals();
  }
});
