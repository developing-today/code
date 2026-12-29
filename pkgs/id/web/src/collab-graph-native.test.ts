// #32506. Fleet runs this test before and after the native bridge test.
// Only synthetic records cross the file boundary. Rust authenticates the
// original p2panda operation and reopens the private durable log. Here we
// verify that the editor consumes that exact evidence and produces the
// same bytes on the local confirmation and cold catch-up paths.
import { readFileSync, writeFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";
// @ts-expect-error The browser graph pack is plain JavaScript.
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";
import {
  type Batch,
  type Descriptor,
  type GraphHost,
  type GraphOptions,
  type Snapshot,
  createGraphDocument,
  graphDocumentId,
  openGraphEditor,
  savedPM,
} from "./collab-graph";
import { applyGraphFrame, graphFrame } from "./collab-graph-frame";
import { type EditorInstance, getSendableSteps, getVersion, initEditor } from "./editor";
import corpus from "./test-fixtures/prosemirror-step-corpus.json";

const write = process.env.ID_GRAPH_EDITOR_WRITE;
const read = process.env.ID_GRAPH_EDITOR_READ;
const key = (n: number) => ("0" + n).repeat(32);
const prefix = "content/raw-blake3-256.";
const options: GraphOptions = {
  owner: { kind: "namespace", id: prefix + key(2) },
  classification: "private",
  build: prefix + key(3),
};
const editors: EditorInstance[] = [];

interface NativeEvidence {
  descriptor: Descriptor;
  initial: Snapshot;
  opening: { session: string; host: string; initialHead: string; initialVersion: number };
  batch: Batch;
  header: number[];
  frame: number[];
  checkpoint: Snapshot;
  pm: unknown;
}

function editor() {
  // The rebase token is a deterministic 7 in both Fleet invocations. It
  // has no relationship to the native actor's public key.
  const random = vi.spyOn(Math, "random").mockReturnValue(7.5 / 0xffffffff);
  try {
    const value = initEditor(document.createElement("div"), corpus.cases[0].base, 0, "rich");
    editors.push(value);
    expect(value.clientID).toBe(7);
    return value;
  } finally {
    random.mockRestore();
  }
}

afterEach(() => {
  for (const instance of editors.splice(0)) instance.view.destroy();
});

function edit(instance: EditorInstance) {
  const { view } = instance;
  view.dispatch(view.state.tr.insertText("!", 6).insertText("?", 7));
}

function seed() {
  const instance = editor();
  const pm = instance.view.state.doc.toJSON();
  const initialVersion = getVersion(instance.view.state);
  edit(instance);
  const frame = graphFrame(instance);
  if (!frame) throw Error("No local edit");
  const folded = applyGraphFrame("rich", pm, initialVersion, frame);
  expect(folded.steps).toHaveLength(2);
  expect(folded.pm).toEqual(instance.view.state.doc.toJSON());
  return {
    owner: options.owner,
    editor: { schema: "richSchema", build: options.build },
    classification: options.classification,
    mode: "rich",
    pm,
    frame: [...frame],
    initialVersion,
  };
}

it("produces a repeatable tag-1 frame directly from a two-step ProseMirror edit", () => {
  const input = seed();
  expect(input).toEqual(seed());
  if (write) writeFileSync(write, JSON.stringify(input), { flag: "wx", mode: 0o600 });
});

it.skipIf(!read)("creates, confirms, checkpoints and replays the signed native editor response", async () => {
  if (!read) throw Error("Expected native graph fixture");
  const native: NativeEvidence = JSON.parse(readFileSync(read, "utf8"));
  const { descriptor: d, initial, checkpoint, opening, batch, header, frame, pm } = native;
  const input = seed();
  expect(d.origin).toMatch(/^[a-f0-9]{64}$/);
  expect(d.origin).not.toBe(key(1));
  expect(d).toEqual({
    schema: "id.collab.descriptor/v1",
    origin: initial.head,
    owner: input.owner,
    mode: input.mode,
    editor: input.editor,
    classification: input.classification,
  });
  expect(opening).toMatchObject({ session: "fixture", host: key(4), initialHead: d.origin, initialVersion: 0 });
  expect(initial.head).toBe(opening.initialHead);
  expect(checkpoint.head).toMatch(/^[a-f0-9]{64}$/);
  expect(checkpoint.head).not.toBe(key(6));
  expect(checkpoint.head).not.toBe(initial.head);
  expect(checkpoint.parents).toEqual([d.origin]);
  expect(frame).toEqual(input.frame);
  expect(header.length).toBeGreaterThan(64);
  expect(header.every((n) => Number.isInteger(n) && n >= 0 && n <= 255)).toBe(true);
  const committed = new Uint8Array(frame);
  expect(digest(new Uint8Array(header))).toBe(prefix + batch.operation);
  expect(digest(committed)).toBe(prefix + batch.bodyHash);
  expect(batch).toMatchObject({
    authority: prefix + key(5),
    doc: initial.doc,
    authorSequence: 0,
    backlink: null,
    baseVersion: 0,
    sequence: 0,
    previousBatch: null,
    steps: 2,
  });
  expect(initial.snapshot).toBe(digest(savedPM(input.pm)));
  expect(checkpoint.snapshot).toBe(digest(savedPM(pm)));
  const host: GraphHost = {
    enabled: true,
    author: batch.author,
    build: options.build,
    digest,
    descriptor,
    async create(request) {
      const { frame: _frame, initialVersion: _version, ...create } = input;
      expect(request).toEqual({ ...create, snapshot: initial.snapshot });
      return { descriptor: d, snapshot: initial, newVersion: initial.snapshot.slice(prefix.length) };
    },
    async checkpoint(request) {
      expect(request).toEqual({
        doc: initial.doc,
        parent: initial.head,
        through: checkpoint.through,
        pm,
        snapshot: checkpoint.snapshot,
      });
      return { snapshot: checkpoint, newVersion: checkpoint.snapshot.slice(prefix.length) };
    },
    async verifySnapshot(saved, bytes) {
      expect(saved.descriptor).toEqual(d);
      expect(saved.snapshot).toEqual(saved.snapshot.head === initial.head ? initial : checkpoint);
      return digest(bytes) === saved.snapshot.snapshot;
    },
    async prepare(request) {
      expect([...request.frame]).toEqual(frame);
      expect(request).toMatchObject({
        doc: initial.doc,
        host: opening.host,
        session: opening.session,
        sequence: 0,
        previousBatch: null,
        baseVersion: 0,
        pm,
      });
      return { author: batch.author, operation: batch.operation, submit: async () => batch };
    },
    async verify(projection, body) {
      expect(projection).toEqual(batch);
      return digest(body) === prefix + batch.bodyHash;
    },
  };
  const source = editor(),
    remote = editor();
  const receipt = await createGraphDocument(source, options, host);
  expect(receipt.snapshot.doc).toBe(graphDocumentId(d, host));
  const writer = await openGraphEditor(source, receipt, opening, host);
  const reader = await openGraphEditor(remote, receipt, opening, host);
  edit(source);
  expect(await writer.flush()).toEqual(checkpoint.through);
  expect(getSendableSteps(source.view)).toBeNull();
  const corrupted = committed.slice();
  corrupted[corrupted.length - 1] ^= 1;
  await expect(reader.observe(batch, corrupted)).rejects.toThrow();
  expect(reader.read().version).toBe(0);
  // A cold editor has the same deliberately colliding client ID. It must
  // apply the two steps, never acknowledge them as its own unsent edits.
  expect(await reader.observe(batch, committed)).toEqual(checkpoint.through);
  expect(reader.read()).toEqual(writer.read());
  for (const instance of [source, remote]) {
    expect(getVersion(instance.view.state)).toBe(2);
    expect(savedPM(instance.view.state.doc.toJSON())).toEqual(savedPM(pm));
  }
  expect((await writer.checkpoint()).snapshot).toEqual(checkpoint);

  // Repeat the write with the same authenticated native operation but lose
  // its delivery receipt. Catch-up must confirm the local prefix only once.
  const recovering = editor();
  const reconnect = await openGraphEditor(recovering, receipt, opening, {
    ...host,
    async prepare(request) {
      const signed = await host.prepare(request);
      return {
        ...signed,
        async submit() {
          await signed.submit();
          throw Error("lost acknowledgement");
        },
      };
    },
  });
  edit(recovering);
  await expect(reconnect.flush()).rejects.toThrow(/lost acknowledgement/);
  expect(await reconnect.observe(batch, committed)).toEqual(checkpoint.through);
  expect(getSendableSteps(recovering.view)).toBeNull();
  expect(savedPM(recovering.view.state.doc.toJSON())).toEqual(savedPM(pm));
  expect(await reconnect.flush()).toBeNull();
});
