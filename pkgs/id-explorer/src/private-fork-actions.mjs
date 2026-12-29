// Private host only. A view can dispatch specific catalog operations but
// cannot choose a signer, supply a control envelope or call an arbitrary RPC.
import { forkSelection } from "./fork-selection.mjs";
import { prepareForkPublication } from "./graph-forks.mjs";
import { snapshotControl } from "./namespace-control-signatures.mjs";
import { stableId } from "./namespace-registry.mjs";

const check = ok => { if (!ok) throw Error("revision-unavailable"); };
const graph = id => typeof id === "string" && stableId.test(id);
const exact = (value, ...keys) => check(value && Object.getPrototypeOf(value) === Object.prototype &&
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key)));

export async function dispatchForkAction({ authority, forks, trust, host, view, scope, current }, packet) {
  exact(packet, "view", "operation", "value");
  const { operation, value } = packet, { actor } = scope;
  const journal = () => view.journal ??= forkSelection(authority, forks, trust, actor, host.query(scope));
  function guard(...ids) {
    const verify = () => {
      current();
      check(ids.every(id => graph(id) && view.ids.has(id) && trust.canRead(id, actor) === true));
      check(trust.active(actor) === true && forks.currentBinding(scope) &&
        host.authorize(scope, operation, structuredClone(value)) === true);
    };
    verify();
    return verify;
  }

  switch (operation) {
    case "choices":
    case "currentChoices":
      guard(value);
      return journal()[operation](value);
    case "replayChoice":
      exact(value, "parent", "ledger");
      check(graph(value.ledger));
      guard(value.parent);
      return journal().replayChoice(value.parent, value.ledger);
    case "resolve": {
      exact(value, "parent", "options");
      const pin = Object.hasOwn(value.options, "pin");
      exact(value.options, pin ? "pin" : "query");
      guard(value.parent, ...(pin ? [value.options.pin] : []));
      return journal().resolve(value.parent, value.options);
    }
    case "remember": {
      exact(value, "parent", "target", "rule", "trace");
      const verify = guard(value.parent, value.target);
      return journal().remember(value, verify);
    }
    case "preview": {
      exact(value, "base", "left", "right", "resolutions");
      check(Array.isArray(value.resolutions));
      guard(value.base, value.left, value.right);
      const plan = await forks.preview(value, actor);
      if (plan.output) plan.output.bytes = [...plan.output.bytes];
      return plan;
    }
    case "prepareDocument": {
      exact(value, "target", "expected");
      check(graph(value.expected) && typeof host.persistDecision === "function");
      const verify = guard(value.target);
      const record = await forks.documentDecision(value.target, value.expected, actor);
      const { namespace, era } = record.signed.event;
      check(namespace === scope.namespace && era === scope.era);
      verify();
      check(await host.persistDecision(scope, record, verify) === record.id);
      return record.id;
    }
    case "commit": {
      const bytes = value.output.bytes;
      check(Array.isArray(bytes) && bytes.length <= 1 << 20 &&
        bytes.every(n => Number.isInteger(n) && n >= 0 && n <= 255));
      value.output.bytes = Uint8Array.from(bytes);
      const { ids, event, output } = prepareForkPublication(scope, value);
      const verify = guard(...ids);
      await forks.reviewPublication(event, output);
      verify();
      const signed = snapshotControl(await host.sign(scope, event));
      check(JSON.stringify(signed.event) === JSON.stringify(event));
      verify();
      return forks.commit(signed, output, verify);
    }
    default:
      throw Error("revision-unavailable");
  }
}
