// #32578. A template preview is never an execution order. No approval,
// reservation, address lookup or read may be inferred from spend rights.
import { contractDenied, evaluateContractConditions } from "./contract-conditions.mjs";
import { stagePlan } from "./contract-stages.mjs";
import { amountOf, publicKey, requireLedger } from "./stage.mjs";

const freeze = Object.freeze;
const check = ok => requireLedger(ok, "contract-preview-unavailable");
const pass = ok => ok ? "pass" : "fail";
const combine = rows => rows.includes("fail") ? "fail" : rows.includes("unchecked") ? "unchecked" : "pass";
const clock = at => Number.isSafeInteger(at) && at >= 0 && !Object.is(at, -0);
// Unit and reservation identifiers exclude the separator.
const slot = (unit, key) => unit + "/" + key;

function permission(canReadBalance, reader, unit, owner) {
  try { return canReadBalance?.(reader, unit, owner) === true; }
  catch { return false; }
}

function wallets(keys, reader, contract, { canReadBalance, account, hold }) {
  const rows = new Map();
  for (const [key, { unit, owner, prior }] of keys) {
    if (!permission(canReadBalance, reader, unit, owner)) continue;
    try {
      const row = account(unit, owner);
      if (row?.id !== owner || (row.unit !== undefined && row.unit !== unit)) continue;
      const wallet = { available: amountOf(row.available, true), frozen: !!row.frozen_by, prior: new Map() };
      if (row.held !== undefined) wallet.held = amountOf(row.held, true);
      rows.set(key, wallet);
      for (const id of prior) {
        if (!permission(canReadBalance, reader, unit, owner)) break;
        const value = hold?.(unit, id, owner, reader, contract);
        if (value?.contract !== contract || value.owner !== owner || value.hold_id !== id || value.custodian !== owner ||
            (value.unit !== undefined && value.unit !== unit) || value.order_id || value.exchange_id ||
            !clock(value.expires) || !publicKey(value.beneficiary) ||
            !["refund", "release"].includes(value.on_expiry)) continue;
        wallet.prior.set(id, { owner, beneficiary: value.beneficiary, state: value.state,
          expires: value.expires, on_expiry: value.on_expiry, remaining: amountOf(value.remaining, true) });
      }
    } catch { /* Missing or unreadable state is indeterminate. */ }
  }
  // Access can be withdrawn during another lookup. Drop the entire
  // wallet before deriving even a pass/fail bit from its opening balance.
  for (const key of rows.keys()) {
    const { unit, owner } = keys.get(key);
    if (!permission(canReadBalance, reader, unit, owner)) rows.delete(key);
  }
  return rows;
}

function move(row, delta, field = "available") {
  if (row?.[field] === undefined) return "unchecked";
  if (field === "available" && delta < 0n && row.frozen) return "fail";
  try { row[field] = amountOf(String(row[field] + delta), true); }
  catch { return "fail"; }
  return "pass";
}

function reservation(op, unit, amount, wallet, held, at) {
  const key = slot(unit, op.hold_id);
  if (op.kind === "hold") {
    if (held.has(key) || op.expires <= at) return "fail";
    held.set(key, { owner: op.from, beneficiary: op.to, state: "open",
      remaining: amount, expires: op.expires, on_expiry: op.on_expiry });
    return "pass";
  }
  const prior = held.get(key) ?? wallet?.prior.get(op.hold_id);
  if (!prior) return "unchecked";
  if (prior.owner !== op.from || prior.beneficiary !== op.to || prior.state !== "open" ||
      amount > prior.remaining || (at >= prior.expires &&
        (prior.on_expiry !== "release" || amount !== prior.remaining))) return "fail";
  prior.remaining -= amount;
  held.set(key, prior);
  return "pass";
}

function feeCheck(fees) {
  if (!fees) return () => "unchecked";
  const { bps, flat } = fees;
  check(Number.isInteger(bps) && bps >= 0 && bps <= 10_000);
  let once = amountOf(flat, true);
  return (amount, fee) => {
    const expected = amount * BigInt(bps) / 10_000n + once;
    once = 0n;
    return pass(expected === fee);
  };
}

function objectCheck(object, unit, op) {
  try {
    const result = object(unit, op);
    return typeof result === "boolean" ? pass(result) : "unchecked";
  } catch { return "unchecked"; }
}

// Host-only synchronous inputs. account(unit, owner) returns a trusted
// LedgerCore account after canReadBalance(reader, unit, owner) grants a
// distinct read, even for the caller. hold(unit,id,owner,reader,contract)
// returns a prior personal hold with its authoritative cycle-hold contract
// link. Unknown or unrelated links are unchecked. fees(unit) selects each currency's
// own quote. A static quote covers only the default unit. object checks
// bytes, title and authority. Proposed executors never grant rights.
export function previewContract(book, stages, id, reader, options = {}) {
  const { now = Date.now, rate, object, fees, scope = "all" } = options;
  check(publicKey(reader) && ["all", "own", "conditions"].includes(scope));
  // view() sweeps expirations. inspect() verifies the member and head
  // without writing either the contract or its held orders.
  const state = book.inspect(id, reader);
  const { terms, head } = state;
  const { unit } = terms;
  const at = now();
  const live = time => clock(time) && (terms.expires === null || time < terms.expires);
  check(live(at) && ["draft", "armed", "partially-executed"].includes(state.status));
  const declared = terms.executors.map(e => e.principal);
  check(Array.isArray(options.executors ?? declared));
  const executors = freeze([...(options.executors ?? declared)]);
  check(executors.length && new Set(executors).size === executors.length &&
    executors.every(key => declared.includes(key)));
  const plan = stagePlan(terms.template, { platformRate: () => true });
  check(state.index < plan.length);
  const totals = [...stages.totals(id)];
  const conditions = [], pending = [], keys = new Map(), opened = new Set();
  const scoped = op => ({ ...op, unit: op.unit ?? unit });
  const components = plan.flatMap(step => step.stages.flatMap(leaf => leaf.ops.map(scoped)));
  const context = { at, executors, signers: options.signers, components, halt: state.halt, resumes: state.resumes,
    receipts: state.receipts.map(row => row.signer) };
  const denied = (components.length > 1 && contractDenied(terms.denials, { ...context, action: "combine" })) ||
    (!!state.halt && contractDenied(terms.denials, { ...context, action: "resume" }));
  // Evaluate the hypothetical signed prefix, never a prefix sampled by
  // hidden wallet success. All-atomic groups pay the flat fee only once.
  for (const step of plan.slice(state.index)) {
    const quotes = new Map();
    for (const { ops, path, conditions: rules } of step.stages) {
      const legs = ops.map(scoped);
      const data = { at, executors, totals, legs, rate };
      const global = evaluateContractConditions(terms.conditions, data);
      const local = evaluateContractConditions(rules, data);
      conditions.push(freeze({ position: step.position, path, status: pass(global.ok && local.ok),
        contract: global.inputs, stage: local.inputs }));
      totals.push(...legs);
      if (scope === "conditions") continue;
      for (const [index, op] of ops.entries()) {
        const own = reader === op.from || reader === op.to;
        const currency = op.unit ?? unit;
        const part = { position: step.position, path, index, unit: currency, kind: op.kind, own };
        if (op.kind === "object-transfer") {
          if (scope === "all" || own) pending.push({ part, op, status: objectCheck(object, currency, op) });
          continue;
        }
        const amount = amountOf(op.amount), cost = amountOf(op.fee ?? "0", true);
        let fee = null;
        if (op.kind === "transfer") {
          if (!quotes.has(currency)) {
            try {
              const policy = typeof fees === "function" ? fees(currency) : currency === unit ? fees : null;
              quotes.set(currency, feeCheck(policy));
            } catch { quotes.set(currency, feeCheck(null)); }
          }
          fee = quotes.get(currency)(amount, cost);
        }
        if (!own && scope === "own") continue;
        if (op.kind === "hold") opened.add(slot(currency, op.hold_id));
        for (const owner of op.kind === "hold" ? [op.from] : [op.from, op.to]) {
          if (scope === "own" && owner !== reader) continue;
          const key = slot(currency, owner);
          if (!keys.has(key)) keys.set(key, { owner, unit: currency, prior: new Set() });
          if (owner === op.from && op.kind === "release" && !opened.has(slot(currency, op.hold_id)))
            keys.get(key).prior.add(op.hold_id);
        }
        pending.push({ part, op, amount, cost, fee });
      }
    }
  }
  const balances = wallets(keys, reader, id, options), held = new Map();
  check(book.inspect(id, reader).head === head && live(now()));
  // Keep validation independent of inaccessible balances. A visible leg
  // can spend a prior leg's signed net output conditionally. A known
  // invalid transfer cannot supply funds for a later part.
  let blocked = false;
  const parts = pending.map(({ part, op, amount, cost, fee, status }) => {
    if (op.kind === "object-transfer") {
      if (status === "fail") blocked = true;
      return freeze({ ...part, balance: null, credit: null, fee: null, status });
    }
    const payer = balances.get(slot(part.unit, op.from));
    const target = balances.get(slot(part.unit, op.to));
    const hold = op.kind === "transfer" ? null : blocked ? "unchecked" :
      reservation(op, part.unit, amount, payer, held, at);
    const balance = blocked || hold === "fail" || (op.kind === "release" && hold === "unchecked") ?
      "unchecked" : move(payer, -amount, op.kind === "release" ? "held" : "available");
    const credit = blocked || balance === "fail" || fee === "fail" || hold === "fail" ? "unchecked" :
      op.kind === "hold" ? move(payer, amount, "held") : move(target, amount - cost);
    const checks = scope === "own" ? [reader === op.from ? balance : credit, fee] : [balance, credit, fee];
    if (hold) checks.push(hold);
    if (op.kind === "hold" && reader === op.from) checks.push(credit);
    if (checks.includes("fail")) blocked = true;
    return freeze({ ...part, balance, credit, fee, ...(hold && { hold }), status: combine(checks) });
  });
  const status = combine([pass(!denied), scope === "own" && !parts.length ? "unchecked" : "pass",
    ...conditions.map(c => c.status), ...parts.map(p => p.status)]);
  return freeze({ contract: id, head, unit, at, scope, status, denied, executors,
    conditions: freeze(conditions), parts: freeze(parts) });
}
