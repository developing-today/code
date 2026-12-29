/**
 * Custom ProseMirror NodeView for images.
 *
 * Features:
 * - Click image to select and show toolbar popover
 * - Edit alt-text inline via popover input
 * - Drag corner handles to resize (maintains aspect ratio)
 * - Width/height persisted as node attributes
 */

import type { Node } from "prosemirror-model";
import type { EditorView, NodeView } from "prosemirror-view";

// ============================================================================
// ImageNodeView
// ============================================================================

/**
 * Accessible name for the image's edit button. A button's children are
 * presentational, so the image's own description has to be carried in
 * the button's name or screen readers lose it.
 */
/**
 * Meaningful default alt text derived from a file name (#26259):
 * directory and extension dropped, separators and camelCase split
 * into words, camera-style numeric suffixes kept. Returns "" only
 * when the name carries no words at all, so callers can distinguish
 * "no description available" from a deliberate decorative empty alt
 * (the image browser's decorative option sets that explicitly).
 */
export function altTextFromFileName(fileName: string): string {
  const base = fileName.split(/[\\/]/).pop() ?? "";
  const stem = base.replace(/\.[A-Za-z0-9]{1,8}$/, "");
  const words = stem
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  return words;
}

function editLabel(alt: unknown): string {
  return typeof alt === "string" && alt.trim() !== "" ? `Edit image alt text: ${alt}` : "Edit image alt text";
}

export class ImageNodeView implements NodeView {
  dom: HTMLElement;
  private img: HTMLImageElement;
  private popover: HTMLElement | null = null;
  private node: Node;
  private view: EditorView;
  private getPos: () => number | undefined;

  // Resize state
  private resizing = false;
  private resized = false;
  // Sign applied to the horizontal drag delta: the west handles (nw/sw)
  // sit on the LEFT edge, so for them dragging left (negative dx) must
  // GROW the image and dragging right must shrink it — the opposite of
  // the east handles (#1389).
  private dxSign = 1;
  private startX = 0;
  private startY = 0;
  private startWidth = 0;
  private startHeight = 0;
  private aspectRatio = 1;

  // Bound handlers for cleanup
  private boundMouseMove: ((e: MouseEvent) => void) | null = null;
  private boundMouseUp: ((e: MouseEvent) => void) | null = null;
  private boundDocClick: ((e: MouseEvent) => void) | null = null;

  constructor(node: Node, view: EditorView, getPos: () => number | undefined) {
    this.node = node;
    this.view = view;
    this.getPos = getPos;

    // Build DOM: figure > img + resize handles
    const figure = document.createElement("figure");
    figure.className = "pm-image-view";
    figure.contentEditable = "false";
    figure.setAttribute("role", "button");
    figure.setAttribute("aria-label", editLabel(node.attrs.alt));
    figure.tabIndex = 0;

    const img = document.createElement("img");
    img.src = node.attrs.src || "";
    if (node.attrs.alt != null) img.alt = node.attrs.alt;
    if (node.attrs.title) img.title = node.attrs.title;
    if (node.attrs.width) {
      img.style.width = `${node.attrs.width}px`;
    }
    if (node.attrs.height) {
      img.style.height = `${node.attrs.height}px`;
    }
    img.className = "pm-image";
    img.draggable = false;

    // Click to show popover
    figure.addEventListener("click", (e) => {
      e.stopPropagation();
      this.showPopover();
    });
    // Only keys aimed at the figure itself activate it: keys typed in
    // the alt-text input bubble up through the figure too.
    figure.addEventListener("keydown", (e) => {
      if (e.target !== figure) return;
      if (e.key !== "Enter" && e.key !== " ") return;
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Enter") this.showPopover();
    });
    figure.addEventListener("keyup", (e) => {
      if (e.target !== figure) return;
      if (e.key !== " ") return;
      e.stopPropagation();
      this.showPopover();
    });

    // Resize handles (4 corners)
    for (const corner of ["nw", "ne", "sw", "se"] as const) {
      const handle = document.createElement("span");
      handle.className = `pm-image-resize-handle pm-image-resize-${corner}`;
      handle.contentEditable = "false";
      handle.addEventListener("mousedown", (e) => {
        e.preventDefault();
        e.stopPropagation();
        this.startResize(e, corner);
      });
      figure.appendChild(handle);
    }

    figure.appendChild(img);

    this.img = img;
    this.dom = figure;

    // Document click to dismiss popover
    this.boundDocClick = (e: MouseEvent) => {
      if (
        this.popover &&
        !this.popover.contains(e.target as HTMLElement) &&
        !this.dom.contains(e.target as HTMLElement)
      ) {
        this.hidePopover();
      }
    };
    document.addEventListener("click", this.boundDocClick);
  }

  // ── Popover for alt-text editing ──

  private showPopover(): void {
    if (this.popover) return;

    const popover = document.createElement("div");
    popover.className = "pm-image-popover";

    const label = document.createElement("label");
    label.textContent = "Alt text:";
    label.className = "pm-image-popover-label";

    const input = document.createElement("input");
    input.type = "text";
    input.className = "pm-image-popover-input";
    input.value = this.node.attrs.alt || "";
    input.placeholder = "Describe this image…";
    // Nesting the input in its visible label gives assistive technology a
    // programmatic name without a page-global id that could be duplicated.
    label.appendChild(input);

    const finish = (save: boolean, restoreFocus: boolean) => {
      if (this.popover !== popover) return;
      const newAlt = input.value;
      // Remove first so any blur from removal cannot commit a second time,
      // including when the explicit action was Escape.
      this.hidePopover();
      if (save && newAlt !== (this.node.attrs.alt || "")) {
        this.updateAttrs({ alt: newAlt });
      }
      if (restoreFocus && this.dom.isConnected) this.dom.focus();
    };
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" && e.key !== "Escape") return;
      if (e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      finish(e.key === "Enter", true);
    });
    input.addEventListener("blur", () => finish(true, false));

    // Show width/height info
    const sizeInfo = document.createElement("span");
    sizeInfo.className = "pm-image-popover-size";
    const w = this.node.attrs.width || this.img.naturalWidth || "auto";
    const h = this.node.attrs.height || this.img.naturalHeight || "auto";
    sizeInfo.textContent = `${w} × ${h}`;

    popover.appendChild(label);
    popover.appendChild(sizeInfo);

    this.dom.appendChild(popover);
    this.popover = popover;

    // Focus the input
    requestAnimationFrame(() => {
      if (this.popover === popover && input.isConnected) input.focus();
    });
  }

  private hidePopover(): void {
    const popover = this.popover;
    this.popover = null;
    popover?.remove();
  }

  // ── Resize ──

  private startResize(e: MouseEvent, corner: string): void {
    this.resizing = true;
    this.resized = false;
    this.dxSign = corner === "nw" || corner === "sw" ? -1 : 1;
    this.startX = e.clientX;
    this.startY = e.clientY;
    this.startWidth = this.img.offsetWidth || this.img.naturalWidth || 200;
    this.startHeight = this.img.offsetHeight || this.img.naturalHeight || 200;
    this.aspectRatio = this.startWidth / this.startHeight;

    this.dom.classList.add("pm-image-resizing");

    this.boundMouseMove = (ev: MouseEvent) => this.onResizeMove(ev);
    this.boundMouseUp = (_ev: MouseEvent) => this.onResizeEnd();
    document.addEventListener("mousemove", this.boundMouseMove);
    document.addEventListener("mouseup", this.boundMouseUp);
  }

  private onResizeMove(e: MouseEvent): void {
    if (!this.resizing) return;

    const dx = e.clientX - this.startX;
    if (dx === 0) return;
    this.resized = true;
    // Use horizontal delta to maintain aspect ratio. West handles invert
    // the delta (#1389); the min/max clamps below apply after the sign
    // fix, so they bound the final width for every corner.
    let newWidth = Math.max(50, this.startWidth + this.dxSign * dx);
    let newHeight = Math.round(newWidth / this.aspectRatio);

    // Clamp to reasonable bounds
    const maxWidth = this.view.dom.offsetWidth - 40;
    if (newWidth > maxWidth) {
      newWidth = maxWidth;
      newHeight = Math.round(newWidth / this.aspectRatio);
    }

    this.img.style.width = `${newWidth}px`;
    this.img.style.height = `${newHeight}px`;
  }

  private onResizeEnd(): void {
    if (!this.resizing) return;
    const resized = this.resized;
    this.resizing = false;
    this.resized = false;
    this.dom.classList.remove("pm-image-resizing");

    if (this.boundMouseMove) {
      document.removeEventListener("mousemove", this.boundMouseMove);
      this.boundMouseMove = null;
    }
    if (this.boundMouseUp) {
      document.removeEventListener("mouseup", this.boundMouseUp);
      this.boundMouseUp = null;
    }

    // Commit final dimensions only when the pointer actually dragged.
    if (!resized) return;
    const newWidth = Math.round(this.img.offsetWidth);
    const newHeight = Math.round(this.img.offsetHeight);
    if (newWidth > 0 && newHeight > 0) {
      this.updateAttrs({ width: newWidth, height: newHeight });
    }
  }

  // ── Attr update helper ──

  private updateAttrs(attrs: Record<string, unknown>): void {
    const pos = this.getPos();
    if (pos == null) return;
    const tr = this.view.state.tr.setNodeMarkup(pos, undefined, {
      ...this.node.attrs,
      ...attrs,
    });
    this.view.dispatch(tr);
  }

  // ── NodeView interface ──

  update(node: Node): boolean {
    if (node.type !== this.node.type) return false;
    this.node = node;

    // Sync DOM. Compare against the authored attribute, not the
    // img.src getter: the getter resolves relative sources to an
    // absolute URL, so it never equals the authored relative attr and
    // the old guard reassigned (reloading the image) on every update
    // (#1392).
    const nextSrc = node.attrs.src || "";
    if (this.img.getAttribute("src") !== nextSrc) this.img.src = nextSrc;
    if (node.attrs.alt == null) this.img.removeAttribute("alt");
    else this.img.alt = node.attrs.alt;
    this.dom.setAttribute("aria-label", editLabel(node.attrs.alt));
    if (node.attrs.title != null) this.img.title = node.attrs.title;

    if (node.attrs.width) {
      this.img.style.width = `${node.attrs.width}px`;
    } else {
      this.img.style.width = "";
    }
    if (node.attrs.height) {
      this.img.style.height = `${node.attrs.height}px`;
    } else {
      this.img.style.height = "";
    }

    return true;
  }

  selectNode(): void {
    this.dom.classList.add("ProseMirror-selectednode");
  }

  deselectNode(): void {
    this.dom.classList.remove("ProseMirror-selectednode");
    this.hidePopover();
  }

  stopEvent(event: Event): boolean {
    // Let the nodeView handle click and mouse events on handles
    if (event.type === "mousedown" || event.type === "click") return true;
    return false;
  }

  ignoreMutation(): boolean {
    return true;
  }

  destroy(): void {
    this.hidePopover();
    if (this.boundDocClick) {
      document.removeEventListener("click", this.boundDocClick);
    }
    if (this.boundMouseMove) {
      document.removeEventListener("mousemove", this.boundMouseMove);
    }
    if (this.boundMouseUp) {
      document.removeEventListener("mouseup", this.boundMouseUp);
    }
  }
}
