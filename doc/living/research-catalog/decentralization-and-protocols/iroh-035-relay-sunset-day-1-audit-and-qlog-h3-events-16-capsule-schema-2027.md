# Iroh `0.35.x` Public Relay Sunset (Day 1 Audit, Jan 1, 2027) & `draft-ietf-quic-qlog-h3-events-16` Capsule Schema Reference

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Series:** `research-library-lane2-b241-v1` (`Refs #20785`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [Iroh 1.0 — Dial Keys, not IPs (relay support schedule)](https://www.iroh.computer/blog/v1) (June 15, 2026)
  - [Iroh 1.6.0 — Hardening (Relay Protocol v3)](https://www.iroh.computer/blog/iroh-1-6-0) (Dec 2, 2026)
  - [n0-computer/iroh Releases (`v1.7.0`, Dec 10, 2026)](https://github.com/n0-computer/iroh/releases)
  - [`draft-ietf-quic-qlog-h3-events-16` — HTTP/3 qlog event definitions](https://datatracker.ietf.org/doc/html/draft-ietf-quic-qlog-h3-events-16) (Dec 15, 2026; expires June 18, 2027)
  - [`draft-ietf-quic-qlog-main-schema-16` — qlog: Structured Logging for Network Protocols](https://datatracker.ietf.org/doc/draft-ietf-quic-qlog-main-schema/) (Dec 14, 2026; expires June 18, 2027)

## Scope & Day-1 Milestone Context

Two concrete protocol milestones converge as of **January 1, 2027**:

1. **Iroh `0.35.x` public relay sunset passed Dec 31, 2026:** Per n0's published major-version support policy in _Iroh 1.0 — Dial Keys, not IPs_, public relay support for **`v0.35.x`** ended on **December 31, 2026** (following the Sept 30, 2026 cutoff for `v0.9x` and `v1.0.0-rcX`). Wire-breaking relay upgrades receive new URLs, and self-hosted open-source relay binaries remain available — meaning any lingering `0.35.x` client in `id`, `Fleet`, or `Super` can no longer rely on n0's public relays starting today.
2. **Concrete HTTP/3 & Capsule qlog event schema (`draft-ietf-quic-qlog-h3-events-16`, Dec 15, 2026):** Standardizes the exact `http3:*` and `http:*` Capsule Protocol event names, importance tiers, and `urn:ietf:params:qlog:events:http3` URI needed for interoperable diagnostics across `iroh`/`noq`, `quiche`, and Cloudflare edge traces.

## Iroh `0.35.x` Sunset: Operational Checklist

| Check                     | Action                                                            | Why It Matters                                                                                                                                                         |
| ------------------------- | ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Crate version audit       | Grep all `Cargo.lock` files for `iroh = "0.35.*"` or `0.9*`       | Public relays stopped supporting `0.35.x` on **Dec 31, 2026** (`0.9x`/`1.0.0-rcX` ended Sept 30, 2026).                                                                |
| Minimum upgrade floor     | Target **`iroh v1.7.0`** (`21eba9a`, Dec 10, 2026)                | Includes **Relay Protocol v3** (fixing replay across relays), `noq 1.6.0`/`1.7.0` DoS fixes (`GHSA-58v7-prvq-5462`), and default `X25519MLKEM768` (`tls-ring-ml-kem`). |
| Self-hosted relay check   | Verify `iroh-relay` and `iroh-dns-server` binaries match `v1.7.0` | Prevents mixed-version fallback stalls and enforces `/64` IPv6 pkarr rate limiting + bounded request bodies.                                                           |
| Mobile/Wasm feature audit | Confirm `tls-aws-lc-rs` does not leak into Android/Wasm builds    | `v1.7.0` prefers `aws-lc-rs` over `ring` when both features are unified (`#4760`).                                                                                     |

## `draft-ietf-quic-qlog-h3-events-16` Reference

Published **Dec 15, 2026** (Standards Track I-D, expires **June 18, 2027**; authors: Robin Marx et al.). Registers the `http3` namespace under URI **`urn:ietf:params:qlog:events:http3`** and defines a separate **`http` namespace** for the Capsule Protocol (`http:capsule_created`, `http:capsule_parsed`).

### Event Matrix & Importance Tiers

| Event Name                  | Importance        | Spec Section | Operational Role                                                                 |
| --------------------------- | ----------------- | ------------ | -------------------------------------------------------------------------------- |
| `http3:parameters_set`      | Base              | Section 3.1  | Local/remote HTTP/3 SETTINGS negotiation                                         |
| `http3:parameters_restored` | Base              | Section 3.2  | Resumed HTTP/3 connection parameters                                             |
| `http3:stream_type_set`     | Base              | Section 3.3  | Control, QPACK, push, or request stream typing                                   |
| `http3:priority_updated`    | Base              | Section 3.4  | RFC 9218 stream priority changes                                                 |
| `http3:frame_created`       | **Core**          | Section 3.5  | Outbound HTTP/3 frames (`DATA`, `HEADERS`, `SETTINGS`, `GOAWAY`, `ORIGIN`, etc.) |
| `http3:frame_parsed`        | **Core**          | Section 3.6  | Inbound HTTP/3 frame decoding                                                    |
| `http3:datagram_created`    | Base              | Section 3.7  | HTTP/3 Datagram transmission (WebTransport / MASQUE)                             |
| `http3:datagram_parsed`     | Base              | Section 3.8  | HTTP/3 Datagram reception                                                        |
| `http3:push_resolved`       | Extra             | Section 3.9  | Server push resolution outcomes                                                  |
| `http:capsule_created`      | Capsule namespace | Section 6.1  | Outbound Capsule Protocol framing (`HTTPCapsuleDatagram` / `Unknown`)            |
| `http:capsule_parsed`       | Capsule namespace | Section 6.2  | Inbound Capsule Protocol decoding                                                |

_Companion main schema note (`draft-ietf-quic-qlog-main-schema-16`, Dec 14, 2026):_ Uses CDDL for definitions, JSON (`RFC 8259`) examples, `VantagePoint` (`client`/`server`), `common_fields` for deduplicating repeated metadata, and `group_id` to separate interleaved logical connections in multi-connection logs.

## Cross-Platform, Wasm & Android Implications

- **Low-overhead selective capture:** On Android/mobile (`id`) and browser-adjacent edge proxies, log only **`Core`** events (`http3:frame_created`, `http3:frame_parsed`) in production triage profiles, adding **`Base`** (`datagram_*`, `priority_updated`) and **`http:capsule_*`** only when diagnosing WebTransport/MASQUE relay drops.
- **Unambiguous relay diagnostics:** Combining `group_id` + `VantagePoint` makes it possible to correlate `iroh` client traces with self-hosted relay traces without leaking payload bytes.

## Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Cloudflare`)

- **Immediate `Cargo.lock` hygiene:** Verify no workspace crate, sample app, or Nix pin in `developing-today/code` remains on `iroh 0.35.x` post-Dec 31, 2026.
- **Standardized telemetry contract:** Treat `urn:ietf:params:qlog:events:http3` and the `Core`/`Base`/`Extra` tiers from `draft-ietf-quic-qlog-h3-events-16` as the target schema when wiring `noq`/`quiche` diagnostic exports in `Fleet` and `id`.

## Cross-Links (Sibling Articles in `decentralization-and-protocols/`)

- [Iroh 1.5 to 1.7: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh Modular Stack: Gossip 0.10.3, Blobs 0.10.5 vs. 0.35 Docs/Redb & `blake3` 1.8.9](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
- [IETF `qlog` Draft 16 (Dec 2026): Main Schema, JSON-SEQ, CDDL & Telemetry](./ietf-qlog-draft-16-dec-2026-main-schema-quic-h3-events-json-seq-cddl-uri-versioning-and-iroh-noq-quiche-telemetry-for-id-and-fleet-2026.md)
- [`noq` QUIC Multipath `qlog` Diagnostics for `id` & `Fleet` (Starter)](./noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter.md)

## Follow-Up Queue Items

- Track `draft-ietf-quic-qlog-h3-events` and `draft-ietf-quic-qlog-main-schema` IESG progression ahead of their **June 18, 2027** expiry date.
- Check `developing-today/code` workspaces for any remaining `iroh 0.35.x` or `iroh-docs`/`iroh-redb` legacy pins requiring migration past the Dec 31, 2026 public relay cutoff.
