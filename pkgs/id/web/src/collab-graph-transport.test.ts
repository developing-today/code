import { afterEach, describe, expect, it, vi } from "vitest";
import { Packr } from "msgpackr";
import type { GraphResume } from "./collab-graph-live";
import { replicaTransport } from "./collab-graph-transport";

class Socket extends EventTarget {
  static OPEN = 1;
  static all: Socket[] = [];
  readyState = 0;
  bufferedAmount = 0;
  sent: unknown[] = [];
  constructor(readonly url: string) {
    super();
    Socket.all.push(this);
  }
  open() {
    this.readyState = 1;
    this.dispatchEvent(new Event("open"));
  }
  emit(data: unknown) {
    this.dispatchEvent(new MessageEvent("message", { data }));
  }
  reply(data: object) {
    this.emit(JSON.stringify(data));
  }
  send(data: unknown) {
    this.sent.push(typeof data === "string" && data ? JSON.parse(data) : data);
  }
  close() {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.dispatchEvent(new Event("close"));
  }
}

const target = { doc: "doc", host: "host", session: "session", head: "a".repeat(64) };
const pair = { target, data: "ws://127.0.0.1:8034/a", control: "ws://127.0.0.1:8034/b" };
const opening = { session: "session", host: "host", initialHead: target.head, initialVersion: 0 };
const resume = { snapshot: {}, through: null } as GraphResume;
const start = { ...resume, start: 0, end: 0 };

afterEach(() => {
  for (const ws of Socket.all.splice(0)) ws.close();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

async function setup(presence = false) {
  vi.stubGlobal("WebSocket", Socket);
  const controller = new AbortController();
  const joining = replicaTransport(async () => ({ ...pair, presence })).join(opening, resume, controller.signal);
  await Promise.resolve();
  const [data, meta] = Socket.all;
  return {
    data,
    meta,
    controller,
    joining,
    async admit(changed = target) {
      meta.open();
      expect(meta.sent).toEqual([]);
      data.open();
      await Promise.resolve();
      expect(meta.sent).toEqual([{ type: "join", resume }]);
      meta.reply({ type: "start", start, target: changed });
      return joining;
    },
  };
}

describe("paired replica transport", () => {
  const wire = new Packr({ useRecords: false });
  const encoded = (fields: unknown[]) => Uint8Array.from(wire.pack(fields)).buffer;
  it("does not activate cursors for an older grant", async () => {
    const { admit } = await setup();
    expect((await admit()).presence).toBeUndefined();
  });

  it("keeps cursor bursts out of the proof queue and off the control socket", async () => {
    const { admit, data, meta } = await setup(true);
    const link = await admit();
    const page = link.page();
    data.emit(encoded([4, 8, 1, 1]));
    meta.reply({ type: "page", page: null });
    await page;
    const receive = vi.fn();
    link.presence!.listen(receive);
    expect(receive).not.toHaveBeenCalled();
    const next = link.next(0);
    meta.reply({ type: "evidence", header: [1], batch: { sequence: 0 } });
    const id = 4294967295;
    for (let i = 0; i < 100; i++) data.emit(encoded([4, id, i, 0, "Lee", 5]));
    expect(receive).toHaveBeenLastCalledWith({ tag: 4, id, head: 99, anchor: 0, name: "Lee", idle: 5 });
    data.emit(encoded([6, id]));
    expect(receive).toHaveBeenLastCalledWith({ tag: 6, id });
    expect(receive).toHaveBeenCalledTimes(101);
    const step = encoded([1, 0, [], 7]);
    data.emit(step);
    expect((await next)?.signed.frame).toEqual(new Uint8Array(step));
    link.presence!.send(11, 13, 2);
    expect(data.sent).toEqual([new Uint8Array(encoded([4, 11, 13, 2]))]);
    data.bufferedAmount = 70_000;
    link.presence!.send(11, 9, 7);
    expect(data.sent).toHaveLength(1);
    expect(meta.sent).toHaveLength(2);
    link.close();
    data.emit(encoded([4, 9, 8, 0]));
    link.presence!.send(11, 7, 7);
    expect(receive).toHaveBeenCalledTimes(101);
    expect(data.sent).toHaveLength(1);
  });

  it.each(
    [
      [4, 1, -1, 2],
      [4, 0, 1, 2],
      [4, 1, 1, 1, {}],
      [4, 1, 2, 3, "A", -3],
      [6, "spoof"],
      [6, 42, 1],
      [4, 1, 1, 1, "x".repeat(513)],
      [4, 2, 1, 2, "bad\nname"],
    ].map((fields) => ({ fields })),
  )("refuses malformed presence without consuming evidence %#", async ({ fields }) => {
    const { admit, data, meta } = await setup(true);
    const link = await admit();
    const receive = vi.fn();
    link.presence!.listen(receive);
    data.emit(encoded(fields));
    expect(link.signal.aborted).toBe(true);
    expect(meta.readyState).toBe(3);
    expect(receive).not.toHaveBeenCalled();
  });

  it("splits step bytes and reservations and handles either evidence ordering", async () => {
    const { admit, data, meta } = await setup();
    const link = await admit();
    const page = link.page();
    const signed = { header: [11], frame: [13] };
    meta.reply({ type: "page", page: { start: 0, end: 1, batches: [{ batch: {}, signed }] } });
    const encoded = { header: Uint8Array.of(11), frame: Uint8Array.of(13) };
    expect((await page)?.batches[0].signed).toEqual(encoded);
    const handoff = link.page();
    meta.reply({ type: "page", page: null });
    expect(await handoff).toBeNull();
    const send = link.send(encoded);
    expect(meta.sent.at(-1)).toEqual({ type: "reserve", header: [11] });
    expect(data.sent).toEqual([]);
    meta.reply({ type: "reserved" });
    await send;
    expect(data.sent).toEqual([encoded.frame]);
    for (const sequence of [1, 2]) {
      const next = link.next(sequence);
      const proof = () => meta.reply({ type: "evidence", header: [11], batch: { sequence } });
      if (sequence === 1) proof();
      data.emit(encoded.frame.buffer);
      await Promise.resolve();
      if (sequence === 2) proof();
      expect(await next).toEqual({ batch: { sequence }, signed: encoded });
    }
    data.emit("");
    expect(data.sent.at(-1)).toBe("");
    meta.close();
    expect(link.signal.aborted).toBe(true);
    expect(data.readyState).toBe(3);
  });

  it.each(["host", "doc", "session", "head"])("rejects a changed %s from the connection", async (key) => {
    const { admit, data, meta } = await setup();
    await expect(admit({ ...target, [key]: "changed" })).rejects.toThrow();
    expect([data.readyState, meta.readyState]).toEqual([3, 3]);
  });

  it("cancels an incomplete pair and ignores a late handshake", async () => {
    const { controller, data, meta, joining } = await setup();
    data.open();
    controller.abort();
    await expect(joining).rejects.toThrow();
    expect([data.readyState, meta.readyState]).toEqual([3, 3]);
    expect(meta.sent).toEqual([]);
  });

  it("expires a held reply even if the data socket is still healthy", async () => {
    vi.useFakeTimers();
    const { admit, data, meta } = await setup();
    const link = await admit();
    const page = link.page();
    vi.advanceTimersByTime(30_001);
    await expect(page).rejects.toThrow();
    expect([data.readyState, meta.readyState]).toEqual([3, 3]);
  });

  it("refuses malformed bytes before Uint8Array can wrap or truncate them", async () => {
    const { admit, meta } = await setup();
    const link = await admit();
    const page = link.page();
    meta.reply({ type: "page", page: { batches: [{ signed: { header: [256], frame: [1] } }] } });
    await expect(page).rejects.toThrow();
    expect(link.signal.aborted).toBe(true);
  });

  it("fails pending work on unexpected messages during catch-up", async () => {
    const { admit, meta } = await setup();
    const link = await admit();
    const page = link.page();
    meta.reply({ type: "evidence", batch: { sequence: 0 }, header: [11] });
    await expect(page).rejects.toThrow();
    expect(link.signal.aborted).toBe(true);
  });

  it("rejects remote endpoints before dialing either half", async () => {
    vi.stubGlobal("WebSocket", Socket);
    const bad = replicaTransport(async () => ({ ...pair, control: "ws://example.org/x" }));
    await expect(bad.join(opening, resume, new AbortController().signal)).rejects.toThrow();
    expect(Socket.all).toHaveLength(0);
  });
});
