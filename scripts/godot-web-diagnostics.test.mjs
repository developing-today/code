import { test } from "node:test";
import assert from "node:assert/strict";
import { webDiagnostic } from "./godot-web-diagnostics.mjs";

test("oracle: Web failure diagnostics retain only allowlisted state and counts", () => {
  const secret = "capability-value-must-not-escape";
  const hash = "a".repeat(64);
  const diagnostic = webDiagnostic({
    join_sent: true, join_hash_present: true, missing_hash: false,
    refused: false, snapshot: true, view: false,
    capability: secret, active_module_hash: hash,
  }, {
    preflight_status: 200, page_errors: 2, request_failures: 1,
    url: `https://example.invalid/?capability=${secret}`,
  }, true, false);
  assert.deepEqual(diagnostic, {
    join_sent: true, join_hash_present: true, missing_hash: false,
    refused: false, snapshot: true, view: false,
    preflight_status: 200, page_errors: 2, request_failures: 1,
    smoke_config_consumed: true, result_seen: false,
  });
  assert.equal(JSON.stringify(diagnostic).includes(secret), false);
  assert.equal(JSON.stringify(diagnostic).includes(hash), false);
});
