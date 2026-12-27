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

function permission(canReadBalance, reader, unit, owner) {
  try { return canReadBalance?.(reader, unit, owner) === true; }
  catch { return false; }
}

function wallets(keys, reader, unit, { canReadBalance, account }) {
  const rows = new Map();
  for (const owner of keys) {
    if (!permission(canReadBalance, reader, unit, owner)) continue;
    try {
      const row = account(unit, owner);
      if (row?.id !== owner) continue;
      rows.set(owner, { available: amountOf(row.available, true), frozen: !!row.frozen_by });
    } catch { /* Missing or unreadable state is indeterminate. */ }
  }
  // Access can be withdrawn during another lookup. Drop the entire
  // wallet before deriving even a pass/fail bit from its opening balance.
  for (const owner of rows.keys())
    if (!permission(canReadBalance, reader, unit, owner)) rows.delete(owner);
  return rows;
}

function move(row, delta) {
  if (!row) return "unchecked";
  if (delta < 0n && row.frozen) return "fail";
  try { row.available = amountOf(String(row.available + delta), true); }
  catch { return "fail"; }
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
// distinct read, even for the caller. object checks exact bytes, title and
// authority. The proposed executor set tests windows, never grants rights.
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
  const conditions = [], pending = [], keys = new Set();
  const components = plan.flatMap(step => step.stages.flatMap(leaf => leaf.ops.map(op => ({ ...op, unit }))));
  const context = { at, executors, signers: options.signers, components, halt: state.halt, resumes: state.resumes,
    receipts: state.receipts.map(row => row.signer) };
  const denied = (components.length > 1 && contractDenied(terms.denials, { ...context, action: "combine" })) ||
    (!!state.halt && contractDenied(terms.denials, { ...context, action: "resume" }));
  // Evaluate the hypothetical signed prefix, never a prefix sampled by
  // hidden wallet success. All-atomic groups pay the flat fee only once.
  for (const step of plan.slice(state.index)) {
    const quote = scope === "conditions" ? null : feeCheck(fees);
    for (const { ops, path, conditions: rules } of step.stages) {
      const legs = ops.map(op => ({ ...op, unit }));
      const data = { at, executors, totals, legs, rate };
      const global = evaluateContractConditions(terms.conditions, data);
      const local = evaluateContractConditions(rules, data);
      conditions.push(freeze({ position: step.position, path, status: pass(global.ok && local.ok),
        contract: global.inputs, stage: local.inputs }));
      totals.push(...legs);
      if (scope === "conditions") continue;
      for (const [index, op] of ops.entries()) {
        const own = reader === op.from || reader === op.to;
        const part = { position: step.position, path, index, kind: op.kind, own };
        if (op.kind === "object-transfer") {
          if (scope === "all" || own) pending.push({ part, op, status: objectCheck(object, unit, op) });
          continue;
        }
        const amount = amountOf(op.amount), cost = amountOf(op.fee, true);
        const fee = quote(amount, cost);
        if (!own && scope === "own") continue;
        for (const key of [op.from, op.to]) if (scope === "all" || key === reader) keys.add(key);
        pending.push({ part, op, amount, cost, fee });
      }
    }
  }
  const balances = wallets(keys, reader, unit, options);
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
    const balance = blocked ? "unchecked" : move(balances.get(op.from), -amount);
    const credit = blocked || balance === "fail" || fee === "fail" ?
      "unchecked" : move(balances.get(op.to), amount - cost);
    const checks = scope === "own" ? [reader === op.from ? balance : credit, fee] : [balance, credit, fee];
    if (checks.includes("fail")) blocked = true;
    return freeze({ ...part, balance, credit, fee, status: combine(checks) });
  });
  const status = combine([pass(!denied), scope === "own" && !parts.length ? "unchecked" : "pass",
    ...conditions.map(c => c.status), ...parts.map(p => p.status)]);
  return freeze({ contract: id, head, unit, at, scope, status, denied, executors,
    conditions: freeze(conditions), parts: freeze(parts) });
}
