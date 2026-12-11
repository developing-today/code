// Fixed-schema Web presenter diagnostics: booleans and bounded counts only.
// Never serialize Playwright payloads, error text, URLs, tokens, or hashes.
export function webDiagnostic(protocol, diagnostics, smokeConfigConsumed, resultSeen) {
  const count = value => Number.isSafeInteger(value) && value >= 0 ? value : 0;
  return {
    join_sent: protocol.join_sent === true,
    join_hash_present: protocol.join_hash_present === true,
    missing_hash: protocol.missing_hash === true,
    refused: protocol.refused === true,
    snapshot: protocol.snapshot === true,
    view: protocol.view === true,
    preflight_status: Number.isInteger(diagnostics.preflight_status) ? diagnostics.preflight_status : null,
    page_errors: count(diagnostics.page_errors),
    request_failures: count(diagnostics.request_failures),
    presenter_preflight_result: Number.isInteger(diagnostics.presenter_preflight_result) ? diagnostics.presenter_preflight_result : null,
    presenter_preflight_status: Number.isInteger(diagnostics.presenter_preflight_status) ? diagnostics.presenter_preflight_status : null,
    presenter_hash_valid: diagnostics.presenter_hash_valid === true,
    connect_result: Number.isInteger(diagnostics.connect_result) ? diagnostics.connect_result : null,
    peer_state: Number.isInteger(diagnostics.peer_state) && diagnostics.peer_state >= 0 && diagnostics.peer_state <= 3 ? diagnostics.peer_state : null,
    peer_packets: Number.isInteger(diagnostics.peer_packets) && diagnostics.peer_packets >= 0 && diagnostics.peer_packets <= 4096 ? diagnostics.peer_packets : null,
    join_marker: diagnostics.join_marker === true,
    frame_error: diagnostics.frame_error === true,
    frame_snapshot: diagnostics.frame_snapshot === true,
    frame_view: diagnostics.frame_view === true,
    smoke_config_consumed: smokeConfigConsumed === true,
    result_seen: resultSeen === true,
  };
}
