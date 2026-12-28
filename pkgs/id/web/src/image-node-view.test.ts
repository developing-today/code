/**
 * Tests for the image NodeView resize handles (#1389).
 *
 * The west handles (nw/sw) sit on the LEFT edge of the image, so their
 * drag direction is inverted relative to the east handles: dragging
 * outward (left, negative dx) must grow the image, dragging inward must
 * shrink it. Before the fix, startResize discarded the corner and every
 * handle used `startWidth + dx`, so nw/sw dragged in the wrong direction
 * and mouse-up persisted the wrong width/height attrs.
 *
 * happy-dom has no layout engine, so the tests stub offsetWidth /
 * offsetHeight on the img to reflect its inline style — exactly what a
 * real browser's layout would report — and on the editor DOM for the
 * max-width clamp.
 */

import type { Node as PMNode } from "prosemirror-model";
import { EditorState } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { afterEach, describe, expect, it } from "vitest";
import { richSchema } from "./editor";
import { altTextFromFileName, ImageNodeView } from "./image-node-view";

describe("altTextFromFileName (#26259)", () => {
  it("humanizes file names into meaningful alt text", () => {
    expect(altTextFromFileName("sunset-over-lake.png")).toBe("sunset over lake");
    expect(altTextFromFileName("IMG_2041.JPG")).toBe("IMG 2041");
    expect(altTextFromFileName("myCatOnPorch.webp")).toBe("my Cat On Porch");
    expect(altTextFromFileName("photos/2026/family_dinner.jpg")).toBe("family dinner");
    expect(altTextFromFileName("cat.png")).toBe("cat");
  });

  it("returns empty only when the name carries no words", () => {
    expect(altTextFromFileName(".png")).toBe("");
    expect(altTextFromFileName("")).toBe("");
  });
});

const START_W = 200;
const START_H = 100;
const EDITOR_W = 1000;

/** Build a view whose doc is one paragraph holding one 200×100 image. */
function createViewWithImage(): { view: EditorView; container: HTMLElement; imageNode: PMNode } {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const imageNode = richSchema.nodes.image.create({
    src: "/api/images/abc123",
    alt: "cat",
    width: START_W,
    height: START_H,
  });
  const doc = richSchema.node("doc", null, [richSchema.node("paragraph", null, [imageNode])]);
  const state = EditorState.create({ schema: richSchema, doc });
  const view = new EditorView(container, { state });
  Object.defineProperty(view.dom, "offsetWidth", { configurable: true, get: () => EDITOR_W });
  return { view, container, imageNode };
}

/** Create the NodeView under test and stub layout sizes from inline style. */
function createNodeView(view: EditorView, imageNode: PMNode): { nv: ImageNodeView; img: HTMLImageElement } {
  // The image node is the first child of the paragraph at position 0.
  const nv = new ImageNodeView(imageNode, view, () => 1);
  document.body.appendChild(nv.dom);
  const img = nv.dom.querySelector<HTMLImageElement>("img");
  if (!img) throw new Error("node view did not render an img");
  Object.defineProperty(img, "offsetWidth", {
    configurable: true,
    get() {
      return Number.parseFloat(this.style.width) || 0;
    },
  });
  Object.defineProperty(img, "offsetHeight", {
    configurable: true,
    get() {
      return Number.parseFloat(this.style.height) || 0;
    },
  });
  return { nv, img };
}

function mouse(target: Document | Element, type: string, clientX: number): void {
  (target as EventTarget).dispatchEvent(new MouseEvent(type, { bubbles: true, clientX, clientY: 0 }));
}

/** Drag a corner handle from x=100 by `dx`, returning the live img size. */
function drag(nv: ImageNodeView, img: HTMLImageElement, corner: string, dx: number): { w: number; h: number } {
  const handle = nv.dom.querySelector<HTMLElement>(`.pm-image-resize-${corner}`);
  expect(handle).not.toBeNull();
  mouse(handle as Element, "mousedown", 100);
  mouse(document, "mousemove", 100 + dx);
  const size = { w: img.offsetWidth, h: img.offsetHeight };
  mouse(document, "mouseup", 100 + dx);
  return size;
}

const views: EditorView[] = [];
const nodeViews: ImageNodeView[] = [];

function setup(): { view: EditorView; nv: ImageNodeView; img: HTMLImageElement } {
  const { view, imageNode } = createViewWithImage();
  views.push(view);
  const { nv, img } = createNodeView(view, imageNode);
  nodeViews.push(nv);
  return { view, nv, img };
}

afterEach(() => {
  for (const nv of nodeViews) {
    nv.destroy();
    nv.dom.remove();
  }
  nodeViews.length = 0;
  for (const view of views) {
    view.destroy();
  }
  views.length = 0;
  document.body.innerHTML = "";
});

// ── East handles: unchanged behaviour ──────────────────────────────

describe("east resize handles (ne/se)", () => {
  it("se: dragging right widens, maintaining aspect ratio", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "se", 40)).toEqual({ w: 240, h: 120 });
  });

  it("se: dragging left shrinks", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "se", -40)).toEqual({ w: 160, h: 80 });
  });

  it("ne: dragging right widens", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "ne", 40)).toEqual({ w: 240, h: 120 });
  });
});

// ── West handles: inverted direction (#1389) ───────────────────────

describe("west resize handles (nw/sw)", () => {
  it("nw: dragging outward (left) widens, maintaining aspect ratio", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "nw", -40)).toEqual({ w: 240, h: 120 });
  });

  it("nw: dragging inward (right) shrinks", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "nw", 40)).toEqual({ w: 160, h: 80 });
  });

  it("sw: dragging outward (left) widens", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "sw", -40)).toEqual({ w: 240, h: 120 });
  });

  it("sw: dragging inward (right) shrinks", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "sw", 40)).toEqual({ w: 160, h: 80 });
  });
});

// ── Clamps apply after the sign fix ────────────────────────────────

describe("resize clamps", () => {
  it("min-width 50px applies to a west drag inward", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "nw", 1000)).toEqual({ w: 50, h: 25 });
  });

  it("editor max-width applies to a west drag outward", () => {
    const { nv, img } = setup();
    // Max width is editor width - 40 = 960; height follows the 2:1 ratio.
    expect(drag(nv, img, "sw", -5000)).toEqual({ w: 960, h: 480 });
  });

  it("editor max-width still applies to an east drag", () => {
    const { nv, img } = setup();
    expect(drag(nv, img, "se", 5000)).toEqual({ w: 960, h: 480 });
  });
});

// ── Committed attrs on mouse-up ────────────────────────────────────

describe("image alt-text editor accessibility", () => {
  it("preserves empty alt for a decorative image from the first render", () => {
    const { view } = createViewWithImage();
    const image = richSchema.nodes.image.create({ src: "/api/images/abc123", alt: "" });
    const { nv, img } = createNodeView(view, image);
    views.push(view);
    nodeViews.push(nv);
    expect(img.getAttribute("alt")).toBe("");
  });

  it.each(["Enter", " "])("opens the alt-text editor with %s", (key) => {
    const { nv } = setup();
    expect(nv.dom.getAttribute("role")).toBe("button");
    expect(nv.dom.getAttribute("aria-label")).toBe("Edit image alt text: cat");
    expect(nv.dom.tabIndex).toBe(0);

    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    nv.dom.dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
    if (key === " ") {
      expect(nv.dom.querySelector(".pm-image-popover-input")).toBeNull();
      nv.dom.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true }));
    }
    expect(nv.dom.querySelector(".pm-image-popover-input")).not.toBeNull();
  });

  it.each(["Enter", " "])("leaves %s typed in the alt-text input to the input", (key) => {
    const { nv } = setup();
    nv.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    const input = nv.dom.querySelector(".pm-image-popover-input") as HTMLInputElement;
    expect(input).not.toBeNull();

    const down = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
    input.dispatchEvent(down);
    input.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true }));

    if (key === " ") {
      expect(down.defaultPrevented).toBe(false);
      expect(nv.dom.querySelector(".pm-image-popover-input")).toBe(input);
    } else {
      // Enter commits and closes the editor; the figure must not reopen it.
      expect(nv.dom.querySelector(".pm-image-popover")).toBeNull();
    }
  });

  it.each([
    ["Enter", "dog"],
    ["Escape", "cat"],
  ])("%s closes the image description editor and restores keyboard focus", (key, expected) => {
    const { view, nv } = setup();
    nv.dom.focus();
    nv.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    const input = nv.dom.querySelector<HTMLInputElement>(".pm-image-popover-input")!;
    input.focus();
    input.value = "dog";
    input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    // Some browsers deliver blur when a focused editor is removed.
    input.dispatchEvent(new FocusEvent("blur"));
    expect(nv.dom.querySelector(".pm-image-popover")).toBeNull();
    expect(view.state.doc.firstChild?.firstChild?.attrs.alt).toBe(expected);
    expect(document.activeElement).toBe(nv.dom);
  });

  it("saves on plain blur without stealing focus from the next control", () => {
    const { view, nv } = setup();
    const next = document.createElement("button");
    document.body.appendChild(next);
    try {
      nv.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      const input = nv.dom.querySelector<HTMLInputElement>(".pm-image-popover-input")!;
      input.focus();
      input.value = "dog";
      next.focus();
      expect(nv.dom.querySelector(".pm-image-popover")).toBeNull();
      expect(view.state.doc.firstChild?.firstChild?.attrs.alt).toBe("dog");
      expect(document.activeElement).toBe(next);
    } finally {
      next.remove();
    }
  });

  it("keeps the image description in the edit button's name as it changes", () => {
    const { nv } = setup();
    const image = (alt: string) => richSchema.nodes.image.create({ src: "/api/images/abc123", alt });
    nv.update(image("a dog"));
    expect(nv.dom.getAttribute("aria-label")).toBe("Edit image alt text: a dog");
    nv.update(image(""));
    expect(nv.dom.getAttribute("aria-label")).toBe("Edit image alt text");
  });

  it("does not open the alt-text editor for other keys", () => {
    const { nv } = setup();
    nv.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(nv.dom.querySelector(".pm-image-popover")).toBeNull();
  });

  it("associates the visible Alt text label with its input", () => {
    const { nv } = setup();
    nv.dom.dispatchEvent(new MouseEvent("click", { bubbles: true }));

    const label = nv.dom.querySelector<HTMLLabelElement>(".pm-image-popover-label");
    const input = nv.dom.querySelector<HTMLInputElement>(".pm-image-popover-input");
    expect(label).not.toBeNull();
    expect(input).not.toBeNull();
    expect(label?.control).toBe(input);
  });
});

describe("committed attrs on mouse-up", () => {
  it("nw outward drag commits the GROWN width/height to the node attrs", () => {
    const { view, nv, img } = setup();
    drag(nv, img, "nw", -40);
    const committed = view.state.doc.firstChild?.firstChild;
    expect(committed?.attrs.width).toBe(240);
    expect(committed?.attrs.height).toBe(120);
  });

  it("se drag commits its width/height to the node attrs", () => {
    const { view, nv, img } = setup();
    drag(nv, img, "se", 40);
    const committed = view.state.doc.firstChild?.firstChild;
    expect(committed?.attrs.width).toBe(240);
    expect(committed?.attrs.height).toBe(120);
  });

  it("zero-delta click on a resize handle does not commit width/height attrs", () => {
    const { view } = createViewWithImage();
    views.push(view);
    const unsized = richSchema.nodes.image.create({
      src: "/blob/fakehash?filename=test.png",
      alt: "original alt",
    });
    const { nv, img } = createNodeView(view, unsized);
    nodeViews.push(nv);
    img.style.width = "110px";
    img.style.height = "20px";

    const initialDoc = view.state.doc;
    const handle = nv.dom.querySelector<HTMLElement>(".pm-image-resize-nw");
    expect(handle).not.toBeNull();
    mouse(handle as Element, "mousedown", 100);
    mouse(document, "mouseup", 100);

    expect(view.state.doc).toBe(initialDoc);
  });

  it("zero-delta mousemove on a resize handle does not commit width/height attrs", () => {
    const { view } = createViewWithImage();
    views.push(view);
    const unsized = richSchema.nodes.image.create({
      src: "/blob/fakehash?filename=test.png",
      alt: "original alt",
    });
    const { nv, img } = createNodeView(view, unsized);
    nodeViews.push(nv);
    img.style.width = "110px";
    img.style.height = "20px";

    const initialDoc = view.state.doc;
    const handle = nv.dom.querySelector<HTMLElement>(".pm-image-resize-se");
    expect(handle).not.toBeNull();
    mouse(handle as Element, "mousedown", 100);
    mouse(document, "mousemove", 100);
    mouse(document, "mouseup", 100);

    expect(view.state.doc).toBe(initialDoc);
  });
});

// ── update() src sync (#1392) ─────────────────────────────────────

describe("update() src sync (#1392)", () => {
  /** Count assignments to img.src via an own-property setter spy. */
  function countSrcSets(img: HTMLImageElement): { sets: () => number } {
    const proto = Object.getPrototypeOf(img) as object;
    const desc = Object.getOwnPropertyDescriptor(proto, "src");
    if (!desc?.get || !desc?.set) throw new Error("img src descriptor not found");
    let count = 0;
    Object.defineProperty(img, "src", {
      configurable: true,
      get() {
        return desc.get!.call(this);
      },
      set(v: string) {
        count += 1;
        desc.set!.call(this, v);
      },
    });
    return { sets: () => count };
  }

  it("an update with unchanged attrs does not reassign img.src", () => {
    const { nv, img, view } = (() => {
      const s = setup();
      return { ...s, view: s.view };
    })();
    const counter = countSrcSets(img);
    const same = richSchema.nodes.image.create({
      src: "/api/images/abc123",
      alt: "cat",
      width: START_W,
      height: START_H,
    });
    expect(nv.update(same)).toBe(true);
    expect(counter.sets()).toBe(0);
    expect(img.getAttribute("src")).toBe("/api/images/abc123");
    void view;
  });

  it("a changed src updates the image exactly once, and clearing clears it", () => {
    const { nv, img } = setup();
    const counter = countSrcSets(img);
    const changed = richSchema.nodes.image.create({
      src: "/api/images/def456",
      alt: "cat",
      width: START_W,
      height: START_H,
    });
    expect(nv.update(changed)).toBe(true);
    expect(counter.sets()).toBe(1);
    expect(img.getAttribute("src")).toBe("/api/images/def456");

    const cleared = richSchema.nodes.image.create({
      src: "",
      alt: "cat",
      width: START_W,
      height: START_H,
    });
    expect(nv.update(cleared)).toBe(true);
    expect(counter.sets()).toBe(2);
    expect(img.getAttribute("src")).toBe("");
  });
});
