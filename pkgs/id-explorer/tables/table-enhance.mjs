// Repo-published, zero-dependency, CSP-clean semantic table enhancer.
// Declaratively activates on tables with `[data-table-caps]` containing any of:
//   sortable | resizable | filterable | searchable
// and optional `data-default-sort="<colIndexOrName>:<asc|desc>"`.
// No innerHTML, no eval, no third-party imports.

export const TABLE_CAPABILITIES = Object.freeze([
  "sortable",
  "resizable",
  "filterable",
  "searchable",
]);

const VALID_CAPS = new Set(TABLE_CAPABILITIES);

export function parseTableCaps(raw) {
  const out = new Set();
  const list = Array.isArray(raw)
    ? raw
    : typeof raw === "string"
      ? raw.split(/[\s,]+/)
      : [];
  for (const item of list) {
    const cap = String(item || "").trim().toLowerCase();
    if (VALID_CAPS.has(cap)) out.add(cap);
  }
  return out;
}

export function parseDefaultSort(raw, headers = []) {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const match = trimmed.match(/^(.+?)(?::(asc|desc))?$/i);
  if (!match) return null;
  const target = match[1].trim();
  const dir = (match[2] || "asc").toLowerCase() === "desc" ? "desc" : "asc";
  if (/^\d+$/.test(target)) {
    const index = Number.parseInt(target, 10);
    if (headers.length === 0 || (index >= 0 && index < headers.length)) {
      return { index, dir };
    }
    return null;
  }
  const lower = target.toLowerCase();
  const found = headers.findIndex(
    (h) => String(h || "").trim().toLowerCase() === lower,
  );
  return found >= 0 ? { index: found, dir } : null;
}

export function compareCellValues(a, b, dir = "asc") {
  const sign = dir === "desc" ? -1 : 1;
  const sa = String(a ?? "").trim();
  const sb = String(b ?? "").trim();
  if (sa === sb) return 0;
  const na = Number(sa.replace(/,/g, ""));
  const nb = Number(sb.replace(/,/g, ""));
  if (sa !== "" && sb !== "" && Number.isFinite(na) && Number.isFinite(nb)) {
    return (na < nb ? -1 : 1) * sign;
  }
  return sa.localeCompare(sb, undefined, { numeric: true, sensitivity: "base" }) * sign;
}

export function sortRowEntries(entries, columnIndex, dir = "asc") {
  return entries
    .map((entry, idx) => ({ entry, idx }))
    .sort((left, right) => {
      const cmp = compareCellValues(
        left.entry.cells[columnIndex],
        right.entry.cells[columnIndex],
        dir,
      );
      return cmp !== 0 ? cmp : left.idx - right.idx;
    })
    .map((wrapped) => wrapped.entry);
}

export function filterRowEntries(entries, { query = "", columnFilters = {} } = {}) {
  const q = String(query || "").trim().toLowerCase();
  const colPairs = Object.entries(columnFilters || {})
    .map(([k, v]) => [Number.parseInt(k, 10), String(v || "").trim().toLowerCase()])
    .filter(([idx, val]) => Number.isInteger(idx) && idx >= 0 && val.length > 0);
  return entries.filter((entry) => {
    if (q) {
      const matchedGlobal = entry.cells.some((c) =>
        String(c ?? "").toLowerCase().includes(q),
      );
      if (!matchedGlobal) return false;
    }
    for (const [colIdx, needle] of colPairs) {
      if (!String(entry.cells[colIdx] ?? "").toLowerCase().includes(needle)) {
        return false;
      }
    }
    return true;
  });
}

function cellText(row, colIndex) {
  const cell = row.cells?.[colIndex];
  if (!cell) return "";
  const sortVal = cell.getAttribute?.("data-sort-value");
  return sortVal != null ? sortVal : String(cell.textContent ?? "");
}

function ensureEnhancedStyles(doc) {
  if (!doc?.head || doc.getElementById("id-table-enhance-styles")) return;
  const style = doc.createElement("style");
  style.id = "id-table-enhance-styles";
  style.textContent = [
    ".id-table-toolbar{display:flex;gap:.5rem;align-items:center;margin-bottom:.4rem;flex-wrap:wrap}",
    ".id-table-search{min-width:12rem;padding:.3rem .5rem;border:1px solid currentColor;border-radius:6px;background:transparent;color:inherit;font:inherit}",
    "th.id-table-sortable{cursor:pointer;user-select:none;position:relative;padding-right:1.25rem}",
    "th.id-table-sortable[aria-sort='ascending']::after{content:' ▲';font-size:.75em}",
    "th.id-table-sortable[aria-sort='descending']::after{content:' ▼';font-size:.75em}",
    ".id-table-resize-handle{position:absolute;top:0;right:0;bottom:0;width:8px;cursor:col-resize;touch-action:none}",
    ".id-table-filter-row input{width:100%;min-width:4rem;box-sizing:border-box;padding:.2rem .35rem;font:inherit;font-size:.85em;background:transparent;color:inherit;border:1px solid currentColor;border-radius:4px}",
    "tr.id-table-hidden{display:none!important}",
  ].join("\n");
  doc.head.append(style);
}

export function enhanceTable(table, options = {}) {
  if (!table || typeof table !== "object" || table.dataset?.tableEnhanced === "1") {
    return null;
  }
  const doc = table.ownerDocument || globalThis.document;
  if (!doc?.createElement) return null;
  const caps = parseTableCaps(options.caps ?? table.getAttribute?.("data-table-caps"));
  const defaultSortRaw = options.defaultSort ?? table.getAttribute?.("data-default-sort") ?? "";
  if (caps.size === 0 && !defaultSortRaw) return null;

  let thead = table.tHead || table.querySelector?.("thead") || null;
  let tbody = table.tBodies?.[0] || table.querySelector?.("tbody") || null;
  let headerRow = thead?.rows?.[0] || null;
  if (!headerRow) {
    const allRows = tbody?.rows?.length
      ? [...tbody.rows]
      : table.rows?.length
        ? [...table.rows]
        : [...(table.querySelectorAll?.("tr") || [])];
    const firstRow = allRows[0] || null;
    const firstCells = firstRow ? [...(firstRow.cells || firstRow.children || [])] : [];
    const isHeaderRow =
      firstCells.length > 0 &&
      firstCells.some((c) => String(c.tagName || "").toUpperCase() === "TH");
    if (isHeaderRow) {
      headerRow = firstRow;
      if (!thead) {
        thead = doc.createElement("thead");
        thead.append?.(headerRow);
        if (typeof table.insertBefore === "function") {
          table.insertBefore(thead, table.firstChild || null);
        } else {
          table.prepend?.(thead);
        }
      }
      if (!tbody) {
        tbody = doc.createElement("tbody");
        for (const tr of allRows.slice(1)) {
          tbody.append?.(tr);
        }
        table.append?.(tbody);
      }
    }
  }
  if (!tbody || !headerRow) return null;

  ensureEnhancedStyles(doc);
  table.dataset.tableEnhanced = "1";

  const headers = [...(headerRow.cells || headerRow.children || [])];
  const headerNames = headers.map((th) => String(th.textContent ?? "").trim());
  const originalRows = [...(tbody.rows || [])].filter((tr) => tr !== headerRow);
  const rowEntries = originalRows.map((tr) => ({
    tr,
    cells: headers.map((_, idx) => cellText(tr, idx)),
  }));

  const state = {
    sortIndex: -1,
    sortDir: "asc",
    query: "",
    columnFilters: {},
  };

  const cleanup = [];

  function render() {
    let ordered = rowEntries;
    if (state.sortIndex >= 0) {
      ordered = sortRowEntries(rowEntries, state.sortIndex, state.sortDir);
      for (const entry of ordered) {
        tbody.append(entry.tr);
      }
    }
    const kept = new Set(filterRowEntries(ordered, state));
    for (const entry of ordered) {
      const hidden = !kept.has(entry);
      entry.tr.classList?.toggle?.("id-table-hidden", hidden);
      entry.tr.hidden = hidden;
    }
    headers.forEach((th, idx) => {
      if (!caps.has("sortable")) return;
      if (idx === state.sortIndex) {
        th.setAttribute("aria-sort", state.sortDir === "desc" ? "descending" : "ascending");
      } else {
        th.setAttribute("aria-sort", "none");
      }
    });
  }

  function applySort(colIdx) {
    if (state.sortIndex === colIdx) {
      state.sortDir = state.sortDir === "asc" ? "desc" : "asc";
    } else {
      state.sortIndex = colIdx;
      state.sortDir = "asc";
    }
    render();
  }

  if (caps.has("searchable") && table.parentNode?.insertBefore) {
    const toolbar = doc.createElement("div");
    toolbar.className = "id-table-toolbar";
    const input = doc.createElement("input");
    input.type = "search";
    input.className = "id-table-search";
    input.placeholder = "Search table…";
    input.setAttribute("aria-label", "Search table");
    const onInput = () => {
      state.query = input.value;
      render();
    };
    input.addEventListener("input", onInput);
    toolbar.append(input);
    table.parentNode.insertBefore(toolbar, table);
    cleanup.push(() => {
      input.removeEventListener("input", onInput);
      toolbar.remove();
    });
  }

  if (caps.has("sortable")) {
    headers.forEach((th, idx) => {
      th.classList?.add?.("id-table-sortable");
      th.setAttribute("aria-sort", "none");
      if (!th.hasAttribute("tabindex")) th.setAttribute("tabindex", "0");
      const onClick = (ev) => {
        if (ev.target?.classList?.contains?.("id-table-resize-handle")) return;
        applySort(idx);
      };
      const onKey = (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          applySort(idx);
        }
      };
      th.addEventListener("click", onClick);
      th.addEventListener("keydown", onKey);
      cleanup.push(() => {
        th.removeEventListener("click", onClick);
        th.removeEventListener("keydown", onKey);
      });
    });
  }

  if (caps.has("resizable")) {
    headers.forEach((th) => {
      const handle = doc.createElement("span");
      handle.className = "id-table-resize-handle";
      handle.setAttribute("aria-hidden", "true");
      let startX = 0;
      let startWidth = 0;
      const onMove = (ev) => {
        const nextW = Math.max(48, startWidth + (ev.clientX - startX));
        th.style.width = `${Math.round(nextW)}px`;
        th.style.minWidth = `${Math.round(nextW)}px`;
      };
      const onUp = () => {
        doc.removeEventListener("pointermove", onMove);
        doc.removeEventListener("pointerup", onUp);
      };
      const onDown = (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        startX = ev.clientX;
        startWidth = th.getBoundingClientRect?.().width || th.offsetWidth || 96;
        doc.addEventListener("pointermove", onMove);
        doc.addEventListener("pointerup", onUp);
      };
      handle.addEventListener("pointerdown", onDown);
      th.append(handle);
      cleanup.push(() => {
        handle.removeEventListener("pointerdown", onDown);
        onUp();
        handle.remove();
      });
    });
  }

  if (caps.has("filterable") && thead?.append) {
    const filterRow = doc.createElement("tr");
    filterRow.className = "id-table-filter-row";
    headers.forEach((th, idx) => {
      const cell = doc.createElement("th");
      const input = doc.createElement("input");
      input.type = "search";
      input.placeholder = `Filter ${headerNames[idx] || idx + 1}…`;
      input.setAttribute("aria-label", `Filter ${headerNames[idx] || "column " + (idx + 1)}`);
      const onFilter = () => {
        state.columnFilters[idx] = input.value;
        render();
      };
      input.addEventListener("input", onFilter);
      cell.append(input);
      filterRow.append(cell);
    });
    thead.append(filterRow);
    cleanup.push(() => filterRow.remove());
  }

  const parsedDefault = parseDefaultSort(defaultSortRaw, headerNames);
  if (parsedDefault) {
    state.sortIndex = parsedDefault.index;
    state.sortDir = parsedDefault.dir;
  }
  render();

  return {
    caps: [...caps],
    sortBy(colIdx, dir = "asc") {
      state.sortIndex = colIdx;
      state.sortDir = dir === "desc" ? "desc" : "asc";
      render();
    },
    setQuery(q) {
      state.query = String(q ?? "");
      render();
    },
    setColumnFilter(colIdx, val) {
      state.columnFilters[colIdx] = String(val ?? "");
      render();
    },
    destroy() {
      for (const fn of cleanup.splice(0)) fn();
      delete table.dataset.tableEnhanced;
    },
  };
}

export function enhanceAllTables(root = globalThis.document) {
  if (!root?.querySelectorAll) return [];
  const tables = [...root.querySelectorAll("table[data-table-caps], table[data-default-sort]")];
  return tables.map((table) => enhanceTable(table)).filter(Boolean);
}

if (typeof document !== "undefined" && typeof document.querySelectorAll === "function") {
  const runAutoEnhance = () => {
    try {
      enhanceAllTables(document);
    } catch {
      // Ignore auto-init errors in minimal or non-browser DOM shims.
    }
  };
  if (document.readyState === "loading" && typeof document.addEventListener === "function") {
    document.addEventListener("DOMContentLoaded", runAutoEnhance, { once: true });
  } else {
    runAutoEnhance();
  }
}
