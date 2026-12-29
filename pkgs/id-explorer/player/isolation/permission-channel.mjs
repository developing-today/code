// Internal launch host only. The Wasm guest cannot access this private port.
// The trusted worker waits at a host-effect boundary until each reply.
import { digest } from "../../graph/pack.mjs";
import { paymentOp, paymentKey } from "./currency-scope.mjs";
import { keyOf } from "./scopes.mjs";
import { createEscalation } from "./escalation.mjs";
import { check, Refusal } from "./instrument.mjs";

const denied = Object.freeze({ status: "deny" });

export function permissionChannel(input, host, starting, signal) {
  const { port1, port2 } = new MessageChannel();
  const grants = new Map();
  const session = crypto.randomUUID();
  let gate, active, planned, busy = false, closed = false;
  const receipts = new Map();
  const policy = { ...host, signal, session, allowStanding: !!host.kept,
    async retain(item, live) {
      const bytes = structuredClone(item);
      const id = await host.retain(item, live);
      if (id === bytes.id && !live.aborted && !closed && !signal.aborted) receipts.set(id, bytes);
      return id;
    } };
  const current = key => !closed && !signal.aborted && host.grants?.has(key) === true;
  const live = item => item && current(item.key) && item.expires > host.now() &&
    (!item.kept || host.kept.valid(item.key, item.kept));
  const allows = key => active?.key === key && live(active);

  const overlaps = effect => {
    const scope = effect.args?.scope;
    return scope && starting.includes(keyOf(scope));
  };
  const staged = new Map();

  function install(result) {
    if (result.status !== "grant") return result;
    // Only the host gate can mint an entry. Neither effect.args nor a
    // capability echoed in a later request can populate this table.
    const grant = result.capability;
    const key = keyOf(grant.scope);
    const kept = grant.lifetime === "standing" ? grant.id : null;
    if (!current(key) || grant.expires <= host.now() ||
        (kept ? grant.session !== null || !host.kept?.valid(key, kept) : grant.session !== session)) return denied;
    grants.set(key, { key, grant, expires: grant.expires, remaining: grant.maxUses, kept,
      receipt: receipts.get(grant.id) ?? host.kept?.receipt(key, grant.id) });
    return result;
  }

  async function permission({ op, effect, effects, id }) {
    gate ??= await createEscalation(input, policy);
    if (closed || signal.aborted) return denied;
    if (op === "collect") {
      const result = staged.get(id);
      staged.delete(id);
      if (!result) return denied;
      await policy.verifiedLaunch(input, policy);
      return install(result);
    }
    staged.clear();
    if (op === "present") {
      const batch = planned;
      planned = null;
      check(batch?.length >= 2, "capability");
      const answers = await gate.requestShared(batch);
      // A callback may remove the next outstanding request. Stage each
      // answer without usable authority until the worker rechecks wants.
      if (!closed && !signal.aborted) batch.forEach(({ id }, i) => staged.set(id, answers[i]));
      return { count: batch.length };
    }
    planned = null;
    if (op === "plan") {
      check(Array.isArray(effects) && effects.length >= 2 && effects.length <= 8, "capability");
      const overlap = effects.findIndex(overlaps);
      const count = gate.shareCount(overlap < 0 ? effects : effects.slice(0, overlap));
      if (count >= 2) planned = effects.slice(0, count);
      return { count };
    }
    // Do not overlay a launch grant with a differently bounded receipt.
    check(op === "request", "capability");
    return overlaps(effect) ? denied : install(await gate.request(effect));
  }

  async function use(op, key) {
    check(op === "begin" || op === "deliver", "capability");
    const item = grants.get(key);
    check(live(item), "capability");
    // Recheck the exact admission, library pins and live publication at
    // both ends of a read, including reads served from a host cache.
    await policy.verifiedLaunch(input, policy);
    check(live(item), "capability");
    if (op === "begin") {
      check(!active && item.remaining > 0, "capability");
      --item.remaining; // charge the attempt, even if the read fails
      active = item;
    } else {
      check(active === item, "capability");
      active = null;
    }
    if (item.kept) {
      await host.kept.use(key, item.kept, op === "begin");
      await policy.verifiedLaunch(input, policy);
      check(live(item), "capability");
    }
    // Count the attempt before any graph I/O. The app signs the exact
    // installed capability, even when a standing choice survived rotation.
    if (op === "begin" && host.launchDelegate && !paymentOp(item.grant.scope.op)) {
      check(item.receipt && host.recordPermission, "capability");
      const admission = digest(new TextEncoder().encode(input.record));
      await host.recordPermission(item.receipt, host.launchDelegate, {
        admission, session, key, grant: item.grant, ceiling: host.permissionScope(key),
        ordinal: item.grant.maxUses - item.remaining, at: host.now(),
      }, () => active === item && live(item));
      await policy.verifiedLaunch(input, policy);
      check(active === item && live(item), "capability");
    }
    return { expires: item.expires };
  }

  async function payment(effect) {
    const { cap, args } = effect;
    check(paymentOp(cap) && typeof host.currency === "function", "capability");
    const key = paymentKey({ op: cap, currency: args.unit });
    if (starting.includes(key)) {
      // The launch wallet owns this scope. No extra request or escalation
      // receipt may stand in for its current signed decision.
      const valid = () => current(key) && !active;
      check(valid() && typeof host.launchCurrency === "function", "capability");
      await policy.verifiedLaunch(input, policy);
      check(valid(), "capability");
      const value = await host.launchCurrency({ key, cap, args, signal, valid });
      await policy.verifiedLaunch(input, policy);
      check(valid(), "capability");
      return { value };
    }
    const item = grants.get(key);
    check(item?.receipt && live(item), "capability");
    await use("begin", key);
    const valid = () => active === item && live(item);
    const result = await host.currency({ cap, args, receipt: item.receipt, session, valid, signal });
    await use("deliver", key);
    return { value: result };
  }

  port1.onmessage = async ({ data }) => {
    if (busy || closed || signal.aborted) return;
    busy = true;
    try {
      const result = data.op === "currency" ? await payment(data.effect) :
        data.op === "begin" || data.op === "deliver" ?
        await use(data.op, data.key) : await permission(data);
      if (!closed && !signal.aborted) port1.postMessage(result);
    } catch (error) {
      if (!closed && !signal.aborted)
        port1.postMessage({ error: error instanceof Refusal ? error.code : "capability" });
    } finally { busy = false; }
  };
  return {
    port: port2, allows,
    close() {
      closed = true;
      gate?.close();
      active = planned = null;
      staged.clear();
      grants.clear();
      receipts.clear();
      port1.close();
      port2.close();
    },
  };
}
