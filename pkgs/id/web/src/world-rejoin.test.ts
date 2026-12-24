import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { installVerifiedWorldReleaseMock, restoreWorldReleaseMock, TEST_RELEASE_IDENTITY } from "./world-test-connect";
import * as worldHttp from "./world-http";
import type { VerifiedWorldRelease } from "./world-http";

/**
 * #1461 regression tests: the world page's rejoin path.
 *
 * A real browser dispatches a socket's `close` event ASYNCHRONOUSLY,
 * after the click handler that called `close()` has finished. The fake
 * below reproduces that timing - a synchronous dispatch is exactly
 * what hid this bug from the existing contract tests.
 */

const here = dirname(fileURLToPath(import.meta.url));

/** The world page markup, read from the Rust template so the test cannot drift from it. */
function worldPageMarkup(): string {
  const source = readFileSync(resolve(here, "../../crates/id-web/src/templates.rs"), "utf8");
  const start = source.indexOf("pub fn render_world_page");
  const open = source.indexOf('r#"', start);
  const close = source.indexOf('"#;', open);
  if (start < 0 || open < 0 || close < 0) throw new Error("world page template not found in templates.rs");
  return source.slice(open + 3, close);
}

class FakeSocket extends EventTarget {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static readonly all: FakeSocket[] = [];

  readyState = FakeSocket.CONNECTING;
  bufferedAmount = 0;
  onclose: ((event: Event) => void) | null = null;
  readonly sentFrames: Array<Record<string, unknown>> = [];

  constructor(readonly url: string) {
    super();
    FakeSocket.all.push(this);
  }

  send(data: string): void {
    if (this.readyState !== FakeSocket.OPEN) throw new Error(`send on a socket in state ${this.readyState}`);
    this.sentFrames.push(JSON.parse(data) as Record<string, unknown>);
  }

  /** Client-initiated close: the close EVENT arrives asynchronously, as in a browser. */
  close(): void {
    if (this.readyState === FakeSocket.CLOSED) return;
    this.readyState = FakeSocket.CLOSED;
    setTimeout(() => this.dispatchEvent(new Event("close")), 0);
  }

  /** Server-initiated drop: also asynchronous. */
  serverDrop(): void {
    this.close();
  }

  open(): void {
    this.readyState = FakeSocket.OPEN;
    this.dispatchEvent(new Event("open"));
  }

  deliver(frame: Record<string, unknown>): void {
    this.dispatchEvent(new MessageEvent("message", { data: JSON.stringify(frame) }));
  }

  sent(type: string): Array<Record<string, unknown>> {
    return this.sentFrames.filter((frame) => frame.type === type);
  }
}

class FakeResizeObserver {
  constructor(readonly callback: ResizeObserverCallback) {}
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
}

const flushAsync = () => new Promise((resolveFlush) => setTimeout(resolveFlush, 10));
const sleep = (ms: number) => new Promise((resolveSleep) => setTimeout(resolveSleep, ms));

describe("world page rejoin (ghost WebSocket, #1461)", () => {
  const realWebSocket = globalThis.WebSocket;
  const realResizeObserver = globalThis.ResizeObserver;
  let root: HTMLElement;
  const q = <T extends HTMLElement>(selector: string): T => {
    const found = root.querySelector<T>(selector);
    if (!found) throw new Error(`missing ${selector}`);
    return found;
  };
  const status = () => q("[data-world-status]").textContent;

  beforeAll(async () => {
    vi.stubGlobal("WebSocket", FakeSocket);
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    await installVerifiedWorldReleaseMock();
    sessionStorage.clear();
    document.body.innerHTML = worldPageMarkup();
    await import("./world");
    root = document.querySelector<HTMLElement>("[data-world-app]") as HTMLElement;
    expect(root.dataset.initialized).toBe("true");
  });

  afterAll(() => {
    vi.stubGlobal("WebSocket", realWebSocket);
    vi.stubGlobal("ResizeObserver", realResizeObserver);
    restoreWorldReleaseMock();
    document.body.innerHTML = "";
  });

  it("rejoin retires the old socket: its async close spawns no ghost connection", async () => {
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    q<HTMLButtonElement>("[data-world-join]").click();
    expect(FakeSocket.all).toHaveLength(0);
    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    expect(q("[data-world-release-summary]").textContent).toContain("This tab has not accepted this publisher key.");
    expect(q("[data-world-release-summary]").textContent).toContain(
      "Publisher key: 2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1",
    );
    expect(q<HTMLButtonElement>("[data-world-connect-once]").textContent).toBe("Accept publisher and connect once");
    q<HTMLButtonElement>("[data-world-connect-once]").click();
    expect(sessionStorage.getItem(`id-world-accepted-publisher:${window.location.host}:default`)).toBe(
      "2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1",
    );
    await vi.waitFor(() => expect(FakeSocket.all).toHaveLength(1));
    const first = FakeSocket.all[0];
    first.open();
    expect(first.sent("join")).toHaveLength(1);
    expect(first.sent("join")[0]?.expected_module_hash).toBe("ab".repeat(32));
    expect(first.sent("join")[0]?.expected_release_identity).toBe(TEST_RELEASE_IDENTITY);

    // Rejoin. The click retires socket 1, creates socket 2; socket 1's
    // close event lands afterwards, asynchronously. A verified release
    // requires a fresh explicit choice for each user initiated connection.
    q<HTMLButtonElement>("[data-world-join]").click();
    expect(FakeSocket.all).toHaveLength(1);
    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    expect(q("[data-world-release-summary]").textContent).toContain("This publisher key was accepted in this tab.");
    expect(q<HTMLButtonElement>("[data-world-connect-once]").textContent).toBe("Connect once");
    q<HTMLButtonElement>("[data-world-connect-once]").click();
    await vi.waitFor(() => expect(FakeSocket.all).toHaveLength(2));
    const second = FakeSocket.all[1];
    await flushAsync();

    // The retired socket's close must not overwrite the status line...
    expect(status()).toBe("Connecting…");
    second.open();
    // ...and the current socket joins exactly once, on itself.
    expect(second.sent("join")).toHaveLength(1);
    expect(second.sent("join")[0]?.expected_module_hash).toBe("ab".repeat(32));
    expect(second.sent("join")[0]?.expected_release_identity).toBe(TEST_RELEASE_IDENTITY);
    expect(first.sent("join")).toHaveLength(1);

    second.deliver({
      type: "snapshot",
      snapshot: { world_id: "lobby", current_sequence: 4, participants: [{ id: 1, display_name: "ada" }] },
    });
    expect(status()).toBe("Connected");

    // Frames arriving on the retired socket are ignored, not duplicated.
    const log = q("[data-world-log]");
    const linesBefore = log.childElementCount;
    first.deliver({
      type: "event",
      event: { sequence: 5, participant_id: 1, kind: { kind: "chat", data: "ghost echo" } },
    });
    expect(log.childElementCount).toBe(linesBefore);
    second.deliver({
      type: "event",
      event: { sequence: 5, participant_id: 1, kind: { kind: "chat", data: "real line" } },
    });
    expect(log.childElementCount).toBe(linesBefore + 1);

    // Long past the first reconnect backoff (500ms): still exactly two
    // sockets created - the ghost would have been a third.
    await sleep(700);
    expect(FakeSocket.all).toHaveLength(2);
  });

  it("requires explicit publisher acceptance when the signer key changes", async () => {
    FakeSocket.all.length = 0;
    sessionStorage.setItem(`id-world-accepted-publisher:${window.location.host}:default`, "ff".repeat(32));
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    q<HTMLButtonElement>("[data-world-join]").click();

    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    expect(q("[data-world-release-summary]").textContent).toContain("The publisher key changed");
    expect(q<HTMLButtonElement>("[data-world-connect-once]").textContent).toBe("Accept publisher and connect once");
    expect(FakeSocket.all).toHaveLength(0);

    q<HTMLButtonElement>("[data-world-connect-decline]").click();
    expect(FakeSocket.all).toHaveLength(0);
    sessionStorage.setItem(
      `id-world-accepted-publisher:${window.location.host}:default`,
      "2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1",
    );
  });

  it("requests new consent when the signed declaration changes but the module hash does not", async () => {
    FakeSocket.all.length = 0;
    const first: VerifiedWorldRelease = {
      moduleHash: "ab".repeat(32),
      releaseIdentity: TEST_RELEASE_IDENTITY,
      publisher: "2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1",
      messageSet: ["chat.read"],
      tableVersion: 3,
    };
    const changed: VerifiedWorldRelease = {
      ...first,
      releaseIdentity: "cd".repeat(32),
      messageSet: ["chat.write"],
    };
    let resolutions = 0;
    const resolver = vi
      .spyOn(worldHttp, "resolveCurrentWorldRelease")
      .mockImplementation(async () => (resolutions++ === 0 ? first : changed));
    try {
      q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
      q<HTMLButtonElement>("[data-world-join]").click();
      await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
      q<HTMLButtonElement>("[data-world-connect-once]").click();

      // The first click consented to the initial declaration. Preflight then
      // returned a new signed manifest over identical bytes; the old consent
      // must be discarded before any WebSocket is constructed.
      await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
      expect(resolutions).toBe(2);
      expect(q("[data-world-release-summary]").textContent).toContain("message set: chat.write");
      expect(FakeSocket.all).toHaveLength(0);
      q<HTMLButtonElement>("[data-world-connect-decline]").click();
    } finally {
      resolver.mockRestore();
    }
  });

  it("holds the join socket until a verified release is explicitly accepted", async () => {
    FakeSocket.all.length = 0;
    q<HTMLInputElement>("[data-world-capability]").value = "unverified-capability";
    q<HTMLButtonElement>("[data-world-join]").click();
    expect(FakeSocket.all).toHaveLength(0);
    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    expect(q("[data-world-connect-notice]").hidden).toBe(false);
    q<HTMLButtonElement>("[data-world-connect-decline]").click();
    expect(FakeSocket.all).toHaveLength(0);
    q<HTMLButtonElement>("[data-world-join]").click();
    expect(FakeSocket.all).toHaveLength(0);
    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    q<HTMLButtonElement>("[data-world-connect-once]").click();
    await vi.waitFor(() => expect(FakeSocket.all).toHaveLength(1));
  });

  it("does not let an unknown-release confirmation bypass preflight", async () => {
    FakeSocket.all.length = 0;
    const realFetch = globalThis.fetch;
    vi.stubGlobal(
      "fetch",
      async () =>
        new Response(
          JSON.stringify({
            active_module_hash: "ab".repeat(32),
            active_module_provenance: null,
          }),
          { status: 200 },
        ),
    );
    try {
      q<HTMLInputElement>("[data-world-capability]").value = "legacy-capability";
      q<HTMLButtonElement>("[data-world-join]").click();
      await vi.waitFor(() => expect(status()).toMatch(/Release unavailable/));
      expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(true);
      q<HTMLButtonElement>("[data-world-connect-once]").click();
      expect(FakeSocket.all).toHaveLength(0);
    } finally {
      vi.stubGlobal("fetch", realFetch);
    }
  });

  it("a genuine unexpected drop still auto-reconnects with backoff", async () => {
    FakeSocket.all.length = 0;
    q<HTMLInputElement>("[data-world-capability]").value = "guest-capability";
    q<HTMLButtonElement>("[data-world-join]").click();
    await vi.waitFor(() => expect(q<HTMLButtonElement>("[data-world-connect-once]").disabled).toBe(false));
    q<HTMLButtonElement>("[data-world-connect-once]").click();
    await vi.waitFor(() => expect(FakeSocket.all).toHaveLength(1));
    const current = FakeSocket.all.at(-1) as FakeSocket;
    current.serverDrop();
    await flushAsync();
    expect(status()).toBe("Disconnected; retrying…");

    await vi.waitFor(() => expect(FakeSocket.all).toHaveLength(2), { timeout: 3000, interval: 50 });
    const reconnected = FakeSocket.all[1];
    reconnected.open();
    expect(reconnected.sent("join")).toHaveLength(1);
  });

  it("host view uses the admin header, shows an empty-program action, and blocks guest input", async () => {
    const realFetch = globalThis.fetch;
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, _init?: RequestInit) =>
        new Response(
          JSON.stringify({
            snapshot: {
              world_id: "lobby",
              current_sequence: 0,
              active_module_hash: null,
              participants: [],
            },
            view: null,
            surface: null,
            records_sequence: 0,
            records: {},
            next_after: null,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        ),
    );
    vi.stubGlobal("fetch", fetchMock);
    try {
      q<HTMLInputElement>("[data-world-admin]").value = "admin-secret";
      const previousCount = FakeSocket.all.length;
      q<HTMLButtonElement>("[data-world-host-view]").click();
      await flushAsync();

      expect(fetchMock).toHaveBeenCalledOnce();
      const [url, options] = fetchMock.mock.calls[0];
      expect(String(url)).not.toContain("admin-secret");
      expect((options?.headers as Record<string, string> | undefined)?.["x-world-admin-token"]).toBe("admin-secret");
      expect(q("[data-world-view]").textContent).toContain("No program is installed");
      expect(q<HTMLFormElement>("[data-world-chat-form]").hidden).toBe(true);
      expect(q<HTMLFormElement>("[data-world-input-form]").hidden).toBe(true);
      q("[data-world-view]").dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
      expect(status()).toBe("Host view is read-only");
      await flushAsync();
      expect(FakeSocket.all).toHaveLength(previousCount);
    } finally {
      vi.stubGlobal("fetch", realFetch);
    }
  });

  it("grant-page times out after a single POST attempt with a clear timeout status", async () => {
    const realFetch = globalThis.fetch;
    vi.useFakeTimers();
    const fetchMock = vi.fn(
      (_input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    try {
      q<HTMLButtonElement>("[data-world-grant-page-refresh]").click();
      await vi.advanceTimersByTimeAsync(worldHttp.WORLD_REQUEST_TIMEOUT_MS);
      expect(fetchMock).toHaveBeenCalledTimes(1);
      expect(String(fetchMock.mock.calls[0][0])).toBe("/api/world/grant-page");
      expect(q("[data-world-grant-page-status]").textContent).toBe(
        "Remembered permissions timed out. Refresh to try again.",
      );
      expect(q<HTMLButtonElement>("[data-world-grant-page-refresh]").disabled).toBe(false);
    } finally {
      vi.useRealTimers();
      vi.stubGlobal("fetch", realFetch);
    }
  });

  it("invite times out after a single POST attempt without duplicating invite creation", async () => {
    const realFetch = globalThis.fetch;
    vi.useFakeTimers();
    const fetchMock = vi.fn(
      (_input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    try {
      q<HTMLInputElement>("[data-world-admin]").value = "admin-secret";
      q<HTMLButtonElement>("[data-world-invite]").click();
      await vi.advanceTimersByTimeAsync(worldHttp.WORLD_REQUEST_TIMEOUT_MS);
      expect(fetchMock).toHaveBeenCalledTimes(1);
      expect(String(fetchMock.mock.calls[0][0])).toBe("/api/world/invite");
      expect(status()).toBe("Invite request timed out after 10s. Check before retrying.");
      expect(q<HTMLButtonElement>("[data-world-invite]").disabled).toBe(false);
    } finally {
      vi.useRealTimers();
      vi.stubGlobal("fetch", realFetch);
    }
  });

  it("host view retries once on timeout and reports a clear timeout status", async () => {
    const realFetch = globalThis.fetch;
    vi.useFakeTimers();
    const fetchMock = vi.fn(
      (_input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    try {
      q<HTMLInputElement>("[data-world-admin]").value = "admin-secret";
      q<HTMLButtonElement>("[data-world-host-view]").click();
      await vi.advanceTimersByTimeAsync(worldHttp.WORLD_REQUEST_TIMEOUT_MS * 2);
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(String(fetchMock.mock.calls[0][0])).toContain("/api/world/host-view?");
      expect(status()).toBe("Host view timed out after 10s. Refresh to try again.");
      expect(q<HTMLButtonElement>("[data-world-host-view]").disabled).toBe(false);
    } finally {
      vi.useRealTimers();
      vi.stubGlobal("fetch", realFetch);
    }
  });
});
