import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSED = 3;
  static instances: FakeWebSocket[] = [];

  readyState = FakeWebSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;

  constructor(_url: string) {
    FakeWebSocket.instances.push(this);
  }

  open(): void {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.();
  }

  drop(): void {
    this.readyState = FakeWebSocket.CLOSED;
    this.onclose?.();
  }

  close(): void {
    this.readyState = FakeWebSocket.CLOSED;
  }
}

// `main.ts` runs `init()` as an import side effect (immediately, or on
// DOMContentLoaded), and every `init()` opens the tag WebSocket. Import it
// lazily here, after the stubs below are installed, so neither the
// import-time run nor any per-test run ever constructs a real WebSocket.
async function initApp(): Promise<void> {
  const { init } = await import("./main");
  await init();
}

function stubAppEnvironment(): void {
  FakeWebSocket.instances = [];
  vi.stubGlobal("WebSocket", FakeWebSocket);
  // The identity bootstrap runs on every `init()`; keep it off the network
  // too, or a dead dev server turns its rejection into an uncaught error.
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      throw new Error("offline test fetch");
    }),
  );
  // Dummy token so ensureIdentity does not hit the network in Happy DOM.
  localStorage.setItem("id_identity_token", "dummy-token");
  localStorage.setItem("id_identity_client_id", "dummy-client");
}

// Every `init()` call opens the tag WebSocket. Without a stub, Happy DOM dials
// the real `ws://<host>/ws/tags`, and in CI the refused connection surfaces as an
// uncaught error that fails the whole run. Stub the socket for the entire file so
// no test depends on a live server being up.
beforeEach(() => {
  stubAppEnvironment();
});

// The first `import("./main")` loads the whole app module graph cold and runs
// `init()` as a side effect. That one-time cost (about 1.5-2s unloaded, several
// times that on a loaded CI runner) is paid here, under this hook's own budget,
// so the first test's 5000ms budget covers only the assertions it names.
beforeAll(async () => {
  stubAppEnvironment();
  await initApp();
  window.idApp?.disconnectTagsWs();
  vi.unstubAllGlobals();
  localStorage.clear();
}, 30_000);

afterEach(() => {
  window.idApp?.disconnectTagsWs();
  vi.unstubAllGlobals();
  localStorage.clear();
  document.body.innerHTML = "";
});

describe("editor tag removal accessibility", () => {
  it("renders tag remove buttons with descriptive aria-label", async () => {
    // Setup minimal DOM required by init and renderEditorTags
    document.body.innerHTML = `
      <div id="editor-tag-panel" data-filename="test.md">
        <div id="editor-tag-list"></div>
      </div>
    `;

    // Store a dummy token in localStorage so ensureIdentity doesn't throw NetworkError in Happy DOM
    localStorage.setItem("id_identity_token", "dummy-token");
    localStorage.setItem("id_identity_client_id", "dummy-client");

    await initApp();

    window.idApp.renderEditorTags([
      { key: "project", value: "alpha" },
      { key: "pinned", value: null },
    ]);

    const removeButtons = document.querySelectorAll<HTMLButtonElement>(".tag-remove-btn");
    expect(removeButtons.length).toBe(2);

    expect(removeButtons[0].getAttribute("aria-label")).toBe("Remove tag project: alpha");
    expect(removeButtons[0].getAttribute("title")).toBe("Remove tag");

    expect(removeButtons[1].getAttribute("aria-label")).toBe("Remove tag pinned");
    expect(removeButtons[1].getAttribute("title")).toBe("Remove tag");
  });
});

describe("editor tag provenance and upload origin (#26228)", () => {
  const setup = async () => {
    document.body.innerHTML = `
      <div id="editor-tag-panel" data-filename="test.md">
        <div id="editor-tag-list"></div>
      </div>
    `;
    localStorage.setItem("id_identity_token", "dummy-token");
    localStorage.setItem("id_identity_client_id", "dummy-client");
    await initApp();
  };
  const author = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

  it("shows who applied each tag and when, and leaves plain tags untitled", async () => {
    await setup();
    window.idApp.renderEditorTags([
      { key: "project", value: "alpha", author, timestamp: 1765929600000000 },
      { key: "pinned", value: null },
    ]);
    const pills = document.querySelectorAll<HTMLElement>(".tag-pill-removable");
    expect(pills.length).toBe(2);
    expect(pills[0].dataset.provenance).toBe("set by a1b2c3d4… on 2025-12-17 00:00 UTC");
    expect(pills[0].title).toBe(`set by a1b2c3d4… on 2025-12-17 00:00 UTC (author ${author})`);
    expect(pills[1].title).toBe("");
    expect(pills[1].dataset.provenance).toBeUndefined();
    expect(document.querySelector(".tag-origin")).toBeNull();
  });

  it("shows the upload origin on its own line, not as a removable pill", async () => {
    await setup();
    vi.stubGlobal("fetch", async () => ({
      ok: true,
      status: 200,
      json: async () => [
        { subject: "test.md", key: "origin", value: author, timestamp: 1765929600000000, author },
        { subject: "test.md", key: "created", value: "1765929600", timestamp: 1765929600000000, author },
        { subject: "test.md", key: "project", value: "alpha", timestamp: 1765929660000000, author },
      ],
    }));
    try {
      await window.idApp.loadFileTags("test.md");
    } finally {
      vi.unstubAllGlobals();
    }
    const pills = document.querySelectorAll<HTMLElement>(".tag-pill-removable");
    expect([...pills].map((pill) => pill.firstChild?.textContent)).toEqual(["project: alpha"]);
    expect(pills[0].dataset.provenance).toBe("set by a1b2c3d4… on 2025-12-17 00:01 UTC");
    const origin = document.querySelector<HTMLElement>(".tag-origin");
    expect(origin?.textContent).toBe("origin: a1b2c3d4…");
    expect(origin?.title).toBe(`Uploaded from node ${author}`);
  });

  it("shows no origin line for a file with no recorded origin", async () => {
    await setup();
    window.idApp.renderEditorTags([{ key: "project", value: "alpha" }], null);
    expect(document.querySelector(".tag-origin")).toBeNull();
  });
});

describe("loadFileTags response validation (#7841)", () => {
  const setup = async () => {
    document.body.innerHTML = `
      <div id="editor-tag-panel" data-filename="test.md">
        <div id="editor-tag-list"></div>
      </div>
    `;
    localStorage.setItem("id_identity_token", "dummy-token");
    localStorage.setItem("id_identity_client_id", "dummy-client");
    await initApp();
  };

  it("replaces stale pills with the load-failure state on a wrong-shape 200", async () => {
    await setup();
    window.idApp.renderEditorTags([{ key: "stale", value: "old" }]);
    expect(document.querySelectorAll(".tag-pill-removable").length).toBe(1);

    vi.stubGlobal("fetch", async () => ({ ok: true, status: 200, json: async () => ({}) }));
    try {
      await window.idApp.loadFileTags("other.md");
    } finally {
      vi.unstubAllGlobals();
    }

    expect(document.querySelectorAll(".tag-pill-removable").length).toBe(0);
    expect(document.querySelector(".tag-load-error")?.textContent).toBe("failed to load tags");
  });

  it("renders the object control shape and filters system tags", async () => {
    await setup();
    vi.stubGlobal("fetch", async () => ({
      ok: true,
      status: 200,
      json: async () => ({
        tags: [
          { key: "project", value: "alpha" },
          { key: "created", value: "2026-01-01" },
          { key: "plain", value: null },
        ],
      }),
    }));
    try {
      await window.idApp.loadFileTags("test.md");
    } finally {
      vi.unstubAllGlobals();
    }

    const pills = [...document.querySelectorAll(".tag-pill-removable")].map((p) => p.textContent?.replace("×", ""));
    expect(pills).toEqual(["project: alpha", "plain"]);
  });
});

describe("tag WebSocket resync", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new Error("offline test fetch");
      }),
    );
    document.body.innerHTML = '<div id="main"><div id="file-list-content"></div></div>';
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("refreshes the visible file list after the server closes a lagged socket", async () => {
    const fetchMock = vi.mocked(fetch);
    await initApp();

    const first = FakeWebSocket.instances[0];
    expect(first).toBeDefined();
    first.open();
    expect(fetchMock.mock.calls.filter(([url]) => url === "/api/files")).toHaveLength(1);

    first.drop();
    vi.advanceTimersByTime(5_000);
    const reconnected = FakeWebSocket.instances[1];
    expect(reconnected).toBeDefined();
    reconnected.open();
    expect(fetchMock.mock.calls.filter(([url]) => url === "/api/files")).toHaveLength(2);
  });
});
