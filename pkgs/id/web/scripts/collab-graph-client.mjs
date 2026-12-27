// Browser half of the private Fleet fixture. Each browser generates its own
// Ed25519 identity. The loopback replica supplies signed metadata separately
// from WS, standing in for the native p2panda callbacks tested in #32506.
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";
import { openGraphLive } from "../src/collab-graph-live";
import { graphSocket } from "../src/collab-graph-socket";
import { applyGraphFrame } from "../src/collab-graph-frame";
import { getSendableSteps, initEditor } from "../src/editor";

const utf8 = value => new TextEncoder().encode(JSON.stringify(value));
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
const unhex = value => Uint8Array.from(value.match(/../g), v => parseInt(v, 16));
const key = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const author = hex(await crypto.subtle.exportKey("raw", key.publicKey));
async function verify(who, signature, body) {
  const key = await crypto.subtle.importKey("raw", unhex(who), "Ed25519", false, ["verify"]);
  return crypto.subtle.verify("Ed25519", key, signature, utf8(body));
}
const packet = ({ batch, signed }) => ({ batch, signed: {
  frame: new Uint8Array(signed.frame), header: new Uint8Array(signed.header),
} });

window.actor = author;
window.mountGraph = async ({ saved, opening, pm, proof, authors, path, authority, nativeAuthor }) => {
  // Each native editor signs with a separate fixture identity. The browser
  // cannot select another editor's key.
  const identity = nativeAuthor ?? author;
  const element = document.querySelector("main");
  const editor = initEditor(element, pm, 0, "rich");
  let approval, live, own = null;
  const host = {
    enabled: true, author: identity, build: saved.descriptor.editor.build, digest, descriptor,
    async verifySnapshot(value) {
      return verify(opening.host, unhex(proof), value);
    },
    async verifyJoin(target, start) {
      return verify(opening.host, unhex(approval), { author: identity, target, start });
    },
    current: target => target.host === opening.host && target.session === opening.session,
    async sign({ frame, pm, ...at }) {
      const folded = applyGraphFrame("rich", live.read().pm, at.baseVersion, frame);
      if (JSON.stringify(folded.pm) !== JSON.stringify(pm)) throw Error("wrong proposal");
      if (nativeAuthor) {
        const { header } = await window.replica("sign", [...frame]);
        return new Uint8Array(header);
      }
      const record = { schema: "id.collab.steps/v1", ...at, classification: saved.descriptor.classification,
        author, authorSequence: own ? own.authorSequence + 1 : 0, backlink: own?.operation ?? null, authority,
        steps: folded.steps.length, stepBytes: folded.stepBytes, frameBytes: frame.length,
        bodyHash: digest(frame).slice(-64), encoding: "msgpack" };
      const encoded = utf8(record);
      const signature = await crypto.subtle.sign("Ed25519", key.privateKey, encoded);
      return new Uint8Array([...new Uint8Array(signature), ...encoded]);
    },
    async verifySigned({ batch, signed }) {
      if (nativeAuthor) {
        const { valid } = await window.replica("verify", {
          batch, frame: [...signed.frame], header: [...signed.header],
        });
        return valid;
      }
      const { operation, ...record } = batch;
      const ok = authors.includes(record.author) && record.authority === authority &&
        digest(signed.header).slice(-64) === operation && digest(signed.frame).slice(-64) === record.bodyHash &&
        await verify(record.author, signed.header.slice(0, 64), record) &&
        new TextDecoder().decode(signed.header.slice(64)) === JSON.stringify(record);
      if (ok && batch.author === author) own = batch;
      return ok;
    },
    async create() { throw Error("existing document"); },
    async checkpoint() { throw Error("not a checkpoint host"); },
  };
  live = await openGraphLive(editor, saved, opening, host, {
    async join(_opening, resume, signal) {
      const ws = new WebSocket("ws://" + location.host + path);
      signal.addEventListener("abort", () => ws.close(), { once: true });
      await new Promise((resolve, reject) => {
        ws.onopen = resolve;
        ws.onerror = ws.onclose = () => reject(Error("loopback connection failed"));
      });
      const socket = graphSocket(ws, {
        reserve: header => window.replica("reserve", [...header]),
        async evidence(sequence) {
          const { batch, header } = await window.replica("evidence", sequence);
          return { batch, header: new Uint8Array(header) };
        },
      });
      // The socket can close before openGraphLive receives its link. Fence
      // that pending callback as well as any authentication result that
      // resolves after a newer connection has taken over.
      const cancelled = AbortSignal.any([signal, socket.signal]);
      let abort;
      const lost = new Promise((_, reject) => {
        abort = () => reject(Error("disconnected during join"));
        cancelled.addEventListener("abort", abort, { once: true });
      });
      let reply;
      try {
        cancelled.throwIfAborted();
        reply = await Promise.race([window.replica("join", resume), lost]);
        cancelled.throwIfAborted();
      } catch (error) {
        socket.close();
        throw error;
      } finally {
        cancelled.removeEventListener("abort", abort);
      }
      const { start, target, signature } = reply;
      approval = signature;
      let offset = start.start;
      return { ...socket, start, target, async page() {
        if (offset === start.end) return null;
        const update = packet(await window.replica("range", offset));
        return { start: offset, end: ++offset, batches: [update] };
      } };
    },
  }, element);
  window.client = {
    read: () => ({ status: live.status, sequence: (live.read().through?.sequence ?? -1) + 1,
      body: editor.view.state.doc.textContent, pm: live.read().pm, pending: !!getSendableSteps(editor.view) }),
    edit(text) {
      const { view } = editor;
      view.dispatch(view.state.tr.insertText(text, view.state.doc.content.size - 1));
    },
    connect: live.connect, disconnect: live.disconnect,
  };
  await live.connect();
};
