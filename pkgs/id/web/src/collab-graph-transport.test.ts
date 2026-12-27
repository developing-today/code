import { afterEach, describe, expect, it, vi } from "vitest";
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

async function setup() {
  vi.stubGlobal("WebSocket", Socket);
  const controller = new AbortController();
  const joining = replicaTransport(async () => pair).join(opening, resume, controller.signal);
  await Promise.resolve();
  const [data, meta] = Socket.all;
  return { data, meta, controller, joining, async admit(changed = target) {
    meta.open();
    expect(meta.sent).toEqual([]);
    data.open();
    await Promise.resolve();
    expect(meta.sent).toEqual([{ type: "join", resume }]);
    meta.reply({ type: "start", start, target: changed });
    return joining;
  } };
}

describe("paired replica transport", () => {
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

  it.each(["host", "doc", "session", "head"])("rejects a changed %s from the connection", async key => {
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
