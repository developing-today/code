# Sijill Proof Wire Format (`draft-almalkawi-qat-sijill-00`, Dec 2026) & OpenClaw `Iroh 1.6.0` Relay v3 Rollout Notes

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b236-v1`)
**Repository base:** `7a949fce3b67e9304e924d7de65fda598c5af60b`
**Scope:** Strictly additive entry analyzing the individual IETF Internet-Draft [`draft-almalkawi-qat-sijill-00`](https://datatracker.ietf.org/doc/draft-almalkawi-qat-sijill/) (`qat-sijill/1`, Dec 20, 2026) — a dual-hash (`BLAKE3` + `SHA-256`) Ed25519-signed canonical-JSON DAG proof log with a Wasm verifier — alongside the real-world `Iroh 1.6.0` / relay protocol v3 upgrade ordering lessons from `OpenClaw 2026.12.15` (Dec 18, 2026).

## Why This Additive Entry Exists

Existing catalog entries already cover [`draft-bruynooghe-n0-quic-nat-traversal-01`](ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md), [NATS Server `2.15.4` post-quantum ML-DSA / X-Wing](blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md), [`draft-denis-xet-06` keyed BLAKE3 CAS](xet-cas-protocol-draft-denis-xet-06-dec-2026-gearhash-cdc-keyed-blake3-xorbs-shards-and-vs-iroh-blobs-bao-tree-2026.md), and [Iroh 1.5–1.7 post-quantum & relay v3 hardening](iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md). Neither **`draft-almalkawi-qat-sijill-00`** nor the operational **`OpenClaw 2026.12.15` relay v3 cutover failure mode** were recorded.

## `draft-almalkawi-qat-sijill-00` (`qat-sijill/1`)

Sources: [IETF Datatracker — `draft-almalkawi-qat-sijill-00`](https://datatracker.ietf.org/doc/draft-almalkawi-qat-sijill/), [Document History](https://datatracker.ietf.org/doc/draft-almalkawi-qat-sijill/history/) (submitted Dec 20, 2026; expires Jun 20, 2027).

### Standards Status & Implementation

- **Status:** Individual Internet-Draft (`draft-00`, **not** a product of the IETF SCITT Working Group and **not** adopted by the IETF).
- **Author:** Yousof Almalkawi (`STEADYWORK`).
- **Reference repo:** `https://github.com/Yousofalali/qat` (`QAT v1.2.0` — `qat-ledger`, `qat-verify-wasm`; the draft notes the wire format is unchanged in `v2.2.0` as of Dec 20, 2026).
- **Test vectors:** `crates/qat-verify-wasm/tests/fixtures/` and `crates/qat-verify-wasm/tests/tamper.rs`.
- **IANA status:** Requests **no** IANA registrations (no media type, URI scheme, algorithm identifier, or COSE header; `qat-sijill/1`, `qat-verify-report/1`, and `qat-ledger-key/1` are local identifiers only).

### Wire Format & Verification Rules

A proof bundle (`.qat-proof` JSON / `SijillBundle`) carries a linear replay log `snapshot.records` plus materialized `snapshot.nodes` and `snapshot.edges` mirror maps:

1. **Canonical JSON preimage (`canonical_json`):** UTF-8, no BOM, no trailing newline, compact separators (`,` and `:`), and object keys sorted ascending by Unicode code point at every nesting level (matching Rust `String::cmp` / UTF-8 byte order).
2. **Dual hashing:** For each record $i = 1..N$, the verifier rebuilds the canonical preimage $P$ and computes both:
   - **BLAKE3:** $B(P)$ — declared `blake3` (and `id`) MUST equal lowercase hex $B(P)$ (64 hex chars).
   - **SHA-256:** $S(P)$ — declared `sha256` MUST equal lowercase hex $S(P)$.
3. **Sequential hash chain:** `sequence` MUST equal $i$; `id` MUST NOT repeat an earlier record; `prev_hash` chains linearly from the expected previous record `id`; `created_at_us` MUST be monotonically non-decreasing.
4. **DAG invariants:**
   - For a `node` record: each `parent` in array order MUST be non-duplicate, 64-lower-hex, and an **already-seen** node ID (preventing cycles and self-parenting).
   - For an `edge` record: both `from` and `to` MUST be 64-lower-hex IDs of **earlier** node records.
5. **Signature verification:** The record signature MUST verify over the **raw 32-byte `B(P)`** digest under `record.public_key` (single Ed25519 ledger key).
6. **Mirror equivalence:** `snapshot.nodes` MUST equal `{node.id -> node}` over all node records, and `snapshot.edges` MUST equal `{edge.id -> edge}` over all edge records.

### Threat-Model Limitations & Trade-Offs (Explicit in Draft)

- **Resource bounds omitted:** The spec sets **no** maximum input size, record count, or JSON nesting depth; verifiers (especially `qat-verify-wasm` in browsers or sandboxes) **SHOULD** enforce parse/verification limits on untrusted inputs.
- **No built-in freshness / anti-rollback:** A validly signed older proof or truncated snapshot with a valid head can be replayed out of context unless bound to an external anchor (compare [Trillian Tessera / C2SP tlog tiles](trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md) and [Sigsum v2 / C2SP tlog witness](sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)).
- **Unattested clocks:** `issued_at_us`, `as_of_us`, and `created_at_us` are `i64` Unix microseconds from the exporter's clock; monotonicity checks are purely internal (future timestamps, back-dating, and skew are not detected).
- **Single-key risk & no revocation:** One Ed25519 seed signs every record and the bundle. Key compromise permits full history rewrite and re-sealing; the format defines no key rotation, revocation, certificate chain, or transparency log.
- **Finite wargame caveat:** The draft explicitly warns that a signed summary claiming "zero escapes" proves only the signed vector set, not universal soundness.

### Relevance to `id`, `fleet`, and Wasm Verifiers

- **Dual-hash pragmatism (`BLAKE3` + `SHA-256`):** Mirrors the interoperability bridge between fast Rust/Iroh native pipelines (`BLAKE3`, see [BLAKE3 1.8.0–1.8.9 & `bao-tree`](blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)) and legacy/ecosystem `SHA-256` verifiers (compare [Nostr Blossom SHA-256 vs. Iroh BLAKE3](nostr-blossom-bud01-to-bud13-2025-2026-sha256-http-blob-storage-kind24242-auth-r2-cdn-and-blossom-rs-vs-iroh-blobs-blake3-and-pubky-for-id-and-launchpad-2026.md)).
- **Contrast with C2SP / Sigstore:** Unlike [Sigstore Rekor v2 / Tessera](sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md), `qat-sijill/1` uses compact canonical JSON over `B(P)` rather than COSE/RFC 3161 timestamps and omits witness cosignatures. If `id` or `launchpad` ever verifies offline `.qat-proof`-style bundles in Wasm, pair them with an external signed root/witness tile (e.g., C2SP tlog) and strict parser depth/byte caps.

## Operational Lesson: `OpenClaw 2026.12.15` & `Iroh 1.6.0` Relay v3 Cutover

Sources: [OpenClaw `2026.12.15` changelog](https://raw.githubusercontent.com/openclaw/openclaw/main/CHANGELOG/2026.12.15.md), [OpenClaw `2026.12.15` upgrade notes](https://ramadigital.id/en/blog/openclaw-2026-12-15-update-keamanan-audit-relay-iroh) (Dec 18, 2026), [n0-computer/iroh releases](https://github.com/n0-computer/iroh/releases).

- **Hard relay v3 floor:** Native `OpenClaw ID` clients in `2026.12.15` (Dec 18, 2026; 2,925 PRs) mandate **relay protocol v3**, including for **peer-supplied** relays.
- **Required rollout order:** Upgrade self-hosted relays to **`Iroh 1.6.0+`** (note `iroh-base 1.6.0` published Dec 2, 2026 on [crates.io](https://crates.io/crates/iroh-base)) and explicitly configure public `relay_urls` **before** updating clients. Otherwise clients fail to connect to stale relays.
- **Takeaway for `id` / `fleet`:** Treat `iroh-relay` protocol bumps as **server-first, expand-and-contract** deployments; keep health diagnostics (`status` / Gateway logs) surfacing explicit relay-version mismatch guidance.

## Related Catalog Entries

- [IETF `draft-bruynooghe-n0-quic-nat-traversal-01` & QAD draft-01](ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
- [Iroh 1.5–1.7 post-quantum `X25519MLKEM768`, relay v3 & noq hardening](iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [BLAKE3 1.8.0–1.8.9 & `bao-tree` hazmat API / Wasm SIMD](blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [XET CAS protocol (`draft-denis-xet-06`) keyed BLAKE3 & Xorbs](xet-cas-protocol-draft-denis-xet-06-dec-2026-gearhash-cdc-keyed-blake3-xorbs-shards-and-vs-iroh-blobs-bao-tree-2026.md)
- [BLAKE3 1.8.9, NATS Server 2.15.4 ML-DSA/X-Wing & Automerge 3.6 refresh](blake3-189-nats-server-2154-ml-dsa-xwing-and-automerge-36-samod-refresh-2026.md)
- [Trillian Tessera & C2SP tlog tiles](trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
- [Sigsum v2 & C2SP tlog-witness v1.1](sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
- [Sigstore Rekor v2, Cosign v3 & OLPC canonical JSON](sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
- [Nostr Blossom BUD-01..BUD-13 SHA-256 vs Iroh BLAKE3](nostr-blossom-bud01-to-bud13-2025-2026-sha256-http-blob-storage-kind24242-auth-r2-cdn-and-blossom-rs-vs-iroh-blobs-blake3-and-pubky-for-id-and-launchpad-2026.md)

## Follow-Up Queue

1. **`draft-seemann-quic-nat-traversal-04` (Nov 2, 2026):** Diff against `draft-bruynooghe-n0-quic-nat-traversal-01` for `ADD_ADDRESS` / `REACH_OUT` convergence.
2. **`qat-sijill/1` `v2.2.0` tamper suite:** Review `crates/qat-verify-wasm/tests/tamper.rs` if `draft-almalkawi-qat-sijill` progresses to `-01` with resource bounds or key-rotation rules.
