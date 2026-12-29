import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { RANK_SIGNALS, rankNamespaces } from "../src/namespace-ranking.mjs";

const id = n => digest(Uint8Array.of(n));
const day = 86_400_000, now = Date.UTC(2026, 9, 14);
const query = { name: "multiply", kind: "roc fn", signature: "(i64, i64) -> i64" };
const refused = fn => assert.throws(fn, { code: "ranking" });
const contribution = (row, signal) => row.contributions.find(c => c.signal === signal);
function options(overrides = {}, base = 0) {
  const values = Object.fromEntries(RANK_SIGNALS.map(key => [key, base]));
  return { mode: "deterministic", state: id(250), asOf: now, admit: () => true,
    weights: { version: id(251), values: { ...values, ...overrides } } };
}

function candidate(n, changes = {}) {
  const namespace = id(n), era = id(20 + n);
  return {
    ...query, namespace, era, target: id(40 + n), binding: id(60 + n), version: "1", created: now - day,
    signals: {
      namespace, era, home: n.toString(16).repeat(64), classification: "public", claimClass: "standard",
      canonical: false, verified: false, asOf: now, firstPublished: now - 365 * day, nameLength: 16,
      edits: 3, editTimes: [now - 30 * day, now - 2 * day, now - day], latestEdit: now - day,
      activity: [now - day], freeze: "none", annotations: [], dormant: false, lapsed: false,
      revoked: false, similarity: { lookalikes: 0 },
    },
    social: {}, ...changes,
  };
}

test("typed and generic lookups filter by exact kind, signature and path before weighting", () => {
  const rows = [candidate(1), candidate(2, { kind: "text", signature: null, social: { own: true } }),
    candidate(3, { signature: "(f64, f64) -> f64" }), candidate(4, { name: "other" })];
  const policy = options({ own: 100 });
  const typed = rankNamespaces(query, rows, policy);
  assert.deepEqual(typed.ranked.map(item => item.target), [rows[0].target]);
  assert.equal(typed.trace.via, "ranked");
  assert.equal(typed.trace.target, rows[0].target);
  assert.equal(typed.trace.winner, rows[0].binding);
  assert.equal(typed.trace.weights, policy.weights.version);
  assert.equal(rankNamespaces({ name: "multiply", kind: "roc fn" }, rows, policy).ranked.length, 2);
  const generic = rankNamespaces({ name: "multiply" }, rows, policy);
  assert.equal(generic.ranked.length, 3);
  assert.equal(generic.winner.kind, "text");
  const miss = rankNamespaces({ ...query, kind: "data" }, rows, policy);
  assert.equal(miss.winner, null);
  assert.equal(miss.trace.via, "missing");
  assert.equal(miss.trace.target, null);
  refused(() => rankNamespaces({ ...query, admin: true }, rows, policy));
  refused(() => rankNamespaces({ ...query, name: "../secret" }, rows, policy));
  refused(() => rankNamespaces({ ...query, namespace: "studio" }, rows, policy));
});

test("all weighted facts overlap, explanations add up and scoped user evidence stays private", () => {
  const user = { id: id(200), firstSeen: now - 365 * day, activity: 20 };
  const row = candidate(1);
  Object.assign(row.signals, { verified: true, claimClass: "verified", freeze: "control", dormant: true, reverts: 2,
    similarity: { lookalikes: 1 }, annotations: ["private-note"] });
  row.social = { own: true, trusted: true, delegated: true, trustedFriend: true, friend: true,
    contact: true, delegateFriend: true, users: [user, user], reverts: 5, comments: 20, links: 20 };
  const policy = options({ reverts: -4, lookalike: -1, dormant: -1, disputed: -1 }, 3);
  const result = rankNamespaces(query, [row], policy);
  const { winner } = result;
  assert.deepEqual(winner.contributions.map(c => c.signal), RANK_SIGNALS);
  assert.equal(winner.contributions.length, 21);
  for (const c of winner.contributions) {
    assert.ok(c.value > 0 && c.value <= 1000 && Number.isSafeInteger(c.value), c.signal);
    assert.equal(c.points, c.value * c.weight);
  }
  assert.equal(winner.score, winner.contributions.reduce((sum, c) => sum + c.points, 0));
  assert.equal(contribution(winner, "age").value, 500);
  assert.equal(contribution(winner, "recentEdits").value, 167);
  assert.equal(contribution(winner, "reverts").points, -2000);
  assert.equal(contribution(winner, "verifiedTrusted").value, 1000);
  assert.equal(contribution(winner, "uniqueUsers").value, 57);
  for (const privateValue of [user.id, "private-note", "firstSeen", "activity"])
    assert.equal(JSON.stringify(result).includes(privateValue), false);
  assert.ok(Object.isFrozen(winner.contributions[0]));
  assert.throws(() => { winner.target = id(99); });
  row.social.users = [user];
  assert.deepEqual(rankNamespaces(query, [row], policy), result);
  const usage = u => {
    row.social.users = [u];
    return contribution(rankNamespaces(query, [row], policy).winner, "uniqueUsers").value;
  };
  assert.ok(usage({ ...user, activity: 0 }) < usage(user));
  assert.ok(usage({ ...user, firstSeen: now }) < usage(user));
  row.social.users = [user, { ...user, activity: 2 }];
  refused(() => rankNamespaces(query, [row], policy));
});

test("version and date are independent signals, stable ASCII ties survive input permutation", () => {
  const older = candidate(1, { version: "2", created: now - 365 * day, social: { contact: true } });
  const newer = candidate(2, { version: "10", created: now });
  const unversioned = candidate(3, { version: "" });
  const rows = [older, newer, unversioned];
  const byVersion = rankNamespaces(query, rows, options({ version: 1 }));
  assert.deepEqual(byVersion.ranked.map(r => r.version), ["10", "2", ""]);
  assert.equal(rankNamespaces(query, rows, options({ date: 1 })).winner.binding, newer.binding);
  assert.equal(rankNamespaces(query, rows, options({ contact: 3, date: 1, version: 1 })).winner.binding, older.binding);
  newer.version = "2.0.0";
  const tied = rankNamespaces(query, rows, options({ version: 1 }));
  assert.equal(tied.trace.tied, true);
  assert.equal(tied.trace.tieBreak, "ascii-home-namespace-binding-target");
  assert.equal(tied.winner.home, older.signals.home);
  assert.deepEqual(rankNamespaces(query, [...rows].reverse(), options({ version: 1 })), tied);
  newer.signals.home = older.signals.home;
  const sameHome = rankNamespaces(query, [older, newer], options());
  assert.equal(sameHome.winner.namespace, [older.namespace, newer.namespace].sort()[0]);
  refused(() => rankNamespaces(query, [older, older], options()));
  refused(() => rankNamespaces(query, [candidate(1, { version: "latest" })], options()));
});

test("canonical provenance is an authority decision and explicit namespace selection bypasses ranking", () => {
  const ordinary = candidate(1, { social: { own: true } });
  const canon = candidate(2);
  Object.assign(canon.signals, { claimClass: "reserved", canonical: true });
  const rows = [ordinary, canon], policy = options({ own: 10000 });
  assert.equal(rankNamespaces(query, rows, policy).winner.namespace, ordinary.namespace);
  policy.canonical = row => row.binding === canon.binding;
  const global = rankNamespaces(query, rows, policy);
  assert.equal(global.winner.binding, canon.binding);
  assert.equal(global.trace.via, "server-canonical");
  assert.equal(global.trace.explicit, false);
  assert.deepEqual(global.winner.contributions, []);
  assert.ok(global.ranked[1].score > global.winner.score);
  delete policy.weights;
  for (const row of rows) {
    const answer = rankNamespaces({ ...query, namespace: row.namespace }, rows, policy);
    assert.equal(answer.trace.via, row === canon ? "server-canonical" : "explicit");
    assert.equal(answer.trace.explicit, true);
    assert.equal(answer.trace.weights, null);
    assert.deepEqual(answer.winner.contributions, []);
    assert.equal(answer.winner.target, row.target);
  }
  const at = { ...query, namespace: ordinary.namespace };
  refused(() => rankNamespaces(at, [ordinary, { ...ordinary, binding: id(115) }], policy));
  policy.admit = () => false;
  assert.equal(rankNamespaces(at, rows, policy).winner, null);
});

test("popularity cannot admit inaccessible, altered, lapsed, withheld or stale candidates", () => {
  const privateRow = candidate(1), frozen = candidate(2), stale = candidate(3);
  const lost = candidate(4), withdrawn = candidate(5), wrongNamespace = candidate(6);
  privateRow.signals.classification = "private";
  frozen.signals.freeze = "full";
  stale.signals.era = id(231);
  lost.signals.lapsed = true;
  withdrawn.signals.revoked = true;
  wrongNamespace.signals.namespace = id(232);
  const rows = [privateRow, frozen, stale, lost, withdrawn, wrongNamespace];
  const policy = options({ own: 1_000_000 });
  for (const row of rows) row.social.own = true;
  assert.deepEqual(rankNamespaces(query, rows, policy).ranked, []);
  assert.equal(rankNamespaces(query, rows, { ...policy, ceiling: "private" }).winner.namespace, privateRow.namespace);
  const withheld = candidate(7);
  Object.defineProperty(withheld, "social", { get() { throw Error("inspected private data"); } });
  for (const status of [false, "unknown", "missing", "denied", null, Promise.resolve(true)]) {
    const check = { ...policy, admit: () => status };
    assert.deepEqual(rankNamespaces(query, [withheld], check).ranked, []);
  }
  refused(() => rankNamespaces(query, rows, { ...policy, admit: null }));
});

test("a scoped host can explicitly withhold the local revert count", () => {
  const row = candidate(1);
  row.signals.reverts = 5;
  row.social.reverts = null;
  const { winner } = rankNamespaces(query, [row], options({ reverts: -4 }));
  assert.equal(contribution(winner, "reverts").value, null);
});

test("foreign facts retain unknown history and cannot confer canonical authority", () => {
  const mirror = candidate(1);
  Object.assign(mirror.signals, {
    mirror: true, registration: id(201), readOnly: true, issued: now - 100, expires: now + 100,
    edits: null, editTimes: null, latestEdit: null, firstPublished: null, dormant: null, similarity: null,
  });
  const policy = options({}, 1);
  const { winner } = rankNamespaces(query, [mirror], policy);
  for (const key of ["age", "edits", "recentEdits", "recency", "reverts", "lookalike", "dormant"]) {
    assert.equal(contribution(winner, key).value, null);
    assert.equal(contribution(winner, key).points, 0);
  }
  mirror.signals.canonical = true;
  mirror.signals.claimClass = "reserved";
  assert.equal(rankNamespaces(query, [mirror], { ...policy, canonical: () => true }).winner, null);
  mirror.signals.canonical = false;
  mirror.signals.expires = now;
  assert.equal(rankNamespaces(query, [mirror], policy).winner, null);
});

test("mode and exact commitments distinguish deterministic replay, bounded snapshots and live capture", () => {
  const row = candidate(1), policy = options();
  const deterministic = rankNamespaces(query, [row], policy);
  assert.equal(deterministic.trace.mode, "deterministic");
  assert.equal(deterministic.trace.state, policy.state);
  assert.equal(deterministic.trace.asOf, now);
  const snapshot = { ...policy, mode: "snapshot", precisionMs: 1000 };
  row.signals.asOf = now - 1000;
  assert.equal(rankNamespaces(query, [row], snapshot).trace.precisionMs, 1000);
  refused(() => rankNamespaces(query, [row], { ...snapshot, precisionMs: 999 }));
  const live = rankNamespaces(query, [row], { ...policy, mode: "live", state: null });
  assert.equal(live.trace.mode, "live");
  assert.equal(live.trace.state, null);
  for (const bad of [{ state: null }, { asOf: -1 }, { mode: "unknown" }, { mode: "snapshot" },
    { mode: "snapshot", precisionMs: 0 }, { mode: "live" }])
    refused(() => rankNamespaces(query, [row], { ...policy, ...bad }));
  row.signals.asOf = now + 1;
  refused(() => rankNamespaces(query, [row], policy));
});

test("a bounded extra feature changes the outcome without changing the comparator", () => {
  const rows = [candidate(1), candidate(2)];
  const policy = options({ affinity: 500 });
  const extensions = { affinity: ({ item, query }) => item.target === rows[1].target && query.kind === "roc fn" ? 1000 : 0 };
  const answer = rankNamespaces(query, rows, { ...policy, extensions });
  assert.equal(answer.winner.target, rows[1].target);
  assert.equal(contribution(answer.winner, "affinity").points, 500000);
  for (const value of [-1, 1001, 0.5, NaN, Promise.resolve(1)])
    refused(() => rankNamespaces(query, rows, { ...policy, extensions: { affinity: () => value } }));
  refused(() => rankNamespaces(query, rows, policy));
  for (const weight of [-1_000_001, 1_000_001, 1.5, NaN])
    refused(() => rankNamespaces(query, rows, options({ comments: weight })));
});

test("trusted delegation scopes match both category and path segments without replacing the binding authority", () => {
  const row = candidate(1, { name: "math/multiply", bindingEra: id(198) });
  const policy = options({ delegated: 2 });
  const at = { ...query, name: row.name };
  const scoped = (kind, prefix) => {
    row.social.delegations = [{ kind, prefix }];
    return rankNamespaces(at, [row], policy).winner;
  };
  assert.equal(scoped("roc fn", "math").score, 2000);
  assert.equal(scoped(null, "math/multiply").bindingEra, row.bindingEra);
  assert.equal(scoped("data", "math").score, 0);
  assert.equal(scoped("roc fn", "mat").score, 0);
  refused(() => scoped(null, "../"));
  row.social.delegations = [{ kind: null, prefix: "" }];
  policy.admit = () => false;
  assert.equal(rankNamespaces(at, [row], policy).winner, null);
});
