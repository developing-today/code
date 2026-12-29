// Exercise the real account cookie, catalog SQLite and pinned Unicode Wasm
// together. The stamps, reserved holds and activity events below are fixture
// inputs from the trusted host. No Worker route or live data is needed.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { descriptor, digest } from "../graph/pack.mjs";
import { signNamespaceAction, verifyNamespaceAction } from "../src/namespace-signatures.mjs";
import { approveHome } from "../src/namespace-global.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { graphRecord, primaryGenesis, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { verifyRanking } from "../src/namespace-ranking-reader.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const wasm = new URL("../graph/namespace-unicode/target/wasm32-unknown-unknown/release/id_namespace_unicode.wasm", import.meta.url);
const evidenceID = digest(new TextEncoder().encode("verified project fixture"));

function textFile(text) {
  const bytes = new TextEncoder().encode(text);
  const file = { kind: "file", format: "text", label: "text", sources: [], hash: digest(bytes), size: bytes.length };
  return { file, bytes: [...bytes], id: descriptor(file) };
}
const quotes = [1, 2].map(i => textFile("Today " + i));
const edits = ["Edited local line", "Another local line\nToday 2"].map(textFile);

async function fixture(t, federationConfig = null) {
  const contents = await readFile(wasm);
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import unicode from "./names.wasm";
      import { namespaceNormalizer } from "./graph/namespace-unicode/index.mjs";
      import { PublisherAccounts } from "./src/identity.mjs";
      import { CanonicalNamespaces } from "./src/namespace-canonical.mjs";
      import { GlobalRegistry, registerLocal } from "./src/namespace-global.mjs";
      import { NamespaceFederation } from "./src/namespace-federation.mjs";
      import { NamespaceDelegates } from "./src/namespace-delegates.mjs";
      import { NamespaceWeights, readPublishedWeights, weightsPath } from "./src/namespace-weights.mjs";
      import launchpad from "./src/public.ts";
      import { NamespaceOverrides } from "./src/namespace-overrides.mjs";
      import { OverridePolicies, signOverridePolicy } from "./src/namespace-override-policy.mjs";
      import { NamespaceSearch, localNameIndex } from "./src/namespace-search.mjs";
      import { privateGraphBrowser } from "./src/private-graph-browser.mjs";
      import { GraphForks } from "./src/graph-forks.mjs";
      import { rankClaims } from "./src/namespace-collisions.mjs";
      import { NamespaceSignals } from "./src/namespace-signals.mjs";
      import { MirrorSignals } from "./src/namespace-mirror-signals.mjs";
      import { NamedClaims } from "./src/namespace-claims.mjs";
      import { digest } from "./graph/pack.mjs";

      const normalize = namespaceNormalizer(unicode);
      const quotes = ${JSON.stringify(quotes)}, edits = ${JSON.stringify(edits)};
      const config = ${JSON.stringify(federationConfig)};
      export class CatalogFixture {
        constructor(state) {
          this.accounts = new PublisherAccounts(state.storage);
          this.claims = new NamedClaims(this.accounts.namespaces, {
            normalize,
            evidence(actor, normalized, skeleton) {
              const instance = { actor, normalized, skeleton, issued: Date.now(), expires: Date.now() + 60000 };
              const verified = normalized === "paypa1" && actor === state.storage.sql.exec(
                "SELECT actor FROM primary_namespaces ORDER BY rowid LIMIT 1").toArray()[0].actor;
              return { ...instance, owner: actor, standing: "good", minAgeMs: 0, minActivity: 2,
                classification: normalized === "interne" ? "internal" : "public",
                ceiling: "internal", gate: normalized === "held" ? "auction" : "standard",
                verification: verified ? { ...instance, kind: "project", reference: "${evidenceID}" } : null };
            },
          });
        }
        async fetch(request) {
          if (new URL(request.url).pathname.startsWith(weightsPath))
            return readPublishedWeights(request, this.accounts.namespaces);
          if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
          const user = await this.accounts.sessionInfo(request);
          if (!user) return new Response(null, { status: 401 });
          const browsing = new URL(request.url).pathname === "/private/graph-browser";
          const { op, key } = browsing ? { op: "fed-browser" } : await request.json();
          try {
            if (config && op.startsWith("fed-")) {
              const authority = this.accounts.namespaces;
              if (op === "fed-publish") {
                if (key.event.actor !== user.id) return Response.json({ refused: "session" });
                const writer = new NamespaceDelegates(authority, {
                  key: actor => actor === user.id ? actor.slice(2) : null, ceiling: () => "public",
                  exists: (id, tier) => tier === "public" && quotes.some(q => q.id === id),
                });
                return Response.json(await writer.commit(key));
              }
              if (op === "fed-export") {
                const { namespace, sequence, previous, active } = key;
                return Response.json(await registerLocal(authority, {
                  registry: config.registry, namespace, normalize, sequence, previous, active,
                  expires: Date.now() + 60000,
                }));
              }
              const registry = new GlobalRegistry(authority, { ...config, normalize });
              const mirrors = new NamespaceFederation(authority, {
                normalize, registry, pin: home => home === config.remote,
                rank: candidates => [...candidates].reverse(),
              });
              if (op === "fed-search" || browsing || op === "fed-fork") {
                // The remote home published one signed binding before this
                // fixture started. Never take the discovery rows or evidence
                // from the browser. The mirror still needs live recognition.
                const trust = {
                  normalize, federation: mirrors, ceiling: () => "public", eligible: () => true,
                  current: id => registry.current(id),
                  canRead: id => [...quotes, ...edits].some(q => q.id === id),
                  object(id) {
                    const item = quotes.find(q => q.id === id);
                    return item && { ...item, classification: "public", proof: digest(Uint8Array.of(19)),
                      bytes: Uint8Array.from(item.bytes) };
                  },
                  bindings(target) {
                    const { signed, id } = config.publication;
                    const ns = signed.event.namespace;
                    const registration = authority.sql("SELECT registration FROM namespace_mirrors WHERE namespace=? ORDER BY sequence DESC LIMIT 1", ns)[0];
                    const rows = authority.sql("SELECT id, record FROM namespace_actions WHERE path='today' AND classification='public' ORDER BY seq DESC")
                      .map(row => ({ binding: row.id, event: JSON.parse(row.record).signed.event }));
                    if (registration && registry.current(registration.registration)) rows.push({ binding: id, event: signed.event });
                    return rows.filter(row => row.event.target === target).map(({ binding, event }) => ({
                      namespace: event.namespace, path: event.path, binding, version: event.version, target,
                      current: rows.find(row => row.event.namespace === event.namespace)?.binding === binding,
                    }));
                  },
                  exists: (id, tier) => tier === "public" && quotes.some(q => q.id === id),
                  policy: () => digest(Uint8Array.of(20)),
                  index(query, reader, pin) {
                    const { namespace, name } = query;
                    if (namespace == null) {
                      const local = localNameIndex(authority, () => authority.sql(
                        "SELECT DISTINCT namespace FROM namespace_actions WHERE classification='public' AND path=?",
                        name).map(row => row.namespace));
                      const remote = config.publication.signed.event.namespace;
                      return [...local(query, reader, pin), ...trust.index({ ...query, namespace: remote }, reader, null)];
                    }
                    const row = authority.sql("SELECT id FROM namespace_actions WHERE namespace=? AND path=? AND (? IS NULL OR id=?) ORDER BY rank DESC,seq DESC LIMIT 1",
                      namespace, name, pin?.binding ?? null, pin?.binding ?? null)[0];
                    if (row) return [{ namespace, path: name, binding: row.id }];
                    const { signed, receipt, chain, id } = config.publication;
                    const head = authority.sql("SELECT registration FROM namespace_mirrors WHERE namespace=? ORDER BY sequence DESC LIMIT 1", namespace)[0];
                    return head && signed.event.namespace === namespace && signed.event.path === name ?
                      [{ namespace, path: name, binding: id, registration: head.registration,
                        record: { signed, receipt, chain } }] : [];
                  },
                  evidence(scope) {
                    const item = quotes.find(q => q.id === scope.id);
                    if (!item || scope.name !== "today") return null;
                    return { ...scope, status: "verified", classification: "public", complete: true,
                      retained: true, expires: Date.now() + 60000, file: item.file, bytes: Uint8Array.from(item.bytes),
                      kind: "text", signature: null, executable: false, authority: scope.binding, provenance: scope.binding,
                      custody: digest(Uint8Array.of(21)), verifier: digest(Uint8Array.of(22)),
                      dependencies: [], effects: [], dynamic: [] };
                  },
                };
                if (browsing) {
                  this.browser ??= privateGraphBrowser({ accounts: this.accounts, origin: "${origin}",
                    trust: { ...trust, socialOrigin: "${origin}", personalize: () => true },
                    ranking: { operator: config.operators[0], userKey: actor => actor.slice(2),
                      allow: (reader, query) => query.name === "today" && query.kind === "text" } });
                  return this.browser.fetch(request);
                }
                if (op === "fed-fork") {
                  if (key.event.actor !== user.id) return Response.json({ refused: "session" });
                  const writer = new GraphForks(authority, { ...trust,
                    key: actor => actor === user.id ? actor.slice(2) : null, authorize: event => event.era,
                  });
                  const item = edits.find(q => q.id === key.event.data.target);
                  return Response.json(await writer.commit(key, { file: item.file, bytes: Uint8Array.from(item.bytes) }));
                }
                const search = new NamespaceSearch(authority, { ...trust, signals: new NamespaceSignals(authority, trust),
                  mirrors: new MirrorSignals(mirrors, registry, trust) });
                return Response.json(await search.resolveIn(key.reference, key.query, user.id));
              }
              if (op === "fed-ranked") {
                const trust = { normalize, ceiling: () => "public", eligible: () => true, exists: () => false };
                const local = new NamespaceSignals(authority, trust), foreign = new MirrorSignals(mirrors, registry, trust);
                const facts = new Map();
                for (const item of await mirrors.global(key, "public"))
                  facts.set(item.namespace, await (item.mirror ? foreign : local).read(item.namespace, user.id));
                const store = new NamespaceWeights(authority, { operator: config.operators[0], userKey: id => id.slice(2) });
                const weights = await store.prepare(user.id, "namespace");
                let result;
                mirrors.rank = claims => {
                  result = rankClaims(claims, {
                    facts: id => facts.get(id), asOf: Date.now(), ceiling: "public", mode: "live",
                    weights: weights(user.id, "namespace"), social: item => ({ own: item.owner === user.id }),
                  });
                  return result.ordered;
                };
                const ordered = await mirrors.global(key, "public");
                return Response.json({ ids: ordered.map(item => item.namespace), trace: result.trace, ranked: result.ranked });
              }
              if (op === "fed-facts") {
                const facts = new MirrorSignals(mirrors, registry, {
                  normalize, ceiling: () => "public", eligible: id => id === key,
                });
                return Response.json(await facts.read(key, user.id));
              }
              if (op === "fed-submit") {
                const proof = await registry.submit(key.entry, key.votes);
                if (key.entry.current.active) await mirrors.recognize(key.entry, proof);
                return Response.json(proof);
              }
              if (op === "fed-discover") return Response.json(await registry.discover(key));
              if (op === "fed-global") return Response.json(await mirrors.global(key, "public"));
              if (op === "fed-forge") {
                const delegates = new NamespaceDelegates(authority, {
                  key: actor => actor.slice(2), ceiling: () => "public", exists: () => true,
                  group: namespace => ({ namespace, owner: key.event.owner, era: key.event.era,
                    classification: "public" }),
                  membership: () => digest(Uint8Array.of(5)),
                });
                try { return Response.json(await delegates.commit(key)); }
                catch (error) { return Response.json({ refused: error.message }); }
              }
              return Response.json(await mirrors.resolve(key, "public"));
            }
            if (op.startsWith("canonical-")) {
              const authority = this.accounts.namespaces;
              // Only the fixture maps the first enrolled device to the operator.
              const operator = authority.sql("SELECT actor FROM primary_namespaces ORDER BY rowid LIMIT 1")[0].actor;
              const registry = new CanonicalNamespaces(authority, {
                operator, normalize, key: actor => actor === operator ? actor.slice(2) : null,
                exists: (id, tier) => tier === "public" && quotes.some(q => q.id === id),
              });
              if (op === "canonical-search") {
                const answer = await registry.resolve(key, "today", "public");
                const store = new NamespaceWeights(authority, { operator: operator.slice(2), userKey: id => id.slice(2) });
                const trust = {
                  normalize, ceiling: () => "public", eligible: id => id === answer.namespace,
                  exists: (id, tier) => tier === "public" && quotes.some(q => q.id === id),
                };
                const proof = index => digest(Uint8Array.of(index));
                const search = new NamespaceSearch(authority, {
                  ...trust, signals: new NamespaceSignals(authority, trust),
                  index: () => [{ namespace: answer.namespace, path: "today", binding: answer.id }],
                  weights: await store.prepare(user.id, "text"), policy: () => proof(20),
                  evidence(scope) {
                    const item = quotes.find(q => q.id === scope.id);
                    if (!item || scope.name !== "qotd") return null;
                    // Pinned fixture projections for custody and availability.
                    return { ...scope, status: "verified", classification: "public", complete: true,
                      retained: true, expires: Date.now() + 60000, file: item.file, bytes: Uint8Array.from(item.bytes),
                      kind: "text", signature: null, executable: false, authority: answer.id, provenance: answer.id,
                      custody: proof(21), verifier: proof(22), dependencies: [], effects: [], dynamic: [] };
                  },
                });
                const result = await search.resolve({ name: "qotd", kind: "text" }, user.id);
                const weights = await store.response(result.trace.weights).json();
                // This private fixture pins an ephemeral host signer. An
                // exact replay must never ask search to choose a new head.
                const host = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
                const admin = Array.from(new Uint8Array(await crypto.subtle.exportKey("raw", host.publicKey)),
                  n => n.toString(16).padStart(2, "0")).join("");
                const policies = new OverridePolicies(authority, admin);
                const version = await policies.commit(await signOverridePolicy(host.privateKey, {
                  admin, previous: null, context: "quote", reason: "Test exact quote selection",
                  settings: { pre1: "newest-within-branch", nonSemVer: "float-to-newest", tie: "ascii" },
                }));
                const policy = await policies.prepare("quote");
                let retracted = false;
                const overrides = new NamespaceOverrides(authority, {
                  policy, key: () => admin, signer: () => host.privateKey, historical: key => key === admin,
                  ranking: () => { if (retracted) throw Error("unexpected ranking"); return result; },
                  eligible: row => row.target === answer.target && row.binding === answer.id && !retracted,
                  privileged: () => null, requireConfirmation: () => false,
                  local: id => ({ eligible: id === answer.target, safe: true, held: true, authoritative: true,
                    publishable: true, retracted }),
                });
                const chosen = await overrides.resolve({ context: "quote", app: proof(30), user: user.id,
                  device: proof(31), query: { name: "qotd", kind: "text" }, records: [] });
                retracted = true;
                const replay = await overrides.replay(chosen.id), check = await overrides.replay(chosen.id, "check");
                return Response.json({ ...result, weights, version, chosen, replay, check });
              }
              if (op === "canonical-facts" || op === "canonical-audit") {
                const facts = new NamespaceSignals(authority, {
                  normalize, operator: id => id === operator, ceiling: () => "internal",
                  eligible: id => id === key, exists: (id, tier) =>
                    tier === "public" && quotes.some(q => q.id === id),
                });
                return Response.json(await (op === "canonical-audit" ?
                  facts.provenance(key, user.id) : facts.read(key, user.id)));
              }
              if (op === "canonical-root") return Response.json(registry.namespace(key));
              if (op === "canonical-write") {
                if (key.event.actor !== user.id) return Response.json({ refused: "session" });
                return Response.json(await registry.commit(key));
              }
              if (op === "canonical-log") return Response.json(await registry.history(key, "today", "public"));
              return Response.json(await registry.resolve(key, "today", "public"));
            }
            if (op === "publish-primary") {
              const primary = await this.accounts.namespaces.primary(user.id);
              return Response.json([3, 3, 4].map(i => this.claims.recordActivity(primary.genesis.id,
                digest(new Uint8Array([i])))));
            }
            const result = op === "claim" ? await this.claims.claimForSession(this.accounts, request, key) :
              await this.claims.resolve(key, op === "internal" ? "internal" : "public");
            const { genesis, proof, claim } = result;
            if (op === "publish" && user.id === claim.event.actor) {
              const deltas = [1,1,2].map(i => this.claims.recordActivity(genesis.id,
                digest(new Uint8Array([i]))));
              return Response.json(deltas);
            }
            return Response.json({ id: genesis.id, receipt: proof.id, claim });
          } catch (error) {
            if (!error.code) throw error;
            return Response.json({ refused: error.code });
          }
        }
      }
      export default {
        fetch(request, env) {
          const path = new URL(request.url).pathname;
          if (path.startsWith(weightsPath) || path === "/.well-known/id-graph") return launchpad.fetch(request, env);
          return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request);
        },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["*.wasm", "node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-claims-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  const restart = async () => {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "claim-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text },
          { type: "CompiledWasm", path: "names.wasm", contents }],
        durableObjects: { STORE: { className: "CatalogFixture", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
    return runtime;
  };
  const send = async ({ cookie }, key, op = "claim") => {
    const response = await runtime.dispatchFetch(origin + "/fixture", {
      method: "POST", headers: { cookie, origin }, body: JSON.stringify({ op, key }),
    });
    if (!response.ok) assert.fail(response.status + " " + await response.text());
    return response.json();
  };
  return { restart, send };
}

test("Unicode first-come claims across authenticated workerd sessions and a SQLite restart", async t => {
  const { restart, send } = await fixture(t);
  const runtime = await restart();
  const a = await signIn(runtime), b = await signIn(runtime);
  assert.equal((await runtime.dispatchFetch(origin + "/fixture")).status, 401);
  const attempts = await Promise.all([send(a, "École"), send(b, "Ｅ\u0301ＣＯＬＥ")]);
  const winner = attempts.find(row => row.id);
  assert.equal(attempts.filter(row => row.refused === "taken").length, 1);
  const { event } = winner.claim;
  assert.equal(event.normalized, "école");
  assert.equal(event.raw, winner === attempts[0] ? "École" : "Ｅ\u0301ＣＯＬＥ");
  assert.equal(event.actor, winner === attempts[0] ? a.actor : b.actor);
  assert.equal(event.authority, primaryGenesis(event.home, event.actor).id);
  const bytes = new TextEncoder().encode(JSON.stringify(winner.claim));
  assert.equal(winner.receipt, descriptor({ kind: "file", format: "record", label: winner.claim.schema,
    sources: [], hash: digest(bytes), size: bytes.length }));
  assert.deepEqual(await send(b, "ＱＯＴＤ"), { refused: "reserved" });
  assert.deepEqual(await send(a, "Held"), { refused: "auction" });
  const internal = await send(a, "Interne");
  assert.deepEqual(await send(b, internal.id, "read"), { refused: "not-found" });
  assert.deepEqual(await send(a, "Interne", "internal"), internal);
  const original = await send(b, "PayPal");
  assert.deepEqual(await send(b, original.id, "publish"), [true, false, true]);
  assert.deepEqual(await send(a, null, "publish-primary"), [true, false, true]);
  await restart();
  assert.deepEqual(await send(a, "e\u0301COLE", "read"), winner);
  assert.deepEqual(await send(b, winner.id, "read"), winner);
  assert.deepEqual(await send(b, original.id, "read"), original);
  for (const alias of [a.actor.replace("u-", "u-\u200b"), "pаypal", "pay\u200bpal", "paypa1"]) {
    assert.deepEqual(await send(b, alias), { refused: "verification" });
  }
  const verified = await send(a, "paypa1");
  assert.equal(verified.claim.event.verification, evidenceID);
  assert.equal(verified.claim.event.claimClass, "verified");
  assert.equal(verified.claim.event.skeleton, original.claim.event.skeleton);
  assert.notEqual(verified.id, original.id);
  assert.deepEqual(await send(a, "paypa1"), verified);
  t.diagnostic(JSON.stringify({ signedIn: 2, normalizedWinners: 1, establishedRefusals: 4,
    verifiedExceptions: 1, restarts: 1 }));
});

test("operator signs two canonical answers across workerd device sessions and restart", async t => {
  const { restart, send } = await fixture(t);
  const runtime = await restart();
  const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const a = await pair(), b = await pair();
  const operator = await signIn(runtime, a), user = await signIn(runtime, b);
  const { namespace, home, owner, era, normalized } = await send(user, "ＱＯＴＤ", "canonical-root");
  assert.equal(normalized, "qotd");
  assert.equal(owner, operator.actor);
  assert.deepEqual(await send(user, "QOTD"), { refused: "reserved" });
  const publish = (keys, account, i) => signNamespaceAction(keys.privateKey, {
    schema: "id.namespace.action/v1", namespace, era, owner, actor: account.actor, grant: null,
    at: Date.now(), nonce: crypto.randomUUID(), operation: "publish", path: "today",
    version: "", target: quotes[i - 1].id,
  });
  const first = await publish(a, operator, 1);
  assert.deepEqual(await send(user, first, "canonical-write"), { refused: "session" });
  assert.deepEqual(await send(user, await publish(b, user, 1), "canonical-write"), { refused: "canonical" });
  const old = await send(operator, first, "canonical-write");
  const current = await send(operator, await publish(a, operator, 2), "canonical-write");
  await restart();
  const resolved = await send(user, "ＱＯＴＤ", "canonical-read");
  const rows = await send(user, namespace, "canonical-log");
  const ranked = await send(user, "qotd", "canonical-search");
  assert.equal(ranked.trace.via, "server-canonical");
  assert.equal(ranked.winner.target, current.target);
  assert.equal(ranked.trace.mode, "live");
  assert.equal(ranked.weights.kind, "text");
  // A different reader can follow the version in a real typed search
  // after a restart. No login or personalized trace accompanies the GET.
  const cold = await restart();
  const discovery = await (await cold.dispatchFetch(origin + "/.well-known/id-graph")).json();
  const response = await cold.dispatchFetch(discovery.rankingWeights + ranked.trace.weights);
  assert.equal(response.status, 200);
  const document = await response.json();
  assert.deepEqual(document, ranked.weights);
  assert.equal(graphRecord(document).id, ranked.trace.weights);
  assert.equal(ranked.chosen.trace.policy, ranked.version);
  assert.equal(ranked.chosen.trace.via, "server-canonical");
  assert.equal(ranked.chosen.target, current.target);
  assert.equal(ranked.replay.target, current.target);
  assert.equal(ranked.replay.retracted, true);
  assert.equal(ranked.replay.runnable, true);
  assert.equal(ranked.check.runnable, false);
  assert.equal(ranked.check.publishable, false);
  assert.ok(ranked.weights.values.own > ranked.weights.values.contact);
  const facts = await send(user, namespace, "canonical-facts");
  assert.equal(facts.canonical, true);
  assert.equal(facts.edits, 2);
  assert.equal(facts.era, era);
  assert.equal(facts.dormant, null);
  assert.equal(await send(user, namespace, "canonical-audit"), null);
  const audit = await send(operator, namespace, "canonical-audit");
  assert.deepEqual(audit.items.find(item => item.id === current.id).effect, "canonical-repoint");
  assert.deepEqual(audit.items.find(item => item.id === old.id).effect, "canonical-binding");
  assert.deepEqual(rows.map(row => row.id), [current.id, old.id]);
  assert.notEqual(current.target, old.target);
  assert.equal(resolved.id, current.id);
  for (const row of [resolved, ...rows]) {
    assert.equal(row.trace.via, "server-canonical");
    assert.equal(row.trace.operator, operator.actor);
    assert.equal(row.trace.home, home);
    assert.equal(row.trace.binding, row.id);
    assert.ok(await verifyNamespaceAction(a.publicKey, row.signed));
    assert.ok(await verifyActionReceipt(row.receipt, home));
  }
  t.diagnostic(JSON.stringify({ operatorBindings: rows.length, deniedWrites: 2, restarts: 1 }));
});

test("two workerd homes keep collisions distinct and never make a withdrawn mirror writable", async t => {
  const registry = digest(Uint8Array.of(31));
  const keys = await Promise.all([1, 2].map(() => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"])));
  const operators = await Promise.all(keys.map(async key =>
    Buffer.from(await crypto.subtle.exportKey("raw", key.publicKey)).toString("hex")));
  const away = await fixture(t, { registry, operators });
  const signer = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const publisher = await signIn(await away.restart(), signer);
  const foreign = await away.send(publisher, "Delta");
  const remote = foreign.claim.event.home;
  const write = (pair, session, root, item) => signNamespaceAction(pair.privateKey, {
    schema: "id.namespace.action/v1", namespace: root.id, owner: session.actor, actor: session.actor,
    era: root.receipt, grant: null, at: Date.now(), nonce: crypto.randomUUID(), operation: "publish",
    path: "today", version: "", target: item.id,
  });
  const publication = await away.send(publisher, await write(signer, publisher, foreign, quotes[0]), "fed-publish");
  assert.equal(publication.event.target, quotes[0].id);
  const local = await fixture(t, { registry, operators, remote, publication });
  const actor = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const owner = await signIn(await local.restart(), actor);
  const native = await local.send(owner, "ＤＥＬＴＡ");
  assert.notEqual(native.claim.event.home, remote);
  assert.notEqual(native.id, foreign.id);
  const localWrite = await local.send(owner, await write(actor, owner, native, quotes[1]), "fed-publish");
  assert.equal(localWrite.event.target, quotes[1].id);
  for (const item of edits) {
    const command = await signControl(actor.privateKey, {
      schema: "id.namespace.control/v1", actor: owner.actor, namespace: native.id, era: native.receipt,
      operation: "fork", nonce: crypto.randomUUID(), at: Date.now(),
      data: { base: quotes[1].id, parents: [quotes[1].id], target: item.id,
        classification: "public", nominated: false },
    });
    const saved = await local.send(owner, command, "fed-fork");
    assert.equal(saved.signed.event.data.target, item.id);
  }
  const update = async previous => {
    const entry = await away.send(publisher, { namespace: foreign.id,
      active: !previous, sequence: previous ? 2 : 1, previous }, "fed-export");
    const votes = await Promise.all(keys.map((key, i) => approveHome(key.privateKey, operators[i], entry)));
    return local.send(owner, { entry, votes }, "fed-submit");
  };
  const admitted = await update(null);
  assert.equal(admitted.entry.current.proof, foreign.receipt);
  assert.deepEqual((await local.send(owner, "Delta", "fed-discover")).map(x => x.id), [admitted.id]);
  const runtime = await local.restart();
  const match = { raw: "delta", home: remote };
  const visitor = await signIn(runtime);
  const sendRead = (session, input, site = origin) => runtime.dispatchFetch(origin + "/private/graph-browser", {
    method: "POST", headers: { cookie: session.cookie, origin: site, "content-type": "application/json" },
    body: JSON.stringify(input),
  });
  const open = reference => ({ method: "open", reference, query: { name: "today", kind: "text" }, pin: null });
  const query = open("delta").query;
  const search = await sendRead(owner, { method: "search", query });
  assert.equal(search.status, 200);
  assert.match(search.headers.get("cache-control"), /private, no-store/);
  const decision = await search.json();
  const verified = await verifyRanking(origin, query, decision, {
    fetcher: request => runtime.dispatchFetch(request.url),
  });
  assert.equal(verified.trace.via, "ranked");
  assert.equal(verified.winner.target, quotes[1].id);
  assert.deepEqual(verified.ranked.map(row => row.binding), [localWrite.id, publication.id]);
  assert.ok(verified.winner.contributions.find(row => row.signal === "own").points > 0);
  assert.equal(verified.ranked[1].contributions.find(row => row.signal === "own").value, null);
  const opened = await sendRead(owner, open("delta"));
  assert.equal(opened.status, 200);
  assert.match(opened.headers.get("cache-control"), /private, no-store/);
  const handle = await opened.json();
  assert.equal(handle.binding, localWrite.id);
  const read = (id, view = handle.view) => ({ method: "read", view, id });
  const refused = async response => {
    const denied = await response;
    assert.equal(denied.status, 403);
    assert.deepEqual(await denied.json(), { error: "revision-unavailable" });
  };
  await refused(sendRead(visitor, read(handle.target)));
  await refused(sendRead(owner, { method: "search", query: { ...query, namespace: native.id } }));
  await refused(sendRead(owner, { method: "search", query }, "https://other.test"));
  await refused(sendRead(owner, open("delta"), "https://other.test"));
  await refused(sendRead(owner, { ...open("delta"), reader: owner.actor }));
  await refused(sendRead(owner, read(edits[0].id)));
  const root = await (await sendRead(owner, read(handle.target))).json();
  assert.deepEqual(root.children.map(row => row.signed.event.data.target), edits.map(row => row.id));
  const child = await (await sendRead(owner, read(edits[0].id))).json();
  assert.equal(atob(child.object.bytes), "Edited local line");
  assert.deepEqual(child.parents, [quotes[1].id]);
  await refused(sendRead(owner, read(quotes[0].id)));
  const mirror = await (await sendRead(owner, open(match))).json();
  assert.equal(mirror.target, quotes[0].id);
  assert.equal((await sendRead(owner, read(mirror.target, mirror.view))).status, 200);
  const lookup = (reference, kind = "text") => local.send(owner, { reference, query: { name: "today", kind } }, "fed-search");
  const answer = await lookup("Ｄｅｌｔａ@" + remote);
  assert.equal(answer.winner.binding, publication.id);
  assert.equal(answer.winner.target, quotes[0].id);
  assert.equal(answer.trace.scope.registration, admitted.id);
  assert.equal(answer.trace.scope.proof, foreign.receipt);
  assert.equal((await lookup("Delta")).winner.binding, localWrite.id);
  assert.equal((await lookup(match, "image")).winner, null);
  assert.equal((await local.send(owner, match, "fed-resolve")).namespace, foreign.id);
  assert.equal((await local.send(owner, "Delta", "fed-resolve")).namespace, native.id);
  const ranked = await local.send(owner, "delta", "fed-global");
  assert.deepEqual(ranked.map(row => row.namespace), [foreign.id, native.id]);
  assert.equal(ranked[0].readOnly, true);
  assert.equal(ranked[0].owner, publisher.actor);
  const collision = await local.send(owner, "delta", "fed-ranked");
  assert.deepEqual(collision.ids, [native.id, foreign.id]);
  assert.equal(collision.trace.via, "ranked");
  assert.equal(collision.trace.target, native.id);
  assert.ok(collision.ranked[0].contributions.find(x => x.signal === "own").points > 0);
  assert.equal(collision.ranked[1].contributions.find(x => x.signal === "edits").value, null);
  const facts = await local.send(owner, foreign.id, "fed-facts");
  assert.equal(facts.registration, admitted.id);
  assert.equal(facts.mirror, true);
  assert.equal(facts.canonical, false);
  assert.equal(facts.edits, null);
  assert.equal(facts.firstPublished, null);
  assert.equal(facts.era, foreign.receipt);
  assert.equal(Object.hasOwn(facts, "owner"), false);
  assert.equal(await local.send(owner, native.id, "fed-facts"), null);
  const forge = async () => {
    const signed = await signNamespaceAction(actor.privateKey, {
      schema: "id.namespace.action/v1", namespace: foreign.id, owner: "group:" + digest(Uint8Array.of(32)),
      era: foreign.receipt, actor: owner.actor, grant: null, at: Date.now(), nonce: crypto.randomUUID(),
      operation: "publish", path: "content", version: "", target: digest(Uint8Array.of(9)),
    });
    assert.deepEqual(await local.send(owner, signed, "fed-forge"), { refused: "Namespace action refused" });
  };
  await forge();
  const historical = { ...open("Delta"), pin: { target: handle.target, binding: handle.binding } };
  const pin = await (await sendRead(owner, historical)).json();
  const advance = async () => local.send(owner, await write(actor, owner, native, quotes[0]), "fed-publish");
  const moved = process.env.ID_GRAPH_BROWSER === "1" ?
    await browserProof(runtime, owner, remote, advance, handle, visitor) : await advance();
  assert.notEqual(moved.id, localWrite.id);
  await refused(sendRead(owner, read(edits[0].id)));
  assert.equal((await sendRead(owner, read(pin.target, pin.view))).status, 200);
  const changed = await (await sendRead(owner, open("Delta"))).json();
  assert.equal(changed.target, quotes[0].id);
  assert.equal(changed.binding, moved.id);
  const removed = await update(admitted.id);
  assert.equal(removed.entry.current.previous, admitted.id);
  await refused(sendRead(owner, read(mirror.target, mirror.view)));
  assert.equal((await sendRead(owner, read(changed.target, changed.view))).status, 200);
  assert.equal((await sendRead(owner, read(pin.target, pin.view))).status, 200);
  const cold = await local.restart();
  const replay = await verifyRanking(origin, query, decision, { fetcher: request => cold.dispatchFetch(request.url) });
  assert.deepEqual(replay.document, verified.document);
  await refused(cold.dispatchFetch(origin + "/private/graph-browser", {
    method: "POST", headers: { cookie: owner.cookie, origin, "content-type": "application/json" },
    body: JSON.stringify(read(pin.target, pin.view)),
  }));
  for (const key of [match, foreign.id]) assert.equal(await local.send(owner, key, "fed-resolve"), null);
  assert.equal(await local.send(owner, foreign.id, "fed-facts"), null);
  assert.equal(await lookup(match), null);
  assert.equal((await lookup("Delta")).winner.binding, moved.id);
  assert.deepEqual(await local.send(owner, "delta", "fed-discover"), []);
  assert.deepEqual((await local.send(owner, "delta", "fed-global")).map(row => row.namespace), [native.id]);
  await forge();
  t.diagnostic(JSON.stringify({ homes: 2, operators: 2, collisionCandidates: 2, restarts: 2,
    typedBindings: 2, signedChildren: 2, refusedGroupWrites: 2, afterWithdrawal: 1 }));
});

async function browserProof(runtime, owner, remote, advance, handle, visitor) {
  const { chromium } = await import("playwright-core");
  const { outputFiles } = await build({ entryPoints: ["src/graph-browser.mjs"],
    format: "iife", globalName: "GraphBrowser", bundle: true, write: false });
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
    page.setDefaultTimeout(7000);
    const split = owner.cookie.indexOf("=");
    await page.context().addCookies([{ name: owner.cookie.slice(0, split),
      value: owner.cookie.slice(split + 1), url: origin, secure: true, httpOnly: true }]);
    const calls = [];
    let switchReader = false, interruptSearch = false, deniedStatus;
    await page.route("**/*", async route => {
      const request = route.request();
      if (request.url() === origin + "/")
        return route.fulfill({ contentType: "text/html", body:
          '<!doctype html><meta charset=utf-8><main></main><script src="/browser.js"></script>' +
          '<script>GraphBrowser.mountGraphBrowser(document.querySelector("main"),' +
          '{ weightsOrigin: location.origin, signal: new AbortController().signal })</script>' });
      if (request.url() === origin + "/browser.js")
        return route.fulfill({ contentType: "text/javascript", body: outputFiles[0].text });
      if (request.url().startsWith(origin + "/try/graph/weights/")) {
        const headers = await request.allHeaders();
        for (const name of ["cookie", "authorization", "referer"]) assert.equal(headers[name], undefined);
        const vector = await runtime.dispatchFetch(request.url());
        return route.fulfill({ status: vector.status, body: await vector.text(), contentType: "application/json" });
      }
      if (request.url() !== origin + "/private/graph-browser") return route.abort();
      const headers = await request.allHeaders();
      const input = request.postDataJSON();
      calls.push(input);
      // A new session cannot read a view opened by the previous reader.
      const switched = (switchReader || (interruptSearch && calls.at(-2)?.id === edits[1].id)) &&
        input.method === "read" && input.id === handle.target;
      const response = await runtime.dispatchFetch(request.url(), {
        method: request.method(), body: request.postData(), headers: {
          cookie: switched ? visitor.cookie : headers.cookie, origin: headers.origin, "content-type": headers["content-type"],
        },
      });
      if (switched) deniedStatus = response.status;
      return route.fulfill({ status: response.status, body: await response.text(),
        headers: { "content-type": "application/json", "cache-control": "private, no-store" } });
    });
    await page.goto(origin);
    const button = name => page.getByRole("button", { name, exact: true });
    const text = value => page.getByText(value, { exact: true }).first().waitFor();
    await page.getByLabel("Name", { exact: true }).fill("today");
    await page.getByLabel("Kind (optional)").fill("text");
    await button("Find ranked matches").click();
    await text("Published weights and scores verified.");
    assert.equal(await button("Open exact revision").count(), 2);
    await button("Open exact revision").first().click();
    await text("Today 2");
    assert.deepEqual(calls.find(row => row.method === "open").pin,
      { binding: handle.binding, target: handle.target });
    await page.getByLabel("Namespace", { exact: true }).fill("delta");
    await button("Open revision").click();
    await text("Today 2");
    const similarId = edits[1].id.split(".")[1].slice(0, 10);
    const scan = [handle.target, ...edits.map(row => row.id), handle.target];
    calls.length = 0;
    await button("Find similar").click();
    await text("66.67% shared · " + similarId);
    assert.deepEqual(calls.map(row => row.id), scan);
    assert.ok(calls.every(row => row.method === "read" && row.view === calls[0].view));
    await button("Compare result " + similarId).click();
    await text("66.67% shared lines");
    assert.equal(await button("Publish merge").count(), 0);
    // Change the authenticated reader only on the final source read.
    calls.length = 0;
    interruptSearch = true;
    await button("Find similar").click();
    await text("Revision unavailable. Check the name and your access, then reopen it.");
    assert.deepEqual(calls.map(row => row.id), scan);
    assert.equal(deniedStatus, 403);
    assert.equal(await page.locator(".gf").count(), 0);
    interruptSearch = false;
    deniedStatus = undefined;
    await button("Open revision").click();
    await text("Today 2");
    await button("Compare siblings").click();
    await text("Edited local line");
    await text("Another local line Today 2");
    assert.equal(await button("Publish merge").count(), 0);
    const short = edits[0].id.split(".")[1].slice(0, 10);
    await button("Open " + short).click();
    await button("Back").waitFor();
    await text("Edited local line");
    await button("Back").click();
    await text("Today 2");
    await button("Pin this binding").click();
    await button("Open current binding").click();
    await text("The current binding matches your pin.");
    assert.equal(await button("Compare pin with current").count(), 0);
    await button("Reopen pinned binding").click();
    await button("Open current binding").waitFor();
    const moved = await advance();
    await button("Refresh").click();
    await text("Today 2");
    await page.getByLabel("Namespace", { exact: true }).fill("delta@" + remote);
    await button("Open current binding").click();
    await text("The name now points to a different revision. Your pin is unchanged.");
    await text("Today 1");
    await page.getByText("Selected binding", { exact: true }).click();
    await text("Binding · " + moved.id);
    await text("Pinned binding · " + handle.binding);
    await text("Pinned target · " + handle.target);
    // Oracle: the two signed local quotes in pinned → current order.
    // The edited form points at a different home and must not redirect either open.
    calls.length = 0;
    await button("Compare pin with current").click();
    await text("Revision comparison");
    await text("0% shared lines");
    assert.equal(await page.locator(".gf-remove").textContent(), "− 1  Today 2 · EOF");
    assert.equal(await page.locator(".gf-add").textContent(), "+ 1  Today 1 · EOF");
    const lookup = { method: "open", reference: "delta", query: { name: "today", kind: "text" } };
    assert.deepEqual(calls.slice(0, 2), [{ ...lookup, pin: null },
      { ...lookup, pin: { binding: handle.binding, target: handle.target } }]);
    const pair = calls.slice(2);
    assert.deepEqual(pair.map(call => call.id).sort(), [handle.target, quotes[0].id].sort());
    assert.ok(pair.every(call => call.method === "read" && call.view));
    assert.notEqual(pair[0].view, pair[1].view);
    assert.equal(await button("Publish merge").count(), 0);
    await button("Reopen pinned binding").click();
    await text("Today 2");
    await page.getByText("Pinned binding", { exact: true }).click();
    await text("Binding · " + handle.binding);
    assert.equal(await page.locator(".gf-add, .gf-remove").count(), 0);
    await button("Open current binding").click();
    await button("Compare pin with current").waitFor();
    switchReader = true;
    await button("Compare pin with current").click();
    await text("Revision unavailable. Check the name and your access, then reopen it.");
    assert.equal(deniedStatus, 403);
    assert.equal(await page.locator(".gf, details").count(), 0);
    assert.equal(await button("Reopen pinned binding").count(), 0);
    switchReader = false;
    await button("Open revision").click();
    await text("Today 1");
    await button("Pin this binding").click();
    await button("Open current binding").waitFor();
    await page.context().clearCookies();
    await button("Refresh").click();
    await text("Revision unavailable. Check the name and your access, then reopen it.");
    assert.equal(await page.getByText("Today 1", { exact: true }).count(), 0);
    assert.equal(await button("Open current binding").count(), 0);
    assert.equal(await page.getByText("Pinned binding", { exact: true }).count(), 0);
    console.log("PASS Chromium revision lookup, scoped similarity, siblings, pin comparison, changed reader, live rebind, qualified home and logout");
    return moved;
  } finally { await browser.close(); }
}
