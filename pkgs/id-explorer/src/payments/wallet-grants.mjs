// Private issuance adapter. The signed wallet decision authorizes this
// exact app identity. Only the host library receives the signed chain.
import { readEscalation } from "../../player/isolation/denial-store.mjs";
import { launchPayment, livePaymentApproval, verifyDecision } from "../../player/isolation/launch.mjs";
import { narrower, paymentKey } from "../../player/isolation/currency-scope.mjs";
import { descriptor, digest } from "../../graph/pack.mjs";
import { digest as sha256 } from "../run-evidence.mjs";
import { commitment, sign, verifies } from "./signing.mjs";

const encode = value => new TextEncoder().encode(value);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const unhex = text => Uint8Array.from(text.match(/../g), part => parseInt(part, 16));
function check(value) {
  if (!value) throw Error("Payment permission unavailable");
}

export async function issueWalletGrants(permissions, binding, owner, record, current, effect, reader) {
  const { policy, privateKey, retain } = permissions;
  const { app, world, path } = binding;
  const claim = JSON.parse(record);
  const packet = await sha256(encode(record));
  const publicKey = await crypto.subtle.importKey("raw", unhex(owner), "Ed25519", false, ["verify"]);
  check((effect || policy?.owns(owner)) && typeof retain === "function" && privateKey?.type === "private" &&
    claim.libraries.some(row => row.id === "id.currency"));
  let temporary;
  if (effect && !effect.launch) {
    const { event, key, item } = await readEscalation(effect.receipt, publicKey);
    const { grant, scope } = event;
    // An authenticated reader can have a distinct account ID. Its
    // decision must still verify under that wallet's actual signing key.
    check(effect.valid() && (event.actor === owner || event.actor === reader) && event.decision === "grant" &&
      event.appKey === binding.key && event.publisher === claim.publisher && event.app === claim.app &&
      event.buildSha256 === claim.buildSha256 && event.admission === digest(encode(record)) &&
      same(grant.scope, scope) && grant.expires <= scope.expires && grant.expires <= event.requested.expires &&
      grant.maxUses <= event.requested.maxUses && Number.isSafeInteger(grant.maxUses) && grant.maxUses > 0 &&
      (grant.lifetime === "standing" ? grant.session === null :
        ["session", "once"].includes(grant.lifetime) && grant.session === effect.session));
    check(!Object.hasOwn(grant, "caps") || narrower(scope, grant.caps));
    temporary = { key, selection: { scope: { ...scope, ...grant.caps }, decision: item.id,
      expires: grant.expires, admission: packet } };
  }
  const retained = new Map();

  return async request => {
    const { kind, unit, account } = request;
    check(request.app === app && request.world === world && account === owner &&
      (kind === "charge" || kind === "balance.read"));
    const key = paymentKey({ op: "currency." + kind, currency: unit });
    function live() {
      if (temporary) return temporary.key === key && effect.valid() ? temporary.selection : null;
      if (effect) return launchPayment(effect.launch, reader, claim.publisher, claim.app, key) ??
        launchPayment(effect.launch, owner, claim.publisher, claim.app, key);
      return livePaymentApproval(policy, claim.publisher, claim.app, key);
    }
    await current();
    const selected = live();
    check(selected && selected.admission === packet && selected.scope.app === app &&
      selected.scope.world === world && same(selected.scope.path, path));
    const { scope, proof, decision, expires } = selected;
    check(scope.currency === unit && scope.op === "currency." + kind && Number.isSafeInteger(expires));
    if (!temporary) check(
      await verifyDecision(publicKey, { record: proof.record, signature: unhex(proof.signature) }) &&
      await sha256(encode(proof.record)) === decision);
    // Keep the grant deterministic. A fresh connection, signature or
    // Worker restart must not reset the ledger's cumulative counter.
    const id = commitment("wallet-grant", { decision, key, owner, app, world }).split(".").at(-1);
    const grant = { id, unit, app, world, path: [...path], parent: null, depth: 0,
      issuer: owner, delegate: app, valid_until: Math.min(expires, scope.expires), kinds: [kind] };
    if (kind === "charge") {
      grant.per_tx = scope.per_tx;
      grant.total = scope.total;
      const conditions = [];
      if (scope.approval !== "standing")
        conditions.push({ approval: scope.approval === "always" ? "always" : { above: scope.approval } });
      if (scope.purpose !== undefined)
        conditions.push({ require: { field: "purpose", is: scope.purpose } });
      if (scope.rateLimit !== undefined)
        conditions.push({ rateLimit: scope.rateLimit, rateWindowMs: scope.rateWindowMs });
      if (conditions.length) grant.conditions = conditions;
    }
    const recheck = async () => {
      await current();
      check(same(live(), selected) && Date.now() < grant.valid_until);
    };
    await recheck();
    let link = retained.get(key);
    if (link?.grant.id !== id) {
      const signature = await sign(privateKey, "grant", grant);
      check(await verifies(owner, signature, "grant", grant));
      link = { grant, signature };
      const label = "id.wallet.currency-grant/v1";
      const bytes = encode(JSON.stringify({ schema: label, decision, link }));
      const file = { kind: "file", format: "record", label, hash: digest(bytes), size: bytes.length, sources: [] };
      const object = descriptor(file);
      await recheck();
      check(await retain({ id: object, file, bytes }) === object);
      await recheck();
      retained.set(key, link);
    }
    return [structuredClone(link)];
  };
}
