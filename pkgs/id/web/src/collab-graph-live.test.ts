import { readFileSync } from "node:fs";
import { graphCursor } from "./collab-graph-frame";
import { afterEach, describe, expect, it, vi } from "vitest";
// @ts-expect-error The shared browser graph pack is implemented in plain JS.
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";
import { type Descriptor, type SavedDocument, savedPM } from "./collab-graph";
import { type GraphLink, type GraphUpdate, type LiveHost, openGraphLive } from "./collab-graph-live";
import { cursorPluginKey } from "./cursors";
import { getSendableSteps, initEditor } from "./editor";
import vectors from "./test-fixtures/collab-graph-v1.json";
import corpus from "./test-fixtures/prosemirror-step-corpus.json";

const destroy: (() => void)[] = [];
afterEach(() => {
  for (const close of destroy.splice(0)) close();
});
const hex = (digit: string) => digit.repeat(64);
const id = (digit: string) => "content/raw-blake3-256." + hex(digit);
const opening = { session: "live", host: hex("1"), initialHead: hex("2"), initialVersion: 0 };

async function fixture(cursors = false) {
  const root = document.createElement("div");
  const editor = initEditor(root, corpus.cases[0].base, 0, "rich", cursors ? vi.fn() : undefined, undefined, "graph");
  const bytes = savedPM(editor.view.state.doc.toJSON());
  const d: Descriptor = {
    schema: "id.collab.descriptor/v1",
    origin: opening.initialHead,
    owner: { kind: "namespace", id: id("3") },
    mode: "rich",
    editor: { schema: "richSchema", build: id("4") },
    classification: "private",
  };
  const payload = new TextEncoder().encode(JSON.stringify(d));
  const doc = descriptor({
    kind: "file",
    format: "record",
    label: d.schema,
    size: payload.length,
    hash: digest(payload),
    sources: [],
  });
  const saved: SavedDocument = {
    descriptor: d,
    newVersion: digest(bytes).slice(-64),
    snapshot: {
      schema: "id.collab.snapshot/v1",
      doc,
      head: opening.initialHead,
      classification: d.classification,
      parents: [],
      through: null,
      snapshot: digest(bytes),
      bytes: bytes.length,
      manifest: null,
    },
  };
  const vector = vectors.cases[0];
  const frame = new Uint8Array(Buffer.from(vector.frameHex, "hex"));
  const header = Uint8Array.of(1, 2, 3);
  const update: GraphUpdate = {
    signed: { frame, header },
    batch: {
      schema: "id.collab.steps/v1",
      doc,
      classification: d.classification,
      session: opening.session,
      host: opening.host,
      author: hex("5"),
      authorSequence: 0,
      sequence: 0,
      previousBatch: null,
      backlink: null,
      operation: digest(header).slice(-64),
      authority: id("6"),
      baseVersion: 0,
      steps: 2,
      stepBytes: vector.stepBytes,
      frameBytes: frame.length,
      bodyHash: digest(frame).slice(-64),
      encoding: "msgpack",
    },
  };
  const verify = vi.fn(async (_proof: GraphUpdate) => true);
  const sign = vi.fn(async () => Uint8Array.of(1, 2, 4));
  const host: LiveHost = {
    enabled: true,
    author: hex("8"),
    build: d.editor.build,
    digest,
    descriptor,
    async verifySnapshot(s, pm) {
      return s.snapshot.doc === doc && digest(pm) === saved.snapshot.snapshot;
    },
    async create() {
      throw Error("unexpected create");
    },
    async checkpoint() {
      throw Error("unexpected checkpoint");
    },
    verifyJoin: async () => true,
    current: () => true,
    verifySigned: verify,
    sign,
  };
  const sent: GraphUpdate["signed"][] = [];
  function link() {
    const closed = new AbortController();
    let ready = true;
    const result: GraphLink = {
      target: { doc, session: opening.session, host: opening.host, head: update.batch.operation },
      start: { snapshot: saved.snapshot, start: 0, end: 1, through: null },
      signal: closed.signal,
      close: () => closed.abort(),
      async page() {
        if (!ready) return null;
        ready = false;
        return { start: 0, end: 1, batches: [update] };
      },
      next: () =>
        new Promise((resolve) => {
          closed.signal.addEventListener("abort", () => resolve(null), { once: true });
        }),
      async send(packet) {
        sent.push(structuredClone(packet));
      },
    };
    return result;
  }
  const first = link();
  const transport = { join: vi.fn(async () => first) };
  const live = await openGraphLive(editor, saved, opening, host, transport, root);
  destroy.push(() => {
    live.close();
    editor.view.destroy();
  });
  return { editor, live, update, host, verify, sign, sent, link, first, transport };
}

describe("private #32507 replica handoff", () => {
  // Fleet passes the actual output of gossip_only_cursor_remove_and_revocation.
  // The in-memory link has no sockets. Measure the editor decoration itself.
  const frames = process.env.ID_GRAPH_GOSSIP_FRAMES;
  it.runIf(frames)("fades, hides and removes native gossip cursors without a WebSocket", async () => {
    const wire = JSON.parse(readFileSync(frames!, "utf8")) as number[][];
    const [position, removal] = wire.map((bytes) => graphCursor(Uint8Array.from(bytes)));
    if (position?.tag !== 4 || removal?.tag !== 6) throw Error("missing native gossip frames");
    expect(position.id).toBe(removal.id);
    expect(position.name).toBeUndefined();
    expect(position.idle).toBeUndefined();
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval", "setTimeout", "clearTimeout"] });
    try {
      const { live, first, editor, sent, sign } = await fixture(true);
      const listen = vi.fn();
      first.presence = { listen, send: vi.fn() };
      await live.connect();
      const receive = listen.mock.calls[0][0];
      const widget = () => editor.view.dom.querySelector<HTMLElement>(".collab-cursor");
      const opacity = () => Number(widget()?.style.getPropertyValue("--base-opacity"));
      const before = live.read();
      receive(position);
      expect(opacity()).toBe(1);
      vi.advanceTimersByTime(30_000);
      expect(opacity()).toBe(1);
      vi.advanceTimersByTime(15_000);
      expect(opacity()).toBeCloseTo(0.65);
      vi.advanceTimersByTime(15_000);
      expect(opacity()).toBeCloseTo(0.3);
      vi.advanceTimersByTime(239_999);
      expect(widget()).not.toBeNull();
      vi.advanceTimersByTime(1);
      expect(widget()).toBeNull();
      receive(position);
      expect(opacity()).toBe(1);
      receive(removal);
      vi.advanceTimersByTime(4_999);
      expect(opacity()).toBeCloseTo(0.3);
      vi.advanceTimersByTime(2);
      expect(widget()).toBeNull();
      expect(cursorPluginKey.getState(editor.view.state)!.cursors.has(position.id)).toBe(false);
      expect(live.read()).toEqual(before);
      expect(sent).toEqual([]);
      expect(sign).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps a cursor that beats its edit inside the last text block", async () => {
    const { live, first, editor, sent, sign } = await fixture(true);
    const listen = vi.fn();
    first.presence = { listen, send: vi.fn() };
    await live.connect();
    const { view } = editor;
    const before = view.state.doc;
    const size = before.content.size;
    const receive = listen.mock.calls[0][0];
    for (const head of [size, size + 1, 0x7fffffff]) {
      receive({ tag: 4, id: 8, head, anchor: 0 });
      const cursor = cursorPluginKey.getState(view.state)!.cursors.get(8)!;
      expect(view.state.doc.resolve(cursor.head).parent.inlineContent).toBe(true);
      expect(view.state.doc.resolve(cursor.anchor).parent.inlineContent).toBe(true);
      expect(view.dom.querySelector(":scope > .collab-cursor")).toBeNull();
    }
    expect(view.state.doc.eq(before)).toBe(true);
    expect(sent).toEqual([]);
    expect(sign).not.toHaveBeenCalled();
  });

  it("keeps presence out of the document, clears on disconnect and ignores an expired lease", async () => {
    const { live, editor, first, host, sign, sent } = await fixture(true);
    const send = vi.fn(),
      listen = vi.fn();
    first.presence = { listen, send };
    live.sendCursor(1, 1);
    expect(send).not.toHaveBeenCalled();
    await live.connect();
    const before = live.read();
    const receive = listen.mock.calls[0][0];
    const peers = () => cursorPluginKey.getState(editor.view.state)!.cursors;
    receive({ tag: 4, id: 55, head: 1, anchor: 1, name: "Guest", idle: 35 });
    expect(peers().get(55)?.name).toBe("Guest");
    expect(peers().get(55)!.lastUpdate).toBeLessThanOrEqual(Date.now() - 35_000);
    receive({ tag: 6, id: 55 });
    expect(peers().get(55)?.pendingRemovalAt).toBeTruthy();
    live.sendCursor(2, 1);
    expect(send).toHaveBeenLastCalledWith(editor.clientID, 2, 1);
    expect(live.read()).toEqual(before);
    expect(getSendableSteps(editor.view)).toBeNull();
    expect(sign).not.toHaveBeenCalled();
    expect(sent).toHaveLength(0);
    host.current = () => false;
    receive({ tag: 4, id: 88, head: 1, anchor: 1 });
    expect(live.status).toBe("offline");
    expect(peers().size).toBe(0);
    host.current = () => true;
    receive({ tag: 4, id: 55, head: 2, anchor: 2 });
    expect(peers().size).toBe(0);
  });

  for (const field of ["host", "doc", "session", "head"] as const) {
    it("refuses a stale directory " + field + " before accepting edits", async () => {
      const { live, first, verify } = await fixture();
      first.target[field] = hex("b");
      await expect(live.connect()).rejects.toThrow(/stale/);
      expect(verify).not.toHaveBeenCalled();
      expect(live.read().through).toBeNull();
      expect(live.status).toBe("offline");
    });
  }

  it("never treats the directory identity as a join grant", async () => {
    const { live, first, host } = await fixture();
    const page = vi.spyOn(first, "page");
    host.verifyJoin = async () => false;
    await expect(live.connect()).rejects.toThrow(/stale/);
    expect(page).not.toHaveBeenCalled();
  });

  for (const failure of ["gap", "truncated", "oversize", "modified", "unauthorized"] as const) {
    it("fails closed on a " + failure + " catch-up page", async () => {
      const { live, first, update, verify } = await fixture();
      if (failure === "gap") first.page = async () => ({ start: 1, end: 2, batches: [update] });
      if (failure === "truncated") first.page = async () => null;
      if (failure === "oversize") first.page = async () => ({ start: 0, end: 33, batches: Array(33).fill(update) });
      if (failure === "modified") update.signed.header[0] ^= 1;
      if (failure === "unauthorized") verify.mockResolvedValue(false);
      await expect(live.connect()).rejects.toThrow();
      expect(first.signal.aborted).toBe(true);
      expect(live.read().version).toBe(0);
      expect(verify).toHaveBeenCalledTimes(failure === "unauthorized" ? 1 : 0);
    });
  }

  it("rejects a withdrawn host while checking an independent author signature", async () => {
    const { live, first, host, editor } = await fixture();
    host.verifySigned = async () => {
      await Promise.resolve();
      first.close();
      return true;
    };
    await expect(live.connect()).rejects.toThrow();
    expect(live.read().version).toBe(0);
    expect(editor.view.state.doc.textContent).toBe("hello");
  });

  it("closes a stale join that finishes after reconnect without retiring the new link", async () => {
    const { live, first, link, transport } = await fixture();
    let entered!: () => void;
    let finish!: (channel: GraphLink) => void;
    const started = new Promise<void>((resolve) => {
      entered = resolve;
    });
    const delayed = new Promise<GraphLink>((resolve) => {
      finish = resolve;
    });
    const second = link();
    transport.join
      .mockImplementationOnce(() => {
        entered();
        return delayed;
      })
      .mockResolvedValueOnce(second);
    const lost = expect(live.connect()).rejects.toThrow(/disconnected/);
    await started;
    live.disconnect();
    await lost;
    await live.connect();
    finish(first);
    await delayed;
    expect(first.signal.aborted).toBe(true);
    expect(second.signal.aborted).toBe(false);
    expect(live.status).toBe("live");
    expect(live.read().version).toBe(2);
  });

  it("recovers the serialized editor after host loss during an unanswered page", async () => {
    const { live, first, link, transport } = await fixture();
    let entered!: () => void;
    const started = new Promise<void>((resolve) => {
      entered = resolve;
    });
    first.page = () =>
      new Promise<null>(() => {
        entered();
      });
    transport.join.mockResolvedValueOnce(first).mockResolvedValueOnce(link());
    const lost = expect(live.connect()).rejects.toThrow(/disconnected/);
    await started;
    first.close();
    await lost;
    expect(live.read().through).toBeNull();
    await live.connect();
    expect(live.read().version).toBe(2);
  });

  it("retransmits an unanswered proposal exactly once per connection with the original signature", async () => {
    const { editor, live, link, first, transport, sign, sent } = await fixture();
    const second = link();
    for (const channel of [first, second]) {
      channel.target.head = opening.initialHead;
      channel.start.end = 0;
      channel.page = async () => null;
    }
    transport.join.mockResolvedValueOnce(first).mockResolvedValueOnce(second);
    const { view } = editor;
    view.dispatch(view.state.tr.insertText("!", 6));
    await live.connect();
    await live.flush();
    expect(sent).toHaveLength(1);
    expect(live.read().version).toBe(0);
    live.disconnect();
    view.dispatch(view.state.tr.insertText("?", 7));
    await live.connect();
    expect(sent).toHaveLength(2);
    expect(sent[0]).toEqual(sent[1]);
    expect(sign).toHaveBeenCalledTimes(1);
    expect(getSendableSteps(view)?.steps).toHaveLength(2);
  });
});
