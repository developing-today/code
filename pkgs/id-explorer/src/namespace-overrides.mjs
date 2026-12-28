// #32435. Private, authenticated host operations. The guest cannot choose
// the policy, omit a host record, supply a key or answer its own prompt.
import { splitName, versionRank } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";

const encoder = new TextEncoder();
const schema = "id.namespace.override/v1";
const issuers = ["user", "server", "app"];
const modes = ["pin-exact", "pin-version", "float-newest", "float-within-major", "float-ranked", "float-lineage", "replace"];
const branches = ["newest-within-branch", "float-to-newest"];
const dimensions = ["context", "app", "user", "device", "namespace", "kind", "signature"];
const graphId = s => typeof s === "string" && stableId.test(s);
const keyId = s => typeof s === "string" && /^[0-9a-f]{64}$/.test(s);
const instant = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const text = (s, n) => typeof s === "string" && s.trim().length > 0 && s.length <= n &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(s);
const path = s => typeof s === "string" && splitName("u-" + "a".repeat(64) + "/" + s)?.path === s;
const ascii = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const equal = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const commit = (schema, value) => graphRecord({ schema, value }).id;
export const OVERRIDE_PREFERENCES = Object.freeze({ user: 1_000_000, server: 1_000_000, app: 500_000 });
const preferenceVersion = values => commit("id.namespace.override-preferences/v1", values);
export const OVERRIDE_RANK_VERSION = preferenceVersion(OVERRIDE_PREFERENCES);

function check(ok, code = "override") {
  if (!ok) throw Object.assign(Error("Namespace resolution refused"), { code });
}

function fields(input, required, optional = []) {
  check(input && [null, Object.prototype].includes(Object.getPrototypeOf(input)));
  const names = [...required, ...optional], out = {};
  check(Reflect.ownKeys(input).every(k => names.includes(k)));
  for (const key of names) {
    const field = Object.getOwnPropertyDescriptor(input, key);
    if (!field && optional.includes(key)) continue;
    check(field?.enumerable && Object.hasOwn(field, "value") && field.value !== undefined);
    out[key] = field.value;
  }
  return out;
}

function frozen(value) {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) frozen(child);
    Object.freeze(value);
  }
  return value;
}

function scope(input) {
  const row = fields(input, ["name"], dimensions);
  const name = row.name;
  check(path(name) || name === "*" || (typeof name === "string" && name.endsWith("/*") && path(name.slice(0, -2))));
  for (const k of ["app", "device", "namespace"]) if (k in row) check(graphId(row[k]));
  for (const k of ["context", "kind", "signature"]) if (k in row) check(text(row[k], k === "signature" ? 1024 : 128));
  if ("user" in row) check(validPersonID(row.user));
  return Object.freeze(row);
}

function rule(input) {
  const row = fields(input, ["issuer", "scope", "mode", "reason", "issued", "expires"],
    ["target", "version", "lineage", "confirm"]);
  row.scope = scope(row.scope);
  const { issuer, mode } = row;
  check(issuers.includes(issuer) && modes.includes(mode) && text(row.reason, 1024) &&
    instant(row.issued) && instant(row.expires) && row.issued < row.expires);
  if (issuer === "user") check(row.scope.user && row.scope.device);
  if (issuer === "app") check(row.scope.app);
  if ("confirm" in row) check(issuer === "app" && typeof row.confirm === "boolean");
  check((mode === "pin-exact" || mode === "replace") ? graphId(row.target) : !("target" in row));
  check((mode === "pin-version" || mode === "float-within-major") ? text(row.version, 128) : !("version" in row));
  check(mode === "float-lineage" ? graphId(row.lineage) : !("lineage" in row));
  return Object.freeze({ schema, ...row });
}

const message = event => encoder.encode(event.schema + "\n" + JSON.stringify(event));
async function seal(privateKey, event) {
  const bytes = await crypto.subtle.sign("Ed25519", privateKey, message(event));
  const signature = Array.from(new Uint8Array(bytes), n => n.toString(16).padStart(2, "0")).join("");
  return Object.freeze({ event, signature });
}

async function verify(pin, signed) {
  check(keyId(pin) && typeof signed.signature === "string" && /^[0-9a-f]{128}$/.test(signed.signature), "signature");
  const bytes = s => Uint8Array.from(s.match(/../g), pair => parseInt(pair, 16));
  const key = await crypto.subtle.importKey("raw", bytes(pin), "Ed25519", false, ["verify"]);
  check(await crypto.subtle.verify("Ed25519", key, bytes(signed.signature), message(signed.event)), "signature");
}

export async function signOverride(privateKey, input) {
  return seal(privateKey, rule(input));
}

function signedRule(input) {
  const { event, signature } = fields(input, ["event", "signature"]);
  const parsed = fields(event, ["schema", "issuer", "scope", "mode", "reason", "issued", "expires"],
    ["target", "version", "lineage", "confirm"]);
  delete parsed.schema;
  const signed = { event: rule(parsed), signature };
  check(typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature) && equal(input, signed));
  return frozen(signed);
}

function request(input) {
  const row = fields(input, ["context", "app", "user", "device", "query", "records"], ["previous", "confirm"]);
  check(text(row.context, 128) && graphId(row.app) && (row.user === null || validPersonID(row.user)) && graphId(row.device));
  if (row.previous != null) check(graphId(row.previous));
  if ("confirm" in row) check(typeof row.confirm === "boolean");
  const query = fields(row.query, ["name"], ["namespace", "kind", "signature"]);
  check(path(query.name));
  for (const key of ["namespace", "kind", "signature"]) if (query[key] == null) delete query[key];
  row.query = scope(query);
  check(Array.isArray(row.records) && Object.getPrototypeOf(row.records) === Array.prototype &&
    Reflect.ownKeys(row.records).length === row.records.length + 1);
  row.records = Array.from({ length: row.records.length }, (_, i) => {
    const item = Object.getOwnPropertyDescriptor(row.records, i);
    check(item?.enumerable && Object.hasOwn(item, "value"));
    return signedRule(item.value);
  });
  return frozen(row);
}

function config(input) {
  const { version, strategies = ["ladder"], combine = "first", stable = branches[0], pre1, nonSemVer, tie, preferences } =
    fields(input, ["version", "pre1", "nonSemVer", "tie"], ["strategies", "combine", "stable", "preferences"]);
  check(graphId(version) && Array.isArray(strategies) && strategies.length > 0 &&
    [...strategies].every(s => ["ladder", "specificity", "ranking-led"].includes(s)) &&
    new Set(strategies).size === strategies.length && ["first", "consensus", "majority"].includes(combine) &&
    [stable, pre1, nonSemVer].every(s => branches.includes(s)) && ["ascii", "ranked", "recent"].includes(tie), "policy");
  const result = { version, strategies: [...strategies], combine, stable, pre1, nonSemVer, tie };
  if (preferences !== undefined) {
    result.preferences = fields(preferences, issuers);
    check(Object.values(result.preferences).every(n => instant(n) && n <= 1_000_000_000), "policy");
  }
  return frozen(result);
}

function exactScope({ context, app, user, device, query }) {
  return scope({ context, app, ...(user ? { user } : {}), device, ...query });
}

function matches(pattern, exact) {
  const { name } = pattern;
  return dimensions.every(key => !(key in pattern) || pattern[key] === exact[key]) &&
    (name === "*" || name === exact.name || (name.endsWith("/*") && exact.name.startsWith(name.slice(0, -1))));
}

const specificity = event => {
  const { name } = event.scope;
  const prefix = name === "*" ? 0 : name.endsWith("/*") ? name.split("/").length - 1 : 9;
  return prefix * 10 + Object.keys(event.scope).length;
};
const priority = row => issuers.indexOf(row.event.issuer);
const specific = (a, b) => specificity(b.event) - specificity(a.event);
const recent = (a, b) => b.event.issued - a.event.issued || ascii(a.id, b.id);
const ladder = (a, b) => priority(a) - priority(b) || specific(a, b) || recent(a, b);

function sameVersion(a, b) {
  const rank = versionRank(a);
  return rank === null ? a === b : rank === versionRank(b);
}

function within(base, candidate, policy) {
  const numeric = versionRank(base);
  const mode = numeric === null ? policy.nonSemVer : Number(base.split(".")[0]) === 0 ? policy.pre1 : policy.stable;
  if (mode === "float-to-newest") return true;
  if (numeric === null) return base === candidate;
  const next = versionRank(candidate);
  if (!next) return false;
  const length = Number(base.split(".")[0]) === 0 ? 19 : 9;
  return next.slice(0, length) === numeric.slice(0, length);
}

function alternative(rule, pool, policy, trust, req) {
  const { mode, version, target, lineage } = rule.event;
  let choices;
  switch (mode) {
    case "pin-exact":
    case "replace": choices = pool.filter(c => c.target === target); break;
    case "pin-version": choices = pool.filter(c => sameVersion(version, c.version)); break;
    case "float-within-major": choices = pool.filter(c => within(version, c.version, policy)); break;
    case "float-lineage": choices = pool.filter(c => trust.lineage?.(c, lineage, req) === true); break;
    case "float-ranked": choices = pool.filter(c => c.rank !== null); break;
    case "float-newest": choices = [...pool]; break;
    default: check(false);
  }
  check(choices.length > 0, "unavailable");
  const rank = c => c.rank ?? Number.MAX_SAFE_INTEGER;
  const tie = (a, b) => (policy.tie === "recent" ? b.created - a.created :
    policy.tie === "ranked" ? rank(a) - rank(b) : 0) || ascii(a.binding, b.binding) || ascii(a.target, b.target);
  if (mode === "float-ranked") choices.sort((a, b) => rank(a) - rank(b));
  else if (mode.startsWith("float-")) {
    // If opaque labels participate, chronology orders the entire set.
    // Mixing numeric and chronological comparisons pairwise is not transitive.
    const numeric = choices.every(c => versionRank(c.version));
    choices.sort((a, b) => (numeric ? ascii(versionRank(b.version), versionRank(a.version)) :
      b.created - a.created) || tie(a, b));
  } else choices.sort(tie);
  return { rule, choice: choices[0] };
}

// Scheme 3 intersects all hard pins, then adjusts the actual #32463
// scores. Re-signing a preference cannot stack more weight for a tier.
function rankingLed(records, pool, policy, trust, req) {
  const sorted = [...records].sort(ladder);
  const hard = sorted.filter(r => r.event.mode.startsWith("pin-"));
  const survivors = pool.filter(c => hard.every(({ event }) => event.mode === "pin-exact" ?
    c.target === event.target : sameVersion(c.version, event.version)));
  check(survivors.length, "conflict");
  const preferences = policy.preferences ?? OVERRIDE_PREFERENCES;
  const soft = new Map();
  for (const r of sorted) {
    if (hard.includes(r) || soft.has(r.event.issuer)) continue;
    soft.set(r.event.issuer, alternative(r, pool, policy, trust, req));
  }
  const prepared = survivors.map(choice => {
    const base = choice.score;
    check(Number.isSafeInteger(base), "ranking");
    const contributions = [];
    let total = base;
    for (const [issuer, { rule, choice: preferred }] of soft) {
      if (preferred.target !== choice.target) continue;
      const points = preferences[issuer];
      contributions.push({ issuer, rule: rule.id, points });
      total += points;
    }
    check(Number.isSafeInteger(total), "ranking");
    return { binding: choice.binding, target: choice.target, base, contributions, total };
  });
  const weighted = [...prepared].sort((a, b) =>
    b.total - a.total || ascii(a.binding, b.binding) || ascii(a.target, b.target));
  // Raw scores cannot reconstruct a canonical answer, a tie broken by
  // home, or an explicit head followed by unranked historical bindings.
  // Without a pin or a winning preference, keep the prepared order.
  const useDefault = !hard.length && !weighted[0].contributions.some(c => c.points > 0);
  if (useDefault) check(survivors[0].rank === 0, "unavailable");
  const scores = useDefault ? prepared : weighted;
  const best = scores[0], choice = survivors.find(c => c.binding === best.binding);
  const support = best.contributions.filter(c => c.points > 0).sort((a, b) => b.points - a.points);
  const rule = hard[0] ?? soft.get(support[0]?.issuer)?.rule ?? null;
  return { rule, choice, weighted: { version: preferenceVersion(preferences), preferences,
    filters: hard.map(r => r.id), scores } };
}

function decide(records, pool, policy, trust, req, fallback) {
  const proposals = policy.strategies.map(strategy => {
    if (strategy === "ranking-led" && records.length)
      return { strategy, ...rankingLed(records, pool, policy, trust, req) };
    if (!records.length) {
      check(fallback, "unavailable");
      return { strategy, rule: null, choice: fallback };
    }
    const order = strategy === "specificity" ? (a, b) => specific(a, b) || ladder(a, b) : ladder;
    const rows = [...records].sort(order);
    return { strategy, ...alternative(rows[0], pool, policy, trust, req) };
  });
  const minimum = policy.combine === "first" ? 1 : policy.combine === "consensus" ? proposals.length :
    Math.floor(proposals.length / 2) + 1;
  const winner = proposals.find(a => proposals.filter(b => b.choice.target === a.choice.target).length >= minimum);
  check(winner, "conflict");
  for (const { weighted } of proposals)
    if (weighted) check(weighted.scores.some(c => c.binding === winner.choice.binding), "conflict");
  return { winner, proposals };
}

export { config as overrideConfig };

// Both a prefiltered ranking and a private selection can contribute
// marks. Never copy a private report, actor or host label into a trace.
function traceTakedowns(marks, rows = []) {
  check(Array.isArray(rows));
  let blocked = false;
  for (const { state, scope, rationale } of rows) {
    check(["annotated", "suspended"].includes(state) &&
      ["object", "binding", "name", "namespace-resolution"].includes(scope) &&
      ["impersonation", "misattribution", "fraud-deception", "abusive-content",
        "not-substantiated", "other-with-note"].includes(rationale));
    if (state === "suspended") blocked = true;
    marks.set([scope, state, rationale].join(), { scope, state, rationale,
      ...(state === "annotated" ? { label: "under takedown review" } : {}) });
  }
  return blocked;
}

function candidates(req, trust, now) {
  const ranking = trust.ranking(req), { trace } = ranking;
  check(Array.isArray(ranking.ranked) && ["live", "snapshot", "deterministic"].includes(trace?.mode) &&
    instant(trace.asOf) && trace.asOf <= now && (trace.mode === "live" || graphId(trace.state)) &&
    (trace.mode !== "snapshot" || instant(trace.precisionMs) && trace.precisionMs > 0));
  const first = ranking.ranked[0] ?? null;
  check(equal(first, ranking.winner) && trace.winner === (first?.binding ?? null) &&
    trace.target === (first?.target ?? null) && text(trace.via, 128));
  const facts = Object.freeze({
    via: trace.via, mode: trace.mode, asOf: trace.asOf, state: trace.state ?? null,
    precisionMs: trace.precisionMs ?? null, weights: trace.weights ?? null, policy: trace.policy ?? null,
    winner: trace.winner, target: trace.target,
  });
  for (const key of ["state", "weights", "policy"]) check(facts[key] === null || graphId(facts[key]));
  const pool = [], bindings = new Set(), marks = new Map();
  traceTakedowns(marks, trace.takedowns);
  let skipped = 0;
  function add(row, rank) {
    if (trust.eligible(row, req) !== true) return;
    const { namespace, binding, target, version, created } = row;
    check([namespace, binding, target].every(graphId) && (version === "" || text(version, 128)) &&
      instant(created) && created <= now && !bindings.has(binding));
    if ((req.query.namespace && req.query.namespace !== namespace) ||
      (req.query.kind && req.query.kind !== row.kind) ||
      (req.query.signature && req.query.signature !== row.signature)) return;
    bindings.add(binding);
    if (trust.takedown) {
      const projection = trust.takedown(row, req);
      const blocked = traceTakedowns(marks, projection.takedowns);
      check(typeof projection.eligible === "boolean" && (!blocked || !projection.eligible));
      if (projection.eligible !== true) {
        if (rank !== null) skipped++;
        return;
      }
      if (rank !== null) rank -= skipped;
    }
    const score = row.score ?? null;
    check(score === null || Number.isSafeInteger(score));
    pool.push(Object.freeze({ namespace, binding, target, version, created, rank, score }));
  }
  ranking.ranked.forEach(add);
  const extra = trust.alternatives ? trust.alternatives(req) : [];
  check(Array.isArray(extra));
  for (const row of extra) add(row, null);
  const fallback = pool.find(row => row.rank === 0) ?? null;
  const replaced = skipped && facts.winner !== fallback?.binding;
  return { facts: replaced ? { ...facts, winner: fallback?.binding ?? null, target: fallback?.target ?? null,
    via: "ranked" } : facts, pool, fallback, marks: [...marks.values()] };
}

// A hard app pin can be the displayed rule even when the winning score
// includes a device or server preference. Read the signed proposals
// so policy changes leave earlier ledgers immutable and replayable.
export function alteredResolution({ altered, inputs, trace }) {
  if (altered === true) return true;
  const applied = new Set();
  for (const [index, proposal] of trace.proposals.entries()) {
    // Hard filters constrain every composition, even a later strategy in "first".
    for (const id of proposal.weighted?.filters ?? []) applied.add(id);
    if (proposal.target !== trace.target || (trace.combine === "first" && index !== 0)) continue;
    if (proposal.rule) applied.add(proposal.rule);
    // Weighted scores are recorded winner first. A zero weight has no effect.
    for (const item of proposal.weighted?.scores[0].contributions ?? [])
      if (item.points > 0) applied.add(item.rule);
  }
  return inputs.some(({ id, signed: { event } }) => applied.has(id) &&
    (event.issuer === "user" || event.issuer === "server" || event.mode === "replace"));
}

function plan(req, trust, prior, keys, now) {
  const policy = config(trust.policy(req.context));
  const { pool, fallback, facts, marks } = candidates(req, trust, now);
  const exact = exactScope(req);
  const records = req.records.map((signed, index) => {
    const { event } = signed;
    check(trust.key(event.issuer, event.scope) === keys[index], "signature");
    return { id: commit("id.namespace.signed-override/v1", signed), event, key: keys[index], signed };
  }).filter(row => matches(row.event.scope, exact));
  for (const { event } of records) check(event.issued <= now && now < event.expires, "stale");
  const { winner, proposals } = decide(records, pool, policy, trust, req, fallback);
  const { rule, choice, strategy } = winner;
  const { target, binding } = choice;
  const issuer = rule?.event.issuer ?? "ranked", reason = rule?.event.reason ?? "Authorized ranked default";
  const mode = rule?.event.mode ?? "float-ranked";
  const privileged = trust.privileged(req);
  check(privileged === null || graphId(privileged), "privileged");
  if (privileged && (target !== privileged || mode !== "pin-exact"))
    check(trust.approved?.(privileged, target, req, binding) === true, "privileged");
  const app = records.filter(r => r.event.issuer === "app").sort(ladder);
  const required = trust.requireConfirmation(req);
  check(typeof required === "boolean");
  const ask = required || req.confirm === true || app.some(r => r.event.confirm);
  const previous = prior?.target ?? (app.length && ask ?
    alternative(app[0], pool, policy, trust, req).choice.target : fallback?.target ?? null);
  const change = ask && previous !== null && previous !== target ?
    { name: req.query.name, context: req.context, previous, target, rule: issuer, reason } : null;
  // Store scoped commitments and signatures, never a full social graph.
  const inputs = records.map(({ id, key, signed }) => ({ id, key, signed }));
  const trace = {
    policy: policy.version, context: req.context, strategy, combine: policy.combine,
    via: binding === facts.winner && facts.via === "server-canonical" ? "server-canonical" : issuer,
    mode, reason, rule: issuer, target, binding, ranking: facts,
    ...(marks.length ? { takedowns: marks } : {}),
    proposals: proposals.map(p => ({ strategy: p.strategy, rule: p.rule?.id ?? null,
      binding: p.choice.binding, target: p.choice.target, ...(p.weighted ? { weighted: p.weighted } : {}) })),
  };
  return frozen({
    key: trust.key("server", exact), scope: exact, policy, privileged, inputs,
    candidates: commit("id.namespace.candidates/v1", pool),
    ranking: facts, fallback, change, target, binding, rule: issuer, reason,
    altered: alteredResolution({ inputs, trace }), trace,
  });
}

function result(id, receipt) {
  const { target, binding, rule, reason, previous, trace } = receipt.event;
  const altered = alteredResolution(receipt.event);
  return frozen({ id, ledger: id, target, binding, rule, reason, altered, previous, trace, receipt });
}

export class NamespaceOverrides {
  #authority;
  #trust;

  constructor(authority, trust) {
    this.#authority = authority;
    this.#trust = trust;
    const { sql } = authority;
    sql(`CREATE TABLE IF NOT EXISTS namespace_resolution_ledgers(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, scope TEXT NOT NULL, record TEXT NOT NULL)`);
    sql("CREATE INDEX IF NOT EXISTS latest_resolution ON namespace_resolution_ledgers(scope,seq)");
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_resolution_${op}
      BEFORE ${op} ON namespace_resolution_ledgers BEGIN SELECT RAISE(ABORT,'immutable resolution'); END`);
  }

  async #read(id) {
    check(graphId(id));
    const row = this.#authority.sql("SELECT record FROM namespace_resolution_ledgers WHERE id=?", id)[0];
    check(row, "gap");
    const receipt = frozen(JSON.parse(row.record)), { event } = receipt;
    check(commit("id.namespace.signed-resolution/v1", receipt) === id &&
      event.schema === "id.namespace.resolution/v1" && this.#trust.historical(event.key, event.issued, id) === true, "signature");
    await verify(event.key, receipt);
    check(this.#trust.historical(event.key, event.issued, id) === true, "signature");
    return receipt;
  }

  async resolve(input) {
    const req = request(input), trust = this.#trust, { sql, atomic } = this.#authority;
    const scope = exactScope(req), scopeId = commit("id.namespace.resolution-scope/v1", scope);
    const latest = () => sql("SELECT id FROM namespace_resolution_ledgers WHERE scope=? ORDER BY seq DESC LIMIT 1",
      scopeId)[0]?.id ?? null;
    const head = latest(), previous = req.previous ?? head;
    // A historical branch cannot supply its own baseline and conceal
    // the last observed change. Historical playback uses replay() only.
    check(previous === head, "stale");
    const prior = previous ? (await this.#read(previous)).event : null;
    if (prior) check(equal(scope, prior.scope), "scope");
    const keys = [];
    for (const signed of req.records) {
      const key = trust.key(signed.event.issuer, signed.event.scope);
      await verify(key, signed);
      keys.push(key);
    }
    const capture = () => {
      check(latest() === head && (!prior || trust.historical(prior.key, prior.issued, previous) === true), "stale");
      return plan(req, trust, prior, keys, Date.now());
    };
    const proposed = atomic(capture);
    check(keyId(proposed.key), "signature");
    if (proposed.change) check(await trust.confirm?.(proposed.change) === true, "declined");
    const signer = await trust.signer(), issued = Date.now(), nonce = crypto.randomUUID();
    const ranked = proposed.fallback ? await seal(signer, frozen({
      schema: "id.namespace.ranked-default/v1", scope, mode: "float-ranked", reason: "Authorized ranked default",
      binding: proposed.fallback.binding, target: proposed.fallback.target, ranking: proposed.ranking, issued, nonce,
    })) : null;
    if (ranked) await verify(proposed.key, ranked);
    const replay = { scope, mode: "pin-exact", reason: "Exact recorded answer",
      binding: proposed.binding, target: proposed.target };
    const receipt = await seal(signer, frozen({ schema: "id.namespace.resolution/v1", ...proposed,
      previous, issued, nonce, ranked, replay, confirmed: proposed.change !== null }));
    await verify(proposed.key, receipt);
    const id = commit("id.namespace.signed-resolution/v1", receipt);
    return atomic(() => {
      check(Date.now() >= issued && equal(capture(), proposed), "stale");
      sql("INSERT INTO namespace_resolution_ledgers(id,scope,record) VALUES(?,?,?)",
        id, scopeId, JSON.stringify(receipt));
      return result(id, receipt);
    });
  }

  // Exact replay and score checking never look up a name, refresh a
  // ranking, fetch bytes or use a replacement. The host supplies only its
  // offline authenticated inventory and local safety verdict.
  async replay(id, purpose = "replay") {
    check(purpose === "replay" || purpose === "check");
    const receipt = await this.#read(id);
    const { target, trace, replay } = receipt.event;
    check(replay?.mode === "pin-exact" && replay.target === target && replay.binding === receipt.event.binding &&
      equal(replay.scope, receipt.event.scope), "gap");
    const status = this.#trust.local(target, id, purpose, replay);
    check(status?.eligible === true && typeof status.retracted === "boolean", "withheld");
    const { retracted } = status;
    const runnable = status.held === true && status.safe === true &&
      (purpose === "replay" || (!retracted && status.authoritative === true));
    return frozen({ ...result(id, receipt), rule: "run", reason: replay.reason, retracted, runnable,
      publishable: purpose === "check" && runnable && !retracted && status.publishable === true,
      trace: { ...trace, rule: "run", mode: replay.mode, originalRule: trace.rule,
        reason: replay.reason, purpose, retracted, missing: status.held !== true } });
  }
}
