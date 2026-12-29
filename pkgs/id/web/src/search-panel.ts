/**
 * Find/Replace panel for the ProseMirror editor.
 *
 * Provides a custom search UI using prosemirror-search under the hood.
 * Keybindings:
 * - Ctrl+F / Cmd+F: open find panel
 * - Ctrl+H / Cmd+H: open find+replace panel
 * - Escape: close panel
 * - Enter / F3: find next
 * - Shift+Enter / Shift+F3: find previous
 * - ArrowDown / ArrowUp: find next / previous (from the search field)
 * - Tab / Shift+Tab: cycle focus within the open panel
 */

import { keymap } from "prosemirror-keymap";
import {
  findNext,
  findPrev,
  getMatchHighlights,
  getSearchState,
  replaceAll,
  replaceNext,
  SearchQuery,
  search,
  setSearchState,
} from "prosemirror-search";
import type { Command, EditorState } from "prosemirror-state";
import { Plugin } from "prosemirror-state";
import type { EditorView } from "prosemirror-view";

/** Options for creating the search panel plugins. */
export interface SearchPanelOptions {
  /** Container element where the search panel will be rendered. */
  container: HTMLElement;
}

/** State tracking for the search panel DOM. */
interface PanelState {
  panelEl: HTMLElement | null;
  searchInput: HTMLInputElement | null;
  replaceInput: HTMLInputElement | null;
  matchCountEl: HTMLElement | null;
  replaceRow: HTMLElement | null;
  view: EditorView | null;
}

const panelState: PanelState = {
  panelEl: null,
  searchInput: null,
  replaceInput: null,
  matchCountEl: null,
  replaceRow: null,
  view: null,
};

/** Count total matches for display. */
function countMatches(view: EditorView): number {
  const ss = getSearchState(view.state);
  if (!ss || !ss.query.valid) return 0;

  // ⚡ Bolt optimization: Use pre-computed DecorationSet instead of
  // O(N) iterative document traversal. Speeds up large document searches.
  return getMatchHighlights(view.state).find().length;
}

/** Update match count label. */
function updateMatchCount(view: EditorView): void {
  if (!panelState.matchCountEl) return;
  const ss = getSearchState(view.state);
  if (!ss || !ss.query.valid || !ss.query.search) {
    panelState.matchCountEl.textContent = "";
    return;
  }
  const total = countMatches(view);
  panelState.matchCountEl.textContent = total === 0 ? "No results" : `${total} match${total === 1 ? "" : "es"}`;
}

/**
 * True when the search query or the searched range differs between states.
 * Selection-only transactions recreate the search state object, so identity
 * alone is not a reliable signal.
 */
function searchStateChanged(prevState: EditorState, state: EditorState): boolean {
  const prev = getSearchState(prevState);
  const next = getSearchState(state);
  if (!prev || !next) return prev !== next;
  if (!prev.query.eq(next.query)) return true;
  if (!prev.range || !next.range) return prev.range !== next.range;
  return prev.range.from !== next.range.from || prev.range.to !== next.range.to;
}

/** Push current input values into prosemirror-search state. */
function syncQuery(view: EditorView): void {
  const searchText = panelState.searchInput?.value ?? "";
  const replaceText = panelState.replaceInput?.value ?? "";
  const caseCheckbox = panelState.panelEl?.querySelector<HTMLInputElement>("#search-case");
  const regexCheckbox = panelState.panelEl?.querySelector<HTMLInputElement>("#search-regex");

  const query = new SearchQuery({
    search: searchText,
    replace: replaceText,
    caseSensitive: caseCheckbox?.checked ?? false,
    regexp: regexCheckbox?.checked ?? false,
  });

  const tr = setSearchState(view.state.tr, query);
  view.dispatch(tr);
  updateMatchCount(view);
}

/** Create the search panel DOM. */
function createPanel(container: HTMLElement): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "search-panel";
  panel.setAttribute("role", "search");
  panel.setAttribute("aria-label", "Find and replace");

  panel.innerHTML = `
    <div class="search-panel-row">
      <input type="text" id="search-input" class="search-field" placeholder="Find…" aria-label="Find text" autocomplete="off" spellcheck="false" />
      <span class="search-match-count" id="search-match-count" aria-live="polite"></span>
      <button class="search-btn" id="search-prev" title="Previous (Shift+Enter)" aria-label="Find previous">&#x25B2;</button>
      <button class="search-btn" id="search-next" title="Next (Enter)" aria-label="Find next">&#x25BC;</button>
      <label class="search-toggle" title="Case sensitive">
        <input type="checkbox" id="search-case" aria-label="Match case" /><span>Aa</span>
      </label>
      <label class="search-toggle" title="Regular expression">
        <input type="checkbox" id="search-regex" aria-label="Use regular expression" /><span>.*</span>
      </label>
      <button class="search-btn search-close" id="search-close" title="Close (Escape)" aria-label="Close search">&times;</button>
    </div>
    <div class="search-panel-row search-replace-row" id="search-replace-row" style="display:none">
      <input type="text" id="replace-input" class="search-field" placeholder="Replace…" aria-label="Replace with" autocomplete="off" spellcheck="false" />
      <button class="search-btn" id="replace-one" title="Replace" aria-label="Replace match">Replace</button>
      <button class="search-btn" id="replace-all" title="Replace all" aria-label="Replace all matches">All</button>
    </div>
  `;

  container.prepend(panel);
  return panel;
}

/** Focusable controls inside the panel, in DOM order, skipping disabled
 * controls and anything inside a hidden row (e.g. the replace row when
 * only find is open). */
function panelFocusables(panelEl: HTMLElement): HTMLElement[] {
  const selector = "input, button, select, textarea, [tabindex]";
  return Array.from(panelEl.querySelectorAll<HTMLElement>(selector)).filter((el) => {
    if (el instanceof HTMLInputElement || el instanceof HTMLButtonElement) {
      if (el.disabled) return false;
    }
    if (el.getAttribute("tabindex") === "-1") return false;
    // Walk up to the panel: a row hidden with display:none or hidden hides its controls.
    let node: HTMLElement | null = el;
    while (node && node !== panelEl) {
      if (node.hidden || node.style.display === "none") return false;
      if (typeof window !== "undefined" && window.getComputedStyle(node).display === "none") return false;
      node = node.parentElement;
    }
    return true;
  });
}

/**
 * Keep Tab / Shift+Tab cycling inside the open panel (#26284). Without a
 * trap, keyboard focus walks out into the document behind the panel while
 * the panel is still open, and the search flow is no longer operable by
 * keyboard alone. Focus still leaves the panel the moment it closes:
 * Escape restores focus to the editor via closeSearchPanel.
 */
function trapPanelTab(panelEl: HTMLElement, e: KeyboardEvent): void {
  const focusables = panelFocusables(panelEl);
  if (focusables.length === 0) return;
  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const active = document.activeElement as HTMLElement | null;
  if (e.shiftKey) {
    if (active === first || !active || !panelEl.contains(active)) {
      e.preventDefault();
      last.focus();
    }
  } else if (active === last || !active || !panelEl.contains(active)) {
    e.preventDefault();
    first.focus();
  }
}

/** Wire up the search panel event handlers. */
function setupPanelEvents(): void {
  const { panelEl, searchInput, replaceInput } = panelState;
  if (!panelEl || !searchInput) return;

  const view = panelState.view;
  if (!view) return;

  // Leave candidate selection and confirmation to the input method in all three key handlers.
  // Tab cycles within the panel and Escape closes it from any control (#26284).
  panelEl.addEventListener("keydown", (e: KeyboardEvent) => {
    if (e.isComposing) return;
    if (e.key === "Tab") {
      trapPanelTab(panelEl, e);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeSearchPanel(view);
    }
  });

  // Search input: live update on typing
  searchInput.addEventListener("input", () => syncQuery(view));

  // Enter / ArrowDown = next, Shift+Enter / ArrowUp = prev
  searchInput.addEventListener("keydown", (e: KeyboardEvent) => {
    if (e.isComposing) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      findNext(view.state, view.dispatch, view);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      findPrev(view.state, view.dispatch, view);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (e.shiftKey) {
        findPrev(view.state, view.dispatch, view);
      } else {
        findNext(view.state, view.dispatch, view);
      }
    } else if (e.key === "F3") {
      e.preventDefault();
      if (e.shiftKey) {
        findPrev(view.state, view.dispatch, view);
      } else {
        findNext(view.state, view.dispatch, view);
      }
    }
  });

  if (replaceInput) {
    replaceInput.addEventListener("input", () => syncQuery(view));
    replaceInput.addEventListener("keydown", (e: KeyboardEvent) => {
      if (e.isComposing) return;
      if (e.key === "Enter") {
        e.preventDefault();
        replaceNext(view.state, view.dispatch, view);
        updateMatchCount(view);
      }
    });
  }

  // Button clicks
  panelEl.querySelector("#search-prev")?.addEventListener("click", () => {
    findPrev(view.state, view.dispatch, view);
  });
  panelEl.querySelector("#search-next")?.addEventListener("click", () => {
    findNext(view.state, view.dispatch, view);
  });
  panelEl.querySelector("#search-close")?.addEventListener("click", () => {
    closeSearchPanel(view);
  });
  panelEl.querySelector("#replace-one")?.addEventListener("click", () => {
    replaceNext(view.state, view.dispatch, view);
    updateMatchCount(view);
  });
  panelEl.querySelector("#replace-all")?.addEventListener("click", () => {
    replaceAll(view.state, view.dispatch, view);
    updateMatchCount(view);
  });

  // Case/regex toggles
  panelEl.querySelector("#search-case")?.addEventListener("change", () => syncQuery(view));
  panelEl.querySelector("#search-regex")?.addEventListener("change", () => syncQuery(view));
}

/** Open find panel, optionally showing replace. */
function openPanel(view: EditorView, showReplace: boolean): void {
  const container = view.dom.parentElement;
  if (!container) return;

  // The panel is a module singleton bound to one view and container. When
  // the editor is recreated (disconnect / open another file) the old panel
  // is detached with the old container and its handlers still point at the
  // destroyed view — and no production code calls destroySearchPanel() on
  // teardown. Rebind instead of "opening" a detached node (#718).
  if (panelState.panelEl && (panelState.view !== view || panelState.panelEl.parentElement !== container)) {
    destroySearchPanel();
  }

  if (!panelState.panelEl) {
    panelState.panelEl = createPanel(container);
    panelState.searchInput = panelState.panelEl.querySelector("#search-input");
    panelState.replaceInput = panelState.panelEl.querySelector("#replace-input");
    panelState.matchCountEl = panelState.panelEl.querySelector("#search-match-count");
    panelState.replaceRow = panelState.panelEl.querySelector("#search-replace-row");
    panelState.view = view;
    setupPanelEvents();
  }

  panelState.panelEl.style.display = "";

  // Show/hide replace row
  if (panelState.replaceRow) {
    panelState.replaceRow.style.display = showReplace ? "" : "none";
  }

  // Populate search from selection
  const { from, to } = view.state.selection;
  if (from !== to && panelState.searchInput) {
    const selectedText = view.state.doc.textBetween(from, to);
    if (selectedText.length > 0 && !selectedText.includes("\n")) {
      panelState.searchInput.value = selectedText;
    }
  }

  // Closing clears highlights but leaves the fields intact. Restore the
  // visible query and recount against edits made while the panel was closed.
  syncQuery(view);

  // Focus and select all
  panelState.searchInput?.focus();
  panelState.searchInput?.select();
}

/** Close the search panel and clear highlights. */
function closeSearchPanel(view: EditorView): void {
  if (panelState.panelEl) {
    panelState.panelEl.style.display = "none";
  }
  // Clear the search
  const tr = setSearchState(view.state.tr, new SearchQuery({ search: "" }));
  view.dispatch(tr);
  view.focus();
}

/** Command: open find panel. */
const openFind: Command = (_state, _dispatch, view) => {
  if (view) openPanel(view, false);
  return true;
};

/** Command: open find+replace panel. */
const openFindReplace: Command = (_state, _dispatch, view) => {
  if (view) openPanel(view, true);
  return true;
};

/**
 * Plugin that keeps the panel's match count in sync with the document.
 *
 * The count is derived from prosemirror-search's decorations, which the
 * search plugin rebuilds on document and selection changes. Without this
 * hook the label was only refreshed by query/replace actions and went stale
 * while the panel stayed open (#1402).
 */
function createMatchCountPlugin(): Plugin {
  return new Plugin({
    view() {
      return {
        update(updatedView, prevState) {
          // The panel is a singleton bound to one view; ignore other editors
          // and editors whose panel is closed.
          if (!panelState.panelEl || panelState.panelEl.style.display === "none") return;
          if (panelState.view !== updatedView) return;

          // Selection-only transactions rebuild the decorations (to restyle
          // the active match) but cannot change the count, so only recount
          // when the document or the search itself changed.
          if (prevState.doc.eq(updatedView.state.doc) && !searchStateChanged(prevState, updatedView.state)) {
            return;
          }
          updateMatchCount(updatedView);
        },
      };
    },
  });
}

/**
 * Create the search/replace plugins.
 *
 * Returns the prosemirror-search plugin, a keymap plugin for
 * opening/closing the search panel, and a plugin that refreshes the
 * panel's match count when the document or query changes.
 */
export function createSearchPlugins(): Plugin[] {
  return [
    search(),
    keymap({
      "Mod-f": openFind,
      "Mod-h": openFindReplace,
      F3: findNext,
      "Shift-F3": findPrev,
    }),
    createMatchCountPlugin(),
  ];
}

/**
 * Destroy the search panel DOM.
 * Call this when the editor is being destroyed.
 */
export function destroySearchPanel(): void {
  if (panelState.panelEl) {
    panelState.panelEl.remove();
    panelState.panelEl = null;
    panelState.searchInput = null;
    panelState.replaceInput = null;
    panelState.matchCountEl = null;
    panelState.replaceRow = null;
    panelState.view = null;
  }
}
