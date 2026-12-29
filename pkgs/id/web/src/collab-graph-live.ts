// #32507. The private host authenticates the replica and the signed directory
// hint separately. No document field or directory address chooses a carrier.
import { openGraphEditor, type Batch, type GraphHost, type SavedDocument, type Snapshot } from "./collab-graph";
import { cursorPluginKey, removeCursor, setConnectionState, updateCursor } from "./cursors";
import { type GraphCursor, index, requireGraph } from "./collab-graph-frame";
import type { EditorInstance } from "./editor";

type Opening = Parameters<typeof openGraphEditor>[2];
type Through = Snapshot["through"];
type Signed = { header: Uint8Array; frame: Uint8Array };
export type GraphUpdate = { batch: Batch; signed: Signed };
export type GraphResume = { snapshot: Snapshot; through: Through };
export type GraphStart = GraphResume & { start: number; end: number };
export type GraphTarget = { doc: string; host: string; session: string; head: string };
export type GraphPage = { start: number; end: number; batches: GraphUpdate[] };

export interface GraphLink {
  target: GraphTarget;
  start: GraphStart;
  signal: AbortSignal;
  // The replica owns the handoff from range sync to live. It may add pages
  // beyond Start.end if edits raced the transfer. Null marks that barrier.
  page(): Promise<GraphPage | null>;
  next(sequence: number): Promise<GraphUpdate | null>;
  send(signed: Signed): Promise<void>;
  presence?: {
    listen(receive: (cursor: GraphCursor) => void): void;
    send(client: number, head: number, anchor: number): void;
  };
  close(): void;
}

export interface GraphTransport {
  join(opening: Opening, resume: GraphResume, signal: AbortSignal): Promise<GraphLink>;
}

export interface LiveHost extends Omit<GraphHost, "prepare" | "verify"> {
  // Check the signed hint against the independently authenticated live host,
  // current head, read grant and checkpoint before disclosing any updates.
  verifyJoin(target: GraphTarget, start: GraphStart, signal: AbortSignal): Promise<boolean>;
  current(target: GraphTarget): boolean;
  sign(request: Parameters<GraphHost["prepare"]>[0], signal: AbortSignal): Promise<Uint8Array>;
  // Native p2panda verifier, including the complete signed projection, exact
  // frame, author chain and point-in-time authorization. Never trust a peer's
  // decoded Batch or a client ID as proof of authorship.
  verifySigned(update: GraphUpdate, signal: AbortSignal): Promise<boolean>;
}

const MiB = 1 << 20;
const sequence = (through: Through) => (through ? through.sequence + 1 : 0);
// Native JSON object order can differ from the browser's. Arrays (including
// parent lists) remain ordered and any missing or extra field still fails.
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (!a || !b || typeof a !== "object" || typeof b !== "object" || Array.isArray(a) !== Array.isArray(b)) return false;
  return (
    Object.keys(a).length === Object.keys(b).length &&
    Object.keys(a).every((k) => Object.hasOwn(b, k) && same(Reflect.get(a, k), Reflect.get(b, k)))
  );
}
type Lease = {
  controller: AbortController;
  link?: GraphLink;
  target?: GraphTarget;
  sent?: string;
  ready: boolean;
};

function size(bytes: Uint8Array) {
  requireGraph(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= MiB, "signed frame size");
  return bytes.length;
}

// Never let an unresponsive carrier or proof provider retain the editor
// serialization lock after host loss. Late responses cannot authorize a write.
function during<T>(lease: Lease, pending: Promise<T>): Promise<T> {
  const { signal } = lease.controller;
  return new Promise<T>((resolve, reject) => {
    const stop = () => reject(Error("Graph document disconnected"));
    if (signal.aborted) stop();
    else signal.addEventListener("abort", stop, { once: true });
    pending.then(
      (value) => {
        signal.removeEventListener("abort", stop);
        resolve(value);
      },
      (error) => {
        signal.removeEventListener("abort", stop);
        reject(error);
      },
    );
  });
}

// One PM instance survives transport loss, including its unconfirmed edits.
// connect() is explicit. No automatic redial of a stale hint or host failover.
export async function openGraphLive(
  editor: EditorInstance,
  saved: SavedDocument,
  opening: Opening,
  host: LiveHost,
  transport: GraphTransport,
  container: HTMLElement,
  onChange: () => void = () => {},
) {
  const initial = structuredClone(opening);
  const author = host.author,
    build = host.build;
  let snapshot = structuredClone(saved.snapshot);
  let lease: Lease | undefined, proof: { lease: Lease; packet: GraphUpdate } | undefined;
  let closed = false;
  let tail = Promise.resolve();
  function serialize<T>(fn: () => Promise<T>) {
    const work = tail.then(fn);
    tail = work.then(
      () => {},
      () => {},
    );
    return work;
  }
  function detach(l: Lease | undefined) {
    if (!l || lease !== l) return;
    lease = undefined;
    l.controller.abort();
    l.link?.close();
    if (l.ready && l.link?.presence && !editor.view.isDestroyed) setConnectionState(editor.view, "disconnected");
    onChange();
  }
  function live(l = lease) {
    requireGraph(
      l &&
        lease === l &&
        !closed &&
        host.enabled &&
        host.author === author &&
        host.build === build &&
        l.target &&
        l.link &&
        !l.link.signal.aborted &&
        host.current(l.target) === true,
      "stale session",
    );
    return l.link;
  }
  const graph = await openGraphEditor(editor, saved, initial, {
    get enabled() {
      return (
        !closed &&
        host.enabled &&
        (!proof ||
          (proof.lease === lease &&
            !proof.lease.controller.signal.aborted &&
            host.current(proof.lease.target!) === true))
      );
    },
    get author() {
      return host.author;
    },
    get build() {
      return host.build;
    },
    digest: (bytes) => host.digest(bytes),
    descriptor: (file) => host.descriptor(file),
    create: (input) => host.create(input),
    verifySnapshot(value, bytes) {
      const l = lease;
      const verified = host.verifySnapshot(value, bytes);
      return l ? during(l, verified) : verified;
    },
    async checkpoint(input) {
      const l = lease!;
      live(l);
      const result = await during(l, host.checkpoint(input));
      live(l);
      return result;
    },
    async prepare(input) {
      const l = lease!;
      live(l);
      const frame = input.frame.slice();
      const header = new Uint8Array(await during(l, host.sign(input, l.controller.signal)));
      live(l);
      size(header);
      const operation = host.digest(header).split(".")[1];
      return {
        operation,
        author,
        async submit() {
          // Re-use the exact signature after a disconnect. Only a verified
          // echo or competing remote batch can clear the editor's prefix.
          const active = lease!;
          const link = live(active);
          if (active.sent !== operation) {
            await during(active, link.send({ header: header.slice(), frame: frame.slice() }));
            live(active);
            active.sent = operation;
          }
          return null;
        },
      };
    },
    async verify(batch, frame) {
      const l = lease!;
      live(l);
      requireGraph(
        proof && proof.lease === l && proof.packet.batch.operation === batch.operation,
        "missing signed evidence",
      );
      const ok = await during(
        l,
        host.verifySigned(
          {
            batch,
            signed: { header: proof.packet.signed.header.slice(), frame },
          },
          l.controller.signal,
        ),
      );
      live(l);
      return ok === true;
    },
  });

  async function accept(l: Lease, packet: GraphUpdate) {
    live(l);
    const { batch, signed } = packet;
    size(signed.header);
    size(signed.frame);
    requireGraph(host.digest(signed.header) === "content/raw-blake3-256." + batch.operation, "operation");
    proof = { lease: l, packet };
    try {
      await graph.observe(batch, signed.frame);
      l.sent = undefined;
      onChange();
    } finally {
      proof = undefined;
    }
  }
  async function flush(l: Lease) {
    live(l);
    requireGraph(l.ready, "catch-up pending");
    if (!l.sent) await graph.flush();
  }
  async function pump(l: Lease, next: number) {
    try {
      for (;;) {
        const update = await during(l, live(l).next(next));
        if (!update) break;
        await serialize(async () => {
          await accept(l, update);
          await flush(l);
        });
        next++;
      }
    } catch {
      // A failed proof, gap, withdrawal or lost host stops the stream.
      // Rejoin derives the cursor from the last verified commit only.
    } finally {
      detach(l);
    }
  }
  async function connect() {
    requireGraph(!lease && !closed, "session already open");
    const l: Lease = { controller: new AbortController(), ready: false };
    lease = l;
    try {
      onChange();
      await serialize(async () => {
        requireGraph(lease === l, "disconnected");
        const resume = { snapshot, through: graph.read().through };
        const joining = transport.join(structuredClone(initial), structuredClone(resume), l.controller.signal);
        const link = await during(
          l,
          joining.then((channel) => {
            if (lease !== l) {
              channel.close();
              throw Error("Graph document disconnected");
            }
            return channel;
          }),
        );
        if (lease !== l) {
          link.close();
          throw Error("Graph document disconnected");
        }
        const target = Object.freeze(structuredClone(link.target));
        const start = structuredClone(link.start);
        l.link = link;
        l.target = target;
        link.signal.addEventListener("abort", () => detach(l), { once: true });
        const first = sequence(resume.through);
        requireGraph(
          !link.signal.aborted &&
            index(first) &&
            target.doc === graph.doc &&
            target.host === initial.host &&
            target.session === initial.session &&
            /^[0-9a-f]{64}$/.test(target.head) &&
            same(start.snapshot, resume.snapshot) &&
            same(start.through, resume.through) &&
            start.start === first &&
            index(start.end) &&
            start.end >= first &&
            (first !== start.end || target.head === (resume.through?.operation ?? initial.initialHead)) &&
            (await during(l, host.verifyJoin(target, structuredClone(start), l.controller.signal))) === true,
          "stale directory",
        );
        let next = first,
          pages = 0;
        for (;;) {
          const page = await during(l, live(l).page());
          live(l);
          if (page === null) break;
          requireGraph(
            ++pages <= 1024 &&
              page.start === next &&
              index(page.end) &&
              Array.isArray(page.batches) &&
              page.batches.length > 0 &&
              page.batches.length <= 32 &&
              page.end === next + page.batches.length,
            "catch-up range",
          );
          let remaining = 4 * MiB;
          for (const { signed } of page.batches) {
            remaining -= size(signed.header) + size(signed.frame);
            requireGraph(remaining >= 0, "catch-up size");
          }
          for (const update of structuredClone(page.batches)) {
            requireGraph(next + 1 !== start.end || update.batch.operation === target.head, "stale head");
            await accept(l, update);
            next++;
          }
        }
        requireGraph(next >= start.end, "missing catch-up batches");
        l.ready = true;
        attachCursors(l);
        onChange();
        await flush(l);
        void pump(l, next);
      });
    } catch (error) {
      detach(l);
      throw error;
    }
  }
  function sendCursor(head: number, anchor: number) {
    const l = lease;
    if (!l?.ready || !l.link?.presence) return;
    try {
      live(l).presence?.send(editor.clientID, head, anchor);
    } catch {
      detach(l);
    }
  }
  function attachCursors(l: Lease) {
    const { view } = editor;
    const channel = live(l).presence;
    if (!channel || !cursorPluginKey.getState(view.state)) return;
    channel.listen((cursor) => {
      if (l !== lease || !l.ready || view.isDestroyed) return;
      try {
        live(l);
      } catch {
        detach(l);
        return;
      }
      const cursors = cursorPluginKey.getState(view.state)?.cursors;
      if (!cursors) return;
      if (cursor.tag === 6) {
        if (cursors.has(cursor.id)) removeCursor(view, cursor.id);
        return;
      }
      if (!cursors.has(cursor.id) && cursors.size >= 256) return;
      updateCursor(view, cursor.id, cursor.head, cursor.anchor, cursor.name, cursor.idle);
    });
    setConnectionState(view, "connected");
    sendCursor(view.state.selection.head, view.state.selection.anchor);
  }
  function send() {
    const l = lease;
    if (!l?.ready) return;
    void serialize(() => flush(l)).catch(() => detach(l));
  }
  // The application's editor emits this event on the container after each
  // local transaction. A resumed stream also drains any edits made offline.
  requireGraph(container.contains(editor.view.dom), "wrong editor container");
  container.addEventListener("editor:change", send);
  return {
    connect,
    sendCursor,
    disconnect: () => detach(lease),
    close() {
      closed = true;
      container.removeEventListener("editor:change", send);
      detach(lease);
    },
    get status() {
      return closed ? "closed" : lease?.ready ? "live" : lease ? "joining" : "offline";
    },
    read: () => graph.read(),
    flush() {
      const current = lease;
      requireGraph(current?.ready, "offline");
      return serialize(() => flush(current));
    },
    checkpoint: () =>
      serialize(async () => {
        const l = lease;
        live(l);
        const saved = await graph.checkpoint();
        live(l);
        snapshot = structuredClone(saved.snapshot);
        return saved;
      }),
  };
}
