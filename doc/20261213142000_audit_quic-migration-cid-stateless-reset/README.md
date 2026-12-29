# Audit — QUIC migration CID rotation and retired-CID Stateless Reset rejection (#24811)

- Date: 2026-12-13 (lane 0637-H, alpha DRIVE)
- Issue: developing-today/code#24811 — "Audit QUIC migration CID rotation
  and retired-CID Stateless Reset rejection"
- Checks named by the issue (RFC 9000): §9.5 rotate to a fresh peer-issued
  Connection ID before probing migrated local addresses; anti-amplification
  limits enforced prior to PATH_RESPONSE; §10.3 Stateless Reset tokens for
  retired Connection IDs ignored immediately.
- Source: batch 21513-b97, Track B (B127–B129) follow-up suggestion 3. The
  cited supplement path
  (`doc/20261213060802_research_supplement-rfc9000-quic-connection-migration-path-validation-reset/README.md`)
  could not be read during this audit (request timed out); the sibling
  supplement cited by #24810 was verified absent from the repo the same day.
- Method: GitHub code search over `developing-today/code` at main
  `a78c17e6a62803adf5de17af8aeaef33b463af7a` (`quinn`, `TransportConfig`,
  `stateless`, `PATH_RESPONSE`, `Stateless Reset`), plus firsthand reads of
  `pkgs/id/Cargo.toml` and the one first-party transport-config file.

## Finding 1 — there is no first-party QUIC stack to configure

This repo implements no QUIC transport of its own. All QUIC connectivity
arrives through **iroh 1.x** (`pkgs/id/Cargo.toml`: `iroh = "1"`,
`iroh-base = "1"`, `iroh-tickets = "1"`), which encapsulates quinn. No
first-party manifest names quinn directly, and code search finds no
first-party code that issues or retires Connection IDs, sends
PATH_CHALLENGE/PATH_RESPONSE, or parses Stateless Reset tokens. Those
mechanisms exist only inside the iroh/quinn dependency.

## Finding 2 — the only first-party transport config is test-only and orthogonal

`TransportConfig` (Rust) matches exactly one file:
`pkgs/id/crates/id-worlds/src/world_replication_net.rs`, inside its
`#[cfg(test)]` module. The test helper `outage_client_endpoint` builds an
iroh `QuicTransportConfig` setting only `max_idle_timeout` (1 s, so a failed
handshake finishes promptly on loopback). Production endpoints in the same
file are built with `presets::Minimal` and `RelayMode::Disabled` and take
iroh's defaults for everything else. No production code path overrides CID
handling, path validation, amplification limits, or reset behaviour.

## Finding 3 — the three RFC 9000 checks resolve to upstream behaviour

- **§9.5 CID rotation before probing a migrated address:** performed by
  quinn's connection state machine as driven by iroh; no first-party code
  initiates address probing with a reused CID, because no first-party code
  initiates probing at all — iroh owns path management.
- **Anti-amplification before PATH_RESPONSE:** enforced inside quinn for
  unvalidated paths; nothing in this repo raises or disables amplification
  limits (no transport-config override exists in production, per Finding 2).
- **§10.3 retired-CID Stateless Reset tokens ignored:** token issuance and
  retirement are quinn-internal; this repo stores no reset tokens and keeps
  no CID registry of its own (contrast the Weak-registry audit, #24828).

## Verdict and standing rule

No first-party fix is owed: the audited behaviours are entirely
dependency-internal, and the repo's posture — production endpoints on iroh
presets, transport overrides confined to one test helper — is the correct
one. Standing rule recorded for future lanes: any future production
`QuicTransportConfig`/`TransportConfig` override in this repo reopens this
audit, and the PR introducing it must state its effect on RFC 9000 §9.5,
§9.6 (amplification), and §10.3 behaviour. Recorded by lane 0637-H;
closes #24811. Refs #21513, #18437, #20785.
