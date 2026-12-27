// #32556. A purchase can fund several entitlements, and one entitlement
// can depend on several purchases. Withdraw it once, preserving every
// subsequent purchase link without changing the original evidence.
import { descriptor, digest } from "../../graph/pack.mjs";
import { graphId } from "./evidence.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const schema = "id.ledger/entitlement-revocation/v1";
const domain = "entitlement-revocation";
const fields = ["entitlement_id", "recording", "purchase_id", "issuance", "tx_id", "digest"];
const encoder = new TextEncoder();
const initialized = new WeakSet();
const check = ok => requireLedger(ok, "bad-entitlement-revocation");

function initialize(ledger) {
  const { sql } = ledger;
  if (initialized.has(sql)) return;
  sql.exec(`CREATE TABLE IF NOT EXISTS ledger_entitlement_revocations (
    seq INTEGER PRIMARY KEY, entitlement TEXT NOT NULL, tx_id TEXT NOT NULL,
    recording TEXT NOT NULL, first_id TEXT, id TEXT UNIQUE NOT NULL, data TEXT NOT NULL,
    UNIQUE(tx_id, entitlement, recording))`);
  sql.exec(`CREATE UNIQUE INDEX IF NOT EXISTS entitlement_withdrawal
    ON ledger_entitlement_revocations(entitlement) WHERE first_id IS NULL`);
  sql.exec(`CREATE INDEX IF NOT EXISTS entitlement_history
    ON ledger_entitlement_revocations(entitlement,seq)`);
  sql.exec(`CREATE TRIGGER IF NOT EXISTS keep_entitlement_revocation BEFORE DELETE ON ledger_entitlement_revocations
    BEGIN SELECT RAISE(ABORT,'immutable entitlement revocation'); END`);
  sql.exec(`CREATE TRIGGER IF NOT EXISTS immutable_entitlement_revocation BEFORE UPDATE ON ledger_entitlement_revocations
    BEGIN SELECT RAISE(ABORT,'immutable entitlement revocation'); END`);
  initialized.add(sql);
}

function graphOf(record, signature) {
  const bytes = encoder.encode(JSON.stringify({ record, signature }));
  const sources = [...new Set([record.recording, record.issuance, record.first].filter(Boolean))].sort();
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources };
  return { id: descriptor(file), file, bytes };
}

// Trust the unit's authority pin, never a key supplied by the object.
// Canonical reconstruction also rejects appended fields and private data.
export async function verifyEntitlementRevocation(graph, expected) {
  const { id, bytes, file } = graph;
  check(graphId(id) && bytes instanceof Uint8Array && bytes.length <= 4096 &&
    descriptor(file) === id && digest(bytes) === file.hash && file.size === bytes.length);
  const signed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const { unit, authority, at, first } = signed.record;
  check(identifier(unit) && unit === expected.unit && publicKey(authority) && authority === expected.authority &&
    Number.isSafeInteger(at) && at >= 0 && (first === null || (graphId(first) && first !== id)) &&
    (!Object.hasOwn(expected, "first") || first === expected.first) &&
    (!Object.hasOwn(expected, "at") || at === expected.at));
  const record = { schema, kind: first === null ? domain : domain + "-link" };
  for (const name of fields) {
    const value = signed.record[name];
    check(graphId(value) && (!Object.hasOwn(expected, name) || value === expected[name]));
    record[name] = value;
  }
  Object.assign(record, { at, first, unit, authority });
  check(graphOf(record, signed.signature).id === id && await verifies(authority, signed.signature, domain, record));
  return Object.freeze(record);
}

function firstRow(ledger, id) {
  return ledger.read("SELECT * FROM ledger_entitlement_revocations WHERE entitlement=? ORDER BY seq LIMIT 1", id);
}

async function stored(ledger, row, id) {
  const { record, signature } = JSON.parse(row.data);
  const graph = graphOf(record, signature);
  check(row.id === graph.id && row.entitlement === id && row.first_id === record.first &&
    row.data === JSON.stringify({ record, signature }));
  await verifyEntitlementRevocation(graph, { unit: ledger.unit, authority: ledger.policy.authority,
    entitlement_id: id, tx_id: row.tx_id, recording: row.recording });
  return graph;
}

export async function entitlementRevocation(ledger, id) {
  check(graphId(id));
  initialize(ledger);
  const row = firstRow(ledger, id);
  if (!row) return null;
  check(row.first_id === null);
  return stored(ledger, row, id);
}

export async function entitlementRevoked(ledger, id) {
  return (await entitlementRevocation(ledger, id)) !== null;
}

export async function entitlementRevocationHistory(ledger, id, after = 0, limit = 100) {
  check(graphId(id) && Number.isSafeInteger(after) && after >= 0 &&
    Number.isInteger(limit) && limit > 0 && limit <= 100);
  const first = await entitlementRevocation(ledger, id);
  if (!first) return Object.freeze([]);
  const rows = ledger.sql.exec(`SELECT * FROM ledger_entitlement_revocations
    WHERE entitlement=? AND seq>? ORDER BY seq LIMIT ?`, id, after, limit).toArray();
  const items = [];
  for (const row of rows) {
    check((row.first_id ?? row.id) === first.id);
    items.push(Object.freeze({ seq: row.seq, graph: await stored(ledger, row, id) }));
  }
  return Object.freeze(items);
}

// Public operations are a projection outside the authority-signed output
// block. Check them against the committed before-intent before any write.
function checkSettlement(ledger, result, signature, ops) {
  const { tx_id, intent_hash, unit } = result;
  const tx = ledger.transaction(tx_id);
  check(tx && tx.signature === signature);
  const { signature: saved, ops: storedOps, reversed_by, ...signed } = tx;
  const proposal = ledger.load("proposal:" + tx_id);
  const intent = proposal?.intent;
  check(intent?.unit === unit && intent.submission_id === result.submission_id &&
    commitment("outputs", signed) === commitment("outputs", result) &&
    commitment("ops", ops) === commitment("ops", storedOps) &&
    commitment("ops", intent.ops) === commitment("ops", storedOps) &&
    commitment("intent", intent) === intent_hash &&
    commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key, intentHash: intent_hash }) === tx_id &&
    (result.proposal_hash === undefined || result.proposal_hash === commitment("proposal", proposal)));
}

// Admission supplies the authenticated trace. Prepare signatures off the
// SQLite transaction, then invoke the returned synchronous write after
// inserting the settlement and proposal in that same transaction.
export async function prepareEntitlementRevocations(ledger, plan, tx, at) {
  initialize(ledger);
  const { unit, purchase_id, issuance, entitlements } = structuredClone(plan);
  const { signature, ops, reversed_by, ...result } = structuredClone(tx);
  const { tx_id, authority } = result;
  check(unit === ledger.unit && result.unit === unit && authority === ledger.policy.authority &&
    graphId(tx_id) && graphId(purchase_id) && graphId(issuance) && Number.isSafeInteger(at) && at >= 0 &&
    at === result.at && result.status === "settled" && Array.isArray(ops) && ops.length > 0 &&
    ops.every(op => op.kind === "revocation" && op.to === "revoked" && op.purchase_id === purchase_id &&
      op.issuance === issuance && op.actor?.mode === "direct" && op.actor.signer === ledger.policy.operator) &&
    Array.isArray(entitlements) && await verifies(authority, signature, "outputs", result));
  const links = new Map();
  for (const item of entitlements) {
    check(graphId(item.id) && graphId(item.recording) && item.purchase_id === purchase_id && item.issuance === issuance);
    links.set(item.id + ":" + item.recording, item);
  }
  const hash = commitment("outputs", result);
  const prepared = [], originals = new Map();
  for (const key of [...links.keys()].sort()) {
    const { id: entitlement_id, recording } = links.get(key);
    if (!originals.has(entitlement_id)) {
      const existing = await entitlementRevocation(ledger, entitlement_id);
      const record = existing && JSON.parse(new TextDecoder().decode(existing.bytes)).record;
      originals.set(entitlement_id, existing ? { id: existing.id, tx_id: record.tx_id, recording: record.recording } : null);
    }
    const original = originals.get(entitlement_id);
    const primary = !original || (original.tx_id === tx_id && original.recording === recording);
    const first = primary ? null : original.id;
    const data = { schema, kind: primary ? domain : domain + "-link", entitlement_id, recording,
      purchase_id, issuance, tx_id, digest: hash, at, first };
    const proof = await ledger.record(domain, data);
    const graph = graphOf(proof.record, proof.signature);
    check(await verifyEntitlementRevocation(graph, { ...data, unit, authority }));
    if (primary) originals.set(entitlement_id, { ...data, id: graph.id });
    prepared.push({ id: graph.id, entitlement_id, recording, first, data: JSON.stringify(proof) });
  }
  const ids = Object.freeze(prepared.map(row => row.id));
  return function write() {
    checkSettlement(ledger, result, signature, ops);
    const saved = ledger.sql.exec(`SELECT id,data FROM ledger_entitlement_revocations
      WHERE tx_id=? ORDER BY entitlement,recording`, tx_id).toArray();
    if (saved.length) {
      check(saved.length === prepared.length && saved.every((row, i) =>
        row.id === prepared[i].id && row.data === prepared[i].data));
      return ids;
    }
    for (const row of prepared) {
      check((firstRow(ledger, row.entitlement_id)?.id ?? null) === row.first);
      ledger.sql.exec(`INSERT INTO ledger_entitlement_revocations
        (entitlement,tx_id,recording,first_id,id,data) VALUES(?,?,?,?,?,?)`,
      row.entitlement_id, tx_id, row.recording, row.first, row.id, row.data);
    }
    return ids;
  };
}
