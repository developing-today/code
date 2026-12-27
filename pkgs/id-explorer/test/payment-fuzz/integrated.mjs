// #32587. Synchronous private fixtures at the boundary immediately after
// signature verification. No wall clock, host storage or signing services.
// Transaction planning, staging, predicates, liveness and receipt classes
// come from the same modules used in the authority and contract host.
import { contractDenials, contractDenied, evaluateContractConditions, liveExecutor }
  from "../../src/payments/contract-conditions.mjs";
import { stagePlan } from "../../src/payments/contract-stages.mjs";
import { cycleUnits } from "../../src/payments/cycle-legs.mjs";
import { receiptPolicy } from "../../src/payments/evidence.mjs";
import { commitment } from "../../src/payments/signing.mjs";
import { LedgerError, stage } from "../../src/payments/stage.mjs";

export { generateIntegrated, integratedClasses } from "./integrated-cases.mjs";

const [a, b, c] = ["1", "2", "3"].map(digit => digit.repeat(64));
const slots = [[a, b, c], [a, b, c], ["fees", "issuance", "revoked"]];
const feePolicy = { bps: 0, flat: "0" };
const receipt = { receipt_ms: 50 };
const unlinked = "content/raw-blake3-256." + "0".repeat(64);

function wallets(opening, phases) {
  let position = 0;
  const books = {};
  for (const unit of ["u", "v"]) {
    const accounts = new Map(), holds = new Map(), history = new Map();
    const view = { account: id => accounts.get(id), hold: id => holds.get(id), transaction: id => history.get(id) };
    books[unit] = { accounts, holds, history, view };
  }
  function each(fn) {
    return slots.flatMap((ids, i) => ids.map(id => fn(books[i === 1 ? "v" : "u"], id)));
  }
  each(({ accounts }, id) => accounts.set(id, { available: opening[position++], held: "0" }));
  const balances = () => each(({ accounts }, id) => accounts.get(id).available);
  function batch(event) {
    const staged = new Map();
    const tx = event.reference ?? unlinked;
    function add(unit, more) {
      const ops = [...(staged.get(unit)?.ops ?? []), ...more];
      const fees = event.fee ? { bps: 0, flat: event.fee } : feePolicy;
      const write = stage(ops, books[unit].view, event.at, fees, tx);
      staged.set(unit, { ops, write });
    }
    return {
      add,
      // Recheck bounded per-unit prefixes at every nested leaf. The write
      // sets are isolated until all currencies and conditions succeed.
      contingent(legs) {
        for (const [unit, ops] of cycleUnits(legs, "u")) add(unit, ops);
      },
      commit() {
        for (const [unit, { ops, write }] of staged) {
          const book = books[unit];
          for (const [id, account] of write.accounts) book.accounts.set(id, account);
          for (const [id, hold] of write.holds) book.holds.set(id, hold);
          if (event.reference) book.history.set(tx, { tx_id: tx, status: "settled", instruments: write.instruments });
          const policy = receiptPolicy(ops, event.at, receipt);
          phases.push([event.id, unit, policy.class, policy.deadline]);
        }
        return "settled";
      },
    };
  }
  return { batch, snapshot: () => ({ balances: balances(), held: books.u.accounts.get(b).held,
    frozen: !!books.u.accounts.get(b).frozen_by }) };
}

function settle(work) {
  try { return work(); } catch (error) {
    if (!(error instanceof LedgerError)) throw error;
    return error.message;
  }
}

function charge(rows, result) {
  for (const counters of rows) {
    counters[0]++;
    if (result === "settled") counters[1]++;
    else if (result === "condition") counters[2]++;
    else if (result !== "stopped") counters[3]++;
  }
  return result;
}

function cycle(input, books, counts) {
  counts.push([0, 0, 0, 0]);
  return event => {
    const step = books.batch(event);
    if (event.id !== "ring") {
      step.add("u", [input.rival]);
      return step.commit();
    }
    return charge(counts, settle(() => {
      step.contingent(input.operations);
      return step.commit();
    }));
  };
}

function resume(input, books, counts) {
  const plan = stagePlan(input.template), rules = contractDenials(input.denials);
  const totals = [];
  let position = 0, resumes = 0, halt = null;
  counts.push([0, 0, 0, 0]);
  return event => {
    if (event.transfer) {
      const step = books.batch(event);
      step.add("u", [event.transfer]);
      return step.commit();
    }
    if (position === plan.length) return "exhausted";
    const context = { at: event.at, executors: [input.actor] };
    if (halt) {
      const proof = event.receipt;
      if (proof?.signer !== input.actor || proof.through !== position || proof.next !== "resume") return "receipt";
      if (contractDenied(rules, { ...context, action: "resume", halt, resumes, receipts: [proof.signer] }))
        return "denied";
      resumes++;
    }
    const result = settle(() => {
      while (position < plan.length) {
        if (event.stop && position) return "stopped";
        const step = books.batch(event), staged = [];
        for (const leaf of plan[position].stages) {
          const legs = leaf.ops;
          if (!evaluateContractConditions(leaf.conditions, { ...context, legs, totals: [...totals, ...staged] }).ok)
            return "condition";
          step.contingent(legs);
          staged.push(...legs);
        }
        step.commit();
        totals.push(...staged);
        position++;
      }
      return "settled";
    });
    halt = result === "stopped" ? "stopped" : result !== "settled" ? "failed" : null;
    return charge(counts, result);
  };
}

function join(input, books, counts) {
  const revoked = new Set(), held = new Set();
  const groups = [input.left, input.right].map(template => stagePlan(template)[0].stages);
  const [root, child] = input.grants;
  const chain = [{ grant: { ...root, parent: null }, signature: "synthetic-parent" }];
  chain.push({ grant: { ...child, parent: commitment("grant", chain[0].grant) }, signature: "synthetic-child" });
  const actor = { mode: "delegated", principal: root.issuer, signer: child.delegate,
    capability_id: child.id, chain_hash: commitment("chain", chain) };
  const deny = contractDenials(chain.flatMap(row => row.grant.deny ?? []));
  const active = grant => !revoked.has(grant.id);
  const components = groups[1].flatMap(row => row.ops.map(op => ({ ...op, contract: input.peer })));
  counts.push([0, 0, 0, 0], [0, 0, 0, 0]);
  return event => {
    if (event.revoke) { revoked.add(event.revoke); return "revoked"; }
    if (event.by === actor.signer && !liveExecutor({ actor, chain, active, at: event.at })) return "delegation";
    held.add(event.by === actor.signer ? actor.principal : event.by);
    if (held.size < input.threshold) return "held";
    const context = { at: event.at, executors: [...held] };
    if (contractDenied(deny, { ...context, action: "combine", components })) return "denied";
    return charge(counts, settle(() => {
      const step = books.batch(event);
      for (const group of groups) {
        const totals = [];
        for (const leaf of group) {
          const legs = leaf.ops;
          const rate = (base, quote, source) => base === "u" && quote === "v" && source.desk === "seller" ?
            input.rate : null;
          if (!evaluateContractConditions(leaf.conditions, { ...context, legs, rate, totals }).ok) return "condition";
          step.contingent(legs);
          totals.push(...legs);
        }
      }
      return step.commit();
    }));
  };
}

function revoke(input, books) {
  return event => {
    const step = books.batch(event);
    step.add("u", event.ops);
    return step.commit();
  };
}

export function simulateIntegrated(input) {
  const counts = [], phases = [], journal = [];
  const books = wallets(input.opening, phases);
  const dispatch = { cycle, resume, join, revoke }[input.scenario](input, books, counts);
  const schedule = input.events.slice().sort((a, b) => a.at - b.at || a.rank - b.rank);
  for (const event of schedule) journal.push([event.id, settle(() => dispatch(event))]);
  return { ...books.snapshot(), counts, phases, journal };
}
