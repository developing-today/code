// #32578. A step is the smallest scope that may actually settle. Nested
// all-atomic scopes have no internal settlement or resumption boundary.
import { cycleParts } from "./cycle-legs.mjs";
import { contractConditions, evaluateContractConditions } from "./contract-conditions.mjs";
import { isContractOrder } from "./contract-terms.mjs";
import { commitment } from "./signing.mjs";
import { graphId } from "./evidence.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const freeze = Object.freeze;
const check = ok => requireLedger(ok, "invalid-contract-stage");
const natural = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const templates = new WeakSet();

function field(input, name) {
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}
function list(input, copy) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype &&
    input.length > 0 && input.length <= 64 && Reflect.ownKeys(input).length === input.length + 1);
  return freeze(Array.from({ length: input.length }, (_, i) => copy(field(input, i))));
}
function fields(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype &&
    Reflect.ownKeys(input).every(name => names.includes(name)));
  return Object.fromEntries(Reflect.ownKeys(input).map(name => {
    const value = field(input, name);
    check(value !== undefined);
    return [name, value];
  }));
}

function partition(template) {
  const steps = [];
  function visit(node, path, parent) {
    let group = parent;
    if (!group && (node.ops || node.mode === "all-atomic")) {
      group = { position: steps.length, path, stages: [] };
      steps.push(group);
    }
    if (node.ops) group.stages.push(freeze({ ...node, path }));
    else node.stages.forEach((child, i) => visit(child, freeze([...path, i]), group));
  }
  visit(template, freeze([]), null);
  for (const step of steps) {
    // Apply the actual LedgerCore batch bound to each atomic submission,
    // even if a nested template puts a single leg in every leaf.
    cycleParts(step.stages.flatMap(stage => stage.ops));
    freeze(step.stages);
    freeze(step);
  }
  return freeze(steps);
}

// Bound both signed nesting and total leaves, in addition to the operation
// bound per application. Reconstruct canonical, deeply immutable plain data.
export function stageTemplate(template, options = {}) {
  let leaves = 0;
  function unit(input, depth) {
    check(depth <= 3);
    const { mode = "stage-atomic", stages } = fields(input, ["mode", "stages"]);
    check(mode === "stage-atomic" || mode === "all-atomic");
    return freeze({ mode, stages: list(stages, item => {
      check(item && typeof item === "object");
      if (!Object.hasOwn(item, "ops")) return unit(item, depth + 1);
      check(++leaves <= 64);
      const value = fields(item, ["ops", "conditions", "executors", "threshold"]);
      const leaf = { ops: cycleParts(value.ops), conditions: contractConditions(value.conditions, options) };
      if (Object.hasOwn(value, "executors") || Object.hasOwn(value, "threshold")) {
        leaf.executors = list(value.executors, key => { check(publicKey(key)); return key; });
        leaf.threshold = value.threshold;
        check(natural(leaf.threshold) && leaf.threshold > 0 && leaf.threshold <= leaf.executors.length &&
          new Set(leaf.executors).size === leaf.executors.length);
      }
      return freeze(leaf);
    }) });
  }
  const result = unit(template, 1);
  partition(result);
  templates.add(result);
  return result;
}

export function stagePlan(template, options) {
  return partition(templates.has(template) ? template : stageTemplate(template, options));
}

function prepareChecks(order, step, at, totals, rate) {
  const executors = order.actors.map(actor => actor.principal);
  const checks = [], staged = [];
  const unit = order.terms.unit;
  let failed = false, closed = false;
  function evaluate(index) {
    check(!closed && !failed && index === checks.length && index < step.stages.length);
    const leaf = step.stages[index];
    const legs = leaf.ops.map(op => ({ ...op, unit: op.unit ?? unit }));
    const state = { at, executors, totals: [...totals, ...staged], legs, rate };
    const global = evaluateContractConditions(order.terms.conditions, state);
    const local = evaluateContractConditions(leaf.conditions, state);
    checks.push(freeze({ path: leaf.path, contract: global.inputs, stage: local.inputs }));
    failed = !global.ok || !local.ok;
    if (!failed) staged.push(...legs);
    return !failed;
  }
  function finish(result) {
    closed = true;
    if (result.failure) {
      check(["leg", "condition"].includes(result.failure) && identifier(result.reason) &&
        failed === (result.failure === "condition") && natural(result.index) && result.index + 1 === checks.length);
    } else {
      check(!failed && checks.length === step.stages.length && graphId(result.transaction) &&
        graphId(result.digest) && typeof result.commit === "function");
    }
    return freeze(checks);
  }
  return { evaluate, finish, staged, checks };
}

// The book, this driver and the prepared ledger write share one storage
// lane. prepare() may await proofs/signatures but must have no effects.
// It must call step.check(i) once immediately BEFORE staging leaf i and
// halt on its first false result or leg failure. A thrown infrastructure
// error leaves the order retryable. Only commit() may move assets.
export class ContractStages {
  #storage; #prepare; #rate; #now;
  #validating = new Map();
  constructor(storage, { prepare, rate, now = Date.now }) {
    check(typeof prepare === "function" && typeof now === "function");
    this.#storage = storage;
    this.#prepare = prepare;
    this.#rate = rate;
    this.#now = now;
    this.#sql(`CREATE TABLE IF NOT EXISTS contract_stage_outputs(
      contract TEXT NOT NULL, attempt INTEGER NOT NULL, position INTEGER NOT NULL,
      tx_id TEXT NOT NULL UNIQUE, digest TEXT NOT NULL,
      PRIMARY KEY(contract,attempt,position))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS contract_stage_totals(
      contract TEXT NOT NULL, unit TEXT NOT NULL, sender TEXT NOT NULL, amount TEXT NOT NULL,
      PRIMARY KEY(contract,unit,sender))`);
    for (const op of ["UPDATE", "DELETE"])
      this.#sql(`CREATE TRIGGER IF NOT EXISTS retain_stage_outputs_${op} BEFORE ${op} ON contract_stage_outputs
        BEGIN SELECT RAISE(ABORT,'immutable contract settlement'); END`);
  }

  #sql(query, ...args) { return this.#storage.sql.exec(query, ...args).toArray(); }

  totals(contract) {
    check(graphId(contract));
    return freeze(this.#sql(`SELECT unit,sender AS "from",amount FROM contract_stage_totals
      WHERE contract=? ORDER BY unit,sender`, contract).map(freeze));
  }

  #settle(order, prepared, legs) {
    const { contract, attempt, index } = order;
    if (prepared.commit) {
      const committed = prepared.commit();
      check(committed === undefined || committed === true);
    }
    this.#sql("INSERT INTO contract_stage_outputs VALUES(?,?,?,?,?)",
      contract, attempt, index, prepared.transaction, prepared.digest);
    for (const { unit, from, amount, kind } of legs) {
      if (kind === "object-transfer") continue;
      const previous = this.#sql("SELECT amount FROM contract_stage_totals WHERE contract=? AND unit=? AND sender=?",
        contract, unit, from)[0];
      const total = String(BigInt(previous?.amount ?? "0") + BigInt(amount));
      this.#sql(`INSERT INTO contract_stage_totals VALUES(?,?,?,?)
        ON CONFLICT(contract,unit,sender) DO UPDATE SET amount=excluded.amount`, contract, unit, from, total);
    }
  }

  // A signed stop may interrupt a stage-atomic child while its enclosing
  // all-atomic unit is still being validated. No extra arming scope or
  // partial settlement exists. Losing the process also loses these pure
  // validations, so this read-only hint must not outlive the preparation.
  inFlight(contract) {
    const pending = this.#validating.get(contract);
    if (!pending?.path) return null;
    const { id: order, epoch, index, attempt } = pending.order;
    return freeze({ order, epoch, index, attempt, path: pending.path });
  }

  async apply(order) {
    check(isContractOrder(order) && order.current() === true);
    const id = order.contract;
    requireLedger(!this.#validating.has(id), "contract-busy");
    const pending = { order, path: null };
    this.#validating.set(id, pending);
    try {
      return await this.#apply(order, pending);
    } finally {
      this.#validating.delete(id);
    }
  }

  async #apply(order, pending) {
    const { contract, attempt, index: position, actors, terms } = order;
    const plan = stagePlan(terms.template, { platformRate: () => true });
    const at = this.#now();
    check(graphId(contract) && natural(at) && natural(attempt) && attempt > 0 &&
      natural(position) && position < plan.length);
    const { stages, path } = plan[position];
    const state = prepareChecks(order, plan[position], at, this.totals(contract), this.#rate);
    function checkLeaf(i) {
      pending.path = null;
      if (!state.evaluate(i)) return false;
      let node = terms.template, contained = false;
      for (const child of stages[i].path) {
        if (node.mode === "all-atomic") contained = true;
        else if (contained && node.stages.length > 1) pending.path = stages[i].path;
        node = node.stages[child];
      }
      return true;
    }
    const step = freeze({ contract, attempt, position, stages, actors, at, order, unit: terms.unit, check: checkLeaf });
    const result = await this.#prepare(step);
    pending.path = null;
    check(result && typeof result.current === "function");
    const checks = state.finish(result);
    const failed = !!result.failure, more = position + 1 < plan.length;
    const event = freeze({
      stage: position, next: !failed && more ? position + 1 : null,
      outcome: failed ? "failed" : more ? "advanced" : "settled",
      kind: failed ? result.failure : null, reason: failed ? result.reason : null,
      output: failed ? null : result.digest,
      inputs: freeze({ at, attempt, position, path: failed ? stages[result.index].path : path,
        transaction: failed ? null : result.transaction, checks }),
    });
    const committed = this.#storage.transactionSync(() => {
      requireLedger(order.current() === true && result.current() === true, "stale-contract-order");
      if (!failed) this.#settle(order, result, state.staged);
      const head = order.commit(event);
      check(head && typeof head.then !== "function");
      return head;
    });
    // A durable cross-unit decision is the settlement point. Finish
    // delivery before the next stage can observe any account.
    if (!failed && result.deliver) await result.deliver();
    return committed;
  }

  // Each signature names the frontier it joins. Validate one ordered
  // batch, while charging each contract only its own turnover.
  async joined(orders) {
    const at = this.#now();
    check(natural(at) && orders.length >= 2 && orders.length <= 64 &&
      new Set(orders.map(order => order.contract)).size === orders.length);
    const leaves = [], owners = [];
    const rows = orders.map(order => {
      check(isContractOrder(order) && order.current() && !this.#validating.has(order.contract));
      const plan = stagePlan(order.terms.template, { platformRate: () => true });
      const step = plan[order.index];
      const state = prepareChecks(order, step, at, this.totals(order.contract), this.#rate);
      const pending = { order, path: null };
      for (const [index, leaf] of step.stages.entries()) {
        const ops = freeze(leaf.ops.map(op => freeze({ ...op, unit: op.unit ?? order.terms.unit })));
        leaves.push(freeze({ ...leaf, ops, origin: order.contract }));
        owners.push({ pending, state, index });
      }
      return { order, pending, state, more: order.index + 1 < plan.length };
    });
    for (const { pending, order } of rows) this.#validating.set(order.contract, pending);
    try {
      let checked = 0;
      const result = await this.#prepare(freeze({ orders, contract: orders[0].contract,
        stages: freeze(leaves), at, unit: orders[0].terms.unit, check: index => {
          check(index === checked++ && index < leaves.length);
          const { state, pending, index: local } = owners[index];
          for (const row of rows) row.pending.path = null;
          let node = pending.order.terms.template, inside = false;
          for (const child of leaves[index].path) {
            if (node.mode === "all-atomic") inside = true;
            else if (inside && node.stages.length > 1) pending.path = leaves[index].path;
            node = node.stages[child];
          }
          return state.evaluate(local);
        } }));
      const failed = !!result.failure;
      check(failed ? checked === result.index + 1 && ["leg", "condition"].includes(result.failure) :
        checked === leaves.length && graphId(result.digest) && graphId(result.transaction));
      const outcomes = this.#storage.transactionSync(() => {
        requireLedger(orders.every(order => order.current()) && result.current(), "stale-contract-order");
        if (!failed) check(result.commit() === true);
        return rows.map(({ order, state, more }) => {
          if (!failed) this.#settle(order, { transaction: commitment("joined-settlement",
            { contract: order.contract, cycle: result.transaction }), digest: result.digest }, state.staged);
          return order.commit({ stage: order.index, next: !failed && more ? order.index + 1 : null,
            outcome: failed ? "failed" : more ? "advanced" : "settled",
            kind: failed ? result.failure : null, reason: failed ? result.reason : null,
            output: failed ? null : result.digest,
            inputs: { at, attempt: order.attempt, position: order.index, checks: state.checks,
              path: failed ? leaves[result.index].path : [], failedContract: failed ? leaves[result.index].origin : null,
              transaction: failed ? null : result.transaction } });
        });
      });
      if (!failed) await result.deliver();
      return outcomes;
    } finally {
      for (const order of orders) this.#validating.delete(order.contract);
    }
  }

  async run(order, book) {
    const head = await this.apply(order);
    return this.#continue(head, book, order.contract);
  }

  // Automatic continuation is only for a still-running per-unit order.
  // A stopped/failed execution needs the book's signed resume command
  // and receipt over prior outputs. Recovery cannot create a new attempt.
  async recover(book, id) {
    return this.#continue(book.head(id), book, id);
  }

  async #continue(head, book, id) {
    while (head.status === "partially-executed" && head.running && head.terms.scope === "per-unit") {
      const order = book.continue(id);
      check(isContractOrder(order) && order.action === "continue" && order.index === head.index &&
        order.contract === id);
      head = await this.apply(order);
    }
    return head;
  }
}
