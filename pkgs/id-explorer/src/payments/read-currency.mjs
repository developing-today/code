// #32557. Reconstruct one registry entry using graph reads only. The home,
// operator, unit and exact receipt pins are independent of the graph server.
import { digest } from "../../graph/pack.mjs";
import { graphRecord, primaryGenesis, verifyPrimaryClaim } from "../namespace-registry.mjs";
import { MAX_BINDINGS } from "../graph-names.mjs";
import { checkTransition, currencyControl, verifiedRegistration } from "./currency-registry.mjs";
import { graphId } from "./evidence.mjs";
import { signedSupply } from "./registered-unit.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "currency-evidence-unavailable");

export function currencyPath(unit) {
  check(identifier(unit));
  return "currency/" + commitment("unit", unit).split(".").at(-1);
}

async function read(readBlob, id, limit) {
  check(graphId(id));
  const bytes = await readBlob(id);
  check(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= limit);
  const body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const object = graphRecord(body);
  check(object.id === id && object.file.hash === digest(bytes));
  return body;
}

async function applyControl(event, current, previousAt, operator, mayAppeal) {
  const { id, body: { record, signer, signature } } = event;
  const row = currencyControl(record, current.namespace);
  check(row.unit === current.unit && publicKey(signer) &&
    graphRecord({ schema: "id.currency-control/v1", record: row, signer, signature }).id === id);
  checkTransition(row, current, previousAt);
  if (row.action === "appeal")
    check(signer === current.issuer || await mayAppeal?.(row.unit, signer, id) === true);
  else check(signer === operator);
  check(await verifies(signer, signature, "currency-control", row));
  const frozen = row.action !== "lift";
  return Object.freeze({ ...current, head: id, status: frozen ? "frozen" : "active",
    freeze_id: row.action === "freeze" ? id : frozen ? current.freeze_id : null,
    appeal_id: row.action === "appeal" ? id : null });
}

// By default the authenticated pin MUST be the published head. Receipt
// mode additionally allows an explicitly requested ancestor on that chain.
// Neither mode supplies spending authority or trusts the name as a signer.
export async function readCurrency({ operator, home, platform, unit, currency_id, registry_head,
  resolveName, readBlob, treasury, mayAppeal, mode = "current", maxEvents = 64 }) {
  check(publicKey(operator) && publicKey(home) && identifier(platform) &&
    graphId(currency_id) && graphId(registry_head) && ["current", "receipt"].includes(mode) &&
    Number.isInteger(maxEvents) && maxEvents > 0 && maxEvents <= MAX_BINDINGS);
  const actor = "u-" + operator, name = actor + "/" + currencyPath(unit);
  const namespace = primaryGenesis(home, actor).id;
  async function resolve() {
    const binding = await resolveName(name);
    check(binding?.name === name && binding.currencyRegistry === true && binding.version === null &&
      binding.namespaceId === namespace && graphId(binding.claimId) && graphId(binding.target));
    return { claimId: binding.claimId, target: binding.target };
  }
  const { claimId, target } = await resolve();
  check(mode === "receipt" || target === registry_head);
  const claim = await read(readBlob, claimId, 4096);
  check(claim.event?.actor === actor && await verifyPrimaryClaim(claim, home));

  const controls = [];
  let cursor = target;
  while (cursor !== currency_id) {
    check(controls.length + 1 < maxEvents);
    const body = await read(readBlob, cursor, 4096);
    check(body.schema === "id.currency-control/v1" && body.record.unit === unit);
    controls.push({ id: cursor, body });
    cursor = body.record.previous;
  }
  // A registration can name up to 4,096 accepted units of up to 128 bytes each.
  const { record, signature, issuerSignature } = await read(readBlob, currency_id, 1 << 20);
  const signed = await verifiedRegistration({ record, signature, issuerSignature }, { namespace, operator, platform });
  const root = signed.record;
  check(root.unit === unit && graphRecord(signed).id === currency_id);
  let current = Object.freeze({ ...root, id: currency_id, head: currency_id,
    status: "active", freeze_id: null, appeal_id: null });
  let requested = registry_head === currency_id ? current : null;
  let at = root.at;
  for (const event of controls.reverse()) {
    current = await applyControl(event, current, at, operator, mayAppeal);
    at = event.body.record.at;
    if (current.head === registry_head) requested = current;
  }
  check(requested && current.head === target);
  if (root.kind === "world") check(await treasury?.(root.world, currency_id) === root.issuer);
  const latest = await resolve();
  check(latest.claimId === claimId && latest.target === target);
  return Object.freeze({ name, claimId, requested, published: current });
}

// Resolve historical currency terms from the existing signed LedgerCore
// output lookup. The authority is pinned by the reader, never by the result.
export async function readPaymentCurrency({ authority, unit, tx_id, lookup, ...trust }) {
  check(publicKey(authority) && identifier(unit) && graphId(tx_id));
  const { record, signature, digest } = structuredClone(await lookup(unit, tx_id));
  check(record.tx_id === tx_id && record.unit === unit && record.authority === authority &&
    record.status === "settled" && digest === commitment("outputs", record) &&
    await verifies(authority, signature, "outputs", record));
  return readCurrency({ ...trust, unit, mode: "receipt",
    currency_id: record.currency_id, registry_head: record.registry_head });
}

// Supply refers to the requested checkpoint count. The checkpoint is
// immutable and must share the registration's authenticated primary claim.
export async function readCurrencySupply({ authority, count, ...trust }) {
  const { operator, unit, resolveName, readBlob } = trust;
  check(publicKey(authority) && Number.isSafeInteger(count) && count > 0);
  const { published, claimId } = await readCurrency({ ...trust, mode: "current" });
  const name = "u-" + operator + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + count;
  const binding = structuredClone(await resolveName(name));
  check(binding?.name === name && binding.ledgerCheckpoint === true && binding.version === null &&
    binding.claimId === claimId && binding.namespaceId === published.namespace && graphId(binding.target));
  const bytes = await readBlob(binding.target);
  check(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= 64 << 10);
  const { record, signature } = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const canonical = new TextEncoder().encode(JSON.stringify({ record, signature }));
  check(record.count === count && digest(bytes) === digest(canonical));
  return signedSupply({ authority, operator, unit, namespace: published.namespace, currency_id: published.id },
    { record, signature, binding });
}
