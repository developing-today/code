import assert from "node:assert/strict";
import test from "node:test";
import { rideAlongPolicy } from "../player/isolation/conditions.mjs";
import { createLaunchPolicy } from "../player/isolation/launch.mjs";

const admission = { app: "reader", publisher: "peer", buildSha256: "a".repeat(64) };
const ask = { scope: { op: "graph.get", ref: "content/raw-blake3-256." + "b".repeat(64) },
  expires: 2000, maxUses: 4 };
const attributes = { namespace: "studio", path: "art/photos/draft", purpose: "render", currency: "coin",
  rateType: "fixed", cap: "9007199254740993", cumulativeCap: "18014398509481986",
  rateLimit: 3, rateWindowMs: 60000, capabilities: ["library.read", "world/map"] };
const share = when => ({ effect: "share", when });
const compile = (rules, data = attributes) => rideAlongPolicy({ user: "alice", rules, attributes: () => data });
const evaluate = (rules, data) => compile(rules, data).classify(ask, admission);

test("positive, negative and nested selectors use trusted fields, segment boundaries and exact integer caps", () => {
  const rules = [share({ all: [
    { field: "namespace", is: "studio" }, { field: "path", like: "art/**" },
    { not: { field: "path", like: "art/private/**" } }, { field: "purpose", is: "render" },
    { any: [{ field: "op", like: "graph.*" }, { field: "op", is: "time.tick" }] },
    { field: "app", is: "reader" }, { field: "publisher", is: "peer" }, { field: "ref", like: "content/*" },
    { field: "currency", is: "coin" }, { field: "rateType", is: "fixed" },
    { field: "rateLimit", lte: 3 }, { field: "rateWindowMs", gte: 60000 },
    { field: "cap", lte: "9007199254740993" }, { field: "cumulativeCap", lte: "18014398509481986" },
    { field: "capabilities", like: "library.*" }, { not: { field: "capabilities", is: "world/admin" } },
    { field: "expires", lte: 2000 }, { field: "maxUses", lte: 4 },
  ] })];
  assert.equal(evaluate(rules), "share");
  for (const patch of [{ namespace: "other" }, { path: "art/private" }, { path: "artist/public" },
    { currency: "other" }, { rateType: "market" }, { purpose: "charge" }, { rateLimit: 4 },
    { rateWindowMs: 59999 }, { cap: "9007199254740994" }, { cumulativeCap: "18014398509481987" },
    { capabilities: ["world/map"] }, { capabilities: ["library.read", "world/admin"] }])
    assert.equal(evaluate(rules, { ...attributes, ...patch }), "separate", JSON.stringify(patch));
  assert.equal(evaluate([share({ field: "path", like: "art/*" })]), "separate");
  for (const patch of [{ expires: 2001 }, { maxUses: 5 }])
    assert.equal(compile(rules).classify({ ...ask, ...patch }, admission), "separate");
});

test("block dominates separate which dominates share regardless of order or absent facts", () => {
  const yes = share({ field: "maxUses", lte: 4 });
  const own = { effect: "separate", when: { field: "cumulativeCap", gte: "1000" } };
  const no = { effect: "block", when: { not: { field: "currency", is: "allowed" } } };
  assert.equal(evaluate([]), "separate");
  assert.equal(evaluate([yes]), "share");
  for (const facts of [attributes, {}]) {
    assert.equal(evaluate([share(no.when)], facts), facts === attributes ? "share" : "separate");
    assert.equal(evaluate([yes, own], facts), "separate");
    assert.equal(evaluate([own, yes], facts), "separate");
    assert.equal(evaluate([own, yes, no], facts), "block");
    assert.equal(evaluate([no, yes, own], facts), "block");
  }
});

test("only immutable user-bound policy may enter the launch wallet", () => {
  const rules = [share({ field: "namespace", is: "other" })];
  const rideAlong = compile(rules);
  rules[0].when.is = "studio";
  rules.push(share({ field: "op", is: "graph.get" }));
  assert.ok(Object.isFrozen(rideAlong));
  assert.equal(rideAlong.classify(ask, admission), "separate");
  const options = { user: "alice", prompt: () => null, append: () => true, rideAlong };
  assert.doesNotThrow(() => createLaunchPolicy(options));
  assert.throws(() => createLaunchPolicy({ ...options, user: "bob" }), /ride-along-policy/);
  assert.throws(() => createLaunchPolicy({ ...options, rideAlong: { ...rideAlong } }), /ride-along-policy/);
});

test("reject unsupported operators, unbounded filters, non-data properties and invalid host attributes", () => {
  let accessed = false;
  const getter = Object.defineProperty({ field: "op" }, "is", { enumerable: true,
    get() { accessed = true; return "graph.get"; } });
  let cyclic = {};
  cyclic.not = cyclic;
  for (const condition of [{}, { any: [] }, { all: new Array(2) }, { field: "reason", is: "yes" },
    { field: "op", regex: ".*" }, { field: "op", like: "g*ph" }, { field: "path", like: "../**" },
    { field: "path", like: "art/**/file" }, { field: "cap", is: "01" },
    { field: "maxUses", lte: Infinity }, { field: "expires", lte: 1.5 },
    { field: "op", is: "x", [Symbol()]: true }, cyclic, getter])
    assert.throws(() => compile([share(condition)]), /ride-along-policy/);
  assert.equal(accessed, false);
  assert.throws(() => compile(Array(65).fill(share({ field: "op", is: "graph.get" }))), /ride-along-policy/);
  assert.throws(() => compile([{ effect: "grant", when: { field: "op", is: "graph.get" } }]), /ride-along-policy/);
  const rules = [share({ field: "op", is: "graph.get" })];
  for (const data of [null, Promise.resolve(attributes), { op: "fake" }, { expires: 2 }, { path: "art/../x" },
    { path: "/root" }, { cap: 2 ** 54 }, { rateLimit: 2 }, { rateLimit: 4, rateWindowMs: 0 }])
    assert.equal(evaluate(rules, data), "block");
  const policy = rideAlongPolicy({ user: "alice", rules, attributes() { throw Error("unavailable"); } });
  assert.equal(policy.classify(ask, admission), "block");
});

test("the signed charge purpose and host facts must agree before sharing a decision", () => {
  const query = { ...ask, scope: { op: "currency.charge", currency: "coins", purpose: "gear",
    per_tx: "2", total: "6" } };
  const rules = [share({ field: "purpose", is: "gear" })];
  assert.equal(compile(rules, {}).classify(query, admission), "share");
  assert.equal(compile(rules, { purpose: "gear" }).classify(query, admission), "share");
  assert.equal(compile(rules, { purpose: "bonus" }).classify(query, admission), "block");
});

test("signed charge rates supply exact grouping facts and conflicting host data blocks requests", () => {
  const rate = { rateLimit: 2, rateWindowMs: 60000 };
  const query = { ...ask, scope: { op: "currency.charge", currency: "coins", ...rate, per_tx: "2", total: "6" } };
  const rules = [share({ all: [{ field: "rateLimit", lte: 2 }, { field: "rateWindowMs", gte: 60000 }] })];
  assert.equal(compile(rules, {}).classify(query, admission), "share");
  assert.equal(compile(rules, rate).classify(query, admission), "share");
  assert.equal(compile(rules, { ...rate, rateLimit: 3 }).classify(query, admission), "block");
  assert.equal(compile(rules, { ...rate, rateWindowMs: 1 }).classify(query, admission), "block");
  assert.equal(compile(rules, { rateLimit: 2 }).classify(query, admission), "block");
});
