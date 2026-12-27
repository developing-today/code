// Private Worker entry point. Deployment and payment caller issuance are
// separate. A currency-library token is a handle to its exact signed chain,
// never a request-controlled actor or a permission to sign for the account.
import { BoundedBodyError, readBoundedJson } from "../bounded-body.mjs";
import { appPolicy } from "./app-policy.mjs";
import { graphId, instrument } from "./evidence.mjs";
import { cloudflareLedger } from "./ledger-core.mjs";
import { mayReview } from "./receipt-queue.mjs";
import { commitment, hex, verifies, walkGrant } from "./signing.mjs";
import { identifier, LedgerError, publicKey } from "./stage.mjs";

const paged = ["statement", "queue", "escalations"];
const reads = ["account", "hold-read", ...paged];
const writes = ["submit", "after", "contest", "appeal", "escalate"];
const utf8 = new TextEncoder();
export async function paymentTokenHash(token) {
  return hex(await crypto.subtle.digest("SHA-256", utf8.encode(token)));
}

class Refusal extends Error {
  constructor(status) { super(); this.status = status; }
}
function check(condition, status = 400) {
  if (!condition) throw new Refusal(status);
}
function reply(value, status = 200) {
  return Response.json(value, { status, headers: {
    "Cache-Control": "private, no-store", "X-Content-Type-Options": "nosniff",
  } });
}

async function authorize(request, env, unit, policy, scope) {
  const token = request.headers.get("authorization")?.match(/^Bearer (idp_[0-9a-f]{64})$/)?.[1];
  check(token, 401);
  const hash = await paymentTokenHash(token);
  const registry = env.PAYMENT_CALLERS;
  const caller = registry && Object.hasOwn(registry, hash) && registry[hash];
  check(caller && caller.revoked === false && Number.isSafeInteger(caller.expires) &&
    caller.expires > Date.now(), 401);
  const { account, role, scopes, chain } = caller;
  check(caller.unit === unit && publicKey(account) && !policy.disabled_keys?.includes(account) &&
    Array.isArray(scopes) && scopes.includes(scope), 403);
  if (role === "admin") {
    check(chain === undefined, 403);
    if (account === policy.operator) {
      check(identifier(policy.operator_capability) && !policy.revoked_grants?.includes(policy.operator_capability), 403);
    } else {
      check(scope === "submit" && account === policy.issuer && identifier(policy.issuance_capability) &&
        caller.capability_id === policy.issuance_capability &&
        !policy.revoked_grants?.includes(policy.issuance_capability), 403);
    }
  } else {
    check(role === "library" && scope !== "appeal" && publicKey(policy.library) &&
      !policy.disabled_keys?.includes(policy.library) && Array.isArray(chain) &&
      chain.length > 0 && chain.length <= 8, 403);
    try {
      const leaf = { signer: policy.library, capability_id: chain.at(-1)?.grant?.id,
        chain_hash: commitment("chain", chain) };
      await walkGrant(leaf, chain, account, { kind: scope, path: ["payments"] },
        { unit }, policy, Date.now(), null);
    } catch {
      throw new Refusal(403);
    }
  }
  check(caller.expires > Date.now(), 401);
  return { account, role };
}

function proposalFor(body, caller, unit, policy) {
  const intent = body?.intent;
  check(intent?.unit === unit && identifier(intent.submission_id) && identifier(intent.idempotency_key) &&
    Array.isArray(intent.ops) && intent.ops.length > 0 && intent.ops.length <= 64);
  check(intent.caller === caller.account, 403);
  if (caller.role === "admin" && caller.account !== policy.operator)
    check(intent.ops.every(op => ["issuance", "purchase-issuance"].includes(op?.kind) && op.actor?.mode === "direct" &&
      op.actor.signer === caller.account && op.actor.principal === caller.account), 403);
  for (const op of intent.ops) {
    if (instrument(op?.kind)) {
      check(caller.role === "admin" && op.actor?.mode === "direct" && op.actor.signer === caller.account &&
        op.actor.principal === caller.account && op.actor.capability_id === policy.operator_capability &&
        op.actor.admin_id === (policy.admin_id ?? caller.account), 403);
    } else if (["issuance", "purchase-issuance", "release", "refund"].includes(op?.kind)) {
      check(caller.role === "admin", 403);
    }
  }
  // A unilateral operator action cannot swallow the acknowledgment policy
  // of a jointly submitted user transaction.
  check(!intent.ops.some(op => instrument(op?.kind)) || intent.ops.every(op => instrument(op?.kind)));
}

function page(query) {
  const value = (name, fallback) => {
    const fields = query.getAll(name);
    if (!fields.length) return fallback;
    check(fields.length === 1 && /^(0|[1-9][0-9]{0,15})$/.test(fields[0]));
    return Number(fields[0]);
  };
  const after = value("after", 0), limit = value("limit", 25);
  check(Number.isSafeInteger(after) && limit > 0 && limit <= 100);
  return { after, limit };
}

async function handle(request, env) {
  const url = new URL(request.url);
  const parts = url.pathname.split("/");
  const [, root, unit, route, arg] = parts;
  const scope = route === "hold" ? "hold-read" : route;
  check(root === "payments" && identifier(unit) && (scope === "verify" || reads.includes(scope) ||
    writes.includes(scope)) && route !== "hold-read" &&
    parts.length === (["verify", "hold"].includes(route) ? 5 : 4), 404);
  check(request.method === (writes.includes(scope) ? "POST" : "GET"), 405);
  check([...url.searchParams.keys()].every(key => paged.includes(scope) && ["after", "limit"].includes(key)));
  check(env.LEDGER_UNITS && Object.hasOwn(env.LEDGER_UNITS, unit), 404);
  const policy = env.LEDGER_UNITS[unit];
  check(publicKey(policy?.authority) && publicKey(policy?.operator), 503);
  if (scope === "verify") {
    let id;
    try { id = decodeURIComponent(arg); } catch { throw new Refusal(400); }
    check(graphId(id));
    const proof = await cloudflareLedger(env, unit).verify(id);
    check(proof, 404);
    check(proof.record?.tx_id === id && proof.record.unit === unit && proof.record.authority === policy.authority &&
      proof.record.status === "settled" && proof.digest === commitment("outputs", proof.record) &&
      await verifies(policy.authority, proof.signature, "outputs", proof.record), 503);
    return reply(proof);
  }
  let body;
  if (writes.includes(scope)) {
    check(request.headers.has("authorization"), 401);
    check(request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() === "application/json", 415);
    body = await readBoundedJson(request, 120 << 10);
    // Leave room for the internal unit/operation envelope, including after
    // JSON canonicalization (e.g. exponential numbers may expand).
    check(utf8.encode(JSON.stringify(body)).length <= 120 << 10, 413);
  }
  const caller = await authorize(request, env, unit, policy, scope);
  let binding;
  try {
    binding = appPolicy(env, unit, { account: caller.account, proposal: scope === "submit" ? body : null });
  } catch {
    throw new Refusal(403);
  }
  const read = async pending => {
    const value = await pending;
    check(binding.current(), 403);
    return value;
  };
  const ledger = cloudflareLedger(env, unit);
  if (scope === "escalations") {
    check(mayReview(policy, caller.account) &&
      (caller.account !== policy.operator || caller.role === "admin"), 403);
  }
  if (paged.includes(scope)) {
    const { after, limit } = page(url.searchParams);
    return reply(await read(ledger[scope](caller.account, after, limit)));
  }
  switch (scope) {
    case "account": return reply(await read(ledger.account(caller.account)));
    case "hold-read": {
      check(identifier(arg));
      const hold = await read(ledger.hold(arg));
      check(hold && [hold.owner, hold.beneficiary].includes(caller.account), 404);
      return reply(hold);
    }
    case "submit":
      proposalFor(body, caller, unit, policy);
      // The DO verifies all before-signatures, attenuation, expiry and nonce
      // at the serialized proposed -> authorized transition. Invalid proofs
      // must reach it so their signed failure is durable and cannot debit.
      return reply(await ledger.submit(body));
    default:
      check(body?.record?.unit === unit && identifier(body.record.idempotency_key));
      check(body.record.account === caller.account, 403);
      return reply(await ledger[scope](body));
  }
}

export async function paymentAuthority(request, env) {
  try {
    return await handle(request, env);
  } catch (error) {
    const status = error instanceof Refusal || error instanceof BoundedBodyError ? error.status :
      error instanceof LedgerError || error instanceof RangeError ? 400 : 503;
    return reply({ error: status === 503 ? "unavailable" : "refused" }, status);
  }
}

export default { fetch: paymentAuthority };
