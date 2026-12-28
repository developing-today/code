// Session adapter for an admitted guest. Consult only local authorization
// during replay and pin its private event journal independently of the guest.
import { graphId, requireRead } from "../graph/read-pull.mjs";
import { journalRef, workerPolicy } from "./isolation/reads.mjs";
import { createGraphStreamHost } from "./graph-stream.mjs";
import { pageArgs, pageReaders, retainedPageBinding } from "./graph-pages.mjs";
import { MAX_ANSWER } from "./graph-read.mjs";

// A retained reference without its journal is incomplete. Do not open a
// fresh page source or borrow a caller-owned buffer across authorization.
function retainedPages(replay, replayRef, budget) {
  if (replay === undefined && replayRef === undefined) return undefined;
  requireRead(Array.isArray(replay) && graphId(replayRef), "replay");
  requireRead(replay.length <= budget.effects, "effects");
  let total = 0;
  const events = [];
  for (const entry of replay) {
    const { id, ref, bytes, offset } = entry ?? {};
    const binding = retainedPageBinding(entry?.binding);
    requireRead(binding && offset === 0 && typeof id === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(id) &&
      graphId(ref) && bytes instanceof Uint8Array && bytes.length <= MAX_ANSWER, "replay");
    total += bytes.length;
    requireRead(total <= budget.outputBytes, "outputBytes");
    events.push({ id, ref, bytes: new Uint8Array(bytes), binding, offset });
  }
  requireRead(journalRef(events) === replayRef, "replay");
  return events;
}

function pageHost({ admission, policy, budget, active, visible, resolve, maxPageSize,
  replay, replayRef }) {
  requireRead(typeof active === "function" && typeof visible === "function" &&
    typeof policy === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(policy), "forbidden");
  const retained = retainedPages(replay, replayRef, budget);
  const allowed = new Set(admission.allowed);
  const expires = admission.expires;
  const granted = ref => Date.now() < expires && allowed.has(ref) && active(ref) === true;
  const maxOpen = budget.maxOpen;
  const readers = pageReaders({ resolve, maxPageSize, maxObjectBytes: budget.maxObjectBytes,
    visible: (binding, id, signal) => granted(binding.snapshot) && visible(binding, id, signal) });
  const host = createGraphStreamHost({ ...readers, budget,
    policy: workerPolicy(admission, policy), replay: retained });
  return { host, granted, maxOpen };
}

// A completed RunSession already has its guest-visible answers. Recover
// them independently from the host journal, in delivery order, including
// the exact continuation context. There is no live mode on this path.
export async function replayPageAnswers(options, requests) {
  const { replay, replayRef } = options;
  requireRead(Array.isArray(replay) && replay.length === requests.length && graphId(replayRef), "replay");
  const { host, granted } = pageHost({ ...options, replay, replayRef });
  const answers = [];
  for (const { id, args } of requests) {
    requireRead(pageArgs(args) && granted(args.ref), "forbidden");
    const { ref: snapshot, query, limit, cursor } = args;
    const answer = await host.page(id, { snapshot, query, limit, cursor });
    requireRead(granted(snapshot), "forbidden");
    answers.push(answer.value);
  }
  host.finish();
  return answers;
}

export function createPageSession(options) {
  const { host, granted, maxOpen } = pageHost(options);
  let busy = false, failed = false;
  async function issue(run, signal) {
    requireRead(!busy && !failed, "bad_state");
    busy = true;
    try {
      const calls = run.issueEffects(r => r.cap === "graph.get" && Object.keys(r).length === 3 &&
        pageArgs(r.args) && granted(r.args.ref));
      requireRead(calls.length <= maxOpen, "maxOpen");
      for (const call of calls) {
        const { id, args: { ref: snapshot, query, limit, cursor } } = call.request;
        requireRead(call.waiting() && granted(snapshot), "forbidden");
        const answer = await host.page(id, { snapshot, query, limit, cursor }, signal);
        signal?.throwIfAborted();
        requireRead(call.waiting() && granted(snapshot), "forbidden");
        // RunSession also checks that the exact request is still pending.
        call.resolve(answer.value);
        requireRead(granted(snapshot), "forbidden");
      }
      return calls.length;
    } catch (error) {
      failed = true;
      throw error;
    } finally { busy = false; }
  }
  function finish() {
    requireRead(!busy && !failed, "incomplete");
    const events = host.finish();
    return { events, journalRef: journalRef(events), metering: host.metering() };
  }
  return { issue, finish };
}
