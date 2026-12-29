// Private channel only. The host selects a single public file, its actual
// predecessors, sender key, read service and authenticated session. A
// receipt attests emission to that transport, never receipt or retention.
import { pack } from "../graph/pack.mjs";
import { loadPack } from "../graph/remote.mjs";
import { graphId } from "../graph/read-pull.mjs";
import { readBoundedJson } from "./bounded-body.mjs";
import { checkedGraphFile, observeGraphFile } from "./graph-provenance.mjs";
import { replicaReceiptService } from "./replica-receipts.mjs";

export const replicaPackPath = "/private/replica/pack";
const schema = "id.replica.pack/v1";
const headers = { "cache-control": "no-store", "content-type": "application/octet-stream" };
function check(ok) {
  if (!ok) throw Error("replica-pack-unavailable");
}

export function replicaSender({ session, select, permit, allow, read, store, signer, policy }) {
  const scope = store.scope;
  check(graphId(scope) && signer.scope === scope);
  // One current delivery per authenticated channel. Never key by an
  // address, a caller-supplied identity or just the requested file.
  const deliveries = new WeakMap();
  const receipts = replicaReceiptService({ store, policy, actor: signer.actor,
    async session(request) {
      const reader = await session(request);
      const transfer = deliveries.get(reader);
      if (!transfer?.tip) return null;
      return { reader, transfer, current: () => reader.current() === true && deliveries.get(reader) === transfer };
    },
    tip: channel => channel.transfer.tip,
    allow({ reader, transfer }, subject, id) {
      return subject.scope === scope && subject.object === transfer.subject.object &&
        subject.hash === transfer.subject.hash && allow(reader, subject, id) === true;
    },
  });

  async function serve(request) {
    try {
      const url = new URL(request.url);
      check(url.protocol === "https:" && url.pathname === replicaPackPath && !url.search &&
        request.method === "POST" && request.headers.get("content-type") === "application/json" &&
        !request.headers.has("origin") && !request.headers.has("cookie"));
      const reader = await session(request);
      check(reader?.current() === true && !request.signal.aborted);
      const transfer = {};
      deliveries.set(reader, transfer);
      const active = () => check(deliveries.get(reader) === transfer &&
        reader.current() === true && !request.signal.aborted);
      const fields = await readBoundedJson(request, 256);
      active();
      check(Array.isArray(fields) && fields.length === 2 && fields[0] === schema && graphId(fields[1]));
      const root = fields[1];
      const { object, hash, previous } = structuredClone(await select(reader, root));
      active();
      check(graphId(object) && graphId(hash) && Array.isArray(previous) && previous.length <= 8 &&
        previous.every(graphId) && new Set(previous).size === previous.length);
      const subject = transfer.subject = Object.freeze({ scope, object, hash });
      const current = () => {
        active();
        check(permit(reader, subject, root) === true);
      };
      current();
      const state = await loadPack(root, true, async (path, options) => {
        const response = await read(path, options);
        current();
        check(response.status === 200 && !response.redirected);
        return response;
      });
      current();
      const file = state.objects.get(object);
      check(state.objects.size === 1 && state.blobs.size === 1 && file?.hash === hash && file.sources.length === 0);
      const item = checkedGraphFile(object, { file, bytes: state.blobs.get(hash) }, policy.maxBytes);
      const wire = pack(state, true);
      // Only a second pull after the complete pack left our stream can
      // produce evidence. Keep the item independent of the outgoing bytes.
      let sent = false;
      const stream = new ReadableStream({
        async pull(controller) {
          current();
          if (!sent) {
            sent = true;
            controller.enqueue(wire);
            return;
          }
          const record = await observeGraphFile(item, "serve", previous, signer, policy);
          current();
          const id = await store.retain(record, subject, policy);
          current();
          check(id === record.id);
          controller.close();
          transfer.tip = id;
        },
        cancel() {
          if (deliveries.get(reader) === transfer) deliveries.delete(reader);
        },
      }, { highWaterMark: 0 });
      return new Response(stream, { headers });
    } catch { return new Response(null, { status: 403, headers }); }
  }
  return Object.freeze({ serve, receipts });
}

// Drop-in source.read for copyPublicFile. Dispatch is a trusted private
// binding to a single origin. Never send credentials to a client URL.
export function replicaPackReader({ origin, dispatch, signal }) {
  check(new URL(origin).protocol === "https:" && new URL(origin).origin === origin);
  return async path => {
    const root = new URL(path, origin).searchParams.get("pack");
    check(graphId(root) && path === "/try/graph/api?" + new URLSearchParams({ pack: root, full: "1" }));
    const timeout = AbortSignal.timeout(15000);
    const stop = signal ? AbortSignal.any([signal, timeout]) : timeout;
    const endpoint = origin + replicaPackPath;
    const response = await dispatch(new Request(endpoint, {
      method: "POST", headers: { "content-type": "application/json", "cache-control": "no-store" },
      redirect: "manual", credentials: "omit", referrerPolicy: "no-referrer", signal: stop,
      body: JSON.stringify([schema, root]),
    }));
    check(!stop.aborted && response.status === 200 && !response.redirected &&
      (!response.url || response.url === endpoint) && response.headers.get("content-type") === headers["content-type"]);
    return response;
  };
}
