import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import test from "node:test";
import { PublisherAccounts } from "../src/identity.mjs";
import { verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";

const origin = "https://id.test", clientId = "123456789-test.apps.googleusercontent.com";
const existing = "u-" + "a".repeat(64);
const encoded = value => Buffer.from(JSON.stringify(value)).toString("base64url");

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage, clientId);
  const { sql, namespaces } = accounts;
  const initial = await namespaces.primary(existing);
  const [signer] = sql("SELECT home,secret FROM namespace_signer");
  function removeSigner() { sql("DELETE FROM namespace_signer"); }
  function restoreSigner() { sql("INSERT INTO namespace_signer VALUES(1,?,?)", signer.home, signer.secret); }
  async function post(command) {
    const response = await accounts.handle(new Request(origin + "/try/store/auth", {
      method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify(command),
    }));
    return { ...await response.json(), status: response.status, cookie: response.headers.get("set-cookie") };
  }
  async function failures(command) {
    const error = await post(command);
    assert.equal(error.status, 401);
    assert.equal(error.cookie, null);
    assert.equal((await post(command)).status, 401, "failed challenges remain consumed");
    for (const table of ["passkeys", "google_signins", "google_emails", "web_sessions"])
      assert.equal(sql("SELECT count(*) AS n FROM " + table)[0].n, 0, table);
    assert.deepEqual(sql("SELECT actor,claim_id FROM primary_namespaces"), [{ actor: existing, claim_id: initial.proof.id }]);
  }
  async function checkAccount(result) {
    assert.equal(result.status, 200);
    assert.match(result.cookie, /^__Host-launchpad=/);
    // Check before a session read can lazily enroll a pre-registry ID.
    const [saved] = sql("SELECT claim_id FROM primary_namespaces WHERE actor=?", result.id);
    assert.ok(saved);
    const restarted = new PublisherAccounts(storage, clientId);
    const session = await restarted.actor(new Request(origin, { headers: { cookie: result.cookie.split(";")[0] } }));
    assert.equal(session.id, result.id);
    const root = await restarted.namespaces.primary(result.id);
    assert.equal(root.proof.id, saved.claim_id);
    assert.equal(root.claim.event.actor, result.id);
    assert.ok(await verifyPrimaryClaim(root.claim, signer.home));
    assert.deepEqual(await restarted.namespaces.primary(existing), initial);
    assert.equal(sql("SELECT count(*) AS n FROM primary_namespaces")[0].n, 2);
    return root;
  }
  return { post, accounts, sql, removeSigner, restoreSigner, failures, checkAccount };
}

// Create a resident ES256 credential using a WebAuthn "none" attestation.
// The RP, challenge, credential ID and proof go through the real verifier.
function passkey(post) {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  const { x, y } = publicKey.export({ format: "jwk" });
  const sha = data => createHash("sha256").update(data).digest();
  const rp = sha("id.test"), raw = sha(Buffer.from(x, "base64url")), id = raw.toString("base64url");
  const cose = Buffer.concat([
    // COSE map {1: EC2, 3: ES256, -1: P-256, -2: x, -3: y}.
    Buffer.from("a5010203262001215820", "hex"), Buffer.from(x, "base64url"),
    Buffer.from([0x22, 0x58, 32]), Buffer.from(y, "base64url"),
  ]);
  return async op => {
    const { ticket, options } = await post({ op });
    const register = op === "register";
    const clientDataJSON = encoded({ type: register ? "webauthn.create" : "webauthn.get",
      challenge: options.challenge, origin, crossOrigin: false });
    const response = { clientDataJSON };
    if (register) {
      const auth = Buffer.concat([rp, Buffer.from([0x45]), Buffer.alloc(4 + 16), Buffer.from([0, raw.length]), raw, cose]);
      const attestation = Buffer.concat([
        Buffer.from([0xa3, 0x63]), Buffer.from("fmt"), Buffer.from([0x64]), Buffer.from("none"),
        Buffer.from([0x67]), Buffer.from("attStmt"), Buffer.from([0xa0, 0x68]), Buffer.from("authData"),
        Buffer.from([0x58, auth.length]), auth,
      ]);
      response.attestationObject = attestation.toString("base64url");
      response.transports = ["internal"];
    } else {
      const auth = Buffer.concat([rp, Buffer.from([5, 0, 0, 0, 1])]);
      response.authenticatorData = auth.toString("base64url");
      const proof = Buffer.concat([auth, sha(Buffer.from(clientDataJSON, "base64url"))]);
      response.signature = sign("sha256", proof, privateKey).toString("base64url");
    }
    return { op: "finish", ticket, response: { id, rawId: id, type: "public-key", clientExtensionResults: {}, response } };
  };
}

function google(t, post) {
  const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const key = { ...publicKey.export({ format: "jwk" }), kid: "fixture", alg: "RS256", use: "sig" };
  t.mock.method(globalThis, "fetch", async url => {
    assert.equal(url, "https://www.googleapis.com/oauth2/v3/certs");
    return Response.json({ keys: [key] }, { headers: { "cache-control": "no-store" } });
  });
  return async (email = "person@example.invalid") => {
    const { ticket, options } = await post({ op: "google" });
    const now = Math.floor(Date.now() / 1000);
    const payload = { iss: "https://accounts.google.com", sub: "fixture", aud: clientId,
      nonce: options.nonce, email, email_verified: true, iat: now, exp: now + 600 };
    const input = encoded({ alg: "RS256", kid: key.kid }) + "." + encoded(payload);
    const signature = sign("sha256", Buffer.from(input), privateKey);
    return { op: "finish", ticket, response: { id: input + "." + signature.toString("base64url") } };
  };
}

function blockPrimary(sql) {
  // Fail after the verified credential binding executes inside SQLite.
  sql(`CREATE TRIGGER refuse_primary BEFORE INSERT ON primary_namespaces
    BEGIN SELECT RAISE(ABORT, 'injected namespace insertion error'); END`);
}

test("passkey registration rolls back on missing signer and primary write failure, then accepts the same key", async t => {
  const { sql, post, removeSigner, restoreSigner, failures, checkAccount } = await fixture(t);
  const challenge = passkey(post);
  removeSigner();
  await failures(await challenge("register"));
  restoreSigner();
  blockPrimary(sql);
  await failures(await challenge("register"));
  sql("DROP TRIGGER refuse_primary");
  const user = await post(await challenge("register"));
  const root = await checkAccount(user);
  assert.deepEqual(sql("SELECT publisher FROM passkeys"), [{ publisher: user.id }]);
  assert.equal((await post(await challenge("register"))).status, 401, "duplicate credential cannot mint a second root");
  const login = await post(await challenge("login"));
  assert.equal(login.id, user.id);
  assert.deepEqual(await checkAccount(login), root);
  assert.equal(sql("SELECT counter FROM passkeys")[0].counter, 1);
});

test("Google retries converge on one mapping and signed primary even when a second login wins during signing", async t => {
  const { sql, accounts, post, removeSigner, restoreSigner, failures, checkAccount } = await fixture(t);
  const challenge = google(t, post);
  removeSigner();
  await failures(await challenge());
  restoreSigner();
  blockPrimary(sql);
  await failures(await challenge());
  sql("DROP TRIGGER refuse_primary");

  // Start both exchanges with distinct valid challenges. Interleave the
  // second exactly after lookup but before the first transaction.
  const first = await challenge(), second = await challenge();
  const register = accounts.namespaces.register.bind(accounts.namespaces);
  let winner;
  accounts.namespaces.register = async (...args) => {
    accounts.namespaces.register = register;
    winner = await post(second);
    return register(...args);
  };
  const retry = await post(first);
  const root = await checkAccount(winner);
  assert.equal(retry.id, winner.id);
  assert.deepEqual(await checkAccount(retry), root);
  assert.deepEqual(sql("SELECT publisher FROM google_signins"), [{ publisher: winner.id }]);
  assert.equal(sql("SELECT count(*) AS n FROM web_sessions")[0].n, 2);
  assert.ok(accounts.links.join(winner.id, existing));
  removeSigner();
  assert.equal((await post(await challenge("other@example.invalid"))).status, 401);
  assert.equal(sql("SELECT email FROM google_emails")[0].email, "person@example.invalid");
  restoreSigner();
  const again = await post(await challenge("other@example.invalid"));
  assert.equal(again.id, winner.id);
  assert.deepEqual(await checkAccount(again), root);
  assert.equal(sql("SELECT email FROM google_emails")[0].email, "other@example.invalid");
  assert.deepEqual(accounts.links.list(winner.id), [existing]);
});
