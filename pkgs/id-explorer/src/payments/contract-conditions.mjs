// #32578. Assembly restrictions, including execution grants, precede
// attempts. A condition miss at evaluation is a recorded attempt failure.
import { conditionPredicates } from "../../player/isolation/conditions.mjs";
import { graphId } from "./evidence.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "invalid-contract-condition");
const clock = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const freeze = Object.freeze;

function field(input, name) {
  check(input && typeof input === "object");
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, fields, optional = []) {
  check(input && Object.getPrototypeOf(input) === Object.prototype);
  const names = [...fields, ...optional.filter(key => Object.hasOwn(input, key))];
  check(Reflect.ownKeys(input).length === names.length);
  return Object.fromEntries(names.map(key => [key, field(input, key)]));
}

function list(input, limit, copy) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype &&
    input.length <= limit && Reflect.ownKeys(input).length === input.length + 1);
  return freeze(Array.from({ length: input.length }, (_, i) => copy(field(input, i))));
}

function sourceOf(source) {
  if (source === "platform") return source;
  if (source && Object.hasOwn(source, "desk")) {
    const row = exact(source, ["desk"]);
    check(identifier(row.desk));
    return freeze(row);
  }
  const row = exact(source, ["book"]);
  check(row.book === true);
  return freeze(row);
}

// C3. At creation the default is legal only for a pair with a published
// platform rate. Never silently replace a missing desk with another source.
export function contractConditions(input = [], { platformRate } = {}) {
  return list(input, 16, rule => {
    const kind = field(rule, "kind");
    if (kind === "window") {
      const row = exact(rule, ["kind", "start", "end"], ["executor"]);
      check(clock(row.start) && clock(row.end) && row.start < row.end &&
        (!Object.hasOwn(row, "executor") || publicKey(row.executor)));
      return freeze(row);
    }
    if (kind === "total") {
      const row = exact(rule, ["kind", "unit", "max"], ["from"]);
      check(identifier(row.unit) && (!Object.hasOwn(row, "from") || publicKey(row.from)));
      amountOf(row.max, true);
      return freeze(row);
    }
    check(kind === "rate");
    const row = exact(rule, ["kind", "base", "quote", "test", "numerator", "denominator"], ["source"]);
    check(identifier(row.base) && identifier(row.quote) && row.base !== row.quote &&
      ["gte", "lte"].includes(row.test));
    amountOf(row.numerator);
    amountOf(row.denominator);
    if (Object.hasOwn(row, "source")) row.source = sourceOf(row.source);
    if (!row.source || row.source === "platform") check(platformRate?.(row.base, row.quote) === true);
    return freeze(row);
  });
}

function observedRate(condition, at, rate) {
  const { base, quote, source = "platform" } = condition;
  try {
    // The trusted resolver supplies a verified desk print or book snapshot
    // for this exact pair and source. Its graph ID pins the observation.
    const row = exact(rate(base, quote, source, at), ["id", "at", "numerator", "denominator"]);
    check(graphId(row.id) && clock(row.at) && row.at <= at);
    amountOf(row.numerator);
    amountOf(row.denominator);
    return freeze({ ...row, source, base, quote });
  } catch { return null; }
}

function volume(items, condition, prior = false) {
  check(Array.isArray(items));
  let sum = 0n;
  for (const item of items) {
    check(identifier(item.unit));
    if (item.kind === "object-transfer" || item.unit !== condition.unit) continue;
    check(publicKey(item.from));
    if (condition.from && condition.from !== item.from) continue;
    if (prior) {
      // Turnover can exceed the largest wallet after repeated exchanges.
      check(typeof item.amount === "string" && /^(0|[1-9][0-9]{0,63})$/.test(item.amount));
      sum += BigInt(item.amount);
    } else sum += amountOf(item.amount);
  }
  return sum;
}

// totals contains only this contract's settled history and any prior
// staged legs visible at this position. The caller commits staged volume
// only when the atomic unit settles. Never add earlier stages on resume.
export function evaluateContractConditions(conditions, { at, executors = [], totals, legs, rate, mode = "all" }) {
  check(clock(at) && Array.isArray(executors) && executors.every(publicKey) && ["all", "any"].includes(mode));
  // A previously valid source may disappear. That is now a condition
  // failure, not a reason to invalidate the historical signed template.
  const rules = contractConditions(conditions, { platformRate: () => true });
  const inputs = rules.map(condition => {
    let ok, observed;
    if (condition.kind === "window") {
      check(!condition.executor || executors.length > 0);
      const applies = !condition.executor || executors.includes(condition.executor);
      observed = freeze({ at, applies });
      ok = applies ? at >= condition.start && at < condition.end : mode === "all";
    } else if (condition.kind === "rate") {
      observed = observedRate(condition, at, rate);
      ok = false;
      if (observed) {
        const left = BigInt(observed.numerator) * BigInt(condition.denominator);
        const right = BigInt(observed.denominator) * BigInt(condition.numerator);
        ok = condition.test === "gte" ? left >= right : left <= right;
      }
    } else {
      const before = volume(totals, condition, true), added = volume(legs, condition);
      observed = freeze({ before: String(before), added: String(added), total: String(before + added) });
      ok = before + added <= BigInt(condition.max);
    }
    return freeze({ condition, ok, observed });
  });
  return freeze({ ok: !inputs.length || (mode === "all" ? inputs.every(r => r.ok) : inputs.some(r => r.ok)),
    inputs: freeze(inputs) });
}

const predicate = () => conditionPredicates({
  strings: ["action", "halt", "from", "to", "contract", "object", "world"],
  quantities: ["at", "amount", "resumes"],
  sets: ["party", "receipt", "executor", "signer"],
});

function immutable(value) {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) immutable(child);
    freeze(value);
  }
  return value;
}

export function contractDenials(input = []) {
  const compile = predicate();
  return list(input, 16, rule => {
    const row = exact(rule, ["action", "when"]);
    check(row.action === "combine" || row.action === "resume");
    compile(row.when); // Also validates inert data and bounds predicate size.
    return immutable(structuredClone(row));
  });
}

function principals(values) {
  return list(values, 128, key => { check(publicKey(key)); return key; });
}

function componentData(item) {
  const { unit, kind, from, to, path } = item;
  check(identifier(unit) && identifier(kind) && publicKey(from) && publicKey(to));
  const data = { from, to, party: [from, to], currency: unit, op: kind };
  for (const field of ["namespace", "rateType", "purpose", "publisher", "app", "ref", "contract", "object", "world"]) {
    if (item[field] === undefined) continue;
    check(identifier(item[field]) || graphId(item[field]));
    data[field] = item[field];
  }
  if (path !== undefined) {
    const parts = typeof path === "string" ? path.split("/") : path;
    check(Array.isArray(parts) && parts.length && parts.every(s => identifier(s) && s !== "." && s !== ".."));
    data.path = parts.join("/");
    check(data.path.length <= 256);
  }
  for (const field of ["amount", "cap", "cumulativeCap"])
    if (item[field] !== undefined) data[field] = amountOf(item[field], true);
  for (const field of ["expires", "maxUses", "rateLimit", "rateWindowMs"]) {
    if (item[field] === undefined) continue;
    check(clock(item[field]));
    data[field] = BigInt(item[field]);
  }
  if (item.capabilities !== undefined) data.capabilities = list(item.capabilities, 64, id => {
    check(identifier(id) || graphId(id));
    return id;
  });
  return data;
}

// Each rule sees the other component's trusted, ordered legs. Missing
// metadata remains unknown even under negation. Only a definite false
// clears a restriction. Receipts come from the verified assembly context,
// never from a leg's attributes.
export function contractDenied(denials, { action, at, executors, signers, components = [],
  halt = null, resumes = 0, receipts = [] }) {
  try {
    check(["combine", "resume"].includes(action) && clock(at) && clock(resumes) &&
      [null, "failed", "stopped"].includes(halt));
    const applicable = list(denials, 256, rule => {
      const row = exact(rule, ["action", "when"]);
      check(["combine", "resume"].includes(row.action));
      return row;
    }).filter(row => row.action === action);
    if (!applicable.length) return false;
    const facts = { action, at: BigInt(at), executor: principals(executors), receipt: principals(receipts),
      resumes: BigInt(resumes), ...(halt && { halt }), ...(signers && { signer: principals(signers) }) };
    const rows = components.length ? components.map(item => ({ ...componentData(item), ...facts })) : [facts];
    return applicable.some(rule => {
      const matches = predicate()(rule.when);
      return rows.some(row => matches(row) !== false);
    });
  } catch { return true; }
}

function consideration(input) {
  const row = exact(input, ["unit", "from", "to", "amount", "fee"]);
  check(identifier(row.unit) && publicKey(row.from) && publicKey(row.to) && row.from !== row.to &&
    amountOf(row.fee, true) <= amountOf(row.amount));
  return freeze(row);
}

function link(input) {
  const row = exact(input, ["grant", "signature"]);
  const g = exact(row.grant, ["id", "issuer", "delegate", "parent", "contract", "start", "valid_until", "depth"],
    ["deny", "consideration"]);
  check(identifier(g.id) && publicKey(g.issuer) && publicKey(g.delegate) && g.issuer !== g.delegate &&
    graphId(g.contract) && (g.parent === null || graphId(g.parent)) && clock(g.start) && clock(g.valid_until) &&
    g.start < g.valid_until && clock(g.depth) && g.depth <= 7 &&
    typeof row.signature === "string" && /^[0-9a-f]{128}$/.test(row.signature));
  if (Object.hasOwn(g, "deny")) g.deny = contractDenials(g.deny);
  if (Object.hasOwn(g, "consideration")) g.consideration = list(g.consideration, 16, consideration);
  return freeze({ grant: freeze(g), signature: row.signature });
}

function executionActor(input, chain) {
  const actor = exact(input, ["mode", "principal", "signer", ...(chain.length ? ["capability_id", "chain_hash"] : [])]);
  check(publicKey(actor.principal) && publicKey(actor.signer));
  if (!chain.length) check(actor.mode === "direct" && actor.principal === actor.signer);
  else check(actor.mode === "delegated" && actor.signer !== actor.principal &&
    actor.capability_id === chain.at(-1).grant.id && actor.chain_hash === commitment("chain", chain));
  return freeze(actor);
}

// Synchronous liveness check for an already authenticated private order
// held across restarts. Admission always uses verifyExecutor below. The
// execution signature itself is verified by the signed-order handler.
export function liveExecutor({ actor, chain = [], at, active }) {
  try {
    if (!clock(at)) return false;
    const links = list(chain, 8, row => row);
    const identity = executionActor(actor, links);
    return links.every(({ grant, signature }, i) =>
      grant.issuer === (i ? links[i - 1].grant.delegate : identity.principal) &&
      (i < links.length - 1 || grant.delegate === identity.signer) &&
      at >= grant.start && at < grant.valid_until && active(grant, signature) === true);
  } catch { return false; }
}

// Execute is an exact contract scope of the same signed Meadowcap chain
// used by payment grants. A descendant can only shrink time and depth.
// Every ancestor's restrictions and consideration still apply. No grant
// authorizes spending outside the full template signed by its parties.
export async function verifyExecutor({ actor, chain = [], contract, executor, at, active, legs = [] }) {
  const links = list(chain, 8, link);
  const identity = executionActor(actor, links);
  check(graphId(contract) && executor.principal === identity.principal &&
    (!links.length || executor.delegable === true));
  let parent = null;
  const seen = new Set([identity.principal]);
  const ids = new Set();
  for (const { grant } of links) {
    check(grant.contract === contract && grant.issuer === (parent?.delegate ?? identity.principal) &&
      !seen.has(grant.delegate) && !ids.has(grant.id));
    if (parent) check(grant.parent === commitment("grant", parent) && grant.depth < parent.depth &&
      grant.start >= parent.start && grant.valid_until <= parent.valid_until);
    else check(grant.parent === null);
    seen.add(grant.delegate);
    ids.add(grant.id);
    parent = grant;
  }
  const deny = freeze(links.flatMap(({ grant }) => grant.deny ?? []));
  const prices = freeze(links.flatMap(({ grant }) => grant.consideration ?? []));
  if (prices.length) {
    const remaining = legs.filter(leg => leg.kind === "transfer");
    for (const price of prices) {
      const index = remaining.findIndex(leg => Object.entries(price).every(([key, value]) => leg[key] === value));
      check(index >= 0);
      remaining.splice(index, 1);
    }
  }
  for (const { grant, signature } of links) check(await verifies(grant.issuer, signature, "grant", grant));
  const current = (now = at) => liveExecutor({ actor: identity, chain: links, at: now, active });
  check(current());
  const proof = { actor: identity, chain: links, deny, consideration: prices };
  Object.defineProperty(proof, "current", { value: current });
  return freeze(proof);
}
