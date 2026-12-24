// ABI & capability-bridge reference: exercises `CapBridge.parseCapsAttribute`
// and `CapBridge.isAllowed` in `../web/embed.mjs`, enforcing fail-closed
// capability allowlists at the browser embed boundary for `../ABI.md`
// (`web_*` ABI v1) and `../../roc-world/ABI.md` (`## Capability protocol`).
import test from "node:test";
import assert from "node:assert/strict";
import { CapBridge } from "../web/embed.mjs";

test("CapBridge.parseCapsAttribute rejects control-character and newline injections fail-closed", () => {
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self, players"), ["layout.self", "players"]);
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self   time.tick:500"), ["layout.self", "time.tick:500"]);
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self\nchat.say"), ["layout.self"]);
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self\r\nchat.say"), ["layout.self"]);
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self\x00,chat.say"), ["layout.self"]);
  assert.deepEqual(CapBridge.parseCapsAttribute("layout.self\tchat.say"), ["layout.self"]);
});

test("CapBridge constructed with newline-injected caps string stays restricted to layout.self", () => {
  const bridge = new CapBridge({
    sessionId: "s1",
    appId: "app",
    allowedCaps: "layout.self\nchat.say",
  });
  assert.equal(bridge.isAllowed("layout.self"), true);
  assert.equal(bridge.isAllowed("chat.say"), false);
});
