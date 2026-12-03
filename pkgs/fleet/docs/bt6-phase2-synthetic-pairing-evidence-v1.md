# BT-6 Phase 2 synthetic pairing evidence v1

Recorded 2026-12-03 from focused tests on `agent-next-26-local/27242-redacted-census`.

This file is **synthetic nonproduction test evidence**, not the Phase 3 production admission list. The certificate and token identities below come from test fixtures only. They do not identify deployed clients or authorize Phase 3 enforcement. No production broker configuration, certificates, or credentials were changed.

| Path / oracle | Synthetic certificate SHA-256 | Synthetic token SHA-256 | Source and merged change | Remote run | Outcome / limits |
| --- | --- | --- | --- | --- | --- |
| Queue-broker pairing logger fixture | `5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a` | `1e03c9a81351453709a09ba7b1ef785cdfb530c65c48e6a3c1f952c13a426165` | `pkgs/fleet/crates/fleet-queue/src/queue_broker.rs`, `bt6_pairing_log_correlates_certificate_and_token_without_logging_tokens`; PR #18419, merge `87b8bd38bc80d837504dd8fba65c1d664c0607cb` | Pending rerun; prior Fleet run #46925320322 | Formatter test uses fingerprint bytes `0x5a` repeated 32 times and a nonproduction token fixture whose literal is omitted here. The log contains both hashes and `precheck=passed`, never the raw token. The separate TLS adapter test verifies an optional client leaf and token-required 200/401 behavior. |
| Laptop-agent client path / test daemon | Pending | `4c5dc9b7708905f77f5e5d16316b5dfb425e68cb326dcd55a860e90a7707031e` | `pkgs/fleet/crates/fleet-laptop-agent/src/tls.rs`, `a_configured_client_leaf_reaches_the_daemon_and_the_token_stays_required`; PR #18536, merge `d9c329b24c8e75b2c8074d7ce1c2bfbc5be470ab` | Pending rerun; prior 13/13 result has no run ID | The test daemon stand-in observes the configured client leaf; valid token returns 200 and invalid token 401. The test does not identify a concrete receiving broker or exercise a broker-side pairing log, so the estate receiver mapping remains unknown. |
| Secrets-broker TLS pairing | Pending | Pending | `pkgs/fleet/crates/fleet-queue/src/secrets_broker.rs`, `phase2_optional_client_certificate_logs_pairing_and_keeps_token_auth`; PR #19276, merge `74f8bf20919c313c2c8aa36d9ead076b965f574e` | Pending rerun; prior Fleet run #47142000802 | Test records a verified synthetic client fingerprint and token hash. Unknown certificate with valid token is accepted; invalid token is unauthorized. Anonymous TLS remains accepted in Phase 2. |

## Run record

A focused Fleet command is queued on `fleet-forks` as of 2026-12-03T17:52Z, with no run ID yet. It runs the queue-broker TLS adapter test, queue-broker pairing logger test, laptop-agent client-leaf test, and secrets-broker pairing/auth test with `--nocapture`; successful terminal run details and emitted hash-only lines will be recorded here. The coordinator's load endpoint has intermittently returned `Resource temporarily unavailable`; do not treat the queued command as a test result.

## Redaction and unknowns

- No raw token, private key, certificate PEM, or credential value is included.
- The queue-broker formatter fixture fingerprint is deterministic test data, not a certificate issued by the test CA.
- The laptop-agent test has a receiving daemon stand-in, not a named broker implementation; the concrete receiver-side pairing oracle is unknown.
- Earlier evidence recorded a laptop-agent TLS suite result of 13/13 without a run ID. This focused rerun is intended to provide a traceable remote run ID and emitted identity pair.
- These rows are illustrative test inputs and outcomes only. The Phase 3 production admission list remains unknown and requires a separate estate census.
