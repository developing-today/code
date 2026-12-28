import assert from "node:assert/strict";
import { generateKeyPairSync, sign, verify } from "node:crypto";
import { sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { digest } from "../graph/pack.mjs";
import { Catalog } from "../src/catalog.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { OverridePolicies, signOverridePolicy } from "../src/namespace-override-policy.mjs";
import { signOverride } from "../src/namespace-overrides.mjs";
import { resolutionPlayer } from "../src/resolution-player.mjs";
import { verifyScore } from "../src/score-verifier.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const bytes = value => new TextEncoder().encode(value);
const proof = value => digest(bytes(value));
const appId = "trio-drop", owner = "u-" + "a".repeat(64);
const namespace = proof("namespace"), device = proof("device");
const name = "rules/block", args = { name: namespace + "/" + name };
const key = generateKeyPairSync("ed25519");
const message = body => bytes("id.run.receipt/v1\n" + body);
const protection = { designated: false, featured: false, publisherRequested: false, approved: false };

export async function resolutionFixture(t, projected) {
  const db = catalogDb();
  t.after(db.close);
  const authority = new NamespaceAuthority(db), { sql } = authority;
  const keys = {}, pins = {};
  for (const role of ["app", "user", "server", "admin"]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    keys[role] = pair.privateKey;
    pins[role] = Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex");
  }
  const policies = new OverridePolicies(authority, pins.admin);
  await policies.commit(await signOverridePolicy(keys.admin, { admin: pins.admin, context: "play",
    reason: "Play policy", settings: { pre1: "newest-within-branch", nonSemVer: "float-to-newest", tie: "ranked" },
    previous: null }));
  const policy = await policies.prepare("play");
  const wasm = buildSyntheticRocWasmBytes({
    score: 17, phase: "over", app_result: { app_id: appId, players: ["player"], outcome: "finished", result_kind: "score" },
  }, { wants: JSON.stringify({ requests: [{ id: "level", cap: "graph.get", args }] }), afterUpdateWants: "{}" });
  const app = digest(wasm), buildSha256 = sha256HexSync(wasm), module = new WebAssembly.Module(wasm);
  const release = { appId, appVersion: "2", buildSha256, validatorSha256: buildSha256,
    revision: "a".repeat(40), abi: "id.roc-web-wasm/v1" };
  const issued = Date.now() - 1000, expires = issued + 600_000;
  const rows = ["original", "replacement"].map((data, index) => ({
    namespace, name, target: proof(data), binding: proof(data + " binding"), created: issued + index,
    version: String(index + 1), score: 10 - index, data,
  }));
  const [a, b] = rows;
  const profile = { release, input: "keyboard/v1", mode: "solo", rules: "standard/v1", protection,
    defaults: { appVersion: "2" }, graph: [{ role: "level", args, ref: a.target }], primary: true, publishedDefault: true };
  const rule = (issuer, target, reason) => signOverride(keys[issuer], {
    issuer, scope: { name, namespace, ...(issuer === "app" ? { app } : { device, user: owner }) }, reason, issued, expires,
    ...(issuer === "app" ? { confirm: true, mode: "pin-exact" } : { mode: "replace" }), target,
  });
  const authored = await rule("app", a.target, "Original rules");
  const changed = await rule("user", b.target, "Try <b>other</b> rules");
  const same = await rule("user", a.target, "Deliberate override");
  const state = { active: true, safe: true, held: true, rank: true, pin: true, stale: false, current: true,
    authoritative: true, now: 1000, records: [authored], reads: 0, signatures: 0, permission: true };

  // Standalone fixture projects local catalog decisions by the exact
  // SHA-256 of the held bytes. Combined-stack tests supply TakedownPolicy.
  const journal = new Map();
  const catalog = new Catalog(db.sql, [], { localPackageDecision: id => journal.get(id) });
  const sha = row => sha256HexSync(bytes(row.data));
  const prior = row => sql("SELECT * FROM package_decisions WHERE sha256=?", sha(row))[0];
  function withdraw(row, action = "suspend") {
    const id = proof("decision " + journal.size);
    journal.set(id, { id, action, previous: prior(row)?.decision ?? null, scope: "object", local: true, operator: owner,
      rationale: "misattribution", sha256: sha(row) });
    assert.equal(authority.atomic(() => catalog.applyPackageDecision(id)), true);
  }
  const withheld = target => prior(rows.find(row => row.target === target))?.suspended === 1;
  const takedowns = projected ?? {
    inspect: ({ target }) => ({ eligible: !withheld(target) }),
    local: (target, status) => withheld(target) ? { ...status, retracted: true, publishable: false } : status,
  };
  const trust = {
    policy, signer: () => keys.server, key: issuer => pins[issuer], historical: pin => state.pin && pin === pins.server,
    privileged: () => null, requireConfirmation: () => false,
    ranking() {
      assert.equal(state.rank, true, "Exact replay cannot resolve a name");
      return { ranked: rows, winner: rows[0], trace: { mode: "snapshot", state: proof("state"),
        precisionMs: 10, weights: proof("weights"), asOf: issued, via: "ranked", target: rows[0].target,
        winner: rows[0].binding } };
    },
    eligible: row => rows.includes(row),
    local: () => ({ eligible: true, safe: state.safe, held: state.held, retracted: false,
      authoritative: state.authoritative, publishable: true }),
  };
  const held = (target, binding) => {
    state.reads++;
    const row = rows.find(item => item.target === target && item.binding === binding);
    return { version: row.version, bytes: bytes(state.stale ? "stale" : row.data) };
  };
  const open = (overrides = {}) => resolutionPlayer({ authority, trust, takedowns, owner, app, device,
    profile, module, allowed: () => state.active, records: () => state.records, held,
    current: () => state.current, clock: () => state.now,
    consent: () => ({ privateArchive: state.permission, publicGraph: true }), ...overrides });
  const env = {
    RUN_VALIDATORS: { [appId]: { module, ...release } }, RUN_ISSUER: "https://private.invalid",
    async signRunReceipt(body) {
      state.signatures++;
      await state.duringSign?.();
      return { algorithm: "Ed25519", keyId: "c".repeat(64),
        signature: sign(null, message(body), key.privateKey).toString("hex") };
    },
    verifyRunReceipt: (body, signature) => verify(null, message(body), key.publicKey, Buffer.from(signature.signature, "hex")),
    publishRunEvidence: () => assert.fail("No replication"),
  };
  const host = open();
  function drive(session) {
    state.now += 800;
    session.input("a");
    state.now += 800;
    session.input("d");
    state.now += 700;
  }
  async function play(confirm = () => assert.fail("Unexpected confirmation")) {
    const session = await host.start(confirm);
    drive(session);
    return session.finish();
  }
  async function score({ bundle }, competition = open().competition) {
    return (await verifyScore(bundle, env, { owner, inputSetup: profile.input, receivedAt: state.now, competition })).result;
  }
  const standings = receipt => open().competition.standings(env, [receipt], appId, receipt.board.id);
  const counts = () => ["namespace_resolution_ledgers", "namespace_run_resolutions"]
    .map(table => sql("SELECT count(*) AS n FROM " + table)[0].n);
  const select = (override = changed) => { state.records = [authored, override]; };
  return { a, b, open, play, drive, score, standings, select, counts, withdraw, same, state, sql, rows, env, trust };
}
