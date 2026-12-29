import assert from "node:assert/strict";
import test from "node:test";
import { PublisherAccounts } from "../src/identity.mjs";
import { privateBackendPanels } from "../src/backend/private-panels.mjs";
import { backendPanelClient } from "../src/backend/panel-client.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { publisher } from "./backend/publisher-fixture.mjs";
import { tag } from "./backend/fixture.mjs";

const origin = "https://admission.example.test";
const path = "/private/backend-admission";
const unavailable = /backend-panel-unavailable/;

async function fixture(t, options) {
  const f = await publisher(t, options);
  const db = catalogDb();
  t.after(() => db.close());
  const accounts = new PublisherAccounts(db), assignments = new Map();
  const host = { ...f.host,
    principal() { throw Error("ambient principal"); },
    allowed(actor, op, backend) {
      return backend === "garden" && (op === "review" || actor === tag(1));
    },
  };
  const desk = privateBackendPanels({ storage: f.storage, accounts, origin, host,
    reviewerFor: (backend, version) => backend === "garden" && assignments.get(version) });
  async function session(n) {
    const id = "u-" + tag(n);
    const cookie = "__Host-launchpad=" + Buffer.from(crypto.getRandomValues(new Uint8Array(32))).toString("hex");
    const hash = await accounts.session(new Request(origin, { headers: { cookie } }));
    accounts.sql("INSERT INTO web_sessions VALUES(?,?,?)", hash, id, Date.now() + 60000);
    const viewed = [], controller = new AbortController();
    async function send(url, init) {
      const response = await desk.fetch(new Request(origin + url, {
        ...init, headers: { origin, cookie, ...init.headers },
      }));
      assert.equal(response.headers.get("cache-control"), "private, no-store");
      return response;
    }
    const raw = (input, extra) => send(path, { method: "POST", headers: {
      "content-type": "application/json", ...extra }, body: JSON.stringify(input) });
    const open = (version = null) => backendPanelClient({
      send, account: () => id, approvedLicense: host.license,
      inspect: bytes => viewed.push(bytes), signal: controller.signal,
      backend: "garden", artifact: version === null ? f.form.artifact : null, version,
    });
    return { id, hash, open, raw, viewed, controller,
      revoke: () => accounts.sql("DELETE FROM web_sessions WHERE hash=?", hash) };
  }
  return { ...f, host, session, accounts, assignments };
}

test("real catalog sessions pin the publisher, assigned reviewer, bytes and one irreversible decision", async t => {
  const { session, form, assignments, identity, storage } = await fixture(t);
  const author = await session(1), reviewer = await session(2), other = await session(3);
  const panel = await author.open();
  assert.deepEqual((await panel.call("describe", [form])).effects, []);
  assert.equal(panel.approvedLicense("MIT"), true);
  const bytes = Uint8Array.of(0, 0xff, 4, 128);
  const proof = await panel.call("upload", [bytes]);
  const { version, status } = await panel.call("submit", [{ ...form, proof: [proof] }]);
  assert.equal(status, "pending");
  await assert.rejects(panel.call("review", [version]), unavailable);
  await assert.rejects(panel.call("submit", [{ ...form, artifact: tag(90) }]), unavailable);
  await assert.rejects(panel.call("prepare", [version, "a1"]), unavailable);
  await assert.rejects(reviewer.open(version), unavailable);
  assignments.set(version, author.id);
  await assert.rejects(author.open(version), unavailable);
  assignments.set(version, reviewer.id);
  await assert.rejects(other.open(version), unavailable);
  const desk = await reviewer.open(version);
  const row = await desk.call("review", [version]);
  assert.equal(row.manifest.publisher, tag(1));
  assert.deepEqual(row.form.proof, [proof]);
  assert.equal(await desk.call("inspect", [version, proof]), true);
  assert.deepEqual(reviewer.viewed, [bytes]);
  await assert.rejects(desk.call("review", [tag(99)]), unavailable);
  await assert.rejects(desk.call("submit", [form]), unavailable);
  assignments.set(version, other.id);
  const decision = [version, "accepted", "Reviewed source and server access"];
  await assert.rejects(desk.call("review", decision), unavailable);
  await assert.rejects(desk.call("inspect", [version, proof]), unavailable);
  const replacement = await other.open(version);
  assert.equal((await replacement.call("review", decision)).status, "accepted");
  await assert.rejects(replacement.call("review", [version, "rejected", "Again"]), unavailable);
  const [record] = storage.sql.exec("SELECT reviewer FROM backend_candidates WHERE version=?", version).toArray();
  assert.equal(record.reviewer, tag(3));
  assert.equal(identity.started, 0);
});

test("a switched, linked, revoked or replaced session cannot inherit the account panel", async t => {
  const { session, form, accounts, assignments } = await fixture(t);
  const author = await session(1), reviewer = await session(2), fresh = await session(1);
  const open = [null, "open", ["garden", form.artifact, null]];
  const { token } = await (await author.raw(open)).json();
  assert.equal(typeof token, "string");
  for (const response of [
    await author.raw(open, { origin: "https://elsewhere.test" }),
    await author.raw(open, { cookie: "" }),
    await author.raw([...open, { role: "reviewer" }]),
    await fresh.raw([token, "describe", [form]]),
  ]) {
    assert.equal(response.status, 403);
    assert.deepEqual(await response.json(), { error: "backend-panel-unavailable" });
  }
  const panel = await author.open();
  const { version } = await panel.call("submit", [form]);
  assignments.set(version, reviewer.id);
  const review = await reviewer.open(version);
  accounts.links.join(author.id, reviewer.id);
  await assert.rejects(review.call("review", [version, "accepted", "Linked"]), unavailable);
  accounts.links.choose(author.hash, author.id, reviewer.id);
  await assert.rejects(panel.call("describe", [form]), unavailable);
  await assert.rejects(author.open(), unavailable);
  const second = await fresh.open();
  fresh.revoke();
  await assert.rejects(second.call("upload", [Uint8Array.of(1)]), unavailable);
});

test("withdrawal while resolving the signed build prevents the automatic Roc commit", async t => {
  const { session, form, host, storage } = await fixture(t, { roc: true });
  const author = await session(1), panel = await author.open();
  const artifact = host.artifact;
  host.artifact = async (...args) => {
    const packet = await artifact(...args);
    author.revoke();
    return packet;
  };
  await assert.rejects(panel.call("submit", [form]), unavailable);
  assert.equal(storage.sql.exec("SELECT version FROM backend_candidates").toArray().length, 0);
  host.artifact = artifact;
  const next = await session(1);
  assert.equal((await (await next.open()).call("submit", [form])).status, "accepted");
});

test("a fresh catalog honors a later primary ownership transfer even with a live cookie", async t => {
  const { session, form, accounts } = await fixture(t);
  const author = await session(1);
  const panel = await author.open();
  const [primary] = accounts.sql("SELECT id,claim_id FROM primary_namespaces WHERE actor=?", author.id);
  accounts.sql(`INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started)
    VALUES(?,?,?,?,?,?)`, primary.id, primary.claim_id, "u-" + tag(2), tag(80), "transfer", Date.now());
  assert.equal(accounts.links.identity(author.hash).id, author.id);
  await assert.rejects(panel.call("submit", [form]), unavailable);
  await assert.rejects(author.open(), unavailable);
});
