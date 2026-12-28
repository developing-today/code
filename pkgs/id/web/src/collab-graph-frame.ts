// #32506. MessagePack for an authenticated tag-1 frame is JSON-shaped.
// Decode the actual byte stream. Repacking loses map header lengths and
// an ordinary object decoder has already discarded duplicate keys.
import { Packr } from "msgpackr";
import { Node } from "prosemirror-model";
import { Step } from "prosemirror-transform";
import { MAX_STEPS_MESSAGE_BYTES, MAX_STEPS_PER_MESSAGE, planStepBatch, stepWireSize } from "./collab-step-budget";
import { type ContentMode, type EditorInstance, getSchema, getSendableSteps } from "./editor";

export type GraphMode = Exclude<ContentMode, "media" | "binary">;
export const index = (value: unknown): value is number => Number.isSafeInteger(value) && Number(value) >= 0;
export function requireGraph(ok: unknown, reason: string): asserts ok {
  if (!ok) throw Error("Graph document " + reason);
}

const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const frameLimit = 1024 * 1024;
const wire = new Packr({ useRecords: false, structuredClone: false });

function reader(frame: Uint8Array) {
  requireGraph(frame instanceof Uint8Array && frame.length > 0 && frame.length <= frameLimit, "frame length");
  const bytes = new DataView(frame.buffer, frame.byteOffset, frame.byteLength);
  let pos = 0;
  function take(size: number) {
    const start = pos;
    pos += size;
    requireGraph(pos <= frame.length, "truncated frame");
    return start;
  }
  const u8 = () => bytes.getUint8(take(1));
  const u16 = () => bytes.getUint16(take(2));
  const u32 = () => bytes.getUint32(take(4));
  function text(n: number) {
    const start = take(n);
    return decoder.decode(frame.subarray(start, pos));
  }
  function arraySize(tag: number) {
    if (tag >= 0x90 && tag <= 0x9f) return tag - 0x90;
    if (tag === 0xdc) return u16();
    if (tag === 0xdd) return u32();
    throw Error("Graph document array required");
  }
  function value(depth: number): unknown {
    // At most 128 PM node levels, each with its content array and metadata.
    requireGraph(depth <= 2 * 128 + 8, "step nesting");
    const tag = u8();
    if (tag < 128) return tag;
    if (tag >= 0xe0) return tag - 256;
    if (tag >= 0xa0 && tag <= 0xbf) return text(tag - 0xa0);
    if (tag === 0xc0) return null;
    if (tag === 0xc2 || tag === 0xc3) return tag === 0xc3;
    if (tag === 0xcc) return u8();
    if (tag === 0xcd) return u16();
    if (tag === 0xce) return u32();
    if (tag === 0xd0) return bytes.getInt8(take(1));
    if (tag === 0xd1) return bytes.getInt16(take(2));
    if (tag === 0xd2) return bytes.getInt32(take(4));
    if (tag === 0xcf || tag === 0xd3) {
      const n = Number(tag === 0xcf ? bytes.getBigUint64(take(8)) : bytes.getBigInt64(take(8)));
      requireGraph(Number.isSafeInteger(n), "integer overflow");
      return n;
    }
    if (tag === 0xd9) return text(u8());
    if (tag === 0xda) return text(u16());
    if (tag === 0xdb) return text(u32());
    if ((tag >= 0x80 && tag <= 0x8f) || tag === 0xde || tag === 0xdf) {
      const n = tag === 0xde ? u16() : tag === 0xdf ? u32() : tag - 0x80;
      const map: Record<string, unknown> = Object.create(null);
      for (let i = 0; i < n; i++) {
        const key = value(depth + 1);
        requireGraph(
          typeof key === "string" &&
            !Object.hasOwn(map, key) &&
            !["__proto__", "constructor", "prototype"].includes(key),
          "invalid map key",
        );
        map[key] = value(depth + 1);
      }
      return map;
    }
    const n = arraySize(tag);
    const array = [];
    for (let i = 0; i < n; i++) array.push(value(depth + 1));
    return array;
  }
  return {
    array: () => arraySize(u8()),
    read: () => value(0),
    get pos() {
      return pos;
    },
  };
}

export type GraphCursor =
  | { tag: 4; id: number; head: number; anchor: number; name?: string; idle?: number }
  | { tag: 6; id: number };

// The same strict MessagePack subset as the recorded step decoder. A
// presence frame cannot claim evidence, advance a watermark or be signed.
function hasControlChar(s: string): boolean {
  for (let i = 0; i < s.length; i++) {
    const code = s.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) return true;
  }
  return false;
}

export function graphCursor(frame: Uint8Array): GraphCursor | undefined {
  const r = reader(frame);
  const n = r.array(),
    tag = r.read();
  if (tag !== 4 && tag !== 6) return;
  requireGraph(frame.length <= 512 && (tag === 6 ? n === 2 : n >= 4 && n <= 6), "cursor shape");
  const id = r.read();
  requireGraph(index(id) && id > 0, "cursor peer");
  if (tag === 6) {
    requireGraph(r.pos === frame.length, "cursor trailing bytes");
    return { tag, id };
  }
  const head = r.read(),
    anchor = r.read();
  const name = n > 4 ? r.read() : null,
    idle = n > 5 ? r.read() : null;
  requireGraph(
    r.pos === frame.length &&
      index(head) &&
      index(anchor) &&
      head <= 0x7fffffff &&
      anchor <= 0x7fffffff &&
      (name === null || (typeof name === "string" && name.length <= 128 && !hasControlChar(name))) &&
      (idle === null || (index(idle) && idle <= 0xffffffff)),
    "cursor fields",
  );
  return { tag, id, head, anchor, name: name ?? undefined, idle: idle ?? undefined };
}

export function cursorBytes(client: number, head: number, anchor: number) {
  requireGraph(
    index(client) && index(head) && index(anchor) && head <= 0x7fffffff && anchor <= 0x7fffffff,
    "selection",
  );
  return new Uint8Array(wire.pack([4, client, head, anchor]));
}

function decode(frame: Uint8Array) {
  const r = reader(frame);
  requireGraph(r.array() === 4 && r.read() === 1, "expected steps");
  const base = r.read(),
    count = r.array();
  requireGraph(index(base) && count > 0 && count <= MAX_STEPS_PER_MESSAGE && index(base + count), "version or count");
  const start = r.pos;
  const entries = [];
  for (let i = 0; i < count; i++) entries.push(r.read());
  const stepBytes = r.pos - start,
    clientID = r.read();
  requireGraph(
    index(clientID) && stepBytes <= MAX_STEPS_MESSAGE_BYTES && r.pos === frame.length,
    "step bytes or client",
  );
  return { base, clientID, stepBytes, entries };
}

export function graphNode(mode: GraphMode, pm: unknown) {
  requireGraph(["raw", "rich", "plain", "markdown"].includes(mode), "mode");
  const schema = getSchema(mode);
  const doc = Node.fromJSON(schema, pm);
  requireGraph(doc.type === schema.topNodeType, "invalid root");
  doc.check();
  return doc;
}

// The host applies the Rust validator under the admission lock. This editor
// fold is the second check, using the pinned PM implementation on full JSON.
export function applyGraphFrame(mode: GraphMode, pm: unknown, version: number, frame: Uint8Array) {
  const { base, clientID, stepBytes, entries } = decode(frame);
  requireGraph(base === version, "base version");
  let draft = graphNode(mode, pm);
  const steps = entries.map((entry, i) => {
    try {
      const step = Step.fromJSON(getSchema(mode), entry as Parameters<typeof Step.fromJSON>[1]);
      const result = step.apply(draft);
      requireGraph(result.doc && !result.failed, "step");
      draft = result.doc;
      return step;
    } catch {
      throw Error("Graph document invalid step " + i);
    }
  });
  draft.check();
  return { pm: draft.toJSON(), version: version + steps.length, steps, stepBytes, clientID };
}

export function graphFrame(editor: EditorInstance, count?: number) {
  const pending = getSendableSteps(editor.view);
  if (!pending) return null;
  const batch = planStepBatch(pending.steps.slice(0, count), stepWireSize);
  requireGraph(batch.kind === "batch" && batch.steps.length > 0, "step exceeds wire budget");
  // Shared references in PM values must not become MessagePack extensions.
  return new Uint8Array(wire.pack([1, pending.version, batch.steps, pending.clientID]));
}
