// Session adapter for an admitted guest. Consult only local authorization
// during replay and pin its private event journal independently of the guest.
import { requireRead } from "../graph/read-pull.mjs";
import { journalRef, workerPolicy } from "./isolation/reads.mjs";
import { createGraphStreamHost } from "./graph-stream.mjs";
import { pageArgs, pageReaders } from "./graph-pages.mjs";

export function createPageSession({ admission, policy, budget, active, visible, resolve, maxPageSize,
  replay, replayRef }) {
  requireRead(typeof active === "function" && typeof visible === "function" &&
    typeof policy === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(policy), "forbidden");
  requireRead(!replay || journalRef(replay) === replayRef, "replay");
  const allowed = new Set(admission.allowed);
  const expires = admission.expires;
  const granted = ref => Date.now() < expires && allowed.has(ref) && active(ref) === true;
  const maxOpen = budget.maxOpen;
  const readers = pageReaders({ resolve, maxPageSize, maxObjectBytes: budget.maxObjectBytes,
    visible: (binding, id, signal) => granted(binding.snapshot) && visible(binding, id, signal) });
  const host = createGraphStreamHost({ ...readers, budget,
    policy: workerPolicy(admission, policy), replay });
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
