const ROW_HEIGHT = 32;
const VIEWPORT_HEIGHT = 256;
const OVERSCAN = 2;
const NATIVE_LIMIT = 64;

/** Bound DOM work independently of how many document names the world returns. */
export function renderWorldDocuments(
  root: HTMLElement,
  names: readonly string[],
  openDocument: (name: string) => void,
): void {
  const doc = root.ownerDocument;
  const makeButton = (name: string) => {
    const button = doc.createElement("button");
    button.type = "button";
    button.className = "btn btn-ghost btn-xs block";
    button.textContent = name;
    button.onclick = () => openDocument(name);
    return button;
  };

  root.onscroll = null;
  root.onkeydown = null;
  root.style.maxHeight = "";
  root.style.overflowY = "";
  root.removeAttribute("tabindex");
  root.removeAttribute("role");
  root.removeAttribute("aria-label");
  root.setAttribute("aria-live", "polite");
  if (names.length <= NATIVE_LIMIT) {
    root.replaceChildren(...names.map(makeButton));
    return;
  }

  root.tabIndex = 0;
  root.setAttribute("role", "region");
  root.setAttribute("aria-label", `Documents (${names.length}). Use Up and Down to move through the list.`);
  root.setAttribute("aria-live", "off"); // Scrolling is not a new announcement.
  root.style.maxHeight = `${VIEWPORT_HEIGHT}px`;
  root.style.overflowY = "auto";
  const canvas = doc.createElement("div");
  canvas.style.position = "relative";
  canvas.style.height = `${names.length * ROW_HEIGHT}px`;
  root.replaceChildren(canvas);
  root.scrollTop = 0;

  const rows = new Map<number, HTMLButtonElement>();
  const viewportHeight = () => root.clientHeight || VIEWPORT_HEIGHT;
  const safeScrollTop = () => (Number.isFinite(root.scrollTop) ? Math.max(0, root.scrollTop) : 0);
  const render = (destination?: number) => {
    const scrollTop = safeScrollTop();
    const start = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
    const end = Math.min(names.length, Math.ceil((scrollTop + viewportHeight()) / ROW_HEIGHT) + OVERSCAN);
    const visible = new Set<number>();
    for (let index = start; index < end; index++) visible.add(index);
    if (destination !== undefined) visible.add(destination);
    // Retain the focused element if pointer scrolling moves it out of view.
    for (const [index, row] of rows) {
      if (row === doc.activeElement) visible.add(index);
      if (!visible.has(index)) {
        row.remove();
        rows.delete(index);
      }
    }
    let next: HTMLButtonElement | null = null;
    for (const index of [...visible].sort((a, b) => b - a)) {
      let row = rows.get(index);
      if (!row) {
        row = makeButton(names[index]);
        row.dataset.documentIndex = String(index);
        Object.assign(row.style, {
          position: "absolute",
          top: `${index * ROW_HEIGHT}px`,
          left: "0",
          width: "100%",
          height: `${ROW_HEIGHT}px`,
          overflow: "hidden",
          textAlign: "start",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
        });
        rows.set(index, row);
        canvas.insertBefore(row, next);
      }
      next = row;
    }
  };
  const scrollToRow = (index: number) => {
    const top = index * ROW_HEIGHT;
    if (top < root.scrollTop) root.scrollTop = top;
    else if (top + ROW_HEIGHT > root.scrollTop + viewportHeight()) {
      root.scrollTop = top + ROW_HEIGHT - viewportHeight();
    }
    render(index);
    rows.get(index)?.focus({ preventScroll: true });
    render();
  };
  root.onkeydown = (event) => {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    let current: number;
    if (event.target === root) {
      current = Math.floor(safeScrollTop() / ROW_HEIGHT);
    } else if (event.target instanceof Element) {
      const rawIndex = event.target.closest("button")?.dataset.documentIndex;
      if (rawIndex === undefined || rawIndex === "") return;
      current = Number(rawIndex);
    } else {
      return;
    }
    if (!Number.isSafeInteger(current) || current < 0 || current >= names.length) return;
    const pageStep = Math.max(1, Math.floor(viewportHeight() / ROW_HEIGHT));
    let next: number;
    switch (event.key) {
      case "ArrowUp":
        next = current - 1;
        break;
      case "ArrowDown":
        next = current + (event.target === root ? 0 : 1);
        break;
      case "PageUp":
        next = current - pageStep;
        break;
      case "PageDown":
        next = current + pageStep;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = names.length - 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    scrollToRow(Math.max(0, Math.min(names.length - 1, next)));
  };
  root.onscroll = () => render();
  render();
}
