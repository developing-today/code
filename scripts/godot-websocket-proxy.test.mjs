import { test } from "node:test";
import assert from "node:assert/strict";
import { upstreamWebSocketHeaders } from "./godot-websocket-proxy.mjs";

test("oracle: same-origin browser WS requests are re-originated to the proxied host", () => {
  const incoming = { host: "127.0.0.1:41000", origin: "http://127.0.0.1:41000", upgrade: "websocket" };
  const forwarded = upstreamWebSocketHeaders(incoming, "127.0.0.1:51000", "127.0.0.1:41000");
  assert.deepEqual(forwarded, {
    host: "127.0.0.1:51000", origin: "http://127.0.0.1:51000", upgrade: "websocket",
  });
  assert.deepEqual(incoming, {
    host: "127.0.0.1:41000", origin: "http://127.0.0.1:41000", upgrade: "websocket",
  }, "the browser-owned request headers must remain unchanged");
});

test("oracle: cross-origin, opaque, missing, or spoofed browser origins fail closed", () => {
  for (const origin of ["http://127.0.0.1:41001", "https://127.0.0.1:41000", "null", undefined]) {
    assert.equal(upstreamWebSocketHeaders({ host: "127.0.0.1:41000", origin }, "127.0.0.1:51000", "127.0.0.1:41000"), null);
  }
  assert.equal(upstreamWebSocketHeaders({
    host: "attacker.invalid:41000", origin: "http://attacker.invalid:41000",
  }, "127.0.0.1:51000", "127.0.0.1:41000"), null);
});

test("oracle: native WS requests preserve absent Origin and only rewrite Host", () => {
  const incoming = { host: "127.0.0.1:41000", upgrade: "websocket" };
  assert.deepEqual(upstreamWebSocketHeaders(incoming, "127.0.0.1:51000"), {
    host: "127.0.0.1:51000", upgrade: "websocket",
  });
});
