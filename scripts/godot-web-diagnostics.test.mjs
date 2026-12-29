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
    presenter_preflight_result: 0, presenter_preflight_status: 200,
    presenter_hash_valid: true, connect_result: 0, peer_state: 1, peer_packets: 2, peer_close_code: -1,
    join_marker: true, frame_error: false, frame_snapshot: true, frame_view: true,
    upgrade_received: true, path_rejected: false, origin_rejected: false,
    upstream_upgraded: false, upstream_status: 403, proxy_error: false,
    capability: secret, active_module_hash: hash,
    url: `https://example.invalid/?capability=${secret}`,
  }, true, false);
  assert.deepEqual(diagnostic, {
    join_sent: true, join_hash_present: true, missing_hash: false,
    refused: false, snapshot: true, view: false,
    preflight_status: 200, page_errors: 2, request_failures: 1,
    presenter_preflight_result: 0, presenter_preflight_status: 200,
    presenter_hash_valid: true, connect_result: 0, peer_state: 1, peer_packets: 2, peer_close_code: -1,
    join_marker: true, frame_error: false, frame_snapshot: true, frame_view: true,
    upgrade_received: true, path_rejected: false, origin_rejected: false,
    upstream_upgraded: false, upstream_status: 403, proxy_error: false,
    smoke_config_consumed: true, result_seen: false,
  });
  assert.equal(JSON.stringify(diagnostic).includes(secret), false);
  assert.equal(JSON.stringify(diagnostic).includes(hash), false);
});
