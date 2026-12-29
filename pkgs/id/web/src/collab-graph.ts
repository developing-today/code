// #32506. Private adapter for the existing ProseMirror editor. No URL,
// public route, ambient identity or fallback to an unsigned WebSocket save.
import { receiveTransaction } from "prosemirror-collab";
import { type EditorInstance, getEditorState, getVersion, initEditor, isEditable } from "./editor";
import { applyGraphFrame, graphFrame, graphNode, type GraphMode, index, requireGraph } from "./collab-graph-frame";

type Classification = "public" | "internal" | "private" | "sensitive";
export interface GraphOptions {
  owner: { kind: "namespace" | "group"; id: string };
  classification: Classification;
  build: string;
}
export interface Descriptor {
  schema: "id.collab.descriptor/v1";
  origin: string;
  owner: GraphOptions["owner"];
  mode: GraphMode;
  editor: { schema: "richSchema" | "rawSchema"; build: string };
  classification: Classification;
}
type Opening = { session: string; host: string; initialHead: string; initialVersion: number };
type Through = { session: string; sequence: number; operation: string; version: number };
export interface Snapshot {
  schema: "id.collab.snapshot/v1";
  doc: string;
  classification: Classification;
  head: string;
  parents: string[];
  through: Through | null;
  snapshot: string;
  bytes: number;
  manifest: string | null;
}
type Position = {
  doc: string;
  session: string;
  host: string;
  sequence: number;
  previousBatch: string | null;
  baseVersion: number;
};
export interface Batch extends Position {
  schema: "id.collab.steps/v1";
  classification: Classification;
  author: string;
  authorSequence: number;
  backlink: string | null;
  operation: string;
  authority: string;
  steps: number;
  stepBytes: number;
  frameBytes: number;
  bodyHash: string;
  encoding: "msgpack";
}
export type SavedDocument = { descriptor: Descriptor; snapshot: Snapshot; newVersion: string };
type Save = { pm: unknown; snapshot: string };
type SignedSubmission = { operation: string; author: string; submit(): Promise<Batch | null> };
type Pending = SignedSubmission & Position & { frame: Uint8Array; steps: number };
function sameFrame(a: Uint8Array, b: Uint8Array | null) {
  return b !== null && a.length === b.length && a.every((byte, i) => byte === b[i]);
}
type GraphFile = { format: "record"; hash: string; kind: "file"; label: string; size: number; sources: string[] };

// The private host supplies graph/pack's digest and descriptor, a pinned
// editor build and its authenticated actor. It must enforce creation ACLs,
// verify signed revisions, reassemble and verify CDC manifests, and check the
// author's p2panda signature, authority, backlink and exact committed body.
// These are host capabilities, never callbacks from the document or a guest.
export interface GraphHost {
  enabled: boolean;
  build: string;
  author: string;
  digest(bytes: Uint8Array): string;
  descriptor(file: GraphFile): string;
  create(request: Omit<Descriptor, "schema" | "origin"> & Save): Promise<SavedDocument>;
  checkpoint(
    request: Save & { doc: string; parent: string; through: Through },
  ): Promise<Omit<SavedDocument, "descriptor">>;
  verifySnapshot(saved: SavedDocument, bytes: Uint8Array): Promise<boolean>;
  // Sign the assigned position without writing. submit() sends those very
  // same signed bytes on each explicit retry, never a newly signed edit.
  prepare(request: Position & { frame: Uint8Array; pm: unknown }): Promise<SignedSubmission>;
  verify(batch: Batch, frame: Uint8Array): Promise<boolean>;
}

const utf8 = new TextEncoder();
const hash = (v: unknown) => typeof v === "string" && /^[0-9a-f]{64}$/.test(v);
const graph = (v: unknown) => typeof v === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(v);
const sessionId = (v: unknown) => typeof v === "string" && v.length > 0 && utf8.encode(v).length <= 512;
function enabled(host: GraphHost) {
  requireGraph(host.enabled === true && graph(host.build) && hash(host.author), "unavailable");
}

function exact(value: object, keys: string) {
  const names = keys.split(" ");
  requireGraph(
    value && Object.keys(value).length === names.length && names.every((k) => Object.hasOwn(value, k)),
    "fields",
  );
}

// PM node/mark/attribute keys in the pinned schemas are ASCII identifiers.
// Mirror serde_json::to_vec_pretty on JSON values, including the absence of
// a final LF. Refuse numbers and unpaired surrogates that cannot round-trip.
export function savedPM(pm: unknown): Uint8Array {
  return utf8.encode(
    JSON.stringify(
      pm,
      (_, value) => {
        if (typeof value === "number") requireGraph(Number.isSafeInteger(value), "numeric precision");
        if (typeof value === "string") requireGraph(!/[\ud800-\udfff]/u.test(value), "invalid Unicode");
        if (!value || typeof value !== "object" || Array.isArray(value)) return value;
        return Object.fromEntries(
          Object.keys(value)
            .sort()
            .map((key) => {
              requireGraph(/^[a-zA-Z][a-zA-Z0-9_]*$/.test(key), "PM field");
              return [key, value[key]];
            }),
        );
      },
      2,
    ),
  );
}

function settings(mode: GraphMode, options: GraphOptions, host: GraphHost, encrypted = false) {
  enabled(host);
  const { owner, classification, build } = options;
  requireGraph(
    graph(owner.id) &&
      ["namespace", "group"].includes(owner.kind) &&
      build === host.build &&
      ["public", "internal", "private", "sensitive"].includes(classification) &&
      !(owner.kind === "namespace" && classification === "sensitive"),
    "owner, build or classification",
  );
  // The private group default requires the #32510 encrypted body adapter.
  requireGraph(
    encrypted
      ? owner.kind === "group" && classification === "private"
      : owner.kind !== "group" || !["private", "sensitive"].includes(classification),
    "encrypted group required",
  );
  requireGraph(["raw", "rich", "plain", "markdown"].includes(mode), "mode");
  const schema: Descriptor["editor"]["schema"] = mode === "raw" ? "rawSchema" : "richSchema";
  return { owner: { kind: owner.kind, id: owner.id }, mode, editor: { schema, build }, classification };
}

export function graphDocumentId(value: Descriptor, host: GraphHost) {
  return documentId(value, host, false);
}

function documentId(value: Descriptor, host: GraphHost, encrypted: boolean) {
  exact(value, "schema origin owner mode editor classification");
  exact(value.owner, "kind id");
  exact(value.editor, "schema build");
  const fields = settings(value.mode, { ...value, build: value.editor.build }, host, encrypted);
  requireGraph(
    value.schema === "id.collab.descriptor/v1" && hash(value.origin) && fields.editor.schema === value.editor.schema,
    "descriptor",
  );
  const bytes = utf8.encode(JSON.stringify({ schema: value.schema, origin: value.origin, ...fields }));
  return host.descriptor({
    format: "record",
    hash: host.digest(bytes),
    kind: "file",
    label: value.schema,
    size: bytes.length,
    sources: [],
  });
}

function throughValues(value: Through | null) {
  if (!value) {
    requireGraph(value === null, "missing through");
    return null;
  }
  exact(value, "session sequence operation version");
  requireGraph(
    sessionId(value.session) &&
      index(value.sequence) &&
      hash(value.operation) &&
      index(value.version) &&
      value.version > value.sequence,
    "through",
  );
  return [value.session, value.sequence, value.operation, value.version];
}

async function verifySaved(host: GraphHost, saved: SavedDocument, pm: unknown, encrypted = false) {
  const { descriptor, snapshot: s, newVersion } = saved;
  const doc = documentId(descriptor, host, encrypted);
  const bytes = savedPM(pm);
  exact(s, "schema doc classification head parents through snapshot bytes manifest");
  requireGraph(
    s.schema === "id.collab.snapshot/v1" &&
      graph(doc) &&
      s.doc === doc &&
      s.classification === descriptor.classification &&
      hash(s.head) &&
      Array.isArray(s.parents) &&
      s.parents.length <= 32 &&
      new Set(s.parents).size === s.parents.length &&
      s.parents.every((h) => hash(h) && h !== s.head) &&
      (s.head === descriptor.origin ? s.parents.length === 0 && s.through === null : s.parents.length > 0) &&
      (s.manifest === null || graph(s.manifest)) &&
      graph(s.snapshot) &&
      s.snapshot === host.digest(bytes) &&
      s.bytes === bytes.length &&
      hash(newVersion) &&
      s.snapshot === "content/raw-blake3-256." + newVersion,
    "snapshot",
  );
  throughValues(s.through);
  requireGraph((await host.verifySnapshot(structuredClone(saved), bytes)) === true, "checkpoint authority");
  enabled(host);
}

function confirmed(editor: EditorInstance) {
  const { version, doc, steps } = getEditorState(editor.view);
  requireGraph(isEditable(editor.mode) && steps === null && index(version), "pending or unsupported edit");
  return { version, pm: graphNode(editor.mode as GraphMode, doc).toJSON() };
}

export async function createGraphDocument(editor: EditorInstance, options: GraphOptions, host: GraphHost) {
  const fields = settings(editor.mode as GraphMode, options, host);
  const author = host.author;
  const { pm, version } = confirmed(editor);
  requireGraph(version === 0, "create version");
  const snapshot = host.digest(savedPM(pm));
  const saved = structuredClone(await host.create(structuredClone({ ...fields, pm, snapshot })));
  requireGraph(host.author === author, "changed author");
  const d = saved.descriptor;
  requireGraph(
    d.owner.kind === fields.owner.kind &&
      d.owner.id === fields.owner.id &&
      d.mode === fields.mode &&
      d.editor.build === fields.editor.build &&
      d.classification === fields.classification &&
      saved.snapshot.head === d.origin,
    "unexpected creation receipt",
  );
  await verifySaved(host, saved, pm);
  requireGraph(host.author === author && host.build === fields.editor.build, "changed creation context");
  return saved;
}

// The trusted session admission supplies the opening head and version.
// A checkpoint in that session resumes after its inclusive through pointer.
export async function openGraphEditor(editor: EditorInstance, saved: SavedDocument, opening: Opening, host: GraphHost) {
  return openEditor(editor, saved, opening, host, false);
}

function unavailable(): never {
  throw Error("Group document unavailable");
}

async function openEditor(
  editor: EditorInstance,
  saved: SavedDocument,
  opening: Opening,
  host: GraphHost,
  encrypted: boolean,
) {
  enabled(host);
  const author = host.author;
  const initial = confirmed(editor);
  const start = structuredClone(saved);
  const { session, host: node, initialHead, initialVersion } = opening;
  const { descriptor, snapshot } = start;
  const { doc, classification } = snapshot;
  const resume = snapshot.through?.session === session ? snapshot.through : null;
  requireGraph(
    editor.mode === descriptor.mode &&
      sessionId(session) &&
      hash(node) &&
      hash(initialHead) &&
      index(initialVersion) &&
      (resume ? initialVersion <= resume.version - resume.sequence - 1 : initialHead === snapshot.head) &&
      (resume?.version ?? initialVersion) === initial.version,
    "opening",
  );
  await verifySaved(host, start, initial.pm, encrypted);
  let parent = snapshot.head,
    pm = initial.pm,
    version = initial.version,
    through = resume;
  const authorTips = new Map<string, Batch>();
  let busy = false;
  let pending: Pending | null = null;
  function current() {
    enabled(host);
    requireGraph(
      host.author === author &&
        host.build === descriptor.editor.build &&
        !editor.view.isDestroyed &&
        getVersion(editor.view.state) === version,
      "stale editor",
    );
  }
  async function locked<T>(action: () => Promise<T>) {
    current();
    requireGraph(!busy, "busy");
    busy = true;
    try {
      return await action();
    } finally {
      busy = false;
    }
  }
  function position(): Position {
    return {
      doc,
      session,
      host: node,
      sequence: through ? through.sequence + 1 : 0,
      previousBatch: through?.operation ?? null,
      baseVersion: version,
    };
  }
  async function apply(frame: Uint8Array, incoming?: Batch) {
    const at = position();
    requireGraph(index(at.sequence), "sequence overflow");
    const result = applyGraphFrame(descriptor.mode, pm, version, frame);
    if (!incoming && !pending) {
      const signed = await host.prepare({ ...at, frame: frame.slice(), pm: structuredClone(result.pm) });
      current();
      requireGraph(
        signed.author === author && hash(signed.operation) && sameFrame(frame, graphFrame(editor, result.steps.length)),
        "unrecognized signed prefix",
      );
      // The server may commit even if the acknowledgement never arrives.
      // Pin this signature, position and extent before crossing that boundary.
      pending = {
        ...at,
        author,
        operation: signed.operation,
        submit: signed.submit.bind(signed),
        frame: frame.slice(),
        steps: result.steps.length,
      };
    }
    const batch = incoming ?? structuredClone(await pending!.submit());
    // A live transport acknowledges on its ordered stream. Queueing bytes
    // must not consume any unconfirmed steps or release the signed prefix.
    if (batch === null) {
      current();
      return null;
    }
    exact(
      batch,
      "schema doc classification session host sequence previousBatch author authorSequence backlink operation authority baseVersion steps stepBytes frameBytes bodyHash encoding",
    );
    const prior = authorTips.get(batch.author);
    requireGraph(
      batch.schema === "id.collab.steps/v1" &&
        batch.encoding === "msgpack" &&
        batch.doc === doc &&
        batch.classification === classification &&
        batch.session === session &&
        batch.host === node &&
        batch.sequence === at.sequence &&
        batch.previousBatch === at.previousBatch &&
        batch.baseVersion === version &&
        hash(batch.author) &&
        graph(batch.authority) &&
        hash(batch.operation) &&
        index(batch.authorSequence) &&
        (batch.authorSequence === 0 ? batch.backlink === null : hash(batch.backlink)) &&
        // The author log spans sessions. The verifier checks any intervening
        // entries on other sessions, which are absent from this editor stream.
        (!prior ||
          (batch.authorSequence > prior.authorSequence &&
            (batch.authorSequence > prior.authorSequence + 1 || batch.backlink === prior.operation))) &&
        batch.steps === result.steps.length &&
        batch.stepBytes === result.stepBytes &&
        batch.frameBytes === frame.length &&
        hash(batch.bodyHash) &&
        "content/raw-blake3-256." + batch.bodyHash === host.digest(frame),
      "batch",
    );
    requireGraph((await host.verify(structuredClone(batch), frame.slice())) === true, "batch authority");
    current();
    const own = pending && pending.operation === batch.operation;
    requireGraph(incoming || own, "unrelated acknowledgement");
    if (pending && own) {
      requireGraph(
        batch.author === pending.author &&
          result.clientID === editor.clientID &&
          batch.sequence === pending.sequence &&
          batch.baseVersion === pending.baseVersion &&
          batch.previousBatch === pending.previousBatch &&
          batch.steps === pending.steps &&
          sameFrame(frame, pending.frame) &&
          sameFrame(frame, graphFrame(editor, pending.steps)),
        "changed signed prefix",
      );
    }
    // A competing signed operation at this position wins even when its
    // numeric client ID matches. Rebase the unsent edits over it as remote.
    const ids = result.steps.map(() => (own ? editor.clientID : -1));
    const state = editor.view.state;
    const transaction = receiveTransaction(state, result.steps, ids);
    editor.view.dispatch(transaction);
    requireGraph(getVersion(editor.view.state) === result.version, "editor refused batch");
    pending = null;
    version = result.version;
    pm = result.pm;
    through = { session, sequence: at.sequence, operation: batch.operation, version };
    authorTips.set(batch.author, batch);
    return structuredClone(through);
  }

  current();
  return {
    doc,
    flush: () =>
      locked(async () => {
        const frame = pending?.frame ?? graphFrame(editor);
        return frame ? apply(frame) : null;
      }),
    observe: (batch: Batch, frame: Uint8Array) => locked(() => apply(new Uint8Array(frame), structuredClone(batch))),
    checkpoint: () =>
      locked(async () => {
        const state = confirmed(editor);
        requireGraph(through && graphNode(descriptor.mode, pm).eq(editor.view.state.doc), "unconfirmed checkpoint");
        const expected = host.digest(savedPM(state.pm));
        const reply = structuredClone(
          await host.checkpoint(
            structuredClone({
              doc,
              parent,
              through,
              pm: state.pm,
              snapshot: expected,
            }),
          ),
        );
        const result = { ...reply, descriptor };
        requireGraph(
          result.snapshot.parents.length === 1 &&
            result.snapshot.parents[0] === parent &&
            JSON.stringify(throughValues(result.snapshot.through)) === JSON.stringify(throughValues(through)),
          "checkpoint lineage",
        );
        await verifySaved(host, result, pm);
        current();
        parent = result.snapshot.head;
        return structuredClone(result);
      }),
    read: () => {
      current();
      return { version, pm: structuredClone(pm), through: structuredClone(through), status: "captured-only" as const };
    },
  };
}

// This interface is local to an authenticated native endpoint. The
// serving relay is never a replica and must never receive editor bytes.
// join runs SignedGroup.join_access, send signs and retains ciphertext,
// and receive returns only the result of SignedGroup.receive. The native
// component must abort the signal on sign-out or loss of access.
export interface PrivateGroupReplica
  extends Pick<GraphHost, "author" | "build" | "digest" | "descriptor" | "verifySnapshot"> {
  signal: AbortSignal;
  join(): Promise<{ doc: string; session: string; host: string; head: string; roster: string; writable: boolean }>;
  initial(): Promise<{ saved: SavedDocument; pm: unknown }>;
  send(frame: Uint8Array): Promise<Batch>;
  receive(): Promise<{ batch: Batch; frame: Uint8Array }>;
}

// No loose flag on the ordinary editor, saved document or transport can
// enable this path. Never offer a plaintext create/save operation here.
export async function openPrivateGroupEditor(
  parent: HTMLElement,
  opening: Opening & { doc: string },
  replica: PrivateGroupReplica,
) {
  const pin = structuredClone(opening);
  const { author, build, signal } = replica;
  const region = parent.ownerDocument.createElement("section");
  const status = parent.ownerDocument.createElement("p");
  const container = parent.ownerDocument.createElement("div");
  status.setAttribute("role", "status");
  region.append(status, container);
  let active = true,
    writable = false,
    busy = false,
    roster = "",
    head = pin.initialHead;
  let editor: EditorInstance | undefined;
  let accepted: { batch: Batch; frame: Uint8Array } | undefined;
  function stop() {
    if (!active) return;
    active = writable = false;
    accepted = undefined;
    signal.removeEventListener("abort", stop);
    parent.ownerDocument.defaultView?.removeEventListener("pagehide", stop);
    editor?.view.destroy();
    editor = undefined;
    region.replaceChildren();
    region.remove();
  }
  function current() {
    return active && !signal.aborted && parent.isConnected && author === replica.author && build === replica.build;
  }
  async function refresh() {
    const target = await replica.join();
    requireGraph(
      current() &&
        target.doc === pin.doc &&
        target.host === pin.host &&
        target.session === pin.session &&
        target.head === head &&
        graph(target.roster) &&
        typeof target.writable === "boolean",
      "group admission",
    );
    if (editor && !target.writable && getEditorState(editor.view).steps) unavailable();
    roster = target.roster;
    writable = target.writable;
    status.textContent = writable ? "Private group · Can edit" : "Private group · Read only";
    editor?.view.setProps({ editable: () => current() && writable });
    return writable;
  }
  async function guarded<T>(run: () => Promise<T>) {
    if (!current()) {
      stop();
      unavailable();
    }
    if (busy) unavailable();
    busy = true;
    try {
      const result = await run();
      if (!current()) unavailable();
      return result;
    } catch {
      stop();
      unavailable();
    } finally {
      accepted = undefined;
      busy = false;
    }
  }
  signal.addEventListener("abort", stop, { once: true });
  parent.ownerDocument.defaultView?.addEventListener("pagehide", stop, { once: true });
  const host: GraphHost = {
    get enabled() {
      return current();
    },
    author,
    build,
    digest: (bytes) => replica.digest(bytes),
    descriptor: (file) => replica.descriptor(file),
    verifySnapshot: (saved, bytes) => replica.verifySnapshot(saved, bytes),
    create: unavailable,
    checkpoint: unavailable,
    async prepare({ frame }) {
      requireGraph(current() && writable, "read only");
      const batch = structuredClone(await replica.send(frame.slice()));
      accepted = { batch, frame };
      return { author, operation: batch.operation, submit: async () => batch };
    },
    async verify(batch, frame) {
      return (
        current() &&
        batch.authority === roster &&
        !!accepted &&
        JSON.stringify(accepted.batch) === JSON.stringify(batch) &&
        sameFrame(accepted.frame, frame)
      );
    },
  };
  return guarded(async () => {
    await refresh();
    const { saved, pm } = structuredClone(await replica.initial());
    requireGraph(
      current() &&
        saved.snapshot.doc === pin.doc &&
        saved.snapshot.through === null &&
        saved.descriptor.owner.kind === "group" &&
        saved.descriptor.classification === "private",
      "group opening",
    );
    editor = initEditor(container, pm, pin.initialVersion, saved.descriptor.mode, undefined, undefined, "graph");
    const live = await openEditor(editor, saved, pin, host, true);
    await refresh();
    parent.append(region);
    return {
      stop,
      refresh: () => guarded(refresh),
      flush: () =>
        guarded(async () => {
          if (!writable) return null;
          const through = await live.flush();
          if (through) head = through.operation;
          return through;
        }),
      receive: () =>
        guarded(async () => {
          const reply = structuredClone(await replica.receive());
          accepted = reply;
          const through = await live.observe(reply.batch, reply.frame);
          requireGraph(through, "missing delivery");
          head = through.operation;
          return through;
        }),
    };
  });
}
