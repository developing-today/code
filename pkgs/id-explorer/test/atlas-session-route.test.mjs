import assert from "node:assert/strict";
import test from "node:test";
import { ok, origin, signIn, worker } from "./launchpad-fixture.mjs";

test("the Atlas route rechecks the active linked ID on delivery and withholds results after logout", async t => {
  // Delay the simulated upstream. Sign-in, linking, switching, and logout go
  // through the ordinary Worker and the same SQLite-backed catalog.
  const observed = [];
  let delay;
  const site = await worker(t, null, null, async request => {
    assert.equal(request.url, "https://door.test/search");
    assert.equal(request.headers.get("cookie"), null);
    const { launchpad_user: user } = await request.json();
    observed.push(user);
    if (delay) {
      delay.arrived.resolve();
      await delay.resume.promise;
    }
    return Response.json({ launchpadUser: user,
      groups: [{ source: "atlas-live", status: "ok", results: [{ title: "Private match" }] }] });
  });
  const generate = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const primary = await generate();
  const { actor, cookie } = await signIn(site, primary);
  const headers = { cookie, origin, "content-type": "application/json" };
  const auth = async command => (await ok(site.dispatchFetch(origin + "/try/store/auth", {
    method: "POST", headers, body: JSON.stringify(command),
  }))).json();
  const verify = async (keys, step, approval) => {
    const { ticket, options } = await auth({ op: "key", owner: actor, step, approval });
    const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
    const signature = Buffer.from(await crypto.subtle.sign("Ed25519", keys.privateKey,
      Buffer.from(options.challenge))).toString("hex");
    return auth({ op: "finish", ticket, response: { id, signature } });
  };
  const first = await verify(primary, "verify");
  const second = await verify(await generate(), "second", first.approval);
  const peer = second.peer;
  await auth({ op: "connect", owner: actor, peer, approval: second.approval });
  const path = origin + "/try/store/api/atlas";
  const search = post => site.dispatchFetch(post ? path : path + "?q=entry",
    post ? { method: "POST", headers, body: JSON.stringify({ q: "entry" }) } : { headers });
  const success = async post => {
    const response = await ok(search(post));
    assert.equal((await response.json()).results[0].title, "Private match");
  };
  async function interrupt(post, change, status, expected) {
    delay = { arrived: Promise.withResolvers(), resume: Promise.withResolvers() };
    const pending = search(post);
    try {
      await Promise.race([delay.arrived.promise, pending.then(r => assert.fail("early reply " + r.status))]);
      await auth(change);
    } finally {
      delay.resume.resolve();
      delay = null;
    }
    const response = await pending;
    assert.equal(response.status, status);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    assert.deepEqual(await response.json(), { results: [], ...expected });
  }
  await success(false);
  await interrupt(true, { op: "switch", owner: actor, peer }, 409, { error: "account_changed" });
  await success(true);
  await interrupt(false, { op: "logout" }, 401, { authenticated: false });
  assert.equal((await search(true)).status, 401);
  assert.deepEqual(observed, [actor, actor, peer, peer]);
});
