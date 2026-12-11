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
    smoke_config_consumed: smokeConfigConsumed === true,
    result_seen: resultSeen === true,
  };
}
