import test from "node:test";
import assert from "node:assert/strict";
import { localBridgeRequest, isJsonPost } from "./agy-acp-local-boundary.mjs";

const make = (overrides = {}) => ({
  socket: { remoteAddress: "127.0.0.1" },
  headers: { host: "127.0.0.1:18752", "content-type": "application/json" },
  rawHeaders: ["Host", "127.0.0.1:18752", "Content-Type", "application/json"],
  ...overrides,
});

test("direct owner-local API requests retain their protocol", () => {
  assert.equal(localBridgeRequest(make(), 18752), true);
  assert.equal(localBridgeRequest(make({ headers: { host: "localhost:18752" } }), 18752), true);
  assert.equal(isJsonPost(make()), true);
  assert.equal(isJsonPost(make({ headers: { "content-type": "application/json; charset=utf-8" } })), true);
});
test("reject nonlocal, missing or ambiguous authority", () => {
  assert.equal(localBridgeRequest(make({ socket: { remoteAddress: "192.0.2.1" } }), 18752), false);
  assert.equal(localBridgeRequest(make({ headers: { host: "untrusted.example" } }), 18752), false);
  assert.equal(localBridgeRequest(make({ headers: {} }), 18752), false);
  assert.equal(localBridgeRequest(make({ rawHeaders: ["Host", "127.0.0.1:18752", "HOST", "localhost"] }), 18752), false);
});
test("reject browser and forwarded metadata", () => {
  for (const name of ["origin", "forwarded", "via", "x-forwarded-for", "sec-fetch-site"]) {
    assert.equal(localBridgeRequest(make({ headers: { host: "127.0.0.1:18752", [name]: "example" } }), 18752), false);
  }
});
test("require explicit JSON content type on completion POST", () => {
  for (const type of [undefined, "text/plain", "application/jsonx", ["application/json"]]) {
    assert.equal(isJsonPost(make({ headers: { "content-type": type } })), false);
  }
});
