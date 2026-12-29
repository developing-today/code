// Private host adapter for the existing signed observation format. The
// authenticated channel supplies the reader. A request cannot select an
// actor, tip, authorization policy, upstream URL or storage binding.
import { digest } from "../graph/pack.mjs";
import { graphId } from "../graph/read-pull.mjs";
import { readBoundedJson } from "./bounded-body.mjs";
import { reviewObservations } from "./graph-provenance.mjs";

export const receiptPath = "/private/replica/receipts";
const schema = "id.replica.receipts/v1";
const headers = { "content-type": "application/json", "cache-control": "no-store" };
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const limit = 256 << 10;

function check(ok) {
  if (!ok) throw Error("replica-receipts-unavailable");
}
function subjectOf({ scope, object, hash }) {
  check([scope, object, hash].every(graphId));
  return Object.freeze({ scope, object, hash });
}
function checkResult(report, actor) {
  check(["verified", "missing"].includes(report.status) &&
    report.observations[0]?.operation === "serve" && report.observations[0].actor === actor);
}

// Only export a completed, independently recorded serve. Never sign in
// response to an evidence request. The host selects the matching delivery
// for this authenticated reader and decides which exact records may leave.
export function replicaReceiptService({ session, tip, store, policy, actor, allow }) {
  return async request => {
    const refused = () => new Response(null, { status: 403, headers });
    try {
      const url = new URL(request.url);
      check(url.protocol === "https:" && url.pathname === receiptPath && !url.search &&
        request.method === "POST" && request.headers.get("content-type") === "application/json" &&
        !request.headers.has("origin") && !request.headers.has("cookie"));
      const reader = await session(request);
      check(reader && reader.current() === true);
      const fields = await readBoundedJson(request, 512);
      check(Array.isArray(fields) && fields.length === 4 && fields[0] === schema);
      const [, scope, object, hash] = fields;
      const subject = subjectOf({ scope, object, hash });
      const permitted = id => reader.current() === true && !request.signal.aborted &&
        allow(reader, subject, id) === true && policy.visible(subject, id) === true;
      check(store.scope === scope && permitted(null));
      const head = await tip(reader, subject);
      check(graphId(head) && permitted(head));
      const trail = new Map();
      const result = await reviewObservations(subject, [head], {
        scope, async load(id) {
          check(permitted(id) && trail.size < 32);
          const bytes = await store.load(id);
          check(permitted(id));
          if (bytes !== null) {
            check(bytes instanceof Uint8Array && bytes.length <= 4096);
            const copy = new Uint8Array(bytes);
            trail.set(id, copy);
            return copy;
          }
          return null;
        },
      }, policy);
      checkResult(result, actor);
      const ids = result.observations.map(row => row.id);
      check(permitted(null) && ids.every(permitted));
      const rows = [...trail.values()].reverse().map(bytes => decoder.decode(bytes));
      const body = JSON.stringify([schema, rows]);
      check(encoder.encode(body).length <= limit);
      return new Response(body, { headers });
    } catch { return refused(); }
  };
}

// The trusted host fixes the endpoint and supplies an authenticated
// transport. Validate the entire response before retaining any packet.
// The receiver trusts only its own grant projection and actor selection.
export function replicaReceipts({ origin, dispatch, actor, policy, current, signal }) {
  const endpoint = new URL(origin);
  check(endpoint.protocol === "https:" && endpoint.origin === origin);
  return async input => {
    try {
      const subject = subjectOf(input);
      const { scope, object, hash } = subject;
      const deadline = AbortSignal.timeout(15_000);
      const stop = signal ? AbortSignal.any([signal, deadline]) : deadline;
      const active = () => check(!stop.aborted && current(subject) === true);
      active();
      const reply = await dispatch(new Request(origin + receiptPath, {
        // Some service-binding runtimes cannot construct a request
        // with redirect mode "error". Manual mode plus the checks below
        // refuses every redirect without following it.
        method: "POST", headers, redirect: "manual", credentials: "omit",
        referrerPolicy: "no-referrer", cache: "no-store", signal: stop,
        body: JSON.stringify([schema, scope, object, hash]),
      }));
      active();
      check(reply.status === 200 && !reply.redirected &&
        reply.headers.get("content-type") === "application/json" &&
        (!reply.url || reply.url === origin + receiptPath));
      const value = await readBoundedJson(reply, limit);
      active();
      check(Array.isArray(value) && value.length === 2 && value[0] === schema);
      const rows = value[1];
      check(Array.isArray(rows) && rows.length && rows.length <= 32);
      const packets = new Map();
      for (const text of rows) {
        check(typeof text === "string" && text.length <= 4096);
        const bytes = encoder.encode(text);
        check(bytes.length <= 4096);
        const id = digest(bytes);
        check(!packets.has(id));
        packets.set(id, bytes);
      }
      const head = [...packets.keys()].at(-1);
      const load = id => packets.get(id) ?? null;
      const report = await reviewObservations(subject, [head], { scope, load }, policy);
      active();
      checkResult(report, actor);
      const ordered = new Map();
      function visit(id) {
        if (ordered.has(id) || !packets.has(id)) return;
        const row = report.observations.find(record => record.id === id);
        row.previous.forEach(visit);
        ordered.set(id, { id, bytes: packets.get(id) });
      }
      visit(head);
      check(ordered.size === packets.size);
      return [...ordered.values()];
    } catch { throw Error("replica-receipts-unavailable"); }
  };
}
