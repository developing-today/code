import { expect, test, type Page, type WebSocket as ObservedSocket } from "@playwright/test";

/**
 * World-surface E2E (#1322, Phase 9 slice of #1076).
 *
 * The world surface (presenter, input/viewport, chat-adjacent records
 * readback, reflow) had no browser-level coverage: pkgs/id/e2e/tests/ held
 * only editor-focused specs. These tests join the lobby world (hosted by
 * the disposable signed loopback server with the same roc-screen bytes)
 * and assert, in a real browser against a real server:
 *
 * - the screen surface renders cell text (not guest HTML),
 * - a keypress and a paste each move the program state and the view updates,
 * - records readback pages with the after cursor and both pages render,
 * - a viewport resize re-renders a reflowed surface (cross-ref #811).
 *
 * The tests in this file share one ephemeral server per project (#229), so
 * the fixture counter accumulates across tests: assertions use before/after
 * deltas, never absolute counts.
 */

// Test-local token matching the disposable signed_world_e2e example.
const WORLD_ADMIN_TOKEN = "signed-world-e2e-local-only";
type JoinIdentity = { expected_module_hash: string; expected_release_identity: string };
type GuestEvent = { type?: string; width?: number; text?: string };

/** Join the lobby world as a fresh guest via the page's own invite + join UI. */
async function joinWorldAsGuest(
  page: Page,
  guestName: string,
  observeGuestEvent?: (event: GuestEvent) => void,
): Promise<JoinIdentity> {
  await page.goto("/world");
  await expect(page).toHaveTitle("World - id");
  await expect(page.locator("[data-world-app]")).toBeVisible();
  // Before joining there is no surface, only the placeholder.
  await expect(page.locator("[data-world-view]")).toContainText("Waiting for a world view");

  await page.fill("[data-world-name]", guestName);
  await page.fill("[data-world-admin]", WORLD_ADMIN_TOKEN);
  await page.click("[data-world-invite]");
  // The invite round-trip fills the (persisted) capability input.
  await expect(page.locator("[data-world-capability]")).not.toHaveValue("", { timeout: 15_000 });

  await page.click("[data-world-join]");
  // A fresh browser context must review the verified release before a
  // guest socket can connect. Follow the production UI, not a test override.
  const status = page.locator("[data-world-status]");
  const acceptOnce = page.locator("[data-world-connect-once]");
  await expect(status).toHaveText("Review the verified release before connecting", { timeout: 15_000 });
  await expect(page.locator("[data-world-release-summary]")).toContainText("Verified release");
  await expect(page.locator("[data-world-view]")).toContainText("Waiting for a world view");
  await expect(acceptOnce).toBeEnabled();
  // Read only the public binding from the actual post-consent join frame.
  const observed: Partial<JoinIdentity> = {};
  const observeSocket = (socket: ObservedSocket) => {
    if (new URL(socket.url()).pathname !== "/ws/world") return;
    socket.on("framesent", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type !== "join") {
        // Do not forward tokens or arbitrary frame fields to test assertions.
        observeGuestEvent?.({ type: frame.type, width: frame.width, text: frame.text });
        return;
      }
      if (typeof frame.expected_module_hash === "string") {
        observed.expected_module_hash = frame.expected_module_hash;
      }
      if (typeof frame.expected_release_identity === "string") {
        observed.expected_release_identity = frame.expected_release_identity;
      }
    });
  };
  // The page is isolated per test; keep its observer subscribed so the
  // subsequent paste and resize assertions see the same accepted socket.
  page.on("websocket", observeSocket);
  await acceptOnce.click();
  await expect(status).toHaveText("Connected", { timeout: 15_000 });
  const { expected_module_hash, expected_release_identity } = observed;
  if (!expected_module_hash || !expected_release_identity) {
    throw new Error("Connected signed world did not send both verified join identities");
  }
  return { expected_module_hash, expected_release_identity };
}

/** The current fixture counter as rendered in the screen surface. */
async function screenCount(page: Page): Promise<number> {
  const text = await page.locator("[data-world-view]").innerText();
  // The presenter renders one DOM node per cell in a CSS grid, so innerText
  // separates every cell with a newline; the logical screen text is the
  // row-major cell stream with those separators removed (#15170).
  const match = /count=(\d+)/.exec(text.replace(/\r?\n/g, ""));
  if (!match) throw new Error(`no count=N in world view: ${JSON.stringify(text)}`);
  return Number(match[1]);
}

test.describe("World surface", () => {
  test("join renders cell text on a Screen surface (not guest HTML)", async ({ page }) => {
    await joinWorldAsGuest(page, `surface-${Date.now()}`);

    const view = page.locator("[data-world-view]");
    // The presenter replaced the placeholder with a validated cell grid:
    // a role=img grid with a "columns by rows" label, not guest HTML text.
    const screen = view.locator(".id-world-screen");
    await expect(screen).toBeVisible({ timeout: 15_000 });
    await expect(view.locator('[role="img"]')).toHaveAttribute("aria-label", /World screen, \d+ columns by \d+ rows/);
    await expect(view).not.toContainText("Waiting for a world view");
    // The roc-screen fixture renders its counter through Screen cells.
    await expect.poll(() => screenCount(page)).toBeGreaterThanOrEqual(0);
    // The join is journaled in the event log.
    await expect(page.locator("[data-world-log]")).toContainText(/Connected to lobby at event \d+/);
  });

  test("a keypress sends input and the view updates", async ({ page }) => {
    await joinWorldAsGuest(page, `key-${Date.now()}`);
    const surface = page.locator("[data-world-view] .id-world-screen");
    await expect(surface).toBeVisible({ timeout: 15_000 });

    const before = await screenCount(page);
    // The view is focusable (tabindex=0): a printable key becomes an input frame.
    await page.locator("[data-world-view]").focus();
    await page.keyboard.press("+");
    // The roc-screen fixture counts "+" presses: the surface re-renders with +1.
    await expect.poll(() => screenCount(page), { timeout: 15_000 }).toBe(before + 1);
    // The input event frame arrived back over the live channel.
    await expect(page.locator("[data-world-log]")).toContainText(/input #\d+ from player/, {
      timeout: 15_000,
    });
  });

  test("a paste sends a paste frame and the view updates", async ({ page }) => {
    const pasted: string[] = [];
    await joinWorldAsGuest(page, `paste-${Date.now()}`, (event) => {
      if (event.type === "paste" && typeof event.text === "string") pasted.push(event.text);
    });
    const surface = page.locator("[data-world-view] .id-world-screen");
    await expect(surface).toBeVisible({ timeout: 15_000 });

    const before = await screenCount(page);
    // Exercise the browser's paste event and live socket, without relying on
    // the headless worker's global OS clipboard or testing its copy shortcut.
    const pane = page.locator("[data-world-view]");
    await pane.focus();
    const result = await pane.evaluate((element) => {
      const clipboardData = new DataTransfer();
      clipboardData.setData("text/plain", "++");
      // Firefox's synthetic ClipboardEvent replaces initializer clipboard
      // data with an empty transfer in this headless runner. Supply the
      // test input on this event alone; the real app listener and socket run.
      const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
      Object.defineProperty(event, "clipboardData", { value: clipboardData });
      const text = event.clipboardData?.getData("text/plain");
      element.dispatchEvent(event);
      return { text, handled: event.defaultPrevented };
    });
    expect(result).toEqual({ text: "++", handled: true });
    await expect.poll(() => pasted).toEqual(["++"]);
    // The pasted "++" is two "+" presses for the fixture: +2.
    await expect.poll(() => screenCount(page), { timeout: 15_000 }).toBe(before + 2);
    await expect(page.locator("[data-world-log]")).toContainText(/input #\d+ from player/, {
      timeout: 15_000,
    });
  });

  test("records readback pages with the after cursor, both pages render", async ({ page }) => {
    const identity = await joinWorldAsGuest(page, `records-${Date.now()}`);
    const recordsView = page.locator("[data-world-records]");
    // The snapshot triggers the first-page records fetch, rendered as JSON.
    await expect(recordsView).toContainText(/"count": \d+/, { timeout: 15_000 });
    const rendered = JSON.parse((await recordsView.innerText()) || "{}") as Record<string, unknown>;

    // Page the guest records channel with the after cursor over a second,
    // in-page WebSocket: a real browser socket against the real server, so
    // the guest-channel pagination path is covered beyond the client's
    // automatic first-page fetch above.
    const capability = await page.locator("[data-world-capability]").inputValue();
    const socketUrl = new URL("/ws/world", page.url()).toString().replace(/^http/, "ws");
    const pages = await page.evaluate(
      async ({ socketUrl, capability, identity }) => {
        type RecordsFrame = {
          type?: string;
          records?: Record<string, unknown>;
          next_after?: string | null;
          message?: string;
        };
        const nextFrame = (socket: WebSocket): Promise<string> =>
          new Promise((resolve, reject) => {
            const timer = window.setTimeout(() => reject(new Error("aux world frame timeout")), 10_000);
            socket.addEventListener(
              "message",
              (event) => {
                window.clearTimeout(timer);
                resolve(String(event.data));
              },
              { once: true },
            );
          });
        const socket = new WebSocket(socketUrl);
        await new Promise<void>((resolve, reject) => {
          const timer = window.setTimeout(() => reject(new Error("aux world open timeout")), 10_000);
          socket.addEventListener(
            "open",
            () => {
              window.clearTimeout(timer);
              resolve();
            },
            { once: true },
          );
          socket.addEventListener(
            "error",
            () => {
              window.clearTimeout(timer);
              reject(new Error("aux world socket error"));
            },
            { once: true },
          );
        });
        const send = (frame: Record<string, unknown>): void => {
          socket.send(JSON.stringify(frame));
        };
        const nextRecords = async (): Promise<RecordsFrame> => {
          for (;;) {
            const frame = JSON.parse(await nextFrame(socket)) as RecordsFrame;
            if (frame.type === "records") return frame;
            if (frame.type === "error") throw new Error(`aux records failed: ${frame.message ?? ""}`);
          }
        };
        try {
          send({ type: "join", capability, ...identity, after: null, screen_patches: true });
          for (;;) {
            const frame = JSON.parse(await nextFrame(socket)) as { type?: string; message?: string };
            if (frame.type === "snapshot") break;
            if (frame.type === "error") throw new Error(`aux join failed: ${frame.message ?? ""}`);
          }
          send({ type: "records", capability });
          const first = await nextRecords();
          const keys = Object.keys(first.records ?? {}).sort();
          // The fixture keeps a single record, so the first page is also the
          // last: page explicitly after its final key to cover the cursor.
          send({ type: "records", capability, after: keys.length > 0 ? keys[keys.length - 1] : "" });
          const second = await nextRecords();
          return { first, second };
        } finally {
          socket.close();
        }
      },
      { socketUrl, capability, identity },
    );

    // The fixture's single record arrives alone: first page holds the count
    // and reports no further page, the explicit after-cursor fetch returns
    // the empty remainder and terminates the chain.
    expect(pages.first.next_after).toBeNull();
    expect(pages.second.records).toEqual({});
    expect(pages.second.next_after).toBeNull();
    // Both pages union to exactly what the UI rendered.
    expect({ ...(pages.first.records ?? {}), ...(pages.second.records ?? {}) }).toEqual(rendered);
  });

  test("viewport resize re-renders a reflowed surface", async ({ page }) => {
    const widths: number[] = [];
    await joinWorldAsGuest(page, `resize-${Date.now()}`, (event) => {
      if (event.type === "resize" && typeof event.width === "number") widths.push(event.width);
    });
    const view = page.locator("[data-world-view]");
    const screen = view.locator('[role="img"]');
    await expect(view.locator(".id-world-screen")).toBeVisible({ timeout: 15_000 });
    // Full-width desktop viewport: the fixture lays out at 30 columns.
    await expect(screen).toHaveAttribute("aria-label", "World screen, 30 columns by 3 rows", {
      timeout: 15_000,
    });
    await expect.poll(() => screenCount(page)).toBeGreaterThanOrEqual(0);

    // Resize the actual pane, which is what ResizeObserver measures. The
    // surrounding grid can impose a larger minimum when the window alone
    // shrinks; this case verifies the live pane reflow contract, not CSS
    // breakpoints in the surrounding responsive page (tracked in #19763).
    const pane = view;
    await pane.evaluate((element) => {
      // Give the content box ~24 cells: narrow enough to require reflow,
      // but large enough to fit the fixture's 20-column compact surface.
      const fontSize = Number.parseFloat(getComputedStyle(element).fontSize) || 16;
      element.style.boxSizing = "content-box";
      element.style.inlineSize = `${24.5 * 0.6 * fontSize}px`;
    });
    await expect
      .poll(() => {
        const width = widths.at(-1) ?? 0;
        return width >= 20 && width < 30;
      })
      .toBe(true);
    await expect(screen).toHaveAttribute("aria-label", "World screen, 20 columns by 3 rows", {
      timeout: 15_000,
    });
    // The reflowed surface still renders the program state, not an error.
    await expect.poll(() => screenCount(page)).toBeGreaterThanOrEqual(0);

    // Restore normal desktop pane sizing and require the actual reflow back.
    await pane.evaluate((element) => {
      element.style.removeProperty("inline-size");
      element.style.removeProperty("box-sizing");
    });
    await expect.poll(() => widths.at(-1) ?? 0).toBeGreaterThanOrEqual(30);
    await expect(screen).toHaveAttribute("aria-label", "World screen, 30 columns by 3 rows", {
      timeout: 15_000,
    });
  });
});
