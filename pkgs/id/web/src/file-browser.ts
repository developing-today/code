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
  function search(): void {
    cancel();
    load(fileListUrl(""));
  }
  function schedule(): void {
    cancel();
    timer = setTimeout(search, 300);
  }
  // Includes paste, dictation, mobile keyboards and native clear buttons.
  input?.addEventListener("input", schedule);
  input?.addEventListener("search", schedule);
  deleted?.addEventListener("change", search);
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
    deleted?.removeEventListener("change", search);
    form?.removeEventListener("formdata", syncFormData);
  };
}
