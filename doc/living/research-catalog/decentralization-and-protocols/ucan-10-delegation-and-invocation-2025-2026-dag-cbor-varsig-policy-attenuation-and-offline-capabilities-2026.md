# UCAN 1.0 (`delegation` & `invocation`, 2025–2026): Canonical DAG-CBOR, `Varsig`, Policy Attenuation, and Offline Object Capabilities

- **Status**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
  - [meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
  - [willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md)

## 1. Architecture & Core 1.0 Specifications

**UCAN (User-Controlled Authorization Network)** is an offline-verifiable, DID-based object-capability (OCAP) authorization scheme inspired by SPKI/SDSI ([UCAN Specification](https://github.com/ucan-wg/spec)). Unlike traditional ACLs or centralized OAuth/OIDC token introspection, authority travels inside self-contained signed capability tokens that any holder can attenuate (narrow) and re-delegate without contacting a central authorization server.

In its **1.0 architecture** (actively updated across `ucan-wg` repositories through July–October 2026, with the `UCAN Invocation Specification v1.0.0` dated July 2026 and cited by IETF `draft-rampalli-pedigree` in December 2026), UCAN moved away from legacy `0.x` JWTs and split into modular core specifications ([UCAN Working Group](https://github.com/ucan-wg); [IETF draft-rampalli-pedigree](https://datatracker.ietf.org/doc/draft-rampalli-pedigree/)):

1. **UCAN Delegation (`ucan/dlg@1.0.0`)**: Grants authority from an issuer (`iss`) to an audience (`aud`) over a subject (`sub`) for a `/`-separated command path (`cmd`), constrained by a declarative policy (`pol`), `nonce`, `exp`, and optional `nbf`/`meta` ([Ekayana UCAN 1.0 Docs](https://ekayana.ai/docs/ucan-authorization); [UCAN-Ai-Agents Protocol](https://github.com/NibrasD/UCAN-Ai-Agents/blob/main/docs/PROTOCOL.md)). Setting `sub: null` creates a **powerline delegation** that forwards whatever authority the audience later proves it holds.
2. **UCAN Invocation (`ucan/inv@1.0.0`)**: Separates _exercising_ a capability from _granting_ it. An invocation carries `iss`, `sub`, `cmd`, `args`, `prf` (an ordered list of delegation proof CIDs with the root first), `nonce`, `exp`, and optional `aud` (the executor).
3. **UCAN Revocation & Promises / Container**: Dedicated specs for broadcasting token revocations by CID, pipelining dependent invocations (`promises`), and bundling multi-token chains transport-agnostically (`ucan-wg/container`).

## 2. Wire Format, `Varsig`, and Policy Attenuation

- **Strict Canonical DAG-CBOR Envelope**: Every UCAN 1.0 token is encoded as a 2-element **DAG-CBOR** array:
  `[ signature: bytes, { "h": varsig_header: bytes, "<type-tag>": payload } ]`
  Decoders strictly require canonical DAG-CBOR (re-encoding and rejecting non-canonical bytes) so that every token has a deterministic **CIDv1** (`dag-cbor` codec `0x71`, `sha2-256` multihash) ([UCAN-Ai-Agents Protocol](https://github.com/NibrasD/UCAN-Ai-Agents/blob/main/docs/PROTOCOL.md); [Ekayana UCAN 1.0 Docs](https://ekayana.ai/docs/ucan-authorization)).
- **Cryptographic Agility via `Varsig`**: The `"h"` header carries a multiformat **Varsig** descriptor identifying the signature algorithm and payload encoding. Because `Varsig` is extensible, post-quantum schemes like **FIPS 204 `ML-DSA`** (2420 / 3309 / 4627-byte signatures) slot cleanly into the same envelope without redefining the UCAN schema, as implemented in `pq-ucan` ([Ekayana UCAN 1.0 Docs](https://ekayana.ai/docs/ucan-authorization)).
- **Monotonic Attenuation Chains**: When an executor validates an invocation's `prf` chain from root to leaf, every hop must satisfy principal alignment (`parent.aud == child.iss`), command containment (child `cmd` is equal to or a sub-path of parent `cmd`), time-bound containment, and `pol` policy narrowing.

## 3. Design Trade-Offs & Failure Modes

- **Strengths**:
  - **Zero-RTT Offline Verification**: Edge workers (e.g. Cloudflare Workers) or offline P2P peers verify entire delegation chains using only the root DID public key and CIDs—no round-trip to a central SpiceDB/OpenFGA database.
  - **Clean Separation of Grant vs. Execution**: Separating `ucan/dlg@1.0.0` from `ucan/inv@1.0.0` enables verifiable audit trails and agentic AI delegation (delegating narrowly scoped budgets/actions to an agent DID).
- **Failure Modes & Operational Gotchas**:
  1. **Revocation Propagation Lag**: Like SPKI certificates and Meadowcap capabilities, revoking a delegated UCAN before `exp` requires distributing revocation CIDs to all verifiers; short-lived session delegations (e.g. 24-hour grants) remain the primary mitigation ([UCAN Specification](https://github.com/ucan-wg/spec); [Ekayana UCAN 1.0 Docs](https://ekayana.ai/docs/ucan-authorization)).
  2. **DAG-CBOR 64-Bit Integer Ceiling**: DAG-CBOR integers cap at `2^64 - 1`, which forces high-precision numeric policy limits (e.g. 18-decimal token amounts) to use string/byte workarounds ([UCAN-Ai-Agents Protocol](https://github.com/NibrasD/UCAN-Ai-Agents/blob/main/docs/PROTOCOL.md)).
  3. **Wallet / Human Signing UX Gap**: Signing raw DAG-CBOR bytes is opaque in hardware/browser wallets that expect structured typed data (e.g. EIP-712), requiring bijective render/parse profiles if end-user wallets sign delegations directly ([UCAN-Ai-Agents Protocol](https://github.com/NibrasD/UCAN-Ai-Agents/blob/main/docs/PROTOCOL.md)).
  4. **Ecosystem Transition Lag**: Some satellite specs (such as `ucan-http-bearer-token`) still note updates pending to align fully with the `v1.0` core specs ([UCAN Working Group](https://github.com/ucan-wg)).

## 4. Implementations, Cross-Platform & Wasm Implications

- **Language Support**: `ucan-wg` maintains `rs-ucan` (Rust, Apache-2.0), `ts-ucan` (TypeScript), and `go-ucan` (Go), alongside IPLD's `js-dag-ucan` and Ekayana's post-quantum Rust crate `pq-ucan` ([UCAN Working Group](https://github.com/ucan-wg); [ipld/js-dag-ucan](https://github.com/ipld/js-dag-ucan/blob/main/README.md); [Ekayana UCAN 1.0 Docs](https://ekayana.ai/docs/ucan-authorization)).
- **Wasm & Edge Fit**: Canonical DAG-CBOR + Ed25519/Varsig verification compiles to compact `wasm32-unknown-unknown` modules with zero OS dependencies, making UCAN 1.0 well suited for browser clients (`id` web), Android/iOS Rust FFI, and Cloudflare Workers edge guards.

## 5. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: UCAN 1.0's split into `delegation`, `invocation`, `revocation`, and `promises` specs; DAG-CBOR 2-element envelope with `varsig` header; `ucan/dlg@1.0.0` and `ucan/inv@1.0.0` fields (`iss`, `aud`, `sub`, `cmd`, `pol`, `prf`, `sub: null` powerline); July 2026 `1.0.0` invocation milestone; and `rs-ucan` / `ts-ucan` / `go-ucan` repositories.
- **Vendor / Community Claims**: Projects such as Ekayana and UCAN-Ai-Agents report clean ergonomics for offline research-data sharing and scoped AI-agent delegation; large-scale production revocation-list throughput benchmarks are not yet standardized across implementations.
- **Speculation / Open Questions**: Whether `ucan-http-bearer-token` and `rs-ucan` will converge on identical `v1.0.0` container/revocation wire encodings across all language SDKs in 2027.

## 6. Relevance to `id`, `Fleet`, `Super`, and Cloudflare Workers

- **Offline P2P + Edge Convergence**: `id` needs offline capability delegation between devices and collaborators (where `Meadowcap` shines for Willow 3D areas), while `Fleet` / `Super` and Cloudflare Workers (`d1-gateway`, Nix binary cache) need stateless HTTP/RPC authorization. **UCAN 1.0** bridges both: a single `did:key` root can delegate `/id/blob/read` to a peer over Iroh and `/cache/nar/put` to a CI worker on Cloudflare with identical DAG-CBOR verification.
- **Next Step**: Compare UCAN 1.0 directly against `Meadowcap` and `NATS NKey/JWT` for `id` + `Fleet` in [ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md).
