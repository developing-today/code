// #32578. Private, single-authority journal. The stage driver commits the
// order inside the very same synchronous SQL transaction as its movements.
// No credential, counter or frontier is consumed by preparing that work.
import { graphRecord } from "../namespace-registry.mjs";
import { contractConditions, contractDenials, contractDenied, evaluateContractConditions,
  liveExecutor, verifyExecutor } from "./contract-conditions.mjs";
import { stagePlan, stageTemplate } from "./contract-stages.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const authorized = new WeakSet();
export const isContractOrder = order => authorized.has(order);
const check = (ok, message = "invalid-contract") => requireLedger(ok, message);
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const natural = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const positive = n => natural(n) && n > 0;
const finite = (expiry, at) => expiry === null || (positive(expiry) && expiry > at);
const live = state => ["armed", "partially-executed"].includes(state.status);
const bounded = ["successes", "conditionFailures", "legFailures", "attempts"];
const exhausted = s => bounded.some(k => s.terms.limits[k] !== null && s.counters[k] >= s.terms.limits[k]);
const unique = array => [...new Set(array)];
const principal = signed => signed.record.actor.principal;
const proofs = rows => rows.map(r => r.signed);

// Capture a closed, bounded tree once, before any asynchronous signature
// check. Do not invoke accessors, absorb hidden keys, or elide array holes.
function snapshot(input) {
  let remaining = 65536;
  function take(v, depth) {
    check(depth <= 32 && --remaining >= 0);
    if (typeof v === "string") { check(v.length <= 65536); return v; }
    if (v === null || typeof v === "boolean" || (Number.isSafeInteger(v) && !Object.is(v, -0))) return v;
    const array = Array.isArray(v);
    check(v && typeof v === "object" &&
      Object.getPrototypeOf(v) === (array ? Array.prototype : Object.prototype));
    const names = Reflect.ownKeys(v);
    const get = key => {
      const d = Object.getOwnPropertyDescriptor(v, key);
      check(d?.enumerable && Object.hasOwn(d, "value"));
      return take(d.value, depth + 1);
    };
    if (array) {
      check(names.length === v.length + 1 && v.length <= remaining);
      return Object.freeze(Array.from({ length: v.length }, (_, i) => get(i)));
    }
    check(names.every(k => typeof k === "string" && k.length <= 128));
    return Object.freeze(Object.fromEntries(names.map(k => [k, get(k)])));
  }
  const out = take(input, 0);
  check(JSON.stringify(out).length <= 524288);
  return out;
}

function fields(v, required, optional = []) {
  check(v && Object.getPrototypeOf(v) === Object.prototype && required.every(k => Object.hasOwn(v, k)) &&
    Object.keys(v).every(k => required.includes(k) || optional.includes(k)));
}

function leaves(template) {
  return template.stages.flatMap(node => node.ops ? [node] : leaves(node));
}

function legs(terms) {
  return leaves(terms.template).flatMap(stage => stage.ops.map(op => ({ ...op, unit: op.unit ?? terms.unit })));
}

export function contractTerms(input, options = {}) {
  const raw = snapshot(input);
  fields(raw, ["creator", "nonce", "unit", "template", "executors"],
    ["threshold", "scope", "conditions", "denials", "limits", "cancel", "stop", "expires", "orderTtlMs", "unbounded"]);
  const { creator, nonce, unit, threshold = 1, scope = "per-unit", cancel = {}, stop = "any-executor",
    limits = {}, expires = null, orderTtlMs = null, unbounded = false } = raw;
  check(publicKey(creator) && identifier(nonce) && identifier(unit));
  check(Array.isArray(raw.executors) && raw.executors.length <= 64 && positive(threshold) &&
    threshold <= raw.executors.length);
  const executors = raw.executors.map(executor => {
    fields(executor, ["principal", "delegable"]);
    check(publicKey(executor.principal) && typeof executor.delegable === "boolean");
    return { principal: executor.principal, delegable: executor.delegable };
  });
  const principals = executors.map(e => e.principal);
  check(unique(principals).length === principals.length && ["per-unit", "per-stage"].includes(scope));
  const template = stageTemplate(raw.template, options);
  check(template.mode !== "all-atomic" || scope === "per-unit");
  for (const stage of leaves(template)) {
    if (stage.executors) check(stage.executors.every(key => principals.includes(key)));
  }
  fields(cancel, [], ["rule", "conditions", "mode"]);
  const { rule = "any-executor", mode = "any" } = cancel;
  check(["any-executor", "m-of-n-cancel"].includes(rule) && ["any", "all"].includes(mode) &&
    ["any-executor", "m-of-n"].includes(stop));
  fields(limits, [], bounded);
  const counts = Object.fromEntries(bounded.map(k => [k, Object.hasOwn(limits, k) ? limits[k] : 1]));
  check(Object.values(counts).every(n => n === null || positive(n)) && finite(expires, 0) && finite(orderTtlMs, 0));
  check(unbounded === (expires === null && Object.values(counts).every(n => n === null)), "unbounded-flag");
  return snapshot({ creator, nonce, unit, template, executors, threshold, scope,
    conditions: contractConditions(raw.conditions, options), denials: contractDenials(raw.denials),
    cancel: { rule, mode, conditions: contractConditions(cancel.conditions, options) }, stop,
    limits: counts, expires, orderTtlMs, unbounded });
}

export const unboundedWarning = "No expiry or usage limits. Executors can repeat this contract until cancellation.";
export function contractGraph({ record, signature }) {
  return graphRecord({ schema: "id.contract/v1", record, signature });
}

function results(s) {
  return snapshot({ contract: s.id, epoch: s.epoch, index: s.index, outputs: s.outputs });
}

function required(s, action, signers) {
  const t = s.terms;
  if (action === "cancel") return signers.length >= (t.cancel.rule === "any-executor" ? 1 : t.threshold);
  if (action === "stop") return signers.length >= (t.stop === "any-executor" ? 1 : t.threshold);
  if (signers.length < t.threshold) return false;
  const steps = stagePlan(t.template, { platformRate: () => true });
  const needed = t.scope === "per-unit" ? steps.slice(s.index) : [steps[s.index]];
  return needed.every(step => step.stages.every(leaf => !leaf.executors ||
    leaf.executors.filter(key => signers.includes(key)).length >= leaf.threshold));
}

function available(s, action, flight = null) {
  if (!live(s)) return false;
  if (action === "cancel" || (action === "stop" && flight)) return true;
  if (s.running) return action === "continue" || action === "stop";
  return action === (s.halt ? "resume" : "execute");
}

function deadline(terms, at) {
  if (terms.orderTtlMs === null) return terms.expires;
  const end = at + terms.orderTtlMs;
  check(positive(end));
  return terms.expires === null ? end : Math.min(terms.expires, end);
}

function manifest(join, id) {
  check(Array.isArray(join) && join.length >= 2 && join.length <= 64, "contract-join");
  for (const pin of join) {
    fields(pin, ["contract", "epoch", "index"]);
    check(graph(pin.contract) && positive(pin.epoch) && natural(pin.index), "contract-join");
  }
  const keys = join.map(pin => pin.contract);
  check(keys.includes(id) && unique(keys).length === keys.length, "contract-join");
}

function pinned(s, pin, at) {
  return live(s) && finite(s.terms.expires, at) && s.id === pin.contract &&
    s.index === pin.index && s.epoch === pin.epoch;
}

function sameJoin(a, b) {
  return a === b || (Array.isArray(a) && Array.isArray(b) && a.length === b.length &&
    a.every(({ contract, epoch, index }, i) =>
      contract === b[i]?.contract && epoch === b[i]?.epoch && index === b[i]?.index));
}

function command(s, { action, actor, nonce, at, join, valid_until = deadline(s.terms, at) }, flight = null) {
  check(available(s, action, flight) && identifier(nonce) && natural(at) && finite(valid_until, at));
  const limit = deadline(s.terms, at);
  check(limit === null || (valid_until !== null && valid_until <= limit));
  const prior = action === "resume" || action === "continue" ? commitment("contract-receipt", results(s)) :
    action === "stop" && flight ? commitment("contract-stop", flight) : null;
  const body = { contract: s.id, epoch: s.epoch, index: s.index, action, actor, prior, nonce, at, valid_until };
  if (join !== undefined) {
    check(["execute", "continue", "resume"].includes(action), "contract-join");
    manifest(join, s.id);
    check(pinned(s, join.find(pin => pin.contract === s.id), at), "stale-contract-join");
    body.join = join;
  }
  return snapshot(body);
}

function executionSlot(s, action, rows) {
  const attempt = s.counters.attempts + (s.running ? 0 : 1);
  const id = commitment("contract-execution", { contract: s.id, epoch: s.epoch, index: s.index,
    attempt, action, submissions: rows.map(row => row.id) });
  return { id, attempt };
}

function start(record, signature, id) {
  const ops = legs(record);
  const parties = unique(ops.flatMap(op => [op.from, op.to])).sort();
  const roles = parties.map(key => ({ principal: key, sends: ops.some(op => op.from === key),
    receives: ops.some(op => op.to === key) }));
  return { id, terms: record, signature, parties, roles, status: "draft", unbounded: record.unbounded,
    counters: { attempts: 0, conditionFailures: 0, legFailures: 0, successes: 0 }, approvals: [],
    epoch: 1, running: false, index: 0, outputs: [], receipts: [], resumes: 0, halt: null,
    held: [], execution: [], sequence: 0, head: null };
}

function members(s) {
  return unique([...s.parties, s.terms.creator, ...s.terms.executors.map(e => e.principal)]);
}

function rowLive(row, at, active) {
  const { record, chain = [] } = row.signed;
  return record.at <= at && finite(record.valid_until, at) &&
    liveExecutor({ actor: record.actor, chain, at, active }) === true;
}

function denied(s, action, rows, at) {
  const components = legs(s.terms);
  const context = { at, components, signers: rows.map(r => r.signed.record.actor.signer),
    executors: rows.map(r => principal(r.signed)), halt: s.halt,
    resumes: s.resumes, receipts: unique([...s.receipts.map(r => r.signer),
      ...rows.filter(r => r.signed.receipt).map(r => r.signed.record.actor.signer)]) };
  return [s.terms.denials, ...rows.map(r => r.deny)].some(rules =>
    (action === "resume" && contractDenied(rules, { ...context, action: "resume" })) ||
    (components.length > 1 && contractDenied(rules, { ...context, action: "combine" })));
}

// Only the pinned atomic positions participate in this submission. Never
// take component metadata from a submitter or inspect unrelated stages.
function joinedDenial(group, at) {
  const actors = group.flatMap(({ rows }) => rows.map(r => r.signed.record.actor));
  const executors = unique(actors.map(actor => actor.principal));
  const signers = unique(actors.map(actor => actor.signer));
  return group.some(({ state, rows }) => {
    const components = group.filter(part => part.state.id !== state.id).flatMap(part => part.legs);
    const context = { action: "combine", at, components, executors, signers,
      resumes: state.resumes, halt: state.halt, receipts: state.receipts.map(r => r.signer) };
    return [state.terms.denials, ...rows.map(row => row.deny)].some(rules => contractDenied(rules, context));
  });
}

export class ContractBook {
  #storage; #trust;

  constructor(storage, trust = {}) {
    this.#storage = storage;
    this.#trust = { now: Date.now, ...trust };
    this.#sql(`CREATE TABLE IF NOT EXISTS payment_contracts(
      id TEXT PRIMARY KEY, creator TEXT NOT NULL, nonce TEXT NOT NULL, state TEXT NOT NULL,
      status TEXT, expires INTEGER, UNIQUE(creator,nonce))`);
    this.#sql(`CREATE TABLE IF NOT EXISTS payment_contract_members(
      principal TEXT NOT NULL, contract TEXT NOT NULL, PRIMARY KEY(principal,contract))`);
    this.#sql("CREATE TABLE IF NOT EXISTS payment_contract_submissions(id TEXT PRIMARY KEY)");
    this.#sql(`CREATE TABLE IF NOT EXISTS payment_contract_events(
      contract TEXT NOT NULL, position INTEGER NOT NULL, id TEXT UNIQUE NOT NULL, data TEXT NOT NULL,
      PRIMARY KEY(contract,position))`);
    for (const action of ["UPDATE", "DELETE"]) this.#sql(`CREATE TRIGGER IF NOT EXISTS immutable_contract_${action}
      BEFORE ${action} ON payment_contract_events BEGIN SELECT RAISE(ABORT,'immutable contract event'); END`);
  }

  #sql(q, ...args) { return this.#storage.sql.exec(q, ...args).toArray(); }
  #now() { const at = this.#trust.now(); check(natural(at)); return at; }

  #load(id) {
    check(graph(id));
    const row = this.#sql("SELECT state FROM payment_contracts WHERE id=?", id)[0];
    check(row, "unknown-contract");
    const s = JSON.parse(row.state);
    const latest = this.#sql("SELECT id,data FROM payment_contract_events WHERE contract=? ORDER BY position DESC LIMIT 1", id)[0];
    const event = JSON.parse(latest.data);
    check(latest.id === s.head && s.id === id && graphRecord(event).id === latest.id &&
      event.state === this.#digest(s), "contract-state");
    return s;
  }

  #digest(s) {
    // A state checkpoint commits the complete projection, including the
    // issuer signature, leg approvals and the exact executor grants.
    return graphRecord({ schema: "id.contract.state/v1", ...s, head: null }).id;
  }

  #append(s, type, detail, at) {
    const previous = s.head;
    s.sequence++;
    const event = { schema: "id.contract.event/v1", contract: s.id, sequence: s.sequence, previous,
      at, type, status: s.status, counters: { ...s.counters }, detail, state: this.#digest(s) };
    s.head = graphRecord(event).id;
    this.#sql("INSERT INTO payment_contract_events VALUES(?,?,?,?)", s.id, s.sequence, s.head, JSON.stringify(event));
    this.#sql("UPDATE payment_contracts SET state=?,status=?,expires=? WHERE id=?",
      JSON.stringify(snapshot(s)), s.status, s.terms.expires, s.id);
  }

  #flight(s) {
    const flight = this.#trust.inFlight?.(s.id);
    if (!flight || flight.epoch !== s.epoch || flight.index !== s.index) return null;
    return snapshot(flight);
  }

  #sweep(s, at) {
    if (!live(s) && s.status !== "draft") return;
    const expired = !finite(s.terms.expires, at);
    const dropped = [];
    const targets = new Map([[s.id, s]]);
    const current = pin => {
      if (!targets.has(pin.contract)) targets.set(pin.contract, this.#load(pin.contract));
      return pinned(targets.get(pin.contract), pin, at);
    };
    s.held = s.held.filter(row => {
      const { action, prior } = row.signed.record;
      const pending = action === "stop" && prior ? this.#flight(s) : null;
      if (!expired && rowLive(row, at, this.#trust.active) &&
        (!row.signed.record.join || row.signed.record.join.every(current)) &&
        (action !== "stop" || !prior || (pending && prior === commitment("contract-stop", pending)))) return true;
      dropped.push(row.id);
      return false;
    });
    if (expired) {
      s.status = "expired";
      s.running = false;
      s.execution = [];
    }
    if (expired || dropped.length) this.#append(s, expired ? "expired" : "void", { voided: dropped }, at);
  }

  head(id) {
    return this.#storage.transactionSync(() => {
      const s = this.#load(id);
      this.#sweep(s, this.#now());
      return snapshot(s);
    });
  }

  inspect(id, reader) {
    const s = this.#load(id);
    check(members(s).includes(reader), "contract-private");
    return snapshot(s);
  }

  view(id, reader) {
    const s = this.head(id);
    check(members(s).includes(reader), "contract-private");
    return s;
  }

  list(reader, after = null, limit = 100) {
    check(publicKey(reader) && (after === null || graph(after)) && positive(limit) && limit <= 100);
    return Object.freeze(this.#sql(`SELECT contract FROM payment_contract_members
      JOIN payment_contracts ON contract=id WHERE principal=? AND contract>?
      AND status IN ('armed','partially-executed') AND (expires IS NULL OR expires>?)
      ORDER BY contract LIMIT ?`, reader, after ?? "", this.#now(), limit)
      .map(row => this.view(row.contract, reader)).filter(live));
  }

  // Trusted host read. Filter private views through view() before exposing.
  history(id, after = 0, limit = 100) {
    check(graph(id) && natural(after) && positive(limit) && limit <= 1000);
    return Object.freeze(this.#sql(`SELECT id,data FROM payment_contract_events WHERE contract=? AND position>?
      ORDER BY position LIMIT ?`, id, after, limit).map(row => {
      const event = JSON.parse(row.data);
      check(graphRecord(event).id === row.id);
      return snapshot({ id: row.id, ...event });
    }));
  }

  async create(input) {
    const creation = snapshot(input);
    fields(creation, ["record", "signature"], ["confirmation"]);
    const { signature, confirmation } = creation;
    const record = contractTerms(creation.record, this.#trust);
    check(await verifies(record.creator, signature, "contract-create", record), "contract-signature");
    const { id } = contractGraph({ record, signature });
    if (record.unbounded) {
      const prompt = snapshot({ contract: id, warning: unboundedWarning });
      check(await verifies(record.creator, confirmation, "contract-unbounded", prompt) &&
        await this.#trust.confirmUnbounded?.(prompt, record.creator) === true, "unbounded-confirmation");
    } else check(!Object.hasOwn(creation, "confirmation"));
    return this.#storage.transactionSync(() => {
      const at = this.#now();
      check(finite(record.expires, at));
      if (this.#sql("SELECT id FROM payment_contracts WHERE id=?", id).length) return snapshot(this.#load(id));
      // A published default must still exist after asynchronous verification.
      contractTerms(record, this.#trust);
      const s = start(record, signature, id);
      this.#sql("INSERT INTO payment_contracts(id,creator,nonce,state) VALUES(?,?,?,?)", id, record.creator, record.nonce, "{}");
      for (const key of members(s)) this.#sql("INSERT INTO payment_contract_members VALUES(?,?)", key, id);
      this.#append(s, "draft", { record, signature, confirmation: confirmation ?? null }, at);
      return snapshot(s);
    });
  }

  async arm(id, input) {
    const approval = snapshot(input);
    fields(approval, ["signer", "signature"]);
    const prior = this.head(id);
    check(prior.parties.includes(approval.signer) &&
      await verifies(approval.signer, approval.signature, "contract-arm", prior.terms), "contract-approval");
    return this.#storage.transactionSync(() => {
      const s = this.#load(id);
      const at = this.#now();
      if (s.approvals.some(p => p.signer === approval.signer)) return snapshot(s);
      check(s.status === "draft" && finite(s.terms.expires, at));
      contractTerms(s.terms, this.#trust);
      s.approvals.push(approval);
      s.approvals.sort((a, b) => a.signer < b.signer ? -1 : 1);
      if (s.approvals.length === s.parties.length) s.status = "armed";
      this.#append(s, s.status === "armed" ? "armed" : "approval", approval, at);
      return snapshot(s);
    });
  }

  results(id) { return results(this.head(id)); }

  async acknowledge(id, input) {
    const ack = snapshot(input);
    fields(ack, ["signer", "signature"]);
    const prior = this.view(id, ack.signer), result = results(prior);
    check(prior.outputs.length && await verifies(ack.signer, ack.signature, "contract-receipt", result),
      "contract-receipt");
    return this.#storage.transactionSync(() => {
      const s = this.#load(id);
      check(s.epoch === result.epoch);
      if (!s.receipts.some(r => r.signer === ack.signer)) {
        s.receipts.push(ack);
        this.#append(s, "receipt", { result, ...ack }, this.#now());
      }
      return snapshot(s);
    });
  }

  command(id, options) {
    const args = snapshot(options);
    fields(args, ["action", "actor", "nonce"], ["valid_until", "join"]);
    const s = this.head(id);
    const body = { ...args, at: this.#now() };
    if (args.join !== undefined) {
      check(Array.isArray(args.join) && args.join.length >= 2 && args.join.length <= 64 &&
        args.join.every(graph) && args.join.includes(id) && unique(args.join).length === args.join.length,
      "contract-join");
      body.join = args.join.map(contract => {
        const state = contract === id ? s : this.head(contract);
        check(live(state), "stale-contract-join");
        return { contract, epoch: state.epoch, index: state.index };
      });
    }
    return command(s, body, this.#flight(s));
  }

  async #verify(s, signed) {
    fields(signed, ["record", "signature"], ["chain", "receipt"]);
    const { record, signature, receipt, chain } = signed;
    fields(record, ["contract", "epoch", "index", "action", "actor", "prior", "nonce", "at", "valid_until"], ["join"]);
    const at = this.#now();
    check(record.contract === s.id && record.at <= at && finite(record.valid_until, at) &&
      commitment("contract-order", command(s, record, this.#flight(s))) === commitment("contract-order", record), "contract-order");
    const executor = s.terms.executors.find(e => e.principal === record.actor?.principal);
    check(executor && await verifies(record.actor.signer, signature, "contract-order", record), "contract-signature");
    if (record.action === "resume" || record.action === "continue")
      check(await verifies(record.actor.signer, receipt, "contract-receipt", results(s)), "contract-receipt");
    else check(!Object.hasOwn(signed, "receipt"));
    const verified = await verifyExecutor({ actor: record.actor, contract: s.id, chain, executor,
      at, active: this.#trust.active, legs: legs(s.terms) });
    // The signed body already binds the full chain (via chain_hash) and
    // any required receipt (via prior). One identity occupies one slot.
    return { id: commitment("contract-order", record), signed, deny: verified.deny,
      prior: record.prior !== null && record.action !== "stop" ? results(s) : null };
  }

  #rejection(id, reason, detail) {
    this.#storage.transactionSync(() => {
      const s = this.#load(id);
      this.#append(s, "rejected", { reason, ...detail }, this.#now());
    });
  }

  #hold(s, row, at) {
    check(rowLive(row, at, this.#trust.active), "inactive-executor");
    const { action, join, actor } = row.signed.record;
    const held = s.held.filter(r => r.signed.record.action === action);
    check(held.every(r => sameJoin(r.signed.record.join, join)), "contract-join");
    if (held.some(r => principal(r.signed) === actor.principal)) return;
    check(!held.some(r => r.signed.record.actor.signer === actor.signer), "duplicate-executor");
    check(!this.#sql("SELECT id FROM payment_contract_submissions WHERE id=?", row.id).length, "void-submission");
    this.#sql("INSERT INTO payment_contract_submissions VALUES(?)", row.id);
    s.held.push(row);
    this.#append(s, "held", { id: row.id, signed: row.signed }, at);
  }

  async submit(input) {
    const signed = snapshot(Array.isArray(input) ? input : [input]);
    const id = signed[0]?.record?.contract;
    const initial = this.head(id);
    const join = signed[0].record.join;
    let ready;
    try {
      check(signed.length <= 64);
      const action = signed[0].record.action;
      const states = new Map([[id, initial]]);
      if (join !== undefined) {
        manifest(join, id);
        for (const pin of join) {
          const state = states.get(pin.contract) ?? this.head(pin.contract);
          check(pinned(state, pin, this.#now()), "stale-contract-join");
          states.set(pin.contract, state);
        }
      }
      check(signed.every(item => states.has(item.record?.contract) && sameJoin(join, item.record.join) &&
        (join || action === item.record.action)), "contract-join");
      const rows = await Promise.all(signed.map(item => this.#verify(states.get(item.record.contract), item)));
      ready = this.#storage.transactionSync(() => {
        const at = this.#now(), current = new Map();
        for (const [key, prior] of states) {
          const state = this.#load(key);
          this.#sweep(state, at);
          check(live(state) && state.epoch === prior.epoch && state.index === prior.index,
            join ? "stale-contract-join" : "stale-contract-order");
          if (join) check(state.held.every(({ signed: { record } }) =>
            ["cancel", "stop"].includes(record.action) || sameJoin(record.join, join)), "contract-join");
          current.set(key, state);
        }
        for (const row of rows) {
          const state = current.get(row.signed.record.contract);
          check(available(state, row.signed.record.action, this.#flight(state)), "stale-contract-order");
          this.#hold(state, row, at);
        }
        if (join) return true;
        const s = current.get(id);
        const held = s.held.filter(row => row.signed.record.action === action);
        if (!required(s, action, proofs(held).map(principal))) return false;
        if (action === "cancel" || action === "stop") return this.#control(s, action, held, at);
        if (denied(s, action, held, at)) {
          this.#discard(s, held, at, "contract-denied", {});
          return "denied";
        }
        return true;
      });
    } catch (error) {
      this.#rejection(id, identifier(error.message) ? error.message : "invalid-contract-order",
        { epoch: initial.epoch, submissions: signed.map(v => graphRecord({ schema: "id.contract.submission/v1", signed: v }).id) });
      throw error;
    }
    check(ready !== "denied", "contract-denied");
    check(ready !== "cancel-conditions", "cancel-conditions");
    if (ready) return this.retry(id);
    return this.head(id);
  }

  #discard(s, rows, at, reason, inputs) {
    const voided = rows.map(row => row.id);
    s.held = s.held.filter(row => !voided.includes(row.id));
    this.#append(s, "rejected", { reason, inputs, voided }, at);
  }

  #control(s, action, rows, at) {
    const actors = proofs(rows).map(r => r.record.actor);
    let inputs = [];
    if (action === "cancel") {
      const { conditions, mode } = s.terms.cancel;
      const totals = conditions.some(c => c.kind === "total") ? this.#trust.totals?.(s.id) : [];
      const evaluation = evaluateContractConditions(conditions, { at, mode, totals, legs: [],
        executors: actors.map(a => a.principal), rate: this.#trust.rate });
      inputs = evaluation.inputs;
      if (!evaluation.ok) {
        this.#discard(s, rows, at, "cancel-conditions", inputs);
        return "cancel-conditions";
      }
      s.status = "cancelled";
    } else {
      const pending = this.#flight(s);
      if (pending) {
        check(rows.every(row => row.signed.record.prior === commitment("contract-stop", pending)));
        const command = s.running ? "continue" : s.halt ? "resume" : "execute";
        const held = s.held.filter(row => row.signed.record.action === command);
        const automatic = s.running && !held.length && s.terms.scope === "per-unit";
        // Stopping authenticates an existing in-flight slot. Never mint a
        // standalone execution capability from a joined component's rows.
        const shares = automatic ? s.execution : held;
        const slot = executionSlot(s, command, shares);
        check(slot.id === pending.order && slot.attempt === pending.attempt &&
          required(s, command, proofs(shares).map(principal)) &&
          shares.every(row => rowLive(row, at, this.#trust.active)) && !denied(s, command, shares, at));
        inputs = [pending];
        if (!s.running) {
          s.counters.attempts++;
          if (command === "resume") s.resumes++;
          else { s.outputs = []; s.resumes = 0; }
        }
      } else check(s.running && s.index > 0 && rows.every(row => row.signed.record.prior === null));
      s.halt = s.terms.template.mode === "stage-atomic" ? "stopped" : null;
      s.status = exhausted(s) ? "exhausted" : "partially-executed";
    }
    const detail = { attempt: s.counters.attempts, stage: s.index, actors, inputs, submissions: proofs(rows),
      voided: s.held.filter(r => !rows.includes(r)).map(r => r.id) };
    s.epoch++;
    s.held = [];
    s.execution = [];
    s.running = false;
    s.receipts = [];
    this.#append(s, action === "cancel" ? "cancelled" : "stopped", detail, at);
  }

  async #joined(id, join) {
    const group = join.map(pin => {
      const state = this.head(pin.contract);
      check(pinned(state, pin, this.#now()), "stale-contract-join");
      const action = state.running ? "continue" : state.halt ? "resume" : "execute";
      const rows = state.held.filter(r => r.signed.record.action === action);
      check(rows.every(row => sameJoin(row.signed.record.join, join)), "contract-join");
      const step = stagePlan(state.terms.template, { platformRate: () => true })[state.index];
      const legs = step.stages.flatMap(stage => stage.ops.map(op =>
        ({ ...op, unit: op.unit ?? state.terms.unit, contract: state.id })));
      return { state, action, rows, legs };
    });
    if (!group.every(({ state, rows, action }) => required(state, action, proofs(rows).map(principal))))
      return this.head(id);

    const at = this.#now();
    if (joinedDenial(group, at) || group.some(({ state, rows, action }) => denied(state, action, rows, at))) {
      this.#storage.transactionSync(() => {
        for (const part of group)
          this.#discard(this.#load(part.state.id), part.rows, at, "contract-denied", { join });
      });
      check(false, "contract-denied");
    }

    // Every position is admitted together. The trusted join driver commits
    // all events in one transactionSync. During that transaction accept an
    // earlier member only at the exact head returned by this dispatch.
    const applied = new Map();
    const gate = {
      applied,
      current: now => group.every(({ state, rows }) => {
        const head = this.#load(state.id);
        return head.head === (applied.get(state.id) ?? state.head) && finite(state.terms.expires, now) &&
          rows.every(row => rowLive(row, now, this.#trust.active));
      }) && !joinedDenial(group, now) &&
        !group.some(({ state, rows, action }) => denied(state, action, rows, now)),
    };
    const orders = group.map(({ state, action, rows }) => this.#order(state, action, rows, false, gate));
    check(typeof this.#trust.join === "function", "contract-join-driver");
    await this.#trust.join(Object.freeze(orders));
    return this.head(id);
  }

  // A process can die between accumulating a quorum and dispatching it.
  // This readmits only the persisted, still-authorized signed epoch.
  async retry(id) {
    const s = this.head(id);
    const action = s.running ? "continue" : s.halt ? "resume" : "execute";
    const rows = s.held.filter(r => r.signed.record.action === action);
    const join = rows[0]?.signed.record.join;
    if (join) return this.#joined(id, join);
    const order = this.#order(s, action, rows, false);
    check(typeof this.#trust.execute === "function", "contract-driver");
    await this.#trust.execute(order);
    return this.head(id);
  }

  continue(id) {
    const s = this.head(id);
    check(s.running && s.terms.scope === "per-unit");
    return this.#order(s, "continue", s.execution, true);
  }

  #order(s, action, rows, automatic, gate = null) {
    check(rows.every(r => Boolean(r.signed.record.join) === Boolean(gate)), "contract-join");
    const submissions = proofs(rows);
    const { terms, epoch, index } = s;
    const actors = submissions.map(row => row.record.actor);
    const { id, attempt } = executionSlot(s, action, rows);
    const proof = { record: terms, signature: s.signature, approvals: s.approvals, submissions,
      prior: rows[0]?.prior ?? null };
    const active = (state, at) => {
      if (state.epoch !== epoch || !available(state, action) || rows.length === 0) return false;
      const actual = automatic ? state.execution : state.held.filter(r => r.signed.record.action === action);
      return finite(terms.expires, at) && rows.length === actual.length &&
        rows.every((r, i) => r.id === actual[i].id && rowLive(r, at, this.#trust.active)) &&
        required(state, action, submissions.map(principal)) && !denied(state, action, rows, at);
    };
    check(active(s, this.#now()), "inactive-contract");
    const order = { id, contract: s.id, terms, proof: snapshot(proof), actors: snapshot(actors), action,
      attempt, index, epoch, outputs: action === "execute" ? Object.freeze([]) : s.outputs };
    Object.defineProperties(order, {
      current: { value: () => {
        try {
          const at = this.#now();
          return active(this.#load(s.id), at) && (!gate || gate.current(at));
        } catch { return false; }
      } },
      commit: { value: input => {
        const event = snapshot(input);
        const state = this.#load(s.id), at = this.#now();
        check(active(state, at) && (!gate || gate.current(at)), "stale-contract-order");
        const result = this.#apply(state, order, rows, event, at);
        gate?.applied.set(s.id, result.head);
        return result;
      } },
      reject: { value: (reason, inputs = {}) => {
        const state = this.#load(s.id);
        check(identifier(reason) && state.epoch === epoch);
        this.#discard(state, rows, this.#now(), reason, snapshot(inputs));
        return snapshot(state);
      } },
    });
    authorized.add(order);
    return Object.freeze(order);
  }

  #apply(s, order, rows, event, at) {
    fields(event, ["outcome", "stage", "next", "kind", "reason", "output", "inputs"]);
    const { outcome, stage, next, kind, reason, output } = event;
    const count = stagePlan(s.terms.template, { platformRate: () => true }).length;
    check(stage === s.index && ["failed", "advanced", "settled"].includes(outcome));
    if (outcome === "failed") {
      check(next === null && output === null && ["condition", "leg"].includes(kind) && identifier(reason));
    } else check(kind === null && reason === null && graph(output) &&
      (outcome === "advanced" ? next === stage + 1 && next < count : next === null && stage + 1 === count));

    if (!s.running) {
      s.counters.attempts++;
      if (order.action === "resume") s.resumes++;
      else { s.outputs = []; s.resumes = 0; }
    }
    check(s.counters.attempts === order.attempt && positive(order.attempt));
    s.running = outcome === "advanced";
    s.halt = null;
    if (outcome === "failed") {
      s.counters[kind === "leg" ? "legFailures" : "conditionFailures"]++;
      if (s.terms.template.mode === "stage-atomic" && count > 1) s.halt = "failed";
    } else {
      s.outputs.push(output);
      if (!s.running) s.counters.successes++;
    }
    const detail = { order: order.id, attempt: order.attempt, action: order.action,
      actors: order.actors, submissions: proofs(rows), ...event,
      voided: s.held.filter(r => !rows.some(row => row.id === r.id)).map(r => r.id) };
    s.index = next ?? (s.halt ? stage : 0);
    s.status = !s.running && exhausted(s) ? "exhausted" : "partially-executed";
    s.epoch++;
    s.held = [];
    s.execution = s.running && s.terms.scope === "per-unit" && !rows[0].signed.record.join ? rows : [];
    s.receipts = [];
    this.#append(s, outcome, detail, at);
    return snapshot(s);
  }
}
