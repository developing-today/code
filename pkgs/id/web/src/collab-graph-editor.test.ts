import { Packr } from "msgpackr";
import { afterEach, describe, expect, it, vi } from "vitest";
// @ts-expect-error The shared browser graph pack is implemented in plain JS.
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";
import {
  type Batch,
  type Descriptor,
  type GraphHost,
  type GraphOptions,
  type SavedDocument,
  createGraphDocument,
  graphDocumentId,
  openGraphEditor,
  openPrivateGroupEditor,
  savedPM,
} from "./collab-graph";
import { applyGraphFrame } from "./collab-graph-frame";
import { type EditorInstance, getSendableSteps, getVersion, initEditor } from "./editor";
import vectors from "./test-fixtures/collab-graph-v1.json";
import corpus from "./test-fixtures/prosemirror-step-corpus.json";

const hex = (digit: string) => digit.repeat(64);
const graph = (digit: string) => "content/raw-blake3-256." + hex(digit);
const opening = { session: "test-graph", host: hex("9"), initialHead: hex("0"), initialVersion: 0 };
const options: GraphOptions = {
  classification: "private",
  build: graph("1"),
  owner: { kind: "namespace", id: graph("2") },
};
const wire = new Packr({ useRecords: false });
const editors: EditorInstance[] = [];

function editor(pm: unknown = corpus.cases[0].base, version = 0, mode: EditorInstance["mode"] = "rich") {
  const instance = initEditor(document.createElement("div"), pm, version, mode);
  editors.push(instance);
  return instance;
}
afterEach(() => {
  for (const instance of editors.splice(0)) instance.view.destroy();
});

// Only the native service is doubled here. The edit, collab plugin,
// MessagePack bytes, descriptor hash, PM fold and replay use real codecs.
function fixture() {
  const log: { batch: Batch; frame: Uint8Array }[] = [];
  let committed: SavedDocument;
  let pm: unknown;
  const host: GraphHost = {
    enabled: true,
    author: hex("3"),
    build: options.build,
    digest,
    descriptor,
    async create({ owner, mode, editor, classification, pm: initial, snapshot }) {
      pm = initial;
      const d: Descriptor = {
        schema: "id.collab.descriptor/v1",
        origin: opening.initialHead,
        owner,
        mode,
        editor,
        classification,
      };
      const payload = new TextEncoder().encode(JSON.stringify(d));
      const doc = descriptor({
        format: "record",
        hash: digest(payload),
        kind: "file",
        label: d.schema,
        size: payload.length,
        sources: [],
      });
      const bytes = savedPM(initial);
      expect(snapshot).toBe(digest(bytes));
      committed = {
        descriptor: d,
        snapshot: {
          schema: "id.collab.snapshot/v1",
          doc,
          classification,
          head: d.origin,
          parents: [],
          through: null,
          snapshot,
          bytes: bytes.length,
          manifest: null,
        },
        newVersion: snapshot.split(".")[1],
      };
      return structuredClone(committed);
    },
    async checkpoint({ doc, parent, through, pm: next, snapshot }) {
      expect(doc).toBe(committed.snapshot.doc);
      expect(parent).toBe(committed.snapshot.head);
      expect(next).toEqual(pm);
      const bytes = savedPM(next);
      expect(snapshot).toBe(digest(bytes));
      const head = hex(String(through.sequence + 4));
      committed = {
        ...committed,
        snapshot: { ...committed.snapshot, head, parents: [parent], through, snapshot, bytes: bytes.length },
        newVersion: snapshot.split(".")[1],
      };
      return { snapshot: committed.snapshot, newVersion: committed.newVersion };
    },
    async verifySnapshot(saved, bytes) {
      return saved.snapshot.head === committed.snapshot.head && digest(bytes) === committed.snapshot.snapshot;
    },
    async prepare({ frame, pm: next, ...position }) {
      const fold = applyGraphFrame(committed.descriptor.mode, pm, position.baseVersion, frame);
      expect(fold.pm).toEqual(next);
      const batch: Batch = {
        schema: "id.collab.steps/v1",
        ...position,
        classification: options.classification,
        author: host.author,
        authorSequence: log.length,
        backlink: log.at(-1)?.batch.operation ?? null,
        operation: hex(String(log.length + 5)),
        authority: graph("a"),
        steps: fold.steps.length,
        stepBytes: fold.stepBytes,
        frameBytes: frame.length,
        bodyHash: digest(frame).split(".")[1],
        encoding: "msgpack",
      };
      return {
        author: batch.author,
        operation: batch.operation,
        async submit() {
          if (!log[batch.sequence]) {
            pm = next;
            log.push({ frame, batch });
          }
          return batch;
        },
      };
    },
    async verify(batch, frame) {
      const stored = log[batch.sequence];
      return (
        !!stored && JSON.stringify(batch) === JSON.stringify(stored.batch) && digest(frame) === digest(stored.frame)
      );
    },
  };
  return { host, log };
}

describe("#32506 private graph-mode editor", () => {
  it("creates one descriptor, confirms a two-step batch, folds from cold and resumes at a checkpoint", async () => {
    const { host, log } = fixture();
    const source = editor();
    const first = await createGraphDocument(source, options, host);
    const session = await openGraphEditor(source, first, opening, host);
    expect(session.doc).toBe(graphDocumentId(first.descriptor, host));
    expect(session.doc).not.toBe(first.snapshot.snapshot);
    const cold = await openGraphEditor(editor(), first, opening, host);
    const view = source.view;
    view.dispatch(view.state.tr.insertText("!", 6).insertText("?", 7));
    await expect(session.checkpoint()).rejects.toThrow(/pending/);
    const through = await session.flush();
    expect(through).toEqual({ session: opening.session, sequence: 0, operation: log[0].batch.operation, version: 2 });
    expect(log).toHaveLength(1);
    expect(getVersion(view.state)).toBe(2);
    expect(getSendableSteps(view)).toBeNull();
    expect(await session.flush()).toBeNull();
    expect(session.read().status).toBe("captured-only");
    expect(session.read().pm).toEqual(view.state.doc.toJSON());
    await cold.observe(log[0].batch, log[0].frame);
    expect(cold.read()).toEqual(session.read());
    const saved = await session.checkpoint();
    const bytes = savedPM(cold.read().pm);
    expect(new TextDecoder().decode(bytes)).toBe(vectors.cases[0].expected.pmJson);
    expect(saved.snapshot.snapshot).toBe(digest(bytes));
    expect(saved.snapshot.snapshot).toBe("content/raw-blake3-256." + saved.newVersion);
    expect(saved.snapshot.through).toEqual(through);
    const restored = editor(cold.read().pm, 2);
    const resume = await openGraphEditor(restored, saved, opening, host);
    view.dispatch(view.state.tr.insertText("é", 8));
    await session.flush();
    expect(log[1].batch).toMatchObject({ sequence: 1, previousBatch: through!.operation, baseVersion: 2 });
    await resume.observe(log[1].batch, log[1].frame);
    expect(restored.view.state.doc.toJSON()).toEqual(view.state.doc.toJSON());
    expect(resume.read()).toEqual(session.read());
    await expect(resume.observe(log[1].batch, log[1].frame)).rejects.toThrow();
    expect(resume.read().version).toBe(3);
  });

  for (const route of ["observe", "flush"] as const) {
    it("recovers a lost acknowledgement via " + route + " without resubmitting a larger edit", async () => {
      const { host, log } = fixture();
      const source = editor(),
        view = source.view;
      const saved = await createGraphDocument(source, options, host);
      const prepare = host.prepare;
      let lost = true;
      const sign = vi.fn(async (request: Parameters<GraphHost["prepare"]>[0]) => {
        const signed = await prepare(request);
        return {
          ...signed,
          async submit() {
            const committed = await signed.submit();
            if (lost) {
              lost = false;
              throw Error("lost acknowledgement");
            }
            return committed;
          },
        };
      });
      host.prepare = sign;
      const session = await openGraphEditor(source, saved, opening, host);
      view.dispatch(view.state.tr.insertText("!", 6));
      await expect(session.flush()).rejects.toThrow(/lost acknowledgement/);
      expect(log).toHaveLength(1);
      if (route === "observe") {
        await session.observe(log[0].batch, log[0].frame);
        expect(view.state.doc.textContent).toBe("hello!");
        expect(getSendableSteps(view)).toBeNull();
        expect(await session.flush()).toBeNull();
      } else {
        view.dispatch(view.state.tr.insertText("?", 7));
        await session.flush();
        expect(view.state.doc.textContent).toBe("hello!?");
        expect(getSendableSteps(view)?.steps).toHaveLength(1);
      }
      expect(sign).toHaveBeenCalledTimes(1);
      expect(log).toHaveLength(1);
      expect(session.read().version).toBe(1);
      if (route === "flush") {
        await session.flush();
        expect(log[1].batch).toMatchObject({ baseVersion: 1, sequence: 1, steps: 1 });
        expect(getSendableSteps(view)).toBeNull();
        expect(session.read().pm).toEqual(view.state.doc.toJSON());
      }
    });
  }

  it("rebases over a different signed operation even with identical author, frame and client ID", async () => {
    const { host, log } = fixture();
    const source = editor(),
      view = source.view;
    const saved = await createGraphDocument(source, options, host);
    const prepare = host.prepare;
    host.prepare = async (request) => {
      const competing = await prepare(request);
      return {
        author: host.author,
        operation: hex("c"),
        async submit() {
          await competing.submit();
          throw Error("lost position");
        },
      };
    };
    const session = await openGraphEditor(source, saved, opening, host);
    view.dispatch(view.state.tr.insertText("!", 6));
    await expect(session.flush()).rejects.toThrow(/lost position/);
    expect(log[0].batch.operation).not.toBe(hex("c"));
    await session.observe(log[0].batch, log[0].frame);
    expect(view.state.doc.textContent).toBe("hello!!");
    expect(getSendableSteps(view)?.steps).toHaveLength(1);
    host.prepare = prepare;
    await session.flush();
    expect(session.read().pm).toEqual(view.state.doc.toJSON());
    expect(getSendableSteps(view)).toBeNull();
  });

  it("accepts verified author-log gaps from other sessions while keeping the host stream contiguous", async () => {
    const { host, log } = fixture();
    const instance = editor();
    const saved = await createGraphDocument(instance, options, host);
    const writer = await openGraphEditor(instance, saved, opening, host);
    const reader = await openGraphEditor(editor(), saved, opening, host);
    for (const pos of [6, 7]) {
      instance.view.dispatch(instance.view.state.tr.insertText("!", pos));
      await writer.flush();
    }
    await reader.observe(log[0].batch, log[0].frame);
    // This host verifies the omitted author position in another session.
    log[1].batch.authorSequence = 2;
    log[1].batch.backlink = hex("b");
    await expect(reader.observe({ ...log[1].batch, backlink: hex("c") }, log[1].frame)).rejects.toThrow();
    await reader.observe(log[1].batch, log[1].frame);
    expect(reader.read()).toEqual(writer.read());
  });

  it("keeps markdown, plain and raw PM checkpoints independent of any text export", async () => {
    for (const mode of ["markdown", "plain", "raw"] as const) {
      const { host } = fixture();
      const instance = editor(corpus.cases[mode === "raw" ? 1 : 0].base, 0, mode);
      const saved = await createGraphDocument(instance, options, host);
      expect(saved.descriptor.editor.schema).toBe(mode === "raw" ? "rawSchema" : "richSchema");
      expect(saved.snapshot.snapshot).toBe(digest(savedPM(instance.view.state.doc.toJSON())));
      expect(saved.snapshot.snapshot).not.toBe(digest(new TextEncoder().encode("hello")));
    }
  });

  it("refuses forged receipts, missing authorization, stale builds and disabled or inadmissible creation", async () => {
    const { host } = fixture();
    const source = editor();
    const create = vi.spyOn(host, "create");
    await expect(createGraphDocument(source, options, { ...host, enabled: false })).rejects.toThrow();
    await expect(createGraphDocument(source, { ...options, classification: "sensitive" }, host)).rejects.toThrow();
    await expect(createGraphDocument(source, { ...options, build: graph("e") }, host)).rejects.toThrow();
    expect(create).not.toHaveBeenCalled();
    const saved = await createGraphDocument(source, options, host);
    await expect(
      openGraphEditor(source, saved, opening, { ...host, verifySnapshot: async () => false }),
    ).rejects.toThrow();
    for (const invalid of [
      { ...saved, newVersion: hex("b") },
      { ...saved, descriptor: { ...saved.descriptor, origin: hex("d") } },
      { ...saved, snapshot: { ...saved.snapshot, bytes: saved.snapshot.bytes - 1 } },
      { ...saved, snapshot: { ...saved.snapshot, doc: saved.snapshot.snapshot } },
      { ...saved, snapshot: { ...saved.snapshot, extra: true } },
    ])
      await expect(openGraphEditor(source, invalid, opening, host)).rejects.toThrow();
    const session = await openGraphEditor(source, saved, opening, host);
    source.view.dispatch(source.view.state.tr.insertText("pending", 1));
    host.prepare = async () => {
      throw Error("Rust validator refused");
    };
    await expect(session.flush()).rejects.toThrow(/validator/);
    expect(session.read()).toMatchObject({ version: 0, through: null });
    expect(getSendableSteps(source.view)?.steps).toHaveLength(1);
  });

  it("checks authenticated metadata and source bytes before touching editor state", async () => {
    const { host, log } = fixture();
    const source = editor(),
      other = editor();
    const saved = await createGraphDocument(source, options, host);
    const writer = await openGraphEditor(source, saved, opening, host);
    const reader = await openGraphEditor(other, saved, opening, host);
    source.view.dispatch(source.view.state.tr.insertText("x", 1));
    await writer.flush();
    const { batch, frame } = log[0];
    for (const invalid of [
      { author: hex("b") },
      { session: "wrong" },
      { sequence: 1 },
      { doc: graph("e") },
      { previousBatch: hex("5") },
      { operation: hex("c") },
      { host: hex("e") },
      { frameBytes: 0 },
      { stepBytes: 1 },
      { steps: 1001 },
      { bodyHash: hex("6") },
      { extra: true },
    ]) {
      await expect(reader.observe({ ...batch, ...invalid }, frame)).rejects.toThrow();
    }
    const changed = frame.slice();
    changed[changed.length - 1] ^= 1;
    await expect(reader.observe(batch, changed)).rejects.toThrow();
    expect(other.view.state.doc.textContent).toBe("hello");
    expect(reader.read()).toMatchObject({ version: 0, through: null });
    await reader.observe(batch, frame);
    expect(reader.read()).toEqual(writer.read());
    host.enabled = false;
    expect(() => reader.read()).toThrow();
  });
});

describe("exact MessagePack / PM interoperability", () => {
  for (const vector of vectors.cases) {
    it(vector.name, () => {
      const mode = vector.mode === "rich" ? "rich" : "raw";
      const base = corpus.cases[vector.baseCase].base;
      const before = structuredClone(base);
      const apply = () => applyGraphFrame(mode, base, 0, Buffer.from(vector.frameHex, "hex"));
      if (vector.expected.refusedAt === null) {
        const result = apply();
        expect(result.clientID).toBe(7);
        expect(result.stepBytes).toBe(vector.stepBytes);
        expect(result.version).toBe(vector.expected.version);
        expect(new TextDecoder().decode(savedPM(result.pm))).toBe(vector.expected.pmJson);
      } else expect(apply).toThrow(/invalid step 1/);
      expect(base).toEqual(before);
    });
  }

  it("refuses duplicate keys, trailing data, cursors, wrong bases, malformed lengths and over-budget batches", () => {
    const valid = Buffer.from(vectors.cases[0].frameHex, "hex");
    const bad = [
      Buffer.concat([valid, Buffer.from([0])]),
      valid.subarray(0, -1),
      Buffer.concat([valid.subarray(0, 4), Buffer.from([0x85, 0xa2, 0x74, 0x6f, 6]), valid.subarray(5)]),
      wire.pack([4, 1, 2, 3]),
      wire.pack([1, 1, [{}], 1]),
      wire.pack([1, 0, [], 1]),
      wire.pack([1, 0, Array.from({ length: 1001 }, () => ({})), 1]),
      new Uint8Array(1024 * 1024 + 1),
      wire.pack([
        1,
        0,
        [
          {
            stepType: "replace",
            from: 1,
            to: 1,
            slice: {
              content: [{ type: "text", text: "x".repeat(1024 * 1024 - 4096) }],
            },
          },
        ],
        7,
      ]),
    ];
    for (const frame of bad) expect(() => applyGraphFrame("rich", corpus.cases[0].base, 0, frame)).toThrow();
  });
});

describe("#32510 encrypted group editor", () => {
  async function group() {
    const { host } = fixture();
    const pm = corpus.cases[0].base;
    const saved = await host.create({
      owner: { kind: "group", id: graph("4") },
      classification: "private",
      mode: "rich",
      editor: { schema: "richSchema", build: options.build },
      pm,
      snapshot: digest(savedPM(pm)),
    });
    const start = { ...opening, doc: saved.snapshot.doc };
    const access = { ...start, head: start.initialHead, writable: false, roster: graph("a") };
    const lifetime = new AbortController();
    const replica = {
      ...host,
      signal: lifetime.signal,
      join: vi.fn(async () => access),
      initial: vi.fn(async () => ({ saved, pm })),
      send: vi.fn(async (): Promise<Batch> => {
        throw Error("unexpected send");
      }),
      receive: vi.fn(async (): Promise<{ frame: Uint8Array; batch: Batch }> => {
        throw Error("unavailable");
      }),
    };
    const parent = document.createElement("div");
    document.body.append(parent);
    return { host, saved, start, access, lifetime, replica, parent };
  }

  it("keeps plaintext creation, loading and checkpoint paths closed to private group documents", async () => {
    const { host, saved, start, access, replica, parent } = await group();
    try {
      expect(() => graphDocumentId(saved.descriptor, host)).toThrow(/encrypted group/);
      await expect(createGraphDocument(editor(), { ...options, owner: saved.descriptor.owner }, host)).rejects.toThrow(
        /encrypted group/,
      );
      await expect(openGraphEditor(editor(), saved, opening, host)).rejects.toThrow(/encrypted group/);
      const active = await openPrivateGroupEditor(parent, start, replica);
      expect("checkpoint" in active).toBe(false);
      expect(parent.textContent).toContain("Read only");
      expect(await active.flush()).toBeNull();
      expect(replica.send).not.toHaveBeenCalled();
      access.writable = true;
      expect(await active.refresh()).toBe(true);
      expect(parent.textContent).toContain("Can edit");
      access.head = hex("c");
      await expect(active.refresh()).rejects.toThrow();
      expect(parent.textContent).toBe("");
    } finally {
      parent.remove();
    }
  });

  it("does not load the private snapshot before admission or expose a late reply after removal", async () => {
    const { start, replica, lifetime, parent } = await group();
    try {
      replica.join.mockRejectedValueOnce(Error("denied"));
      await expect(openPrivateGroupEditor(parent, start, replica)).rejects.toThrow();
      expect(replica.initial).not.toHaveBeenCalled();
      expect(parent.textContent).toBe("");
      const active = await openPrivateGroupEditor(parent, start, replica);
      let finish!: () => void;
      replica.join.mockImplementationOnce(async () => {
        await new Promise<void>((resolve) => {
          finish = resolve;
        });
        return { ...start, head: start.initialHead, writable: true, roster: graph("b") };
      });
      const refreshing = active.refresh();
      lifetime.abort();
      expect(parent.textContent).toBe("");
      finish();
      await expect(refreshing).rejects.toThrow();
      await expect(active.flush()).rejects.toThrow();
      expect(replica.send).not.toHaveBeenCalled();
      expect(parent.textContent).toBe("");
    } finally {
      parent.remove();
    }
  });
});
