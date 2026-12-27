/**
 * Tests for the image browser dialog (#1381).
 *
 * The overlay is appended to document.body and captures the EditorView in
 * its Insert closures, so it must not survive the view: teardown closes it
 * via closeImageBrowser(), opening for a different view self-closes the
 * stale one, and Insert/double-click dismiss in a finally even when the
 * insert dispatch throws.
 */

import { EditorState } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { richSchema } from "./editor";
import { closeImageBrowser, openImageBrowser } from "./image-browser";

const IMAGES = [{ hash: "abc123", name: "cat.png", url: "/blob/abc123?filename=cat.png", size: 42 }];

function stubFetchImages(): void {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      status: 200,
      json: async () => ({ images: IMAGES, next_cursor: null }),
    })),
  );
}

/** Stub /api/images to return an arbitrary (possibly malformed) payload. */
function stubFetchPayload(payload: unknown): void {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => ({
      ok: true,
      status: 200,
      json: async () => payload,
    })),
  );
}

function gridText(): string {
  return document.querySelector(".pm-image-browser-grid")?.textContent ?? "";
}

/** Open the browser and wait for the load-failure message in the grid. */
async function openAndFail(view: EditorView): Promise<void> {
  openImageBrowser(view, richSchema);
  await vi.waitFor(() => {
    expect(gridText()).toContain("Failed to load images");
  });
}

/** Create an EditorView with a one-paragraph doc in a container div. */
function createView(): { view: EditorView; container: HTMLElement } {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const doc = richSchema.node("doc", null, [richSchema.node("paragraph", null, [richSchema.text("hello")])]);
  const state = EditorState.create({ schema: richSchema, doc });
  const view = new EditorView(container, { state });
  return { view, container };
}

/** Open the browser and wait for the image cards to render. */
async function openAndLoad(view: EditorView): Promise<void> {
  openImageBrowser(view, richSchema);
  await vi.waitFor(() => {
    expect(document.querySelector(".pm-image-browser-card")).not.toBeNull();
  });
}

function overlay(): Element | null {
  return document.querySelector(".pm-image-browser-overlay");
}

function selectFirstCard(): void {
  const card = document.querySelector<HTMLElement>(".pm-image-browser-card");
  expect(card).not.toBeNull();
  card?.click();
}

const views: EditorView[] = [];
const containers: HTMLElement[] = [];

function trackedView(): { view: EditorView; container: HTMLElement } {
  const made = createView();
  views.push(made.view);
  containers.push(made.container);
  return made;
}

beforeEach(() => {
  stubFetchImages();
});

describe("thumbnail scheduling", () => {
  it("loads only nearby thumbnails, keeps filenames available and disconnects", async () => {
    const observe = vi.fn();
    const unobserve = vi.fn();
    const disconnect = vi.fn();
    let root: Element | Document | null | undefined;
    let intersect: (target: Element, isIntersecting: boolean) => void = () => {
      throw new Error("observer was not constructed");
    };
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(callback: IntersectionObserverCallback, options: IntersectionObserverInit) {
          root = options.root;
          intersect = (target, isIntersecting) =>
            callback(
              [{ target, isIntersecting }] as IntersectionObserverEntry[],
              this as unknown as IntersectionObserver,
            );
        }
        observe = observe;
        unobserve = unobserve;
        disconnect = disconnect;
      },
    );
    stubFetchPayload({
      images: [...IMAGES, { hash: "def456", name: "dog.png", url: "/blob/def456", size: 7 }],
      next_cursor: null,
    });
    const { view } = trackedView();
    await openAndLoad(view);
    const grid = document.querySelector(".pm-image-browser-grid");
    const tiles = Array.from(document.querySelectorAll<HTMLElement>(".pm-image-browser-media"));
    const [first, second] = tiles;
    const [cat, dog] = tiles.map((tile) => tile.querySelector("img")!);
    expect(root).toBe(grid);
    expect(observe.mock.calls).toEqual([[first], [second]]);
    expect(first.parentElement?.getAttribute("aria-label")).toBe("Select image cat.png");
    expect(cat.alt).toBe("cat.png");
    expect(cat.getAttribute("src")).toBeNull();
    expect(dog.getAttribute("src")).toBeNull();
    intersect(first, false);
    expect(cat.getAttribute("src")).toBeNull();
    intersect(first, true);
    expect(cat.getAttribute("src")).toBe(IMAGES[0].url);
    expect(dog.getAttribute("src")).toBeNull();
    expect(unobserve).toHaveBeenCalledWith(first);
    cat.dispatchEvent(new Event("load"));
    expect(cat.classList.contains("is-ready")).toBe(true);
    expect(cat.hasAttribute("aria-hidden")).toBe(false);
    expect(first.querySelector<HTMLElement>(".pm-image-browser-thumb-placeholder")?.hidden).toBe(true);
    closeImageBrowser();
    expect(disconnect).toHaveBeenCalledTimes(1);
    intersect(second, true);
    expect(dog.getAttribute("src")).toBeNull();
  });

  it("uses native lazy loading when intersection observation is unavailable", async () => {
    vi.stubGlobal("IntersectionObserver", undefined);
    const { view } = trackedView();
    await openAndLoad(view);
    const thumb = document.querySelector<HTMLImageElement>(".pm-image-browser-thumb")!;
    expect(thumb.loading).toBe("lazy");
    expect(thumb.getAttribute("src")).toBe(IMAGES[0].url);
    thumb.dispatchEvent(new Event("error"));
    expect(thumb.classList.contains("is-ready")).toBe(false);
    expect(thumb.getAttribute("aria-hidden")).toBe("true");
    expect(document.querySelector(".pm-image-browser-thumb-placeholder")?.textContent).toBe("Preview unavailable");
  });
});

describe("image browser pagination", () => {
  it("loads another bounded page when requested", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      if (String(input) === "/api/images") {
        return {
          ok: true,
          status: 200,
          json: async () => ({ images: IMAGES, next_cursor: "Y2F0LnBuZw" }),
        };
      }
      return {
        ok: true,
        status: 200,
        json: async () => ({
          images: [{ hash: "def456", name: "dog.png", url: "/blob/def456?filename=dog.png", size: 7 }],
          next_cursor: null,
        }),
      };
    });
    vi.stubGlobal("fetch", fetchMock);
    const { view } = trackedView();
    await openAndLoad(view);

    const loadMore = document.querySelector<HTMLButtonElement>(".pm-image-browser-load-more");
    expect(loadMore?.hidden).toBe(false);
    loadMore?.click();
    await vi.waitFor(() => {
      expect(document.querySelectorAll(".pm-image-browser-card")).toHaveLength(2);
    });
    expect(String(fetchMock.mock.calls[1]?.[0])).toBe("/api/images?after=Y2F0LnBuZw");
    expect(loadMore?.hidden).toBe(true);
  });
});

afterEach(() => {
  closeImageBrowser();
  for (const view of views) {
    view.destroy();
  }
  views.length = 0;
  for (const container of containers) {
    container.remove();
  }
  containers.length = 0;
  document.body.innerHTML = "";
  vi.unstubAllGlobals();
});

// ── closeImageBrowser ──────────────────────────────────────────────

describe("closeImageBrowser", () => {
  it("can be called without error when no browser is open", () => {
    expect(() => closeImageBrowser()).not.toThrow();
  });

  it("can be called multiple times safely", () => {
    expect(() => {
      closeImageBrowser();
      closeImageBrowser();
      closeImageBrowser();
    }).not.toThrow();
  });

  it("removes the overlay after the browser has opened (editor teardown)", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    expect(overlay()).not.toBeNull();

    // Simulates closeEditor(): the teardown hook closes the browser for
    // the view that is about to be destroyed.
    closeImageBrowser();
    expect(overlay()).toBeNull();
  });
});

// ── stale browser from a previous view ─────────────────────────────

describe("openImageBrowser for a different view", () => {
  it("self-closes the previous view's browser instead of leaving it stuck", async () => {
    const first = trackedView();
    await openAndLoad(first.view);
    expect(overlay()).not.toBeNull();

    // The first editor is torn down (navigation / collab re-init) and a
    // new editor opens the browser — without any explicit close call.
    const second = trackedView();
    openImageBrowser(second.view, richSchema);

    // Exactly one overlay, owned by the second view.
    expect(document.querySelectorAll(".pm-image-browser-overlay")).toHaveLength(1);
    await vi.waitFor(() => {
      expect(document.querySelector(".pm-image-browser-card")).not.toBeNull();
    });

    // Insert now dispatches on the live second view, not the stale one.
    selectFirstCard();
    document.querySelector<HTMLButtonElement>(".pm-image-browser-insert")?.click();
    expect(overlay()).toBeNull();
    let imageInSecond = false;
    second.view.state.doc.descendants((node) => {
      if (node.type.name === "image") imageInSecond = true;
    });
    expect(imageInSecond).toBe(true);
  });

  it("does not open a second browser for the same view", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    openImageBrowser(view, richSchema);
    expect(document.querySelectorAll(".pm-image-browser-overlay")).toHaveLength(1);
  });
});

// ── Insert dismissal ───────────────────────────────────────────────

describe("Insert dismissal", () => {
  it("inserts the image at the selection and closes on the normal path", async () => {
    const { view } = trackedView();
    await openAndLoad(view);

    selectFirstCard();
    const insertBtn = document.querySelector<HTMLButtonElement>(".pm-image-browser-insert");
    expect(insertBtn?.disabled).toBe(false);
    insertBtn?.click();

    expect(overlay()).toBeNull();
    let found = false;
    view.state.doc.descendants((node) => {
      if (node.type.name === "image" && node.attrs.src === "/blob/abc123?filename=cat.png") found = true;
    });
    expect(found).toBe(true);
  });

  it("requires nonblank alt unless the author selects decorative", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    selectFirstCard();
    const alt = document.querySelector<HTMLInputElement>(".pm-image-browser-alt input")!;
    const decorative = document.querySelector<HTMLInputElement>(".pm-image-browser-decorative input")!;
    const insert = document.querySelector<HTMLButtonElement>(".pm-image-browser-insert")!;
    expect(alt.value).toBe("cat.png");
    alt.value = "  ";
    alt.dispatchEvent(new Event("input", { bubbles: true }));
    expect(insert.disabled).toBe(true);
    document
      .querySelector(".pm-image-browser-card.selected")!
      .dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(overlay()).not.toBeNull();
    decorative.checked = true;
    decorative.dispatchEvent(new Event("change", { bubbles: true }));
    expect(alt.disabled).toBe(true);
    insert.click();
    let insertedAlt: unknown = null;
    view.state.doc.descendants((node) => {
      if (node.type.name === "image") insertedAlt = node.attrs.alt;
    });
    expect(insertedAlt).toBe("");
  });

  it("uses the author's edited description when inserting", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    selectFirstCard();
    const alt = document.querySelector<HTMLInputElement>(".pm-image-browser-alt input")!;
    alt.value = " A tabby on the porch ";
    alt.dispatchEvent(new Event("input", { bubbles: true }));
    document.querySelector<HTMLButtonElement>(".pm-image-browser-insert")!.click();
    let insertedAlt: unknown = null;
    view.state.doc.descendants((node) => {
      if (node.type.name === "image") insertedAlt = node.attrs.alt;
    });
    expect(insertedAlt).toBe("A tabby on the porch");
  });

  it("closes even when the insert dispatch throws (Insert button)", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    // Simulate dispatching on a destroyed view.
    view.dispatch = () => {
      throw new Error("dispatch on destroyed view");
    };

    selectFirstCard();
    document.querySelector<HTMLButtonElement>(".pm-image-browser-insert")?.click();
    expect(overlay()).toBeNull();
  });

  it("closes even when the insert dispatch throws (double-click)", async () => {
    const { view } = trackedView();
    await openAndLoad(view);
    view.dispatch = () => {
      throw new Error("dispatch on destroyed view");
    };

    const card = document.querySelector<HTMLElement>(".pm-image-browser-card");
    card?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    expect(overlay()).toBeNull();
  });
});

// ── Accessibility (Palette PR #1039) ────────────────────────────────

describe("openImageBrowser", () => {
  let container: HTMLElement;
  let view: EditorView;

  beforeEach(() => {
    container = document.createElement("div");
    document.body.appendChild(container);
    const state = EditorState.create({ schema: richSchema });
    view = new EditorView(container, { state });

    // Mock fetch for /api/images
    vi.stubGlobal(
      "fetch",
      vi.fn().mockImplementation(async (url: string) => {
        if (url === "/api/images") {
          return {
            ok: true,
            status: 200,
            json: async () => ({
              images: [
                {
                  hash: "hash1",
                  name: "test1.png",
                  url: "/blob/hash1?filename=test1.png",
                  size: 1024,
                },
                {
                  hash: "hash2",
                  name: "test2.jpg",
                  url: "/blob/hash2?filename=test2.jpg",
                  size: 2048,
                },
              ],
              next_cursor: null,
            }),
          };
        }
        return { ok: false, status: 404 };
      }),
    );
  });

  afterEach(() => {
    vi.restoreAllMocks();
    view.destroy();
    container.remove();
    // Clean up any remaining overlays
    const overlay = document.querySelector(".pm-image-browser-overlay");
    if (overlay) overlay.remove();
  });

  it("renders overlay and dialog with proper ARIA attributes", () => {
    openImageBrowser(view, richSchema);

    const dialog = document.querySelector(".pm-image-browser-dialog");
    expect(dialog).not.toBeNull();
    expect(dialog?.getAttribute("role")).toBe("dialog");
    expect(dialog?.getAttribute("aria-modal")).toBe("true");
    expect(dialog?.getAttribute("aria-label")).toBe("Image Browser");

    const closeBtn = document.querySelector(".pm-image-browser-close");
    expect(closeBtn).not.toBeNull();
    expect(closeBtn?.getAttribute("aria-label")).toBe("Close image browser");
  });

  it("does not create duplicate overlays when called twice", () => {
    openImageBrowser(view, richSchema);
    openImageBrowser(view, richSchema);

    const overlays = document.querySelectorAll(".pm-image-browser-overlay");
    expect(overlays.length).toBe(1);
  });

  it("renders image cards with accessibility attributes and handles selection and keyboard events", async () => {
    openImageBrowser(view, richSchema);

    // Allow promise tick to complete fetchImages .then()
    await new Promise((resolve) => setTimeout(resolve, 50));

    const cards = document.querySelectorAll<HTMLElement>(".pm-image-browser-card");
    expect(cards.length).toBe(2);
    const firstCard = cards[0];
    expect(firstCard.getAttribute("role")).toBe("button");
    expect(firstCard.getAttribute("tabindex")).toBe("0");
    expect(firstCard.getAttribute("aria-label")).toBe("Select image test1.png");

    const insertBtn = document.querySelector<HTMLButtonElement>(".pm-image-browser-insert");
    expect(insertBtn?.disabled).toBe(true);

    // Press Enter to select card via keyboard
    firstCard.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }) as unknown as Event);

    expect(firstCard.classList.contains("selected")).toBe(true);
    expect(insertBtn?.disabled).toBe(false);
  });

  it("closes dialog when Escape key is pressed", () => {
    openImageBrowser(view, richSchema);

    expect(document.querySelector(".pm-image-browser-overlay")).not.toBeNull();

    // Cast needed: Datastar overrides Document.dispatchEvent to only accept DatastarSignalEvent
    (document as unknown as EventTarget).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));

    expect(document.querySelector(".pm-image-browser-overlay")).toBeNull();
  });

  it("closes dialog when close button is clicked", () => {
    openImageBrowser(view, richSchema);

    const closeBtn = document.querySelector<HTMLButtonElement>(".pm-image-browser-close");
    closeBtn?.click();

    expect(document.querySelector(".pm-image-browser-overlay")).toBeNull();
  });

  it("announces status, exposes selection, and manages focus", async () => {
    openImageBrowser(view, richSchema);

    // Focus moves into the dialog on open.
    expect(document.activeElement?.className).toContain("pm-image-browser-close");

    // Loading / empty states are announced via the grid live region.
    const grid = document.querySelector(".pm-image-browser-grid");
    expect(grid?.getAttribute("role")).toBe("status");
    expect(grid?.getAttribute("aria-live")).toBe("polite");

    await vi.waitFor(() => {
      expect(document.querySelector(".pm-image-browser-card")).not.toBeNull();
    });

    // Selection state is exposed to assistive tech.
    const firstCard = document.querySelector<HTMLElement>(".pm-image-browser-card");
    expect(firstCard?.getAttribute("aria-pressed")).toBe("false");
    firstCard?.click();
    expect(firstCard?.getAttribute("aria-pressed")).toBe("true");

    // Closing returns focus to the editor.
    document.querySelector<HTMLButtonElement>(".pm-image-browser-close")?.click();
    expect(document.activeElement).toBe(view.dom);
  });

  it("announces load failures as an alert", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new Error("offline");
      }),
    );
    openImageBrowser(view, richSchema);

    await vi.waitFor(() => {
      expect(document.querySelector('[role="alert"]')).not.toBeNull();
    });
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("Failed to load images");
  });
});

// ── Malformed /api/images payloads (#7812) ─────────────────────────
//
// The /api/images contract is a page with an `images` array and nullable
// `next_cursor`. A wrong-shape 200 must
// fail closed: no cards, Insert stays disabled, and a clean failure
// message — never a raw TypeError, and never bogus cards built from
// unvalidated elements. Validation is all-or-nothing: one bad element
// rejects the whole payload instead of half-rendering the grid.

describe("malformed /api/images payloads", () => {
  const VALID = { hash: "abc123", name: "cat.png", url: "/blob/abc123?filename=cat.png", size: 42 };

  const cases: Array<[string, unknown]> = [
    ["null body", null],
    ["missing page cursor", { images: [VALID] }],
    ["non-array images", { images: VALID, next_cursor: null }],
    ["string body", "abc"],
    ["null element", { images: [null], next_cursor: null }],
    ["wrong-typed field", { images: [{ ...VALID, hash: 123 }], next_cursor: null }],
    [
      "missing field",
      { images: [{ hash: "abc123", name: "cat.png", url: "/blob/abc123?filename=cat.png" }], next_cursor: null },
    ],
    ["wrong-typed cursor", { images: [VALID], next_cursor: 123 }],
    ["one bad element among valid ones", { images: [VALID, null], next_cursor: null }],
  ];

  for (const [name, payload] of cases) {
    it(`fails closed on ${name}`, async () => {
      stubFetchPayload(payload);
      const { view } = trackedView();
      await openAndFail(view);

      expect(document.querySelectorAll(".pm-image-browser-card")).toHaveLength(0);
      expect(gridText()).not.toContain("TypeError");
      expect(gridText()).not.toContain("undefined");
      const insertBtn = document.querySelector<HTMLButtonElement>(".pm-image-browser-insert");
      expect(insertBtn?.disabled).toBe(true);
    });
  }

  it("retries /api/images once on timeout and reports the timeout message", async () => {
    vi.useFakeTimers();
    try {
      const fetchMock = vi.fn(
        (_input: RequestInfo | URL, init?: RequestInit) =>
          new Promise<Response>((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
          }),
      );
      vi.stubGlobal("fetch", fetchMock);
      const { view } = trackedView();
      openImageBrowser(view, richSchema);
      await vi.advanceTimersByTimeAsync(20_000);
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(document.querySelector('[role="alert"]')?.textContent).toContain("timed out");
    } finally {
      vi.useRealTimers();
    }
  });
});
