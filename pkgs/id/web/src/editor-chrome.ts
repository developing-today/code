/**
 * Auto-collapsing editor page chrome (#26242).
 *
 * TODO.md (pkgs/id) asks for the editor page header to be "smaller and
 * hide it except on hover when on an editor page". This module owns the
 * collapse/expand state machine for the `.editor-page` chrome (the
 * `.editor-inline-header` and `.editor-inline-footer` rendered by
 * templates.rs):
 *
 * - expanded by default;
 * - collapses after an idle delay once the pointer has left the chrome
 *   and focus is outside it;
 * - expands on hover (pointer-enter) or focus-within, so keyboard focus
 *   is never trapped inside hidden chrome;
 * - Alt+H toggles it manually, and the explicit toggle choice is
 *   persisted in localStorage alongside the other editor settings
 *   (theme uses `id-theme`, wrap state is editor-local) under
 *   `id-editor-chrome`.
 *
 * The visual collapse itself lives in editor-compat.css under
 * `.editor-page.editor-chrome-collapsed`; CSS also re-expands the chrome
 * on :hover / :focus-within as a belt-and-braces guarantee that focused
 * controls are visible even between controller events.
 */

export type ChromeState = "expanded" | "collapsed";

export type ChromeEvent = "idle" | "pointer-enter" | "pointer-leave" | "focus-in" | "focus-out" | "toggle";

/** localStorage key for the persisted explicit chrome preference. */
export const CHROME_STORAGE_KEY = "id-editor-chrome";

export const CHROME_COLLAPSED_CLASS = "editor-chrome-collapsed";

/**
 * Pure collapse/expand transition. Pointer and focus events always win
 * over the idle collapse: entering or focusing the chrome expands it,
 * and it only collapses again on idle / leave / focus-out.
 */
export function chromeStateAfter(state: ChromeState, event: ChromeEvent): ChromeState {
  switch (event) {
    case "toggle":
      return state === "expanded" ? "collapsed" : "expanded";
    case "pointer-enter":
    case "focus-in":
      return "expanded";
    case "idle":
    case "pointer-leave":
    case "focus-out":
      return "collapsed";
  }
}

/** Read the persisted explicit preference, if the user ever toggled. */
export function loadChromePreference(storage: Pick<Storage, "getItem"> | null | undefined): ChromeState | null {
  try {
    const stored = storage?.getItem(CHROME_STORAGE_KEY);
    if (stored === "collapsed" || stored === "expanded") return stored;
  } catch {
    // Browser storage is optional; the chrome stays usable without it.
  }
  return null;
}

/** Persist an explicit toggle choice. */
export function saveChromePreference(storage: Pick<Storage, "setItem"> | null | undefined, state: ChromeState): void {
  try {
    storage?.setItem(CHROME_STORAGE_KEY, state);
  } catch {
    // As above: persistence is best-effort.
  }
}

function defaultStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export interface EditorChromeOptions {
  /** Idle delay before the chrome collapses. Default: 2000 ms. */
  idleMs?: number;
  /** Storage override (tests). Defaults to window.localStorage. */
  storage?: Pick<Storage, "getItem" | "setItem"> | null;
}

export interface EditorChromeController {
  readonly state: ChromeState;
  /** Apply one state-machine event (used by the wiring and by tests). */
  handle(event: ChromeEvent): void;
  destroy(): void;
}

/**
 * Wire the state machine to a rendered `.editor-page` element. Returns a
 * controller; calling init twice on the same page returns the existing
 * controller instead of stacking listeners.
 */
export function initEditorChrome(page: HTMLElement, options: EditorChromeOptions = {}): EditorChromeController {
  const existing = (page as unknown as { __editorChrome?: EditorChromeController }).__editorChrome;
  if (existing) return existing;

  const storage = options.storage === undefined ? defaultStorage() : options.storage;
  const idleMs = options.idleMs ?? 2000;

  let state: ChromeState = loadChromePreference(storage) ?? "expanded";
  let pointerInside = false;
  let focusInside = false;
  let idleTimer: ReturnType<typeof setTimeout> | null = null;

  const apply = () => {
    page.classList.toggle(CHROME_COLLAPSED_CLASS, state === "collapsed");
    page.dataset.chromeState = state;
  };

  const clearIdle = () => {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
  };

  const scheduleIdle = () => {
    clearIdle();
    if (pointerInside || focusInside) return;
    idleTimer = setTimeout(() => {
      idleTimer = null;
      handle("idle");
    }, idleMs);
  };

  function handle(event: ChromeEvent): void {
    if (event === "pointer-enter") pointerInside = true;
    if (event === "pointer-leave") pointerInside = false;
    if (event === "focus-in") focusInside = true;
    if (event === "focus-out") focusInside = false;

    const next = chromeStateAfter(state, event);
    if (event === "toggle") {
      // An explicit toggle is a preference: persist it, and do not let
      // a pending idle timer immediately override the user's choice.
      saveChromePreference(storage, next);
      clearIdle();
    }
    state = next;
    apply();
    if (state === "expanded") scheduleIdle();
  }

  const chromeEls = Array.from(page.querySelectorAll<HTMLElement>(".editor-inline-header, .editor-inline-footer"));
  const isInsideChrome = (target: EventTarget | null): boolean =>
    target instanceof Node && chromeEls.some((el) => el.contains(target));
  const onPointerEnter = () => handle("pointer-enter");
  const onPointerLeave = () => handle("pointer-leave");
  const onFocusIn = () => handle("focus-in");
  const onFocusOut = (event: FocusEvent) => {
    if (isInsideChrome(event.relatedTarget)) return;
    handle("focus-out");
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey && (event.key === "h" || event.key === "H")) {
      event.preventDefault();
      handle("toggle");
    }
  };

  for (const el of chromeEls) {
    el.addEventListener("pointerenter", onPointerEnter);
    el.addEventListener("pointerleave", onPointerLeave);
    el.addEventListener("focusin", onFocusIn);
    el.addEventListener("focusout", onFocusOut);
  }
  page.addEventListener("keydown", onKeyDown);

  apply();
  scheduleIdle();

  const controller: EditorChromeController = {
    get state() {
      return state;
    },
    handle,
    destroy() {
      clearIdle();
      for (const el of chromeEls) {
        el.removeEventListener("pointerenter", onPointerEnter);
        el.removeEventListener("pointerleave", onPointerLeave);
        el.removeEventListener("focusin", onFocusIn);
        el.removeEventListener("focusout", onFocusOut);
      }
      page.removeEventListener("keydown", onKeyDown);
      delete (page as unknown as { __editorChrome?: EditorChromeController }).__editorChrome;
    },
  };
  (page as unknown as { __editorChrome?: EditorChromeController }).__editorChrome = controller;
  return controller;
}
