import { recordRecentSearch } from "./home";

/**
 * Current file-list query params: search + show-deleted + the #4973
 * sort/origin controls. Every partial refresh (search debounce,
 * show-deleted toggle, tag WebSocket events) must carry all of them, or
 * the refresh silently drops the sort order and origin filter while the
 * controls still show them selected (Codex review, PR #5191).
 */
function currentFileListParams(): URLSearchParams {
  const searchInput = document.getElementById("file-search") as HTMLInputElement | null;
  const showDeletedCheckbox = document.getElementById("show-deleted") as HTMLInputElement | null;
  const sortSelect = document.getElementById("file-sort") as HTMLSelectElement | null;
  const originInput = document.getElementById("file-origin") as HTMLInputElement | null;
  const params = new URLSearchParams();
  if (searchInput?.value) params.set("search", searchInput.value);
  if (showDeletedCheckbox?.checked) params.set("show_deleted", "true");
  if (sortSelect?.value) params.set("sort", sortSelect.value);
  if (originInput?.value) params.set("origin", originInput.value);
  return params;
}

/** Build a query from the visible controls. Only page and page size come from the pager. */
export function fileListUrl(pager = window.location.search): string {
  const query = currentFileListParams();
  const page = new URL(pager || "/files", window.location.href).searchParams;
  for (const key of ["page", "per_page"]) {
    const value = page.get(key);
    if (value) query.set(key, value);
  }
  const search = query.toString();
  return search ? `/api/files?${search}` : "/api/files";
}

/**
 * Keyboard + screen-reader model for the SSR file list (#26257).
 *
 * The server renders the list as a <ul> of <li class="file-item"> rows
 * (templates.rs), each holding a bulk-select checkbox and a primary
 * link. Before this binding the rows had no keyboard model at all:
 * a keyboard user had to tab through every checkbox and link, and a
 * screen reader got a plain list with no selection state.
 *
 * The binding upgrades the list in place to the ARIA listbox pattern:
 * the <ul> becomes role="listbox", each row role="option" with
 * aria-selected, and a roving tabindex (only the active row is in the
 * tab order). Arrow keys move, Home/End jump, type-ahead selects the
 * next row whose name starts with the typed prefix, and Enter/Space
 * activates the active row's link. An aria-live region announces the
 * current folder and every active-row change. Hidden rows (the
 * show-auto filter sets display:none) are skipped. Returns cleanup.
 */
export function bindFileListKeyboard(): () => void {
  const list = document.querySelector<HTMLElement>("#file-list-content ul");
  if (!list) return () => {};
  const rows = Array.from(list.querySelectorAll<HTMLElement>(".file-item")).filter((row) => {
    if (!row.hidden && row.style.display !== "none") return true;
    row.tabIndex = -1;
    row.setAttribute("aria-selected", "false");
    return false;
  });
  if (rows.length === 0) return () => {};

  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", "Files");

  let live = document.getElementById("file-list-live");
  if (!live) {
    live = document.createElement("div");
    live.id = "file-list-live";
    live.setAttribute("aria-live", "polite");
    live.setAttribute("role", "status");
    live.className = "sr-only";
    list.before(live);
  }
  const folder = window.location.pathname || "/";
  const announce = (message: string): void => {
    if (live) live.textContent = message;
  };

  let active = -1;
  const applyActive = (index: number, focus: boolean): void => {
    const next = Math.max(0, Math.min(index, rows.length - 1));
    if (active < 0) {
      // Establish listbox state once; later moves only touch the two active rows.
      rows.forEach((row, i) => {
        row.setAttribute("role", "option");
        row.setAttribute("aria-selected", String(i === next));
        row.tabIndex = i === next ? 0 : -1;
      });
      active = next;
    } else if (active !== next) {
      rows[active].setAttribute("aria-selected", "false");
      rows[active].tabIndex = -1;
      active = next;
      rows[active].setAttribute("aria-selected", "true");
      rows[active].tabIndex = 0;
    }
    const name = rows[active].getAttribute("data-name") ?? "";
    announce(`${folder}: ${name}, ${active + 1} of ${rows.length}`);
    if (focus) rows[active].focus();
  };

  let typeBuffer = "";
  let typeTimer: ReturnType<typeof setTimeout> | undefined;
  const typeAhead = (key: string): void => {
    typeBuffer += key.toLowerCase();
    clearTimeout(typeTimer);
    typeTimer = setTimeout(() => {
      typeBuffer = "";
    }, 500);
    for (let step = 1; step <= rows.length; step++) {
      const i = (active + step) % rows.length;
      const name = (rows[i].getAttribute("data-name") ?? "").toLowerCase();
      if (name.startsWith(typeBuffer)) {
        applyActive(i, true);
        return;
      }
    }
  };

  const onKeydown = (event: KeyboardEvent): void => {
    const target = event.target as HTMLElement | null;
    // Leave the checkbox and link to their native keyboard behaviour;
    // the listbox keys operate when the row itself holds focus.
    if (target && target !== rows[active] && !rows.includes(target as HTMLElement)) return;
    if (target instanceof HTMLInputElement || target instanceof HTMLAnchorElement) return;
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        applyActive(active + 1, true);
        break;
      case "ArrowUp":
        event.preventDefault();
        applyActive(active - 1, true);
        break;
      case "Home":
        event.preventDefault();
        applyActive(0, true);
        break;
      case "End":
        event.preventDefault();
        applyActive(rows.length - 1, true);
        break;
      case "Enter":
      case " ": {
        event.preventDefault();
        rows[active].querySelector<HTMLAnchorElement>("a")?.click();
        break;
      }
      default:
        if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) typeAhead(event.key);
    }
  };

  const onFocusIn = (event: FocusEvent): void => {
    const row = (event.target as HTMLElement | null)?.closest?.(".file-item");
    const index = row ? rows.indexOf(row as HTMLElement) : -1;
    if (index >= 0 && index !== active) applyActive(index, false);
  };

  // Keep the current row when revealing extra files before it. If the
  // selected row was hidden, the first visible option becomes the Tab stop.
  applyActive(
    rows.findIndex((row) => row.getAttribute("aria-selected") === "true"),
    false,
  );
  list.addEventListener("keydown", onKeydown);
  list.addEventListener("focusin", onFocusIn);
  return () => {
    clearTimeout(typeTimer);
    list.removeEventListener("keydown", onKeydown);
    list.removeEventListener("focusin", onFocusIn);
  };
}

/**
 * Keep filtering and the keyboard model in sync for the lifetime of one
 * files page. The checkbox survives partial swaps, but the list does not.
 */
export function bindFileRows() {
  const content = document.getElementById("file-list-content");
  if (!content) return;
  const showAuto = document.querySelector<HTMLInputElement>("#show-auto");
  let unbind: (() => void) | undefined;
  const refresh = () => {
    unbind?.();
    const items = content.querySelectorAll<HTMLElement>(".file-item");
    let hiddenCount = 0;
    for (const item of items) {
      if (showAuto && (item.dataset.kind === "auto" || item.dataset.kind === "archive")) {
        item.style.display = showAuto.checked ? "" : "none";
        if (!showAuto.checked) hiddenCount++;
      }
    }
    // A page of only automatic files otherwise appears blank, even though
    // the pager counts them. Keep the pager usable and explain the filter.
    content.querySelector("[data-files-filtered]")?.remove();
    if (hiddenCount > 0 && hiddenCount === items.length) {
      const notice = document.createElement("p");
      notice.dataset.filesFiltered = "";
      notice.setAttribute("role", "status");
      notice.textContent = "All files on this page are hidden. Turn on “show auto/archive” to see them.";
      content.prepend(notice);
      content.querySelector("#file-list-live")?.remove();
    }
    unbind = bindFileListKeyboard();
  };
  showAuto?.addEventListener("change", refresh);
  refresh();
  return {
    refresh,
    dispose() {
      showAuto?.removeEventListener("change", refresh);
      unbind?.();
    },
  };
}

/** Pager links from SSR have no href. Make them reachable with Tab and Enter. */
export function hydratePager(): void {
  for (const link of document.querySelectorAll<HTMLAnchorElement>("#file-list-content a[data-page-nav]")) {
    link.href = fileListUrl(link.dataset.pageNav).replace("/api/files", "/files");
  }
}

/** Bind one file page. Return cleanup for any still-pending input debounce. */
export function bindFileSearch(load: (url: string) => void): () => void {
  const input = document.querySelector<HTMLInputElement>("#file-search");
  const deleted = document.querySelector<HTMLInputElement>("#show-deleted");
  const form = document.querySelector<HTMLFormElement>("#file-filter form");
  let timer: ReturnType<typeof setTimeout> | undefined;

  function cancel(): void {
    clearTimeout(timer);
  }
  function search(fromInput = false): void {
    cancel();
    // Remember settled searches (after the debounce) on this device so
    // the home popular list can rank by them. Toggling show-deleted is
    // not a new search, so it does not refresh the stored query.
    if (fromInput && input) recordRecentSearch(input.value);
    load(fileListUrl(""));
  }
  function schedule(): void {
    cancel();
    timer = setTimeout(() => search(true), 300);
  }
  // Includes paste, dictation, mobile keyboards and native clear buttons.
  const onDeletedChange = (): void => search();
  input?.addEventListener("input", schedule);
  input?.addEventListener("search", schedule);
  deleted?.addEventListener("change", onDeletedChange);
  // The GET form's SSR hidden fields reflect only the initial page.
  function syncFormData(event: FormDataEvent): void {
    const params = currentFileListParams();
    for (const key of ["search", "show_deleted"]) {
      const value = params.get(key);
      if (value) event.formData.set(key, value);
      else event.formData.delete(key);
    }
  }
  form?.addEventListener("formdata", syncFormData);
  hydratePager();
  return () => {
    cancel();
    input?.removeEventListener("input", schedule);
    input?.removeEventListener("search", schedule);
    deleted?.removeEventListener("change", onDeletedChange);
    form?.removeEventListener("formdata", syncFormData);
  };
}
