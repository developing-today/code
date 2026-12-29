// Private additional permissions use the wallet's signed graph record as
// the capability. The guest only sees the narrowed response, never a key.
import { recipient } from "./launch-ledger.mjs";
import { paymentOp } from "./currency-scope.mjs";
import { keyOf, privileges } from "./scopes.mjs";

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
function check(ok) {
  if (!ok) throw Error("permission-identity");
}

async function project(event, publicKey, target, binding, ceiling) {
  const { app, namespace, world, path } = target;
  const { grant, requested, scope, at, session } = event;
  check([app, namespace, world, binding].every(graph) &&
    Array.isArray(path) && path.length <= 128 && path.every(p =>
      typeof p === "string" && /^[a-zA-Z0-9_.:-]{1,128}$/.test(p) && p !== "." && p !== "..") &&
    path.join("/").length <= 256 && !paymentOp(scope.op));
  check(grant && event.decision === "grant" && same(grant.scope, scope) &&
    Number.isSafeInteger(grant.maxUses) && grant.maxUses > 0 && grant.maxUses <= requested.maxUses &&
    Number.isSafeInteger(grant.expires) && grant.expires > at && grant.expires <= requested.expires &&
    ["once", "session", "standing"].includes(grant.lifetime) &&
    (grant.lifetime !== "once" || grant.maxUses === 1) &&
    grant.session === (grant.lifetime === "standing" ? null : session));
  if (ceiling !== null) {
    const [declared] = privileges({ askedFor: [], canAskFor: [ceiling], noAdditional: false }).canAskFor;
    check(same(ceiling, declared) && keyOf(ceiling) === keyOf(scope));
  }
  const warned = !ceiling || (ceiling.maxUses !== undefined && requested.maxUses > ceiling.maxUses) ||
    (ceiling.expires !== undefined && requested.expires > ceiling.expires);
  check(warned === event.outOfCeiling);
  const signer = hex(await crypto.subtle.exportKey("raw", publicKey));
  const area = { ...scope, ...(ceiling?.namespace !== undefined &&
    { namespace: ceiling.namespace, path: ceiling.path }), maxUses: grant.maxUses, expires: grant.expires };
  return { binding, ceiling, actor: { mode: "direct", principal: event.actor, signer },
    capability: { issuer: signer, delegate: app, namespace, world, path, parent: null, depth: 0,
      scopes: [area], start: at, end: grant.expires, once: grant.lifetime === "once", session: grant.session } };
}

export async function issuePermission(event, host, ceiling) {
  if (!event.grant || !host.launchDelegate || paymentOp(event.scope.op)) return event;
  const { id, key } = host.launchDelegate.binding;
  check(event.appKey === key);
  const delegation = await project(event, host.keys.publicKey, recipient(host), id, ceiling ?? null);
  check(host.launchDelegate.current());
  return { ...event, delegation };
}

export async function verifyPermission(event, publicKey) {
  const { binding, ceiling, capability } = event.delegation;
  const { delegate: app, namespace, world, path } = capability;
  const expected = await project(event, publicKey, { app, namespace, world, path }, binding, ceiling);
  check(same(expected, event.delegation));
}

// Only a previously verified receipt may reach this check. Verify both
// the binding at issuance and the live app's identity, including its area.
export function currentPermission(event, delegate, appKey) {
  if (paymentOp(event.scope.op) || !delegate) return !event.delegation && event.appKey === appKey;
  if (!event.delegation || !delegate.current()) return false;
  const { binding, capability } = event.delegation;
  const { app, namespace, world, path, key } = delegate.binding;
  return key === appKey && capability.delegate === app && capability.namespace === namespace &&
    capability.world === world && same(capability.path, path) && delegate.witnessed(event.at, binding, event.appKey);
}
