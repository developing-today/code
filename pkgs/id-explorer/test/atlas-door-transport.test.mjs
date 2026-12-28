import assert from "node:assert/strict";
import test from "node:test";
import { atlasSearchResponse } from "../src/store.mjs";

const actor = { id: "u-" + "a".repeat(64), guest: false };
const credential = { ATLAS_DOOR_TOKEN: "fixture-only" };
const external = { ...credential, ATLAS_DOOR_URL: "https://external.invalid/private/" };
function request() {
  return new Request("https://launchpad.test/try/store/api/atlas?q=notes&limit=3&launchpad_user=other", {
    headers: { cookie: "client=private", authorization: "Bearer client-only" },
  });
}
function reply(launchpadUser = actor.id) {
  return Response.json({
    launchpadUser,
    groups: [{ source: "atlas-live", status: "ok", results: [{ title: "A private entry" }] }],
  });
}

test("the bound door receives only the scoped server request and needs no external URL", async () => {
  const calls = [];
  let externalCalls = 0;
  const service = {
    async fetch(url, init) {
      calls.push({ receiver: this, url, init });
      return reply();
    },
  };
  const options = { fetch: async () => { externalCalls++; return reply(); } };
  for (const settings of [credential, external]) {
    const env = { ...settings, PM_SEARCH_DOOR_SVC: service };
    const response = await atlasSearchResponse(request(), env, actor, options);
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    assert.equal((await response.json()).results[0].title, "A private entry");
  }
  assert.equal(externalCalls, 0);
  assert.equal(calls.length, 2);
  for (const { receiver, url, init } of calls) {
    assert.equal(receiver, service);
    assert.equal(url, "https://pm-search-door.internal/search");
    assert.equal(init.method, "POST");
    assert.equal(init.redirect, "manual");
    assert.ok(init.signal instanceof AbortSignal);
    assert.deepEqual(init.headers, {
      authorization: "Bearer fixture-only",
      "content-type": "application/json",
      accept: "application/json",
    });
    assert.deepEqual(JSON.parse(init.body), { query: "notes", launchpad_user: actor.id, perSource: 3 });
  }
});

test("only an absent binding permits the configured HTTPS provider", async () => {
  const calls = [];
  const options = { fetch: async (url) => { calls.push(url); return reply(); } };
  const response = await atlasSearchResponse(request(), external, actor, options);
  assert.equal(response.status, 200);
  assert.deepEqual(calls, ["https://external.invalid/private/search"]);
  for (const settings of [
    credential,
    { ...external, ATLAS_DOOR_URL: "http://external.invalid" },
    { ...external, PM_SEARCH_DOOR_SVC: null },
    { ...external, PM_SEARCH_DOOR_SVC: {} },
  ]) {
    const refused = await atlasSearchResponse(request(), settings, actor, options);
    assert.equal(refused.status, 503);
    assert.deepEqual((await refused.json()).results, []);
  }
  assert.equal(calls.length, 1);
});

test("the binding cannot bypass authentication, scoped credentials or the upstream echo", async () => {
  let boundCalls = 0;
  let externalCalls = 0;
  const options = { fetch: async () => { externalCalls++; return reply(); } };
  const service = { fetch: async () => { boundCalls++; return reply(); } };
  const env = { ...external, PM_SEARCH_DOOR_SVC: service };
  assert.equal((await atlasSearchResponse(request(), env, null, options)).status, 401);
  assert.equal((await atlasSearchResponse(request(), { PM_SEARCH_DOOR_SVC: service }, actor, options)).status, 503);
  assert.equal(boundCalls, 0);

  for (const [fetch, status] of [
    [async () => { throw new Error("provider unavailable"); }, 503],
    [async () => new Response(null, { status: 401 }), 503],
    [async () => Response.redirect("https://elsewhere.invalid/", 307), 503],
    [async () => reply("u-" + "b".repeat(64)), 502],
  ]) {
    const binding = { fetch: async () => { boundCalls++; return fetch(); } };
    const refused = await atlasSearchResponse(request(), { ...env, PM_SEARCH_DOOR_SVC: binding }, actor, options);
    assert.equal(refused.status, status);
    assert.deepEqual((await refused.json()).results, []);
  }
  assert.equal(boundCalls, 4);
  assert.equal(externalCalls, 0);
});
