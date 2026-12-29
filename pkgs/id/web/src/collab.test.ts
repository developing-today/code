import { Packr, Unpackr } from "msgpackr";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  MAX_STEPS_MESSAGE_BYTES,
  MAX_STEPS_PER_MESSAGE,
  type StatusCallback,
  buildCollabWsUrl,
  createCollabConflict,
  initCollab,
  isContentMode,
  resolveCollabConflict,
  stepBatch,
  stepWireSize,
} from "./collab";
import { cursorPluginKey } from "./cursors";
import { getSendableSteps, getVersion } from "./editor";

// Same MessagePack configuration as collab.ts
const packr = new Packr({ useRecords: false, structuredClone: true });
const unpackr = new Unpackr({ useRecords: false, structuredClone: true });

const MSG_AUTH = 8;
const MSG_AUTH_OK = 9;
const MSG_NEW_VERSION = 7;
const MSG_INIT = 0;

/** Minimal WebSocket stand-in: records sent frames, lets the test drive
 * open/message/close by hand. No real network is involved. */
class FakeWebSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: FakeWebSocket[] = [];

  readonly CONNECTING = 0;
  readonly OPEN = 1;
  readonly CLOSING = 2;
  readonly CLOSED = 3;

  readyState = FakeWebSocket.CONNECTING;
  binaryType = "";
  sent: unknown[] = [];
  onopen: (() => void) | null = null;
  onclose: ((event: { code: number; reason: string }) => void) | null = null;
  onerror: ((event: unknown) => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;

  constructor(readonly url: string) {
    FakeWebSocket.instances.push(this);
  }

  send(data: unknown): void {
    this.sent.push(data);
  }

  close(): void {
    this.readyState = FakeWebSocket.CLOSED;
  }

  // Test drivers -----------------------------------------------------------
  open(): void {
    this.readyState = FakeWebSocket.OPEN;
    this.onopen?.();
  }

  deliver(msg: unknown): void {
    const packed = packr.pack(msg);
    const buf = packed.buffer.slice(packed.byteOffset, packed.byteOffset + packed.byteLength) as ArrayBuffer;
    this.onmessage?.({ data: buf });
  }

  drop(): void {
    this.readyState = FakeWebSocket.CLOSED;
    // 1006 = abnormal closure (a dropped connection, not an intentional one)
    this.onclose?.({ code: 1006, reason: "dropped" });
  }

  firstFrame(): unknown {
    expect(this.sent.length).toBeGreaterThan(0);
    return unpackr.unpack(this.sent[0] as Uint8Array);
  }
}

function makeContainer(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

const liveConnections: { disconnect: () => void }[] = [];
function track<T extends { disconnect: () => void }>(conn: T): T {
  liveConnections.push(conn);
  return conn;
}

function openCollab(onEditorReady = vi.fn(), onStatus?: StatusCallback) {
  const conn = track(
    initCollab(
      "ws://example.test/collab",
      makeContainer(),
      "doc-1",
      "notes.md",
      null,
      undefined,
      onStatus,
      onEditorReady,
    ),
  );
  const socket = FakeWebSocket.instances.at(-1)!;
  socket.open();
  return { conn, socket, onEditorReady };
}

// Raw mode schema-valid INIT: the raw schema only allows code_block nodes.
// (A paragraph doc in raw mode does not parse and is now rejected, #7884.)
const validInit = () => [MSG_INIT, 0, { type: "doc", content: [{ type: "code_block" }] }, "raw"];

describe("initCollab protocol handling (#1463, #2824)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) {
      liveConnections.pop()?.disconnect();
    }
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("#32942 omits private content and malformed frames from editor diagnostics", () => {
    const logs = vi.spyOn(console, "log").mockImplementation(() => {});
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      const { conn, socket } = openCollab();
      const privateText = "private-32942";
      socket.deliver([MSG_INIT, 0, { type: "doc", content: [{ type: privateText }] }, "raw"]);
      socket.deliver([
        MSG_INIT,
        0,
        { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: privateText }] }] },
        "raw",
      ]);
      const view = conn.editor!.view;
      view.dispatch(view.state.tr.insertText(privateText, 1));
      expect(socket.sent.length).toBeGreaterThan(0);
      socket.deliver([2, [{ stepType: privateText }], [privateText]]);
      socket.deliver([5, privateText]);
      socket.deliver([MSG_AUTH_OK, privateText, privateText, privateText]);
      socket.deliver([MSG_NEW_VERSION, privateText, privateText]);
      expect(errors.mock.calls.length).toBeGreaterThan(0);
      for (const args of [...logs.mock.calls, ...errors.mock.calls]) {
        expect(JSON.stringify(args)).not.toContain(privateText);
        expect(args.map(String).join(" ")).not.toContain(privateText);
      }
    } finally {
      logs.mockRestore();
      errors.mockRestore();
    }
  });

  it("reconnect AUTH sends the AUTH_OK refreshed token, not the init token", () => {
    const onTokenRefresh = vi.fn();
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", "OLD_TOKEN_A", onTokenRefresh),
    );

    const first = FakeWebSocket.instances[0];
    first.open();
    expect(first.firstFrame()).toEqual([MSG_AUTH, "OLD_TOKEN_A"]);

    // Server confirms identity and hands back a refreshed token
    first.deliver([MSG_AUTH_OK, "client-1", "alice", "NEW_TOKEN_B"]);
    expect(onTokenRefresh).toHaveBeenCalledWith("NEW_TOKEN_B");

    // Connection drops; the scheduled reconnect creates a second socket
    first.drop();
    vi.advanceTimersByTime(1_000);
    expect(FakeWebSocket.instances.length).toBe(2);

    const second = FakeWebSocket.instances[1];
    second.open();
    expect(second.firstFrame()).toEqual([MSG_AUTH, "NEW_TOKEN_B"]);

    conn.disconnect();
  });

  // Oracle (#7854): the frame-field validation contract — a
  // refreshed token is adopted only when it is a non-empty string,
  // and NEW_VERSION fires only for string hash/name. Malformed
  // frames are dropped, leaving the current token untouched.
  it.each([
    ["numeric", 12345],
    ["object", { token: "nested" }],
  ])("AUTH_OK with a %s token is dropped and the reconnect re-sends the old token", (_kind, badToken) => {
    const onTokenRefresh = vi.fn();
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", "OLD_TOKEN_A", onTokenRefresh),
    );

    const first = FakeWebSocket.instances[0];
    first.open();
    first.deliver([MSG_AUTH_OK, "client-1", "alice", badToken]);
    expect(onTokenRefresh).not.toHaveBeenCalled();

    first.drop();
    vi.advanceTimersByTime(1_000);
    const second = FakeWebSocket.instances[1];
    second.open();
    expect(second.firstFrame()).toEqual([MSG_AUTH, "OLD_TOKEN_A"]);

    conn.disconnect();
  });

  it("NEW_VERSION with a non-string hash is dropped; the string control fires", () => {
    const onNewVersion = vi.fn();
    const conn = track(
      initCollab(
        "ws://example.test/collab",
        makeContainer(),
        "doc-1",
        "notes.md",
        null,
        undefined,
        undefined,
        undefined,
        onNewVersion,
      ),
    );

    const socket = FakeWebSocket.instances[0];
    socket.open();
    socket.deliver([MSG_NEW_VERSION, { x: 1 }, "notes.md"]);
    expect(onNewVersion).not.toHaveBeenCalled();

    socket.deliver([MSG_NEW_VERSION, "abc123hash", "notes.md"]);
    expect(onNewVersion).toHaveBeenCalledWith("abc123hash", "notes.md");

    conn.disconnect();
  });

  it("reconnect without any refresh re-sends the init token", () => {
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", "ONLY_TOKEN", undefined),
    );

    const first = FakeWebSocket.instances[0];
    first.open();
    expect(first.firstFrame()).toEqual([MSG_AUTH, "ONLY_TOKEN"]);

    first.drop();
    vi.advanceTimersByTime(1_000);
    const second = FakeWebSocket.instances[1];
    second.open();
    expect(second.firstFrame()).toEqual([MSG_AUTH, "ONLY_TOKEN"]);

    conn.disconnect();
  });

  it("desync error reconnects and accepts a fresh Init", () => {
    const onEditorReady = vi.fn();
    const { conn, socket: first } = openCollab(onEditorReady);
    first.deliver([5, "Session desynchronized: 1 messages lost"]);

    expect(first.readyState).toBe(FakeWebSocket.CLOSED);
    vi.advanceTimersByTime(1_000);
    expect(FakeWebSocket.instances).toHaveLength(2);

    const second = FakeWebSocket.instances[1];
    second.open();
    second.deliver(validInit());
    expect(onEditorReady).toHaveBeenCalled();
    conn.disconnect();
  });

  it("anonymous connect sends no AUTH frame, before or after reconnect", () => {
    const conn = track(initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", null, undefined));

    const first = FakeWebSocket.instances[0];
    first.open();
    expect(first.sent.length).toBe(0);

    first.drop();
    vi.advanceTimersByTime(1_000);
    const second = FakeWebSocket.instances[1];
    second.open();
    expect(second.sent.length).toBe(0);

    conn.disconnect();
  });

  it("caps repeated open-then-drop failures until Init succeeds", () => {
    const statuses: string[] = [];
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", null, undefined, (status) =>
        statuses.push(status),
      ),
    );

    let socket = FakeWebSocket.instances[0];
    // The initial connection plus ten reconnects all reach OPEN, but the
    // server drops each one before sending Init.
    for (let i = 0; i < 11; i++) {
      socket.open();
      socket.drop();
      if (i < 10) {
        vi.advanceTimersToNextTimer();
        socket = FakeWebSocket.instances.at(-1)!;
      }
    }

    expect(FakeWebSocket.instances).toHaveLength(11);
    expect(statuses.at(-1)).toBe("error");
    conn.disconnect();
  });

  it("starts a fresh retry budget after receiving Init", () => {
    const statuses: string[] = [];
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", null, undefined, (status) =>
        statuses.push(status),
      ),
    );

    let socket = FakeWebSocket.instances[0];
    for (let i = 0; i < 10; i++) {
      socket.open();
      socket.drop();
      vi.advanceTimersToNextTimer();
      socket = FakeWebSocket.instances.at(-1)!;
    }

    socket.open();
    socket.deliver([0, 0, { type: "doc", content: [{ type: "code_block" }] }, "raw"]);
    socket.drop();
    vi.advanceTimersToNextTimer();
    socket = FakeWebSocket.instances.at(-1)!;

    // Ten failures after successful initialization may still schedule the
    // tenth retry; the following failed connection reaches the cap.
    for (let i = 0; i < 9; i++) {
      socket.open();
      socket.drop();
      if (i < 8) {
        vi.advanceTimersToNextTimer();
        socket = FakeWebSocket.instances.at(-1)!;
      }
    }
    expect(statuses.at(-1)).toBe("connecting");

    vi.advanceTimersToNextTimer();
    socket = FakeWebSocket.instances.at(-1)!;
    socket.open();
    socket.drop();
    expect(statuses.at(-1)).toBe("error");
    conn.disconnect();
  });

  it("does not reconnect after an intentional disconnect", () => {
    const conn = track(initCollab("ws://example.test/collab", makeContainer(), "doc-1"));
    const socket = FakeWebSocket.instances[0];

    socket.open();
    conn.disconnect();
    // A failed close handshake can surface as an abnormal close after the
    // client has already requested a normal, intentional close.
    socket.drop();
    vi.advanceTimersByTime(10_000);

    expect(FakeWebSocket.instances).toHaveLength(1);
  });

  it("drops non-array frames and still initializes from a later valid INIT (#2824)", () => {
    const onEditorReady = vi.fn();
    const { conn, socket } = openCollab(onEditorReady);
    vi.spyOn(console, "error").mockImplementation(() => {});

    for (const frame of [null, { type: MSG_INIT }, "not an array"]) {
      socket.deliver(frame);
      expect(conn.editor).toBeNull();
    }
    expect(onEditorReady).not.toHaveBeenCalled();

    socket.deliver(validInit());
    expect(conn.editor).not.toBeNull();
    expect(onEditorReady).toHaveBeenCalledOnce();
  });

  it("rejects malformed INIT version/document fields before editor initialization (#2824)", () => {
    const onEditorReady = vi.fn();
    const { conn, socket } = openCollab(onEditorReady);
    vi.spyOn(console, "error").mockImplementation(() => {});

    for (const frame of [
      [MSG_INIT],
      [MSG_INIT, "0", { type: "doc", content: [] }, "raw"],
      [MSG_INIT, 0, null, "raw"],
      [MSG_INIT, 0, [], "raw"],
      [MSG_INIT, 0, {}, "raw"],
    ]) {
      socket.deliver(frame);
      expect(conn.editor).toBeNull();
      expect(onEditorReady).not.toHaveBeenCalled();
    }

    socket.deliver(validInit());
    expect(conn.editor).not.toBeNull();
    expect(onEditorReady).toHaveBeenCalledOnce();
  });

  it("rejects INIT docs whose content entries do not parse against the mode schema (#7884)", () => {
    const onEditorReady = vi.fn();
    const { conn, socket } = openCollab(onEditorReady);
    vi.spyOn(console, "error").mockImplementation(() => {});

    // One bad entry must reject the whole INIT at the frame boundary:
    // before this check, Node.fromJSON threw inside initEditor and the
    // session silently continued with an empty editor.
    for (const doc of [
      // unknown node type alongside a valid paragraph
      {
        type: "doc",
        content: [
          { type: "paragraph", content: [{ type: "text", text: "good paragraph" }] },
          { type: "future_node_from_newer_server" },
        ],
      },
      // unknown mark type
      {
        type: "doc",
        content: [{ type: "paragraph", content: [{ type: "text", text: "hi", marks: [{ type: "future_mark" }] }] }],
      },
      // non-string text
      { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: 12345 }] }] },
      // numeric content entry
      { type: "doc", content: [42] },
    ]) {
      socket.deliver([MSG_INIT, 0, doc, "rich"]);
      expect(conn.editor).toBeNull();
      expect(onEditorReady).not.toHaveBeenCalled();
    }

    // Control: the same shape with only valid entries initializes normally.
    socket.deliver([
      MSG_INIT,
      0,
      { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "hello rich" }] }] },
      "rich",
    ]);
    expect(conn.editor).not.toBeNull();
    expect(onEditorReady).toHaveBeenCalledOnce();
    expect(conn.editor?.view.state.doc.textContent).toBe("hello rich");
  });

  it("rejects malformed INIT mode fields before editor initialization (#7859)", () => {
    const onEditorReady = vi.fn();
    const { conn, socket } = openCollab(onEditorReady);
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    const richDoc = { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "hello" }] }] };

    // Non-string, unknown-string, and falsy modes are all present-but-
    // invalid: the frame drops, the editor never initializes, and in
    // particular a rich doc is never coerced into the raw schema.
    for (const frame of [
      [MSG_INIT, 0, richDoc, 123],
      [MSG_INIT, 0, richDoc, { type: "doc" }],
      [MSG_INIT, 0, richDoc, "bogus"],
      [MSG_INIT, 0, richDoc, 0],
      [MSG_INIT, 0, richDoc, false],
      [MSG_INIT, 0, richDoc, null],
    ]) {
      socket.deliver(frame);
      expect(conn.editor).toBeNull();
      expect(onEditorReady).not.toHaveBeenCalled();
    }
    expect(errorSpy).toHaveBeenCalledWith(expect.stringContaining("invalid mode"));

    socket.deliver(validInit());
    expect(conn.editor).not.toBeNull();
    expect(onEditorReady).toHaveBeenCalledOnce();
  });

  it("keeps the raw default for an absent INIT mode and adopts valid modes verbatim (#7859)", () => {
    const absent = openCollab();
    absent.socket.deliver([MSG_INIT, 0, { type: "doc", content: [{ type: "code_block" }] }]);
    expect(absent.conn.editor).not.toBeNull();
    expect(absent.conn.mode).toBe("raw");

    const markdown = openCollab();
    markdown.socket.deliver([
      MSG_INIT,
      0,
      { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "hello" }] }] },
      "markdown",
    ]);
    expect(markdown.conn.editor).not.toBeNull();
    expect(markdown.conn.mode).toBe("markdown");
    expect(markdown.conn.editor!.view.state.doc.textContent).toContain("hello");
  });

  it("isContentMode accepts exactly the ContentMode union (#7859)", () => {
    for (const mode of ["rich", "markdown", "plain", "raw", "media", "binary"]) {
      expect(isContentMode(mode)).toBe(true);
    }
    for (const mode of ["bogus", "", "RAW", 123, 0, false, null, undefined, { type: "doc" }, ["raw"]]) {
      expect(isContentMode(mode)).toBe(false);
    }
  });
});

describe("stepBatch (client side of the server step cap, #1965)", () => {
  it("sends every step when the batch is at or under the cap", () => {
    const steps = [1, 2, 3];
    expect(stepBatch(steps)).toEqual([1, 2, 3]);
    const atCap = Array.from({ length: MAX_STEPS_PER_MESSAGE }, (_, i) => i);
    expect(stepBatch(atCap)).toHaveLength(MAX_STEPS_PER_MESSAGE);
  });

  it("chunks an oversized transaction to the cap, preserving order", () => {
    // Indenting >1000 lines legitimately produces >1000 steps; the first
    // message must carry only the cap and leave the rest pending, or the
    // server rejection wedges the session (Codex P2 on PR #4051).
    const steps = Array.from({ length: MAX_STEPS_PER_MESSAGE + 250 }, (_, i) => i);
    const batch = stepBatch(steps);
    expect(batch).toHaveLength(MAX_STEPS_PER_MESSAGE);
    expect(batch[0]).toBe(0);
    expect(batch[MAX_STEPS_PER_MESSAGE - 1]).toBe(MAX_STEPS_PER_MESSAGE - 1);
    expect(steps).toHaveLength(MAX_STEPS_PER_MESSAGE + 250);
  });

  it("returns an empty batch for no pending steps", () => {
    expect(stepBatch([])).toEqual([]);
  });

  it("chunks by encoded size as well as count (Codex P2 on PR #4051)", () => {
    // 1,000 small steps fit the count cap, but medium steps can encode to
    // far more than the 1 MiB server frame cap; the batch must stop at
    // the byte budget and leave the remainder pending, in order.
    const stepBytes = 4096;
    const steps = Array.from({ length: 1000 }, (_, i) => i);
    const batch = stepBatch(steps, () => stepBytes);
    const expected = Math.floor(MAX_STEPS_MESSAGE_BYTES / stepBytes);
    expect(batch).toHaveLength(expected);
    expect(batch[0]).toBe(0);
    expect(batch[expected - 1]).toBe(expected - 1);
    expect(steps).toHaveLength(1000);
  });

  it("withholds a single step that alone exceeds the byte budget", () => {
    // A >1 MiB paste can be one replace step; it can never be sent within
    // the server cap, so the batch is empty and the caller keeps the edit
    // local instead of triggering a server refusal + reconnect discard.
    const steps = ["huge", "later"];
    const batch = stepBatch(steps, (s) => (s === "huge" ? MAX_STEPS_MESSAGE_BYTES + 1 : 1));
    expect(batch).toEqual([]);
  });

  it("includes a first step that exactly fits the byte budget", () => {
    const steps = ["exact", "later"];
    const batch = stepBatch(steps, (s) => (s === "exact" ? MAX_STEPS_MESSAGE_BYTES : 1));
    expect(batch).toEqual(["exact"]);
  });
});

describe("step chunking over a live connection (#4324)", () => {
  const MSG_STEPS = 1;
  const MSG_UPDATE = 2;
  // Server frame cap (pkgs/id/src/frames.rs), enforced as max_message_size.
  const SERVER_FRAME_BUDGET = 1024 * 1024;

  const frame = (socket: FakeWebSocket, index: number): unknown[] =>
    unpackr.unpack(socket.sent[index] as Uint8Array) as unknown[];

  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) {
      liveConnections.pop()?.disconnect();
    }
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("surfaces a withheld single-oversized step as a user-visible error, keeping the edit local", () => {
    const onStatus = vi.fn();
    const { conn, socket } = openCollab(vi.fn(), onStatus);
    socket.deliver(validInit());

    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = conn.editor!.view;
    const huge = "x".repeat(MAX_STEPS_MESSAGE_BYTES + 1024);
    // Since #4119 the editor splitter chunks a plain oversized text
    // insertion into bounded steps before the collab plugin sees it, so a
    // plain single-step dispatch no longer reaches this wedge. The
    // splitter only rewrites single-step transactions: a two-step
    // transaction whose head step alone exceeds the budget passes through
    // intact, which is the remaining wedge case (any un-splittable
    // oversized head step behaves the same way).
    const tr = view.state.tr.insertText(huge, 1);
    tr.insertText("z", huge.length + 1);
    view.dispatch(tr);

    // The step alone exceeds the per-message byte budget: nothing is sent,
    // so the server never refuses the frame and the reconnect path never
    // re-initializes the editor over the edit.
    expect(socket.sent).toHaveLength(0);
    // The wedge is visible to the UI, and the detail stays in the console.
    expect(onStatus).toHaveBeenLastCalledWith("error");
    expect(consoleError).toHaveBeenCalledWith(
      "[collab] Pending step exceeds the",
      MAX_STEPS_MESSAGE_BYTES,
      "byte message budget and cannot be synced; edit kept locally only.",
    );
    // The edit is kept in the local document rather than discarded.
    expect(view.state.doc.textContent).toBe(huge + "z");
    consoleError.mockRestore();
  });

  it("sends the next batch only after the UPDATE ACK, in order and without loss", () => {
    const { conn, socket } = openCollab();
    socket.deliver(validInit());
    const view = conn.editor!.view;

    // One editor change whose steps cannot fit a single capped message:
    // 1,200 steps of ~1.1 KB each encode to more than the byte budget.
    const CHUNK = 1100;
    const TOTAL = 1200;
    const tr = view.state.tr;
    for (let i = 0; i < TOTAL; i++) {
      tr.insertText("y".repeat(CHUNK), tr.doc.content.size - 1);
    }
    const expected = tr.steps.map((step) => step.toJSON());
    expect(expected).toHaveLength(TOTAL);
    view.dispatch(tr);

    // First message: one capped batch, respecting both server caps.
    expect(socket.sent).toHaveLength(1);
    const first = frame(socket, 0);
    expect(first[0]).toBe(MSG_STEPS);
    const firstBatch = first[2] as unknown[];
    const clientID = first[3] as number;
    expect(firstBatch.length).toBeGreaterThan(0);
    expect(firstBatch.length).toBeLessThan(TOTAL);
    // With ~1.1 KB steps the byte budget binds before the count cap, so
    // this proves the size cap is exercised rather than the count cap.
    expect(firstBatch.length).toBeLessThan(MAX_STEPS_PER_MESSAGE);
    expect(packr.pack(firstBatch).byteLength).toBeLessThanOrEqual(SERVER_FRAME_BUDGET);
    expect(firstBatch).toEqual(expected.slice(0, firstBatch.length));

    // The remainder stays pending until the server confirms the first batch.
    expect(socket.sent).toHaveLength(1);
    socket.deliver([MSG_UPDATE, firstBatch, firstBatch.map(() => clientID)]);

    // Only now is the second batch sent, and it continues in order.
    expect(socket.sent).toHaveLength(2);
    const second = frame(socket, 1);
    expect(second[0]).toBe(MSG_STEPS);
    const secondBatch = second[2] as unknown[];
    expect(secondBatch.length).toBeGreaterThan(0);
    expect(secondBatch).toEqual(expected.slice(firstBatch.length));
    // Every step exactly once: none dropped, none duplicated.
    expect([...firstBatch, ...secondBatch]).toEqual(expected);

    // Confirming the last batch leaves nothing pending.
    socket.deliver([MSG_UPDATE, secondBatch, secondBatch.map(() => clientID)]);
    expect(socket.sent).toHaveLength(2);
  });
});

describe("in-flight step batches are not resent (#15146)", () => {
  const MSG_STEPS = 1;
  const MSG_UPDATE = 2;

  const frame = (socket: FakeWebSocket, index: number): unknown[] =>
    unpackr.unpack(socket.sent[index] as Uint8Array) as unknown[];

  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) {
      liveConnections.pop()?.disconnect();
    }
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("holds a second edit until the first batch confirms, then sends it at the confirmed version", () => {
    const { conn, socket } = openCollab();
    socket.deliver(validInit());
    const view = conn.editor!.view;

    // First edit: one batch goes out at version 0.
    view.dispatch(view.state.tr.insertText("a", 1));
    expect(socket.sent).toHaveLength(1);
    const first = frame(socket, 0);
    expect(first[0]).toBe(MSG_STEPS);
    expect(first[1]).toBe(0);
    const firstBatch = first[2] as unknown[];
    const clientID = first[3] as number;
    expect(firstBatch).toHaveLength(1);

    // Second edit while the first batch is still unconfirmed:
    // prosemirror-collab still reports both steps as sendable, but
    // they must NOT go out again — the server accepts the first copy
    // and rejects a resend at version 0 ("Version mismatch: expected
    // 1, got 0"), and the error path resyncs the session, discarding
    // unconfirmed edits and churning the save flow.
    view.dispatch(view.state.tr.insertText("b", 2));
    expect(socket.sent).toHaveLength(1);
    expect(getSendableSteps(view)?.steps).toHaveLength(2);

    // The server confirms the first batch (its broadcast Update echoes
    // the step back): the pending step is flushed exactly once, at the
    // now-current version 1.
    socket.deliver([MSG_UPDATE, firstBatch, [clientID]]);
    expect(socket.sent).toHaveLength(2);
    const second = frame(socket, 1);
    expect(second[0]).toBe(MSG_STEPS);
    expect(second[1]).toBe(1);
    expect(second[2] as unknown[]).toHaveLength(1);

    // Confirming the second batch leaves nothing pending.
    socket.deliver([MSG_UPDATE, second[2] as unknown[], [clientID]]);
    expect(socket.sent).toHaveLength(2);
    expect(getVersion(view.state)).toBe(2);
  });
});

describe("UPDATE/CURSOR frame validation (#7873)", () => {
  const MSG_UPDATE = 2;
  const MSG_CURSOR = 4;
  const MSG_CURSOR_REMOVE = 6;

  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) {
      liveConnections.pop()?.disconnect();
    }
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  function openAndInit() {
    const { conn, socket } = openCollab();
    socket.deliver(validInit());
    return { conn, socket, view: conn.editor!.view };
  }

  // The session-intact oracle for a dropped frame: socket never
  // closed (no 4001 teardown), no reconnect socket appears even
  // after timers run, and the collab version does not move.
  function expectSessionIntact(socket: FakeWebSocket, view: ReturnType<typeof openAndInit>["view"], version: number) {
    expect(socket.readyState).toBe(FakeWebSocket.OPEN);
    vi.advanceTimersByTime(120_000);
    expect(FakeWebSocket.instances).toHaveLength(1);
    expect(getVersion(view.state)).toBe(version);
  }

  function remoteStepJson(view: ReturnType<typeof openAndInit>["view"]) {
    return view.state.tr.insertText("x", 1).steps[0].toJSON();
  }

  it("drops an UPDATE whose steps is not an array, with the session intact", () => {
    const { socket, view } = openAndInit();
    const v0 = getVersion(view.state);
    socket.deliver([MSG_UPDATE, "not-an-array", [1]]);
    expectSessionIntact(socket, view, v0);
    // A following valid UPDATE still applies.
    socket.deliver([MSG_UPDATE, [remoteStepJson(view)], [9999]]);
    expect(getVersion(view.state)).toBe(v0 + 1);
    expect(view.state.doc.textContent).toContain("x");
  });

  it("drops an UPDATE whose clientIDs is not an array or whose lengths differ", () => {
    const { socket, view } = openAndInit();
    const v0 = getVersion(view.state);
    const step = remoteStepJson(view);
    socket.deliver([MSG_UPDATE, [step], "not-an-array"]);
    expectSessionIntact(socket, view, v0);
    socket.deliver([MSG_UPDATE, [step, step], [9999]]);
    expectSessionIntact(socket, view, v0);
    socket.deliver([MSG_UPDATE, [], "not-an-array"]);
    expectSessionIntact(socket, view, v0);
  });

  it("drops an UPDATE with an unparseable step instead of reconnecting", () => {
    const { socket, view } = openAndInit();
    const v0 = getVersion(view.state);
    socket.deliver([MSG_UPDATE, [123], [999]]);
    expectSessionIntact(socket, view, v0);
    socket.deliver([MSG_UPDATE, [{ stepType: "bogus" }], [999]]);
    expectSessionIntact(socket, view, v0);
    // A following valid UPDATE still applies.
    socket.deliver([MSG_UPDATE, [remoteStepJson(view)], [9999]]);
    expect(getVersion(view.state)).toBe(v0 + 1);
  });

  it("stops reconnecting when the same steps keep failing to apply after fresh Inits (#1618)", () => {
    const statuses: string[] = [];
    const conn = track(
      initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", null, undefined, (status) =>
        statuses.push(status),
      ),
    );
    // Well-shaped (Step.fromJSON accepts it) but out of range for the
    // one-node document, so applying it throws.
    const unappliable = { stepType: "replace", from: 50, to: 50, slice: { content: [{ type: "text", text: "x" }] } };

    let socket = FakeWebSocket.instances[0];
    for (let i = 0; i < 3; i++) {
      socket.open();
      socket.deliver(validInit());
      socket.deliver([MSG_UPDATE, [unappliable], [9999]]);
      expect(socket.readyState).toBe(FakeWebSocket.CLOSED);
      if (i < 2) {
        // The reconnect fires within ~300ms (the budget resets on Init),
        // before the new socket's 2s connect timeout.
        vi.advanceTimersByTime(1_000);
        socket = FakeWebSocket.instances.at(-1)!;
      }
    }

    expect(FakeWebSocket.instances).toHaveLength(3);
    expect(statuses.at(-1)).toBe("error");
    vi.advanceTimersByTime(120_000);
    expect(FakeWebSocket.instances).toHaveLength(3);
    conn.disconnect();
  });

  it("a successful apply between failures keeps reconnecting (#1618)", () => {
    const { conn, socket: first } = openAndInit();
    const unappliable = { stepType: "replace", from: 50, to: 50, slice: { content: [{ type: "text", text: "x" }] } };

    let socket = first;
    for (let i = 0; i < 4; i++) {
      // A good step applies, then a bad one fails: the streak never builds.
      socket.deliver([MSG_UPDATE, [remoteStepJson(conn.editor!.view)], [9999]]);
      socket.deliver([MSG_UPDATE, [unappliable], [9999]]);
      expect(socket.readyState).toBe(FakeWebSocket.CLOSED);
      vi.advanceTimersByTime(1_000);
      socket = FakeWebSocket.instances.at(-1)!;
      socket.open();
      socket.deliver(validInit());
    }
    expect(FakeWebSocket.instances).toHaveLength(5);
    conn.disconnect();
  });

  it("stores a valid CURSOR and drops malformed CURSOR frames as phantoms", () => {
    const { socket, view } = openAndInit();
    const cursors = () => cursorPluginKey.getState(view.state)?.cursors;
    socket.deliver([MSG_CURSOR, 4242, 1, 1, "bob", 5]);
    expect(cursors()?.get(4242)?.head).toBe(1);
    // The probe frame from #7873: object head, string anchor,
    // object name, string idleSecs - dropped whole, nothing stored.
    socket.deliver([MSG_CURSOR, 5151, { x: 1 }, "abc", { evil: 1 }, "zzz"]);
    expect(cursors()?.has(5151)).toBe(false);
    // Bad clientID and non-string name are dropped too.
    socket.deliver([MSG_CURSOR, { bad: 1 }, 1, 1, "eve"]);
    expect(cursors()?.size).toBe(1);
    socket.deliver([MSG_CURSOR, 6161, 1, 1, 42]);
    expect(cursors()?.has(6161)).toBe(false);
    // A string clientID with a null name is a valid cursor.
    socket.deliver([MSG_CURSOR, "peer-7", 1, 1, null]);
    expect(cursors()?.has("peer-7")).toBe(true);
    expect(cursors()?.size).toBe(2);
  });

  it("CURSOR_REMOVE validates the clientID before removing", () => {
    const { socket, view } = openAndInit();
    const cursors = () => cursorPluginKey.getState(view.state)?.cursors;
    socket.deliver([MSG_CURSOR, 4242, 1, 1, "bob"]);
    expect(cursors()?.has(4242)).toBe(true);
    socket.deliver([MSG_CURSOR_REMOVE, { bad: 1 }]);
    // Not even marked pending removal: still present after timers run.
    vi.advanceTimersByTime(60_000);
    expect(cursors()?.has(4242)).toBe(true);
    socket.deliver([MSG_CURSOR_REMOVE, 4242]);
    // removeCursor defers: the cursor is fully removed only after
    // the pending-removal grace period (PENDING_REMOVAL_MS).
    vi.advanceTimersByTime(60_000);
    expect(cursors()?.has(4242)).toBe(false);
  });
});

describe("large text insertion collaboration (#4119)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) liveConnections.pop()?.disconnect();
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("sends and confirms all bounded steps from a single oversized paste", () => {
    const { conn, socket } = openCollab();
    socket.deliver([MSG_INIT, 0, { type: "doc", content: [{ type: "code_block" }] }, "raw"]);
    expect(conn.editor).not.toBeNull();

    const view = conn.editor!.view;
    const text = "x".repeat(1_100_000);
    view.dispatch(view.state.tr.insertText(text, 1));

    let confirmed = 0;
    for (let frameIndex = 0; frameIndex < 100; frameIndex++) {
      const frames = socket.sent.map((data) => unpackr.unpack(data as Uint8Array) as unknown[]);
      const stepFrames = frames.filter((frame) => frame[0] === 1);
      const frame = stepFrames[frameIndex];
      if (!frame) break;

      const steps = frame[2] as unknown[];
      const clientID = frame[3] as number;
      expect(steps.length).toBeGreaterThan(0);
      expect(steps.length).toBeLessThanOrEqual(MAX_STEPS_PER_MESSAGE);
      expect(steps.every((step) => stepWireSize(step) <= MAX_STEPS_MESSAGE_BYTES)).toBe(true);

      confirmed += steps.length;
      socket.deliver([2, steps, steps.map(() => clientID)]);
    }

    const allFrames = socket.sent.map((data) => unpackr.unpack(data as Uint8Array) as unknown[]);
    const stepFrameData = socket.sent.filter((data) => (unpackr.unpack(data as Uint8Array) as unknown[])[0] === 1);
    const sentSteps = allFrames.filter((frame) => frame[0] === 1).flatMap((frame) => frame[2] as unknown[]);
    expect(stepFrameData.every((data) => (data as Uint8Array).byteLength <= 1024 * 1024)).toBe(true);
    expect(sentSteps.length).toBeGreaterThan(1);
    expect(
      sentSteps
        .map((step) =>
          (step as { slice: { content: Array<{ text?: string }> } }).slice.content
            .map((node) => node.text ?? "")
            .join(""),
        )
        .join(""),
    ).toBe(text);
    expect(confirmed).toBe(sentSteps.length);
    expect(getSendableSteps(view)).toBeNull();
    expect(getVersion(view.state)).toBe(confirmed);
    expect(view.state.doc.textContent).toBe(text);
  });
});

describe("collab conflict state (#26263)", () => {
  const localDoc = { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: "mine" }] }] };
  const remoteDoc = { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: "theirs" }] }] };

  it("freezes the local copy as a named conflict draft holding both versions", () => {
    const conflict = createCollabConflict({
      docId: "doc-1",
      name: "notes.md",
      localDoc,
      remoteDoc,
      localVersion: 2,
      remoteVersion: 5,
    });
    expect(conflict.status).toBe("conflict");
    expect(conflict.draftName).toBe("notes.md (conflict v5)");
    expect(conflict.localDoc).toEqual(localDoc);
    expect(conflict.remoteDoc).toEqual(remoteDoc);
  });

  it("resolves mine/theirs/manual to the chosen synced document", () => {
    const conflict = createCollabConflict({
      docId: "doc-1",
      name: "notes.md",
      localDoc,
      remoteDoc,
      localVersion: 2,
      remoteVersion: 5,
    });
    expect(resolveCollabConflict(conflict, "mine")).toMatchObject({ doc: localDoc, resumeSync: true });
    expect(resolveCollabConflict(conflict, "theirs")).toMatchObject({ doc: remoteDoc, resumeSync: true });
    const merged = { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: "merged" }] }] };
    expect(resolveCollabConflict(conflict, "manual", merged)).toMatchObject({ doc: merged, resumeSync: true });
    expect(() => resolveCollabConflict(conflict, "manual")).toThrow(/merged document/);
  });
});

describe("divergent reconnect freezes instead of overwriting (#26263)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
  });

  afterEach(() => {
    while (liveConnections.length > 0) {
      liveConnections.pop()?.disconnect();
    }
    vi.unstubAllGlobals();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("keeps local keystrokes, exposes both versions, and resumes only after resolution", () => {
    const onConflict = vi.fn();
    const conn = track(
      initCollab(
        "ws://example.test/collab",
        makeContainer(),
        "doc-1",
        "notes.md",
        null,
        undefined,
        undefined,
        vi.fn(),
        undefined,
        onConflict,
      ),
    );
    const socket = FakeWebSocket.instances[0];
    socket.open();
    socket.deliver(validInit());
    const view = conn.editor!.view;
    // Local edit the server never confirms.
    view.dispatch(view.state.tr.insertText("mine", 1));
    const sentBefore = socket.sent.length;
    expect(sentBefore).toBeGreaterThan(0);

    // Reconnect: the server now holds a different document.
    const remoteDoc = { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: "theirs" }] }] };
    socket.deliver([MSG_INIT, 5, remoteDoc, "raw"]);

    // Frozen, not overwritten: local text survives, both versions exposed.
    expect(conn.editor!.view.state.doc.textContent).toContain("mine");
    expect(conn.conflict?.draftName).toBe("notes.md (conflict v5)");
    expect(conn.conflict?.remoteDoc).toEqual(remoteDoc);
    expect(onConflict).toHaveBeenCalledOnce();
    // While frozen, further edits send nothing.
    conn.editor!.view.dispatch(conn.editor!.view.state.tr.insertText("more", 5));
    expect(socket.sent.length).toBe(sentBefore);

    // Pick theirs: the chosen resolution becomes the synced state.
    const adopted = conn.resolveConflict("theirs") as typeof remoteDoc;
    expect(adopted).toEqual(remoteDoc);
    expect(conn.conflict).toBeNull();
    expect(conn.editor!.view.state.doc.textContent).toBe("theirs");
    conn.disconnect();
  });

  it("pick-mine keeps the local document and clears the conflict", () => {
    const conn = track(initCollab("ws://example.test/collab", makeContainer(), "doc-1", "notes.md", null, undefined));
    const socket = FakeWebSocket.instances[0];
    socket.open();
    socket.deliver(validInit());
    conn.editor!.view.dispatch(conn.editor!.view.state.tr.insertText("mine", 1));
    socket.deliver([
      MSG_INIT,
      3,
      { type: "doc", content: [{ type: "code_block", content: [{ type: "text", text: "theirs" }] }] },
      "raw",
    ]);
    expect(conn.conflict).not.toBeNull();
    conn.resolveConflict("mine");
    expect(conn.conflict).toBeNull();
    expect(conn.editor!.view.state.doc.textContent).toContain("mine");
    conn.disconnect();
  });
});

describe("buildCollabWsUrl (#2830)", () => {
  // [docId, expected single path segment] — the segment must decode
  // back to the exact docId, and plain names must be untouched.
  const cases: Array<[string, string]> = [
    ["notes.md", "notes.md"],
    ["a/b.md", "a%2Fb.md"],
    ["a#b.md", "a%23b.md"],
    ["a?b.md", "a%3Fb.md"],
    ["a%20b.md", "a%2520b.md"],
    ["100%.md", "100%25.md"],
    ["my notes.md", "my%20notes.md"],
    ["caf\u00e9.md", "caf%C3%A9.md"],
  ];
  it.each(cases)("docId %s -> one segment %s that decodes back exactly", (docId, segment) => {
    const url = new URL(buildCollabWsUrl("ws:", "example.test", docId));
    expect(url.pathname).toBe(`/ws/collab/${segment}`);
    const parts = url.pathname.split("/");
    expect(parts).toHaveLength(4); // "", "ws", "collab", segment
    expect(decodeURIComponent(parts[3])).toBe(docId);
  });

  it("keeps the filename query parameter intact for a # name", () => {
    vi.useFakeTimers();
    FakeWebSocket.instances = [];
    vi.stubGlobal("WebSocket", FakeWebSocket);
    const conn = track(
      initCollab(buildCollabWsUrl("ws:", "example.test", "a#b.md"), makeContainer(), "a#b.md", "a#b.md", null),
    );
    const socket = FakeWebSocket.instances.at(-1)!;
    const url = new URL(socket.url);
    expect(decodeURIComponent(url.pathname.split("/")[3])).toBe("a#b.md");
    expect(url.searchParams.get("filename")).toBe("a#b.md");
    conn.disconnect();
    vi.useRealTimers();
  });
});
