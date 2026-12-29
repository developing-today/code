import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { rankNamespaces } from "../src/namespace-ranking.mjs";
import { defaultWeights } from "../src/namespace-weights.mjs";
import { alteredResolution, NamespaceOverrides, OVERRIDE_RANK_VERSION, overrideConfig,
  signOverride } from "../src/namespace-overrides.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const uid = "u-" + "a".repeat(64), app = id(1), device = id(2);
const branch = "newest-within-branch", newest = "float-to-newest";
const query = { name: "code/paint", kind: "roc fn", signature: "(Color) -> Image" };
const eventTime = Date.UTC(2026, 0, 5);
const refused = (promise, code) => assert.rejects(promise, { code });

function candidate(n, version, created = eventTime - 100 + n) {
  return { ...query, score: (3 - n) * 750_000, namespace: id(10 + n), binding: id(30 + n), target: id(50 + n), version, created };
}

async function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  const authority = new NamespaceAuthority(db), { sql } = authority;
  const keys = {}, pins = {};
  for (const issuer of ["app", "user", "server"]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    keys[issuer] = pair.privateKey;
    pins[issuer] = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
  }
  const rows = [candidate(1, "2.0"), candidate(2, "1.2.5"), candidate(3, "1.10.0")];
  const state = {
    now: eventTime, required: false, privileged: null, approval: null, allow: true,
    policy: { version: id(80), pre1: branch, nonSemVer: branch, tie: "ascii" },
    local: { eligible: true, held: true, safe: true, retracted: false, authoritative: true },
    denied: new Set(), prompts: [], history: new Set([pins.server]),
  };
  t.mock.method(Date, "now", () => state.now);
  const trust = {
    signer: () => keys.server, key: issuer => pins[issuer], historical: key => state.history.has(key),
    policy: () => state.policy,
    ranking: () => ({ ranked: rows, winner: rows[0], trace: { mode: "snapshot", state: id(81),
      precisionMs: 10, weights: id(82), asOf: eventTime, via: "ranked", target: rows[0].target, winner: rows[0].binding } }),
    eligible: row => !state.denied.has(row.target),
    privileged: () => state.privileged,
    approved: (from, to, req, binding) => from === state.privileged && req.app === app &&
      to === state.approval?.target && binding === state.approval?.binding,
    local: () => state.local, requireConfirmation: () => state.required,
    confirm: async change => { state.prompts.push(change); return state.allow; },
  };
  const open = () => new NamespaceOverrides(authority, trust);
  const store = open();
  function sign(issuer, fields, match = {}) {
    const scope = { name: query.name, ...(issuer === "user" ? { user: uid, device } :
      issuer === "app" ? { app } : {}), ...match };
    return signOverride(keys[issuer], { issuer, scope, reason: issuer + " preference", issued: eventTime,
      expires: eventTime + 1000, ...fields });
  }
  const resolve = (records = [], extra = {}) => store.resolve({
    app, user: uid, device, context: "play", query, records, ...extra,
  });
  return { rows, pins, trust, state, open, sql, sign, resolve };
}

test("ranking and selection share a redacted trace, and removed bindings cannot win the fallback", async t => {
  const { trust, resolve, rows: [first, next] } = await fixture(t);
  const rank = trust.ranking;
  const earlier = { scope: "name", state: "annotated", rationale: "impersonation", label: "private report" };
  const skipped = { scope: "binding", state: "suspended", rationale: "abusive-content" };
  trust.ranking = () => {
    const result = rank();
    result.trace.takedowns = [earlier];
    return result;
  };
  trust.takedown = row => row === first ?
    { eligible: false, takedowns: [{ ...skipped, accuser: uid }] } : { eligible: true, takedowns: [earlier] };
  const result = await resolve();
  assert.equal(result.target, next.target);
  assert.equal(result.receipt.event.ranked.event.binding, next.binding);
  assert.deepEqual(result.trace.takedowns, [{ ...earlier, label: "under takedown review" }, skipped]);
  assert.equal(JSON.stringify(result.trace).includes(uid), false);
  trust.takedown = () => ({ eligible: true, takedowns: [skipped] });
  await refused(resolve(), "override");
  trust.takedown = () => ({ eligible: true, takedowns: [{ ...earlier, rationale: "private report" }] });
  await refused(resolve(), "override");
});

test("the default ladder records signed ranked, author, server and device decisions in separate immutable ledgers", async t => {
  const { rows: [a, b, c], sign, resolve, sql } = await fixture(t);
  const base = await resolve();
  assert.equal(base.rule, "ranked");
  assert.equal(base.target, a.target);
  assert.equal(base.trace.ranking.mode, "snapshot");
  assert.equal(base.receipt.event.ranked.event.target, a.target);
  assert.match(base.receipt.event.ranked.signature, /^[a-f0-9]{128}$/);
  assert.equal(base.trace.strategy, "ladder");
  assert.equal(base.previous, null);
  const author = await sign("app", { mode: "pin-exact", target: b.target });
  const server = await sign("server", { mode: "pin-version", version: "1.10" });
  const user = await sign("user", { mode: "replace", target: a.target });
  const authored = await resolve([author]);
  assert.equal(authored.target, b.target);
  assert.equal(authored.rule, "app");
  const hosted = await resolve([author, server]);
  assert.equal(hosted.target, c.target);
  assert.equal(hosted.rule, "server");
  const personal = await resolve([server, user, author]);
  assert.equal(personal.target, a.target);
  assert.equal(personal.rule, "user");
  assert.equal(personal.reason, "user preference");
  assert.equal(personal.altered, true);
  assert.equal(personal.previous, hosted.id);
  assert.notEqual(personal.ledger, base.ledger);
  assert.equal(personal.receipt.event.inputs.length, 3);
  assert.equal((await resolve([user, server], { device: id(128) })).rule, "server");
  assert.equal(sql("SELECT count(*) AS n FROM namespace_resolution_ledgers")[0].n, 5);
  assert.throws(() => sql("DELETE FROM namespace_resolution_ledgers"), /immutable/);
});

test("signed scope, key, mode and reason are mandatory, stale or unavailable exact pins never fall through", async t => {
  const { rows: [a, b], sign, resolve, pins, state } = await fixture(t);
  const exact = { mode: "pin-exact", target: b.target };
  for (const fields of [{ ...exact, reason: "" }, { ...exact, version: "1" }, { mode: "pin-exact" },
    { ...exact, confirm: true }, { ...exact, scope: { name: query.name, user: uid } }])
    await refused(sign("user", fields), "override");
  const user = await sign("user", exact);
  const forged = structuredClone(user);
  forged.event.target = a.target;
  await refused(resolve([forged]), "signature");
  const saved = pins.user;
  pins.user = pins.server;
  await refused(resolve([user]), "signature");
  pins.user = saved;
  const unknown = await sign("user", { ...exact, target: id(250) });
  await refused(resolve([unknown]), "unavailable");
  state.denied.add(b.target);
  await refused(resolve([user]), "unavailable");
  state.now += 1000;
  await refused(resolve([user]), "stale");
});

test("specificity and the ladder can run concurrently with explicit agreement or conflict", async t => {
  const { rows: [a, b], state, sign, resolve } = await fixture(t);
  const user = await sign("user", { mode: "replace", target: b.target }, { name: "code/*" });
  const server = await sign("server", { mode: "pin-exact", target: a.target }, { context: "play", kind: query.kind });
  const records = [user, server];
  state.policy.strategies = ["specificity", "ladder"];
  const result = await resolve(records);
  assert.equal(result.target, a.target);
  assert.deepEqual(result.trace.proposals.map(p => p.target), [a.target, b.target]);
  state.policy.combine = "consensus";
  await refused(resolve(records), "conflict");
  const same = await sign("app", { mode: "pin-exact", target: b.target });
  assert.equal((await resolve([user, same])).target, b.target);
  state.policy.strategies = ["ladder", "specificity", "ranking-led"];
  state.policy.combine = "majority";
  const joint = await resolve(records);
  assert.equal(joint.trace.proposals.length, 3);
  assert.equal(joint.trace.proposals.filter(p => p.target === joint.target).length, 2);
});

test("all three issuers can float, while branch, pre-1.0, opaque versions and ties come from the pinned policy", async t => {
  const { rows, state, sign, resolve, trust } = await fixture(t);
  const [a, b, c] = rows;
  const select = async (issuer, fields) => (await resolve([await sign(issuer, fields)])).binding;
  for (const issuer of ["app", "server", "user"]) {
    assert.equal(await select(issuer, { mode: "float-within-major", version: "1.2" }), c.binding);
    assert.equal(await select(issuer, { mode: "float-newest" }), a.binding);
    assert.equal(await select(issuer, { mode: "float-ranked" }), a.binding);
    assert.equal(await select(issuer, { mode: "pin-version", version: b.version }), b.binding);
    assert.equal(await select(issuer, { mode: "replace", target: c.target }), c.binding);
  }
  trust.lineage = (row, ancestor) => ancestor === id(200) && row.target === b.target;
  assert.equal(await select("app", { mode: "float-lineage", lineage: id(200) }), b.binding);
  const floating = version => select("app", { mode: "float-within-major", version });
  state.policy.stable = newest;
  assert.equal(await floating("1.2"), a.binding);
  b.version = "0.2.9";
  c.version = "0.3.1";
  assert.equal(await floating("0.2.0"), b.binding);
  state.policy.pre1 = newest;
  assert.equal(await floating("0.2.0"), a.binding);
  b.version = "preview";
  assert.equal(await floating("preview"), b.binding);
  state.policy.nonSemVer = newest;
  assert.equal(await floating("preview"), c.binding);
  b.version = c.version = a.version;
  state.policy.tie = "recent";
  assert.equal(await floating("2"), c.binding);
  state.policy.tie = "ranked";
  assert.equal(await floating("2"), a.binding);
  state.policy.tie = "ascii";
  assert.equal(await floating("2"), rows.map(r => r.binding).sort()[0]);
  for (const field of ["pre1", "nonSemVer", "tie"]) {
    const invalid = { ...state.policy };
    delete invalid[field];
    assert.throws(() => overrideConfig(invalid));
  }
});

test("privileged pins only move under exact host approval, independently of user confirmation", async t => {
  const { rows: [a, b], state, sign, resolve } = await fixture(t);
  state.privileged = a.target;
  const author = await sign("app", { mode: "pin-exact", target: a.target, confirm: true });
  const substitute = await sign("user", { mode: "replace", target: b.target });
  await resolve([author]);
  await refused(resolve([author, substitute]), "privileged");
  state.approval = { target: b.target, binding: a.binding };
  await refused(resolve([author, substitute]), "privileged");
  assert.equal(state.prompts.length, 0);
  state.approval = b;
  const moved = await resolve([author, substitute], { confirm: false });
  assert.equal(moved.receipt.event.confirmed, true);
  assert.deepEqual(state.prompts, [{ name: query.name, context: "play", previous: a.target,
    target: b.target, rule: "user", reason: "user preference" }]);
  state.approval = null;
  await refused(resolve([await sign("app", { mode: "float-newest" })]), "privileged");
});

test("ranking-led intersects hard pins and applies soft weights at most once per authority tier", async t => {
  const { state, rows: [a, b, c], sign, resolve } = await fixture(t);
  state.policy.strategies = ["ranking-led"];
  const appChoice = await sign("app", { mode: "replace", target: b.target });
  const user = await sign("user", { mode: "replace", target: b.target });
  const first = await resolve([appChoice]);
  assert.equal(first.target, a.target);
  assert.equal(first.rule, "ranked");
  const second = await resolve([user, user, appChoice]);
  assert.equal(second.target, b.target);
  const { weighted } = second.trace.proposals[0];
  assert.equal(weighted.version, OVERRIDE_RANK_VERSION);
  assert.equal(weighted.scores.length, 3);
  assert.deepEqual(weighted.scores[0].contributions.map(c => c.points), [1_000_000, 500_000]);
  assert.equal(weighted.scores[0].total, b.score + 1_500_000);
  const server = await sign("server", { mode: "pin-version", version: c.version });
  const restricted = await resolve([user, server]);
  assert.equal(restricted.target, c.target);
  const view = restricted.trace.proposals[0].weighted;
  assert.equal(view.scores.length, 1);
  assert.equal(view.filters.length, 1);
  state.policy.strategies = ["ladder", "ranking-led"];
  await refused(resolve([user, server]), "conflict");
  await refused(resolve([server, await sign("app", { mode: "pin-exact", target: a.target })]), "conflict");
  state.policy.strategies = ["ranking-led"];
  state.policy.preferences = { user: 0, server: 0, app: 0 };
  const adjusted = await resolve([user]);
  assert.equal(adjusted.target, a.target);
  assert.notEqual(adjusted.trace.proposals[0].weighted.version, OVERRIDE_RANK_VERSION);
});

test("ranking-led preserves the canonical and explicit heads until a signed intervention wins", async t => {
  const { rows: [official, ordinary, prior], state, trust, sign, resolve, open } = await fixture(t);
  const rows = [ordinary, official].map((row, i) => {
    const era = id(70 + i), canonical = row === official;
    return { ...row, era, social: { own: !canonical }, signals: { namespace: row.namespace, era,
      home: String(i + 1).repeat(64), classification: "public", asOf: eventTime, canonical,
      claimClass: canonical ? "reserved" : "standard" } };
  });
  const options = { mode: "deterministic", asOf: eventTime, state: id(90),
    weights: { version: id(91), values: defaultWeights(query.kind) },
    admit: () => true, canonical: row => row.binding === official.binding };
  trust.ranking = req => rankNamespaces(req.query, rows, options);
  state.policy.strategies = ["ranking-led"];
  state.policy.preferences = { app: 0, user: 0, server: 0 };
  const ranked = await sign("app", { mode: "float-ranked" });
  const global = await resolve([ranked]);
  const scores = global.trace.proposals[0].weighted.scores;
  assert.ok(scores[0].total < scores[1].total);
  assert.equal(scores[0].binding, official.binding);
  assert.equal(global.binding, official.binding);
  assert.equal(global.rule, "ranked");
  assert.equal(global.trace.via, "server-canonical");
  assert.equal(global.receipt.event.ranked.event.binding, global.binding);
  assert.equal(global.altered, false);
  state.policy.preferences.app = 100;
  assert.equal((await resolve([ranked])).binding, official.binding);
  const preferred = await sign("app", { mode: "replace", target: ordinary.target });
  const moved = await resolve([preferred]);
  assert.equal(moved.binding, ordinary.binding);
  assert.equal(moved.rule, "app");
  assert.equal(moved.altered, true);
  assert.equal(moved.receipt.event.ranked.event.binding, official.binding);

  const explicit = { query: { ...query, namespace: ordinary.namespace } };
  trust.alternatives = () => [{ ...prior, namespace: ordinary.namespace, score: 500 }];
  const replace = await sign("user", { mode: "replace", target: prior.target });
  const current = await resolve([replace], explicit);
  assert.equal(current.binding, ordinary.binding);
  assert.equal(current.trace.ranking.via, "explicit");
  assert.equal(current.receipt.event.ranked.event.binding, current.binding);
  assert.equal(current.trace.proposals[0].weighted.scores[0].binding, current.binding);
  assert.equal(current.altered, false);

  state.policy.preferences.user = 100;
  const changed = await resolve([replace], explicit);
  assert.equal(changed.binding, prior.binding);
  assert.equal(changed.rule, "user");
  assert.equal(changed.altered, true);
  state.policy.preferences.user = 0;
  const pin = await sign("server", { mode: "pin-exact", target: prior.target });
  assert.equal((await resolve([pin], explicit)).binding, prior.binding);
  trust.ranking = req => rankNamespaces(req.query, [], options);
  await refused(resolve([replace], explicit), "unavailable");
  assert.equal((await open().replay(current.ledger)).binding, ordinary.binding);
});

test("only applied overrides mark a composed choice, including every binding filter", async t => {
  const { sign, resolve, state, rows: [a, b] } = await fixture(t);
  const app = await sign("app", { mode: "pin-exact", target: a.target }, { context: "play", kind: query.kind });
  const server = await sign("server", { mode: "replace", target: a.target });
  state.policy.strategies = ["specificity", "ladder"];
  assert.equal((await resolve([app, server])).altered, false);
  state.policy.combine = "consensus";
  const joint = await resolve([app, server]);
  assert.equal(joint.rule, "app");
  assert.equal(joint.altered, true);
  state.policy.combine = "first";
  state.policy.strategies = ["specificity", "ranking-led"];
  assert.equal((await resolve([app, server])).altered, false);
  const filter = await sign("server", { mode: "pin-version", version: a.version });
  assert.equal((await resolve([app, filter])).altered, true);

  state.policy.strategies = ["ranking-led"];
  const weighted = await resolve([app, server]);
  assert.equal(weighted.rule, "app");
  assert.equal(weighted.altered, true);
  // Older signed ledgers could record false despite an applied override.
  assert.equal(alteredResolution({ ...weighted.receipt.event, altered: false }), true);
  const losing = await sign("server", { mode: "replace", target: b.target });
  assert.equal((await resolve([app, losing])).altered, false);
  state.policy.preferences = { app: 0, server: 0, user: 0 };
  assert.equal((await resolve([app, server])).altered, false);
});

test("host confirmation cannot be disabled, raced or bypassed with an older observed ledger", async t => {
  const { rows: [a, b], sql, state, sign, resolve, trust } = await fixture(t);
  const base = await resolve();
  const user = await sign("user", { mode: "replace", target: b.target });
  state.required = true;
  state.allow = false;
  await refused(resolve([user], { confirm: false }), "declined");
  assert.equal(sql("SELECT count(*) AS n FROM namespace_resolution_ledgers")[0].n, 1);
  state.allow = true;
  const next = await resolve([user]);
  await refused(resolve([], { previous: base.id }), "stale");
  assert.equal(state.prompts.length, 2);
  const latest = await resolve();
  assert.equal(latest.previous, next.id);
  assert.equal(state.prompts.at(-1).previous, b.target);
  assert.equal(state.prompts.at(-1).target, a.target);
  trust.confirm = async change => {
    assert.ok(Object.isFrozen(change));
    state.policy.version = id(251);
    return true;
  };
  await refused(resolve([user]), "stale");
  trust.confirm = async () => { state.denied.add(b.target); return true; };
  await refused(resolve([user]), "unavailable");
  assert.equal(sql("SELECT count(*) AS n FROM namespace_resolution_ledgers")[0].n, 3);
});

test("concurrent prompt results cannot commit over a different accepted playthrough", async t => {
  const { rows: [, b, c], state, sign, resolve, trust, sql } = await fixture(t);
  await resolve();
  state.required = true;
  const one = await sign("user", { mode: "replace", target: b.target });
  const two = await sign("user", { mode: "replace", target: c.target });
  let release, entered;
  const paused = new Promise(resolve => { entered = resolve; });
  trust.confirm = change => {
    if (change.target === c.target) return true;
    return new Promise(resolve => { release = resolve; entered(); });
  };
  const pending = resolve([one]);
  await paused;
  const result = await resolve([two]);
  release(true);
  await refused(pending, "stale");
  assert.equal(sql("SELECT id FROM namespace_resolution_ledgers ORDER BY seq DESC LIMIT 1")[0].id, result.id);
});

test("offline replay pins exact prior answers, requires archival trust and labels retracted material", async t => {
  const { rows: [a, b], trust, pins, state, resolve, sign, open, sql } = await fixture(t);
  const initial = await resolve();
  const replacement = await resolve([await sign("server", { mode: "replace", target: b.target })]);
  assert.notEqual(replacement.id, initial.id);
  for (const key of ["policy", "ranking", "key", "signer", "eligible", "confirm"])
    trust[key] = () => { throw Error("live service called during replay"); };
  const replay = open();
  const original = await replay.replay(initial.id);
  assert.equal(original.target, a.target);
  assert.equal(original.rule, "run");
  assert.equal(original.trace.mode, "pin-exact");
  assert.equal(original.ledger, initial.id);
  assert.equal(original.publishable, false);
  assert.equal((await replay.replay(initial.id, "check")).publishable, false);
  state.local.publishable = true;
  assert.equal((await replay.replay(initial.id, "check")).publishable, true);
  state.local.authoritative = false;
  assert.equal((await replay.replay(initial.id, "check")).publishable, false);
  state.local.authoritative = true;
  state.local.retracted = true;
  assert.equal((await replay.replay(initial.id)).runnable, true);
  const check = await replay.replay(initial.id, "check");
  assert.equal(check.target, a.target);
  assert.ok(check.retracted && !check.runnable && !check.publishable);
  state.local.safe = false;
  assert.equal((await replay.replay(initial.id)).runnable, false);
  state.local.held = false;
  assert.equal((await replay.replay(initial.id)).trace.missing, true);
  state.local.eligible = false;
  await refused(replay.replay(initial.id), "withheld");
  await refused(replay.replay(id(220)), "gap");
  state.history.delete(pins.server);
  await refused(replay.replay(initial.id), "signature");
  assert.equal(sql("SELECT count(*) AS n FROM namespace_resolution_ledgers")[0].n, 2);
});

test("receipt restoration cannot replace a verified selected hash", async t => {
  const { resolve, sql, open } = await fixture(t);
  const result = await resolve();
  const changed = structuredClone(result.receipt);
  changed.event.target = id(144);
  sql("DROP TRIGGER immutable_resolution_UPDATE");
  sql("UPDATE namespace_resolution_ledgers SET record=?", JSON.stringify(changed));
  await refused(open().replay(result.id), "signature");
});
