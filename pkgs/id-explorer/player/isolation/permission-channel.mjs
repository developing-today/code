// Internal launch host only. The Wasm guest cannot access this private port.
// The trusted worker waits at a host-effect boundary until each reply.
import { createEscalation } from "./escalation.mjs";
import { check, Refusal } from "./instrument.mjs";

const denied = Object.freeze({ status: "deny" });

export function permissionChannel(input, host, starting, signal) {
  const { port1, port2 } = new MessageChannel();
  const grants = new Map();
  const session = crypto.randomUUID();
  let gate, active, busy = false, closed = false;
  const policy = { ...host, signal, session, allowStanding: false };
  const current = key => !closed && !signal.aborted && host.grants?.has(key) === true;
  const live = item => item && current(item.key) && item.expires > host.now();
  const allows = key => active?.key === key && live(active);

  async function request(effect) {
    gate ??= await createEscalation(input, policy);
    if (closed || signal.aborted) return denied;
    // An existing launch grant has its own lifetime. Never overlay a
    // narrower receipt while the original authority still permits use.
    const scope = effect.args?.scope;
    if (starting.includes(scope?.op === "graph.get" ? scope.ref : scope?.op)) return denied;
    const result = await gate.request(effect);
    if (result.status !== "grant") return result;
    // Only the host gate can mint an entry. Neither effect.args nor a
    // capability echoed in a later request can populate this table.
    const grant = result.capability;
    const key = grant.scope.op === "graph.get" ? grant.scope.ref : grant.scope.op;
    if (!current(key) || grant.session !== session || grant.expires <= host.now()) return denied;
    grants.set(key, { key, expires: grant.expires, remaining: grant.maxUses });
    return result;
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
    return { expires: item.expires };
  }

  port1.onmessage = async ({ data }) => {
    if (busy || closed || signal.aborted) return;
    busy = true;
    try {
      const result = data.op === "request" ? await request(data.effect) : await use(data.op, data.key);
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
      active = null;
      grants.clear();
      port1.close();
      port2.close();
    },
  };
}
