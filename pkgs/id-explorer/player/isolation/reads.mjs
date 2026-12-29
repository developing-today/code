// Worker side of the private graph channel. Effects settle serially, so
// only one policy check or fragment pull can be outstanding on this port.
import { descriptor, digest } from "../../graph/pack.mjs";
import { graphId, natural } from "../../graph/read-pull.mjs";
import { MAX_ANSWER } from "../graph-read.mjs";
import { pageArgs } from "../graph-pages.mjs";
import { createGraphStreamHost } from "../graph-stream.mjs";
import { check, Refusal } from "./instrument.mjs";

export const rangeArgs = args => graphId(args?.ref) && natural(args.start) && natural(args.end) &&
  args.start <= args.end && Object.keys(args).length === 3;
export const sameRequest = (a, b) => a.id === b.id && a.args.ref === b.args.ref &&
  a.args.start === b.args.start && a.args.end === b.args.end &&
  a.args.query === b.args.query && a.args.limit === b.args.limit &&
  a.args.cursor?.context === b.args.cursor?.context && a.args.cursor?.position === b.args.cursor?.position;

// A slice's digest is not the admitted object's hash. Pin the ordered
// journal independently on the trusted host, then verify each body against
// its pinned digest in the stream reader before delivering it.
export const journalRef = events => digest(new TextEncoder().encode(JSON.stringify([
  "id.graph.worker-journal/v1", events.map(e => e.scalar
    ? [e.id, e.ref, e.scalar, e.error] : [e.id, e.ref, e.binding, e.offset]),
])));

export const workerPolicy = (admission, policy) => digest(new TextEncoder().encode(JSON.stringify([
  admission.publisher, admission.app, admission.buildSha256, policy,
]))).slice(-64);

export function workerReads({ graph, admission, budget, replay, spend, debit, refund, progress }) {
  // A truncated journal can lose every bound entry. The host's pin
  // still applies even if the supplied replay is empty or scalar-only.
  if (replay && (graph.replayRef != null || replay.some(e => e.binding || e.scalar)))
    check(journalRef(replay) === graph.replayRef, "replay");
  const { port } = graph;
  const handles = new Map();
  const policy = workerPolicy(admission, graph.policy);

  function ask(object, fragment, scalar, page) {
    return new Promise((resolve, reject) => {
      port.onmessage = ({ data }) => {
        port.onmessage = null;
        if (data.error) reject(new Refusal(data.error));
        else resolve(data);
      };
      port.postMessage({ object, fragment, scalar, page });
    });
  }
  async function pinned(object) {
    const { file } = await ask(object);
    check(file?.kind === "file" && file.label === "id.chunked/v1" && graphId(file.hash) &&
      natural(file.size) && descriptor(file) === object, "bad_content");
    return file;
  }

  const isPage = binding => binding.schema === "id.graph.page/v1";
  function consult(binding, op, value) {
    debit(256);
    return ask(binding.snapshot, undefined, undefined, { binding, op, value });
  }
  const stream = createGraphStreamHost({
    budget, policy, replay: replay?.filter(entry => entry.binding),
    authorize: async binding => isPage(binding) ? (await consult(binding, "authorize")).ok :
      (await pinned(binding.object)).hash === binding.content,
    async pageSource(binding) {
      check(!replay, "replay");
      spend("bandwidthBytes", MAX_ANSWER);
      progress();
      const { bytes } = await consult(binding, "read");
      check(bytes instanceof Uint8Array && bytes.length <= MAX_ANSWER, "bad_page");
      refund(MAX_ANSWER - bytes.length);
      debit(bytes.length);
      return { bytes };
    },
    verifyPage: async (binding, value) => (await consult(binding, "verify", value)).ok,
    async pull(fragment) {
      check(!replay, "replay");
      // The stream's own window and reservation limits remain in force.
      // Share the outer bandwidth and fuel budgets with scalar reads too.
      debit(256 + fragment.count);
      spend("bandwidthBytes", fragment.count);
      progress();
      const { frame } = await ask(fragment.object, fragment);
      refund(fragment.count - frame.bytes.length);
      return frame;
    },
  });

  return {
    async scalar(object, load = false) { return ask(object, undefined, load); },
    async next(request) {
      const { id, args: { ref: object, start, end } } = request;
      try {
        if (pageArgs(request.args)) {
          const { query, limit, cursor } = request.args;
          return await stream.page(id, { query, limit, cursor, snapshot: object });
        }
        if (!handles.has(id)) {
          const file = await pinned(object);
          check(file.size <= budget.maxObjectBytes && end <= file.size, "bad_range");
          handles.set(id, { request, read: stream.open({ object, file, start, end }) });
        }
        const handle = handles.get(id);
        check(sameRequest(request, handle.request), "capability");
        const event = await handle.read.next(id);
        if (event.value.done) handles.delete(id);
        return event;
      } catch (error) {
        if (error?.code === "interrupted") throw new Refusal("unavailable");
        if (error instanceof Refusal) throw error;
        if (["maxOpen", "inFlightBytes", "bandwidthBytes", "outputBytes", "effects", "replay", "cursor", "bad_page", "maxObjectBytes"].includes(error?.code))
          throw new Refusal(error.code);
        throw new Refusal("bad_content");
      }
    },
    reconcile(requests) {
      for (const [id, { request, read }] of handles) {
        if (requests.some(r => sameRequest(r, request))) continue;
        read.close();
        handles.delete(id);
      }
    },
    finish() {
      this.reconcile([]);
      return stream.finish();
    },
    counters() {
      const { pulls, retries, verifiedChunks, dataBytes, metadataBytes } = stream.metering();
      return { pulls, retries, verifiedChunks, dataBytes, metadataBytes };
    },
  };
}
