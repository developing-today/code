// #32538. The graph preserves the settled facts. Receipt signatures and
// contests are separate journal events, never edits to an old recording.
import { descriptor, digest } from "../../graph/pack.mjs";
import { bundleIntent, bundleParts } from "./bundle-terms.mjs";
import { checkCycle, cycleLeg } from "./cycle-legs.mjs";
import { cycleId, joinedContract, verifyContractProof } from "./contract-proof.mjs";
import { graphId, receiptPolicy } from "./evidence.mjs";
import { commitment, sign, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey } from "./stage.mjs";

const schema = "id.ledger/transfer-recording/v1";
const utf8 = new TextEncoder();
const kinds = new Set(["issuance", "purchase-issuance", "conversion", "transfer", "charge", "grant",
  "hold", "release", "refund", "reversal", "revocation", "freeze", "marketplace-order", "fee"]);
const epoch = value => Number.isSafeInteger(value) && value >= 0;
const account = value => publicKey(value) || ["issuance", "fees", "escrow", "revoked"].includes(value);
const signatureHex = value => typeof value === "string" && /^[0-9a-f]{128}$/.test(value);
const same = (a, b) => commitment("recording-field", a) === commitment("recording-field", b);

function check(ok) {
  if (!ok) throw Error("Inconsistent transfer evidence");
}

function actorOf(actor) {
  const { mode, signer, principal, capability_id, chain_hash } = actor;
  check(publicKey(signer) && publicKey(principal) && ["direct", "delegated", "app-self"].includes(mode));
  check(mode === "delegated" ? signer !== principal : signer === principal);
  if (mode !== "direct") check(identifier(capability_id) && graphId(chain_hash));
  else check(chain_hash === undefined && (capability_id === undefined || identifier(capability_id)));
  return { mode, signer, principal, ...(capability_id && { capability_id }), ...(chain_hash && { chain_hash }) };
}

// Select public fields explicitly. In particular, never copy a full op,
// actor, hold condition, app path, method reference, nonce or funding detail.
// The method slug names a window in a signed exchange policy. It carries
// no provider confirmation, per-payment reference or clock.
function leg(op, visible, unit, legacy = false) {
  const { kind, from, to, amount, fee } = op;
  check(kinds.has(kind) && account(from) && (kind === "freeze" ? to === undefined : account(to)));
  const item = { kind, from, actor: actorOf(op.actor) };
  if (kind !== "freeze") {
    item.to = to;
    if (visible) {
      amountOf(amount);
      item.amount = amount;
      if (fee !== undefined) {
        amountOf(fee, true);
        item.fee = fee;
      }
    }
  }
  if (op.proposal !== undefined) {
    const { app, world, key } = op.proposal;
    check(["transfer", "marketplace-order"].includes(kind) && graphId(app) && graphId(world) && publicKey(key));
    item.proposal = { app, world, key };
  }
  if (kind === "transfer") item.recipient = actorOf({ mode: "direct", signer: to, principal: to });
  if (kind === "purchase-issuance") {
    check(from === "issuance" && publicKey(to) && graphId(op.purchase_id));
    item.purchase_id = op.purchase_id;
    if (!legacy || op.method !== undefined || op.policy_id !== undefined) {
      check(identifier(op.method) && ![".", "..", "__proto__", "constructor", "prototype"].includes(op.method) &&
        graphId(op.policy_id));
      item.method = op.method;
      item.policy_id = op.policy_id;
    }
  }
  if (kind === "hold" && (op.purchase_id !== undefined || op.issuance !== undefined)) {
    check(publicKey(from) && op.hold_id !== undefined && graphId(op.purchase_id) &&
      graphId(op.issuance) && graphId(op.exchange_id));
    item.purchase_id = op.purchase_id;
    item.issuance = op.issuance;
    item.exchange_id = op.exchange_id;
  }
  if (kind === "conversion") {
    check(publicKey(from) && graphId(op.exchange_id) && identifier(op.target_unit) && op.target_unit !== unit);
    item.exchange_id = op.exchange_id;
    item.target_unit = op.target_unit;
  }
  if (kind === "revocation" || kind === "conversion") {
    const linked = op.purchase_id !== undefined || op.issuance !== undefined;
    if (kind === "conversion") check(to === "revoked" || (legacy && !linked && publicKey(to)));
    else check(to === "revoked" && (publicKey(from) || (from === "fees" && linked)));
    if (linked || (kind === "conversion" && to === "revoked")) {
      check(graphId(op.purchase_id) && graphId(op.issuance));
      item.purchase_id = op.purchase_id;
      item.issuance = op.issuance;
    }
  }
  if (op.entitlement_id !== undefined) {
    check((kind === "charge" || (kind === "revocation" && publicKey(from) && item.issuance)) &&
      graphId(op.entitlement_id));
    item.entitlement_id = op.entitlement_id;
  }
  for (const key of ["namespace", "reversal_of", "freeze_id", "order_id", "listing_id", "hold_id"]) {
    if (op[key] === undefined) continue;
    check(graphId(op[key]) || (["order_id", "listing_id", "hold_id"].includes(key) && identifier(op[key])));
    item[key] = op[key];
  }
  return item;
}

function postings(lines) {
  check(Array.isArray(lines) && lines.length <= 256);
  let sum = 0n;
  const result = lines.map(({ account: id, kind, balance, amount }) => {
    check(account(id) && kinds.has(kind) && ["available", "held"].includes(balance) &&
      typeof amount === "string" && amount !== "-0");
    amountOf(amount.replace(/^-/, ""), true);
    sum += BigInt(amount);
    return { account: id, kind, balance, amount };
  });
  check(sum === 0n);
  return result;
}

// Contingent bundles have a closed public part schema. Validate it again
// on replay without the caller's private nonce, expiry or submission ID.
// Each currency leg has three exact outputs, including the zero fee row.
// Object transfers have no monetary posting or imputed price.
function bundleLeg(op) {
  const { kind, from, to, actor, contingent } = op;
  const recipient = { mode: "direct", signer: to, principal: to };
  return { kind, from, to, actor, recipient, contingent, ...(kind === "object-transfer" ?
    { object: op.object, hash: op.hash, provenance: op.provenance } : { amount: op.amount, fee: op.fee }) };
}

function checkBundle(record) {
  check(record.visibility === "public" && record.policy.class === "B" && graphId(record.bundle?.id));
  const parts = bundleParts(record.legs.map(({ recipient, ...op }) => op));
  const objects = [], outputs = [];
  for (const op of parts) {
    const { kind, from, to, amount, fee, object, hash, provenance } = op;
    if (kind === "object-transfer") {
      objects.push({ object, hash, provenance, from, to });
    } else {
      outputs.push({ kind, account: from, amount: "-" + amount, balance: "available" },
        { kind, account: to, amount: String(BigInt(amount) - BigInt(fee)), balance: "available" },
        { kind: "fee", account: "fees", amount: fee, balance: "available" });
    }
  }
  check(same(record.legs, parts.map(bundleLeg)) && same(record.postings, outputs) &&
    same(record.bundle, { id: record.bundle.id, objects }));
}

// Ordinary sales post the gross debit, net credit and a separate fee in
// leg order. A rotated app key can post to its original treasury address.
// Address history is checked separately by the custody and issuance audits.
const paymentKinds = new Set(["transfer", "charge", "grant", "marketplace-order"]);
function checkPaymentAmounts(record, result) {
  if (record.bundle || record.visibility !== "public") return;
  const legs = record.legs.filter(item => paymentKinds.has(item.kind));
  const lines = record.postings.filter(line => paymentKinds.has(line.kind) || line.kind === "fee");
  // A standalone marketplace escrow release also posts a fee.
  if (!legs.length) {
    check(lines.every(line => line.kind === "fee"));
    return;
  }
  if (legs.length === record.legs.length) check(lines.length === record.postings.length);
  let pos = 0;
  for (const leg of legs) {
    const amount = amountOf(leg.amount), fee = amountOf(leg.fee ?? "0", true);
    const debit = lines[pos++], credit = lines[pos++];
    check(fee <= amount && publicKey(leg.from) && publicKey(leg.to) && leg.from !== leg.to &&
      debit?.kind === leg.kind && credit?.kind === leg.kind &&
      publicKey(debit.account) && publicKey(credit.account) && debit.account !== credit.account &&
      debit.balance === "available" && debit.amount === "-" + leg.amount &&
      credit.balance === "available" && credit.amount === String(amount - fee));
    if (result.market) {
      const market = result.market;
      check(leg.kind === "marketplace-order" && market.buyer === leg.from && market.seller === leg.to &&
        market.order === leg.order_id && market.listing === (leg.listing_id ?? null) &&
        market.amount === leg.amount && market.fee === leg.fee);
    }
    // Historical outputs without a signed receipt policy can omit a zero fee.
    if (!result.receipt && !fee && lines[pos]?.kind !== "fee") continue;
    const cost = lines[pos++];
    check(cost?.kind === "fee" && cost.account === "fees" && cost.balance === "available" &&
      cost.amount === String(fee));
  }
  check(pos === lines.length);
}

// A public purchase cannot promise one amount and issue another. Escrow
// exchanges reserve from the holder and settle from held escrow. Historical
// direct conversions and clawbacks still debit an available balance.
function checkPurchasePostings(legs, lines) {
  for (const kind of ["purchase-issuance", "conversion", "revocation", "hold"]) {
    const selected = legs.filter(item => item.kind === kind);
    if (!selected.some(item => item.purchase_id)) continue;
    const movements = lines.filter(line => line.kind === kind);
    check(movements.length === 2 * selected.length);
    for (const [index, item] of selected.entries()) {
      const debit = movements[2 * index], credit = movements[2 * index + 1];
      if (kind === "hold" && !item.purchase_id) continue;
      check(debit.amount === "-" + item.amount && credit.amount === item.amount);
      if (kind === "conversion" && item.hold_id !== undefined) {
        check(legs.length === 1 && debit.account === "escrow" && debit.balance === "held" &&
          credit.balance === "available" && credit.account === "revoked");
      } else {
        check(debit.balance === "available" &&
          (publicKey(item.from) ? publicKey(debit.account) : debit.account === item.from));
        if (kind === "hold") check(credit.balance === "held" && credit.account === "escrow");
        else check(credit.balance === "available" && credit.account === item.to);
      }
    }
  }
}

function policyOf(policy) {
  const { class: type, parties, deadline } = policy;
  check(["A", "B", "C"].includes(type) && (type === "C" ? deadline === null : epoch(deadline)) &&
    Array.isArray(parties) && (parties.length > 0 || type === "C") && parties.length <= 128 &&
    parties.every(publicKey) && new Set(parties).size === parties.length);
  return { class: type, parties, deadline };
}

function checkpointName(unit, operator, count) {
  return "u-" + operator + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + count;
}

async function checkpointOf(checkpoint, subject) {
  const { record, signature, binding } = checkpoint;
  const { target, name, namespaceId, claimId } = binding;
  const { unit, operator, authority, settlement, at } = subject;
  const { count, tip } = record;
  check(graphId(target) && graphId(namespaceId) && graphId(claimId) && graphId(tip) &&
    name === checkpointName(unit, operator, count) && record.unit === unit && record.operator === operator &&
    record.authority === authority && epoch(record.at) && record.at >= at &&
    epoch(count) && count >= settlement.seq && (count !== settlement.seq || tip === settlement.hash) &&
    await verifies(authority, signature, "checkpoint", record));
  const bytes = utf8.encode(JSON.stringify({ record, signature }));
  check(descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] }) === target);
  return { target, name, namespaceId, claimId, count, tip };
}

// The dormant withheld shape needs the operator's explicit, transaction-
// specific signature. There is no ambient unit-level amount visibility flag.
async function approvalOf(signed, { unit, operator, tx_id, digest: hash }) {
  if (signed == null) return null;
  const record = { unit, operator, tx_id, digest: hash, visibility: "withheld" };
  check(same(record, signed.record) && await verifies(operator, signed.signature, "recording-visibility", record));
  return { record, signature: signed.signature };
}

async function validEvent(event, subject, state) {
  const { record, signature, hash } = event;
  return record.unit === subject.unit && record.authority === subject.authority && record.tx_id === subject.tx_id &&
    record.state === state && epoch(record.seq) && record.seq > 0 && graphId(record.previous) &&
    epoch(record.at) && record.at >= subject.at && commitment("entry", { record, signature }) === hash &&
    await verifies(subject.authority, signature, "event", record);
}

// Called by the sequencer only after it has established that the exact
// settlement row belongs to the published checkpoint. The signature is its
// inclusion attestation. A hash from a linear log alone is not a Merkle path.
export async function createRecording({ tx, proposal, settlement, checkpoint, secret, approval, policy = {} }) {
  const snapshot = structuredClone({ tx, proposal, settlement, checkpoint, approval });
  const { signature, ops, reversed_by, ...result } = snapshot.tx;
  const { unit, authority, at, tx_id, intent_hash, submission_id } = result;
  const { intent, signatures } = snapshot.proposal;
  const operator = snapshot.checkpoint.record.operator;
  check(result.status === "settled" && epoch(at) && publicKey(authority) && publicKey(operator) &&
    identifier(unit) && graphId(tx_id) && Array.isArray(ops) && ops.length > 0 && ops.length <= 64 &&
    intent.unit === unit && intent.submission_id === submission_id && intent.valid_until > at &&
    intent_hash === commitment("intent", intent) && same(ops, intent.ops) &&
    tx_id === commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: intent_hash }) && await verifies(authority, signature, "outputs", result));
  // Scoped units bind the entire admission proof, including any extra
  // signature required by the conditions in force at the time of charge.
  if (result.proposal_hash !== undefined)
    check(result.proposal_hash === commitment("proposal", snapshot.proposal));
  const bundled = ops.some(op => op.kind === "object-transfer" || Object.hasOwn(op, "contingent"));
  const cycle = Object.hasOwn(result, "cycle");
  if (cycle) check(bundled && result.contract && result.cycle === cycleId(result.contract));
  const parts = cycle ? ops : bundled ? bundleIntent(intent).ops : null;
  check(bundled ? result.bundle?.id === intent_hash && result.receipt?.class === "B" &&
    same(result.outputs, postings(result.outputs)) :
    !Object.hasOwn(result, "bundle"));
  if (Object.hasOwn(result, "contract")) {
    check(bundled && signatures === undefined && graphId(result.proposal_hash) &&
      await verifyContractProof(snapshot.proposal, result.contract, at, result.cycle));
  } else {
    const required = new Set(ops.flatMap(op => bundled || op.kind === "transfer" ?
      [op.actor.signer, op.to] : [op.actor.signer]));
    const payers = new Set(ops.filter(op => ["charge", "marketplace-order"].includes(op.kind) &&
      op.actor.mode === "delegated")
      .map(op => op.actor.principal).filter(account => !required.has(account)));
    check(Array.isArray(signatures) && signatures.length >= required.size &&
      signatures.length <= required.size + payers.size);
    for (const proof of signatures) {
      check((required.delete(proof.signer) || payers.delete(proof.signer)) &&
        await verifies(proof.signer, proof.signature, "intent", intent));
    }
    check(required.size === 0);
  }
  // App evidence for transfers and purchases is distinct from the payer's
  // authorization. Never import an app proof into the intent signer set.
  const applications = new Set(ops.filter(op => op.proposal).map(op => op.proposal.key));
  const proposals = snapshot.proposal.proposals ?? [];
  check(Array.isArray(proposals) && proposals.length === applications.size);
  for (const claim of proposals) {
    check(applications.delete(claim.signer) && await verifies(claim.signer, claim.signature, "proposal", intent));
  }
  // A delegate's authenticated intent pins the exact historical chain.
  // Re-check its bytes without applying later revocations retroactively.
  const chains = new Map((snapshot.proposal.chains ?? []).map(chain => [commitment("chain", chain), chain]));
  for (const { actor } of ops) {
    if (actor.mode === "direct") continue;
    const chain = chains.get(actor.chain_hash);
    check(Array.isArray(chain) && chain.at(-1)?.grant?.id === actor.capability_id &&
      (chain.at(-1).grant.delegate === actor.signer ||
        (graphId(chain.at(-1).grant.app) && graphId(chain.at(-1).grant.world) &&
          chain.at(-1).grant.delegate === chain.at(-1).grant.app)));
  }
  const subject = { schema, kind: "transfer-recording", unit, tx_id, operator, authority, at,
    digest: commitment("outputs", result), output_signature: signature };
  const entry = snapshot.settlement;
  check(await validEvent(entry, subject, "settled") && entry.record.at === at &&
    entry.record.detail.result_hash === commitment("result", { record: result, signature }));
  const settlementLink = { seq: entry.record.seq, hash: entry.hash };
  const anchor = await checkpointOf(snapshot.checkpoint, { ...subject, settlement: settlementLink });
  const approved = await approvalOf(snapshot.approval, subject);
  const receipt = policyOf(result.receipt ?? receiptPolicy(ops, at, policy));
  const record = { ...subject, visibility: approved ? "withheld" : "public", approval: approved,
    policy: receipt, parties: receipt.parties,
    ...(bundled && { bundle: result.bundle }),
    ...(result.contract && { contract: result.contract }),
    ...(cycle && { cycle: result.cycle }),
    ...(result.phases && { phases: result.phases }),
    legs: bundled ? parts.map(cycle ? cycleLeg : bundleLeg) : ops.map(op => leg(op, !approved, unit, result.receipt === undefined)),
    postings: approved ? null : postings(result.outputs), settlement: settlementLink, checkpoint: anchor };
  shape(record);
  checkPaymentAmounts(record, result);
  const proof = await sign(secret, "recording", record);
  check(await verifies(authority, proof, "recording", record));
  return { record, signature: proof };
}

export function recordingObject(signed) {
  const bytes = utf8.encode(JSON.stringify(signed));
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length,
    sources: [signed.record.checkpoint.target] };
  return { id: descriptor(file), file, bytes };
}

function keys(value, expected) {
  check(Object.keys(value).length === expected.length && expected.every(key => Object.hasOwn(value, key)));
}

function shape(record) {
  const bundled = Object.hasOwn(record, "bundle");
  keys(record, ["schema", "kind", "unit", "tx_id", "operator", "authority", "at", "digest",
    "output_signature", "visibility", "approval", "policy", "parties", "legs", "postings",
    "settlement", "checkpoint", ...(bundled ? ["bundle"] : []),
    ...(Object.hasOwn(record, "contract") ? ["contract"] : []),
    ...(Object.hasOwn(record, "cycle") ? ["cycle"] : []),
    ...(Object.hasOwn(record, "phases") ? ["phases"] : [])]);
  if (Object.hasOwn(record, "phases")) {
    check(!bundled && Array.isArray(record.phases) && record.phases.length > 0 && record.phases.length <= 64);
    const ids = new Set();
    for (const phase of record.phases) {
      keys(phase, ["hold_id", "previous", "after"]);
      check(identifier(phase.hold_id) && !ids.has(phase.hold_id) && graphId(phase.previous) && graphId(phase.after) &&
        record.legs.some(leg => leg.kind === "release" && leg.hold_id === phase.hold_id));
      ids.add(phase.hold_id);
    }
  }
  if (record.contract && Object.hasOwn(record.contract, "components")) {
    const joined = joinedContract(record.contract.components);
    check(bundled && record.cycle === cycleId(joined) && same(record.contract, joined));
  } else if (Object.hasOwn(record, "contract")) {
    const { id, order, attempt, position, epoch: version, action, actors, unbounded } = record.contract;
    keys(record.contract, ["id", "order", "attempt", "position", "epoch", "action", "actors", "unbounded"]);
    check(bundled && graphId(id) && graphId(order) && epoch(attempt) && attempt > 0 &&
      epoch(position) && position < 64 && epoch(version) && version > 0 && typeof unbounded === "boolean" &&
      ["execute", "continue", "resume"].includes(action) && Array.isArray(actors) &&
      actors.length && actors.length <= 64 && actors.every(a => a.mode !== "app-self" && same(a, actorOf(a))) &&
      new Set(actors.map(a => a.signer)).size === actors.length &&
      new Set(actors.map(a => a.principal)).size === actors.length);
  }
  check(record.schema === schema && record.kind === "transfer-recording" && identifier(record.unit) &&
    graphId(record.tx_id) && graphId(record.digest) && publicKey(record.authority) && publicKey(record.operator) &&
    epoch(record.at) && signatureHex(record.output_signature) && same(record.policy, policyOf(record.policy)) &&
    same(record.parties, record.policy.parties));
  const { checkpoint, settlement } = record;
  keys(checkpoint, ["name", "target", "namespaceId", "claimId", "count", "tip"]);
  keys(settlement, ["seq", "hash"]);
  check(graphId(settlement.hash) && epoch(settlement.seq) && settlement.seq > 0 &&
    graphId(checkpoint.target) && epoch(checkpoint.count) && checkpoint.count >= settlement.seq &&
    checkpoint.name === checkpointName(record.unit, record.operator, checkpoint.count));
  const visible = record.visibility === "public";
  check(visible ? record.approval === null && same(record.postings, postings(record.postings)) :
    record.visibility === "withheld" && record.approval && record.postings === null);
  // Pre-policy projection vectors predate the signed receipt block. The
  // current shape is enforced again against that block during replay.
  check(Array.isArray(record.legs) && record.legs.length > 0 && record.legs.length <= 64);
  if (Object.hasOwn(record, "cycle")) {
    check(bundled && record.contract && record.cycle === cycleId(record.contract));
    checkCycle(record);
  } else if (bundled) checkBundle(record);
  else check(record.legs.every(item => same(item, leg(item, visible, record.unit, true))));
  const parties = [...new Set(record.legs.flatMap(item => [item.from, item.to]).filter(publicKey))];
  check(same(parties, record.parties));
  if (visible) checkPurchasePostings(record.legs, record.postings);
  const feeReversal = item => item.kind === "revocation" && item.from === "fees";
  if (!parties.length) check(record.legs.every(feeReversal));
  for (const item of record.legs.filter(feeReversal)) {
    check(record.policy.class === "C" && item.actor.mode === "direct" &&
      item.actor.signer === record.operator && identifier(item.actor.capability_id) && item.freeze_id === undefined);
  }
}

async function verifyProof(event, subject, action, signer) {
  check(await validEvent(event, subject, action) && event.record.seq > subject.settlement.seq);
  const { record, signature, late } = event.record.detail;
  check(record.account === signer && record.unit === subject.unit && record.tx_id === subject.tx_id &&
    record.digest === subject.digest && identifier(record.idempotency_key) && epoch(record.valid_until) &&
    event.record.at < record.valid_until && await verifies(signer, signature, action, record));
  if (action === "after") {
    check(subject.policy.class !== "C" && late === (event.record.at >= subject.policy.deadline));
    check(subject.policy.class === "B" ? graphId(record.next_intent) : record.next_intent === undefined);
  } else check(identifier(record.rationale));
  return record;
}

async function inspectEvents(report, record, current, now) {
  const { elements } = report;
  const seen = new Set();
  const contests = new Map(), ruled = new Set();
  const unique = event => {
    check(!seen.has(event.record.seq));
    seen.add(event.record.seq);
  };
  if (current.contests && current.appeals) {
    elements.contests = "broken";
    check(Array.isArray(current.contests) && current.contests.length <= record.parties.length &&
      Array.isArray(current.appeals) && current.appeals.length <= current.contests.length);
    for (const event of current.contests) {
      const party = event.record.detail.record.account;
      check(record.parties.includes(party) && !contests.has(party));
      await verifyProof(event, record, "contest", party);
      unique(event);
      contests.set(party, event);
    }
    for (const event of current.appeals) {
      const proof = await verifyProof(event, record, "appeal", record.operator);
      unique(event);
      check(identifier(proof.admin_id) && identifier(proof.capability_id) &&
        ["upheld", "denied"].includes(proof.decision) && !ruled.has(proof.contest_id) &&
        [...contests.values()].some(contest => contest.hash === proof.contest_id &&
          contest.record.seq < event.record.seq));
      ruled.add(proof.contest_id);
    }
    elements.contests = "verified";
    report.contested = contests.size > 0;
  }
  if (!current.receipts) return;
  elements.countersignatures = "broken";
  check(Array.isArray(current.receipts) && current.receipts.length === record.parties.length);
  let count = 0;
  for (const party of record.parties) {
    const item = current.receipts.find(receipt => receipt.account === party);
    const status = { account: party, evidence: "missing" };
    report.receipts.push(status);
    if (!item) continue;
    status.evidence = "broken";
    const event = item.evidence;
    const { deadline } = record.policy;
    try {
      check(item.contested === contests.has(party));
      if (event) {
        check(item.state === "signed");
        const proof = await verifyProof(event, record, "after", party);
        unique(event);
        count++;
        status.evidence = "verified";
        status.state = "signed";
        status.event = event.hash;
        status.late = event.record.detail.late;
        if (proof.next_intent) status.next_intent = proof.next_intent;
      } else {
        check(item.evidence === null && (record.policy.class === "C" ? item.state === "not-expected" :
          ["pending", "absent"].includes(item.state)));
        status.evidence = "unsigned";
        status.state = record.policy.class === "C" ? "not-expected" : now >= deadline ? "absent" : "pending";
      }
      status.contested = item.contested;
    } catch {
      status.evidence = "broken";
    }
  }
  if (report.receipts.some(item => item.evidence === "broken")) return;
  if (report.receipts.some(item => item.evidence === "missing")) {
    elements.countersignatures = "missing";
    return;
  }
  elements.countersignatures = count ? "verified" : "unsigned";
  const signed = new Set(report.receipts.filter(row => row.state === "signed").map(row => row.account));
  const label = n => n === 2 ? "both-signed" : n === 1 ? "one-signed" : n === 0 ? "unsigned" : null;
  report.legs = record.legs.map(({ from, to }) =>
    label([...new Set([from, to])].filter(id => signed.has(id)).length));
  report.counts = { signed: count, expected: record.policy.class === "C" ? 0 : record.parties.length };
  // Three or more parties can only be represented exactly by the individual
  // party statuses and leg labels, never by treating two as a quorum.
  report.countersignatures = record.parties.length > 2 && count > 1 ? null : label(count);
}

async function fetchProof(fn, ...args) {
  try { return structuredClone(await fn(...args)); } catch { return null; }
}

// resolve must read the operator's namespace independently. The operator
// and authority pins come from trusted public namespace evidence, never
// from the subject. lookup is the current authority verification response.
export async function verifyRecording(object, { unit, tx_id, authority, operator, resolve, lookup,
  now = Date.now() } = {}) {
  const elements = { content: "missing", authority: "missing", checkpoint: "missing", lookup: "missing",
    outputs: "missing", amounts: "missing", countersignatures: "missing", contests: "missing" };
  const report = { verified: false, elements, countersignatures: null, contested: null, receipts: [] };
  try {
    if (!object?.id || !object.file || !object.bytes) return report;
    elements.content = "broken";
    const { id, file, bytes } = structuredClone(object);
    check(bytes instanceof Uint8Array && bytes.length <= 512 << 10 && descriptor(file) === id &&
      file.format === "record" && file.kind === "file" && file.label === schema &&
      file.size === bytes.length && digest(bytes) === file.hash);
    const signed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    keys(signed, ["record", "signature"]);
    const { record, signature } = signed;
    shape(record);
    check(recordingObject(signed).id === id);
    elements.content = "verified";
    if (!authority || !operator || !unit || !tx_id) return report;
    elements.authority = "broken";
    check(record.authority === authority && record.operator === operator &&
      record.unit === unit && record.tx_id === tx_id && await verifies(authority, signature, "recording", record) &&
      same(record.approval, await approvalOf(record.approval, record)));
    elements.authority = "verified";
    const [checkpoint, current] = await Promise.all([
      fetchProof(resolve, record.checkpoint.name), fetchProof(lookup, unit, tx_id),
    ]);
    if (checkpoint) {
      elements.checkpoint = "broken";
      try {
        check(same(record.checkpoint, await checkpointOf(checkpoint, record)));
        elements.checkpoint = "verified";
      } catch { /* Preserve independently verifiable output and receipt evidence. */ }
    }
    if (!current || !current.recording) return report;
    elements.lookup = "broken";
    check(current.recording === id && current.digest === record.digest && same(current.policy, record.policy));
    elements.lookup = "verified";
    if (record.visibility === "withheld") {
      elements.outputs = "broken";
      check(current.visibility === "withheld" && !current.record && !current.outputs &&
        current.signature === record.output_signature);
      elements.outputs = elements.amounts = "withheld";
    } else if (current.record && current.signature) {
      elements.outputs = "broken";
      const original = current.record;
      check(original.tx_id === tx_id && original.unit === unit && original.authority === authority &&
        original.at === record.at && original.status === "settled" && current.signature === record.output_signature &&
        (!original.receipt || same(record.policy, original.receipt)) &&
        commitment("outputs", original) === record.digest &&
        await verifies(authority, current.signature, "outputs", original));
      if (record.phases || original.phases) {
        check(same(record.phases, original.phases));
        for (const phase of record.phases) {
          const leg = record.legs.find(item => item.kind === "release" && item.hold_id === phase.hold_id);
          const prior = await fetchProof(lookup, unit, phase.previous);
          if (!prior) {
            elements.outputs = "missing";
            return report;
          }
          const event = prior.receipts?.find(item => item.account === leg.from)?.evidence;
          check(event?.hash === phase.after && prior.record.unit === unit &&
            prior.record.tx_id === phase.previous && prior.record.authority === authority &&
            prior.record.status === "settled" && prior.record.receipt.class === "B" &&
            prior.record.receipt.parties.includes(leg.from) &&
            await verifies(authority, prior.signature, "outputs", prior.record));
          const subject = { unit, authority, tx_id: phase.previous, at: prior.record.at,
            policy: prior.record.receipt, digest: commitment("outputs", prior.record), settlement: { seq: 0 } };
          const proof = await verifyProof(event, subject, "after", leg.from);
          check(proof.next_intent === original.intent_hash && event.record.at <= original.at);
        }
      }
      check(original.cycle === record.cycle);
      if (Object.hasOwn(original, "contract") || Object.hasOwn(record, "contract"))
        check(same(record.contract, original.contract));
      if (Object.hasOwn(original, "bundle") || Object.hasOwn(record, "bundle")) {
        check(original.receipt?.class === "B" && record.bundle?.id === original.intent_hash &&
          same(record.bundle, original.bundle) &&
          same(record.postings, original.outputs));
      } else if (original.receipt) check(record.legs.every(item => same(item, leg(item, true, unit))));
      elements.outputs = "verified";
      elements.amounts = "broken";
      try {
        check(same(record.postings, postings(original.outputs)));
        checkPaymentAmounts(record, original);
        elements.amounts = "verified";
      } catch { /* The signed output set and party evidence can still be checked independently. */ }
    }
    check(epoch(now));
    await inspectEvents(report, record, current, now);
    report.verified = Object.values(elements).every(value => ["verified", "unsigned", "withheld"].includes(value));
  } catch {
    // No attacker-supplied values, names or payloads in an error report.
  }
  return report;
}
