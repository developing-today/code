# Biscuit vs. UCAN 1.0 vs. Macaroons: Offline-Attenuatable Capability Tokens for `id` and `Fleet`

- **Status**: `r2` (promoted from `r1` starter draft on `2026-12-28`)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Eclipse Biscuit (`biscuit-auth 6.0.0`): Ed25519 Datalog Capabilities](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
  - [UCAN 1.0 Delegation & Invocation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)

## Executive Summary

Choosing an offline-attenuatable capability token format for **`id`**, **`Fleet`**, and multi-hop **MCP / AI agent tool delegation** comes down to three distinct cryptographic and policy architectures: **Eclipse Biscuit (`biscuit-auth 6.0.0`, Spec `v3.3`)**, **UCAN 1.0 (`ucan/dlg@1.0.0` + `ucan/inv@1.0.0`)**, and **Macaroons (symmetric HMAC-SHA256)**.

1. **Cryptographic & Trust-Domain Split**: **Macaroons** require every verifier to hold the root symmetric HMAC secret, limiting them to a single tightly coupled trust domain. Both **Biscuit** and **UCAN 1.0** use asymmetric public-key verification so edge workers, P2P peers, and third-party MCP tools verify attenuated chains offline using only public keys or DIDs.
2. **Expressiveness vs. Cryptographic Agility**: **Biscuit (`v3.3`)** pairs binary Protobuf blocks with a deterministic **Datalog** engine (`check if`, `check all`, `reject if`, default-deny allow/deny authorizer policies, and third-party signed blocks) and Ed25519/P-256 signatures. **UCAN 1.0** pairs strict canonical **DAG-CBOR** envelopes (`CIDv1`) with **`Varsig`** algorithm agility (supporting Ed25519, P-256, secp256k1, and post-quantum FIPS 204 **`ML-DSA`** via `pq-ucan`) and cleanly separates **grant (`ucan/dlg@1.0.0`)** from **execution (`ucan/inv@1.0.0`)**.
3. **Recommended Standard for `id` + `Fleet` + MCP**: Standardize on **Eclipse Biscuit (`biscuit-auth 6.0.0`)** as the primary capability token for **`Fleet` service-to-service APIs, Cloudflare Workers edge auth, and multi-hop MCP/agent delegation** (where Datalog budget/path/time checks, sealing, and Rust/Wasm ergonomics shine), while retaining **UCAN 1.0** strictly at **federated DID / IPLD / post-quantum (`Varsig` + `ML-DSA`) external boundaries**. Avoid Macaroons for cross-service or edge-verified tokens.

## Architecture, Cryptography & Policy Mechanics

### Three-Way Capability Token Comparison

| Dimension                   | Eclipse Biscuit (`6.0.0`, Spec `v3.3`)                                                                               | UCAN 1.0 (`ucan/dlg@1.0.0` / `inv@1.0.0`)                                                             | Macaroons                                                                |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------- |
| **Cryptographic Model**     | Asymmetric chain: Ed25519 (default) or ECDSA `secp256r1` (RFC 6979); ephemeral per-block attenuation keys            | Asymmetric chain: `Varsig` multiformat header (Ed25519, P-256, secp256k1, post-quantum `ML-DSA`)      | Symmetric chained `HMAC-SHA256` from shared root secret                  |
| **Who Can Verify**          | Any verifier holding the issuer's root public key                                                                    | Any verifier resolving issuer DID public key (`did:key`, `did:plc`, etc.)                             | Only holders of the root symmetric secret                                |
| **Wire Serialization**      | Binary Protocol Buffers (base64url for HTTP; cookie-sized for 1–3 blocks)                                            | Strict canonical DAG-CBOR 2-element array (`CIDv1` content-addressed)                                 | Binary / base64 caveat list                                              |
| **Policy Expressiveness**   | Relational Datalog (`check if`, `check all`, `reject if`, facts, rules, third-party blocks, default-deny authorizer) | `/`-separated command paths (`cmd`) + declarative `pol` matchers; separate invocation (`args`, `prf`) | Flat key-value first-party & third-party caveats (application-evaluated) |
| **Sealing / Terminal Hop**  | Explicit `seal()` signs last block with last private key to forbid further attenuation                               | Enforce via `exp`, narrow `cmd`/`pol`, or non-delegatable audience constraints                        | Not natively sealed (anyone holding bearer can append caveats)           |
| **Revocation Primitive**    | Per-block `revocation_id` derived from block signature checked against verifier deny list                            | Dedicated revocation spec broadcasting revoked delegation CIDs + invocation CID replay store          | Version/generation caveat bumped centrally to invalidate a token class   |
| **Standardization & Audit** | Eclipse Foundation Incubating (`Apache-2.0`); spec `v3.3`; project notes still seeking formal third-party audit      | `ucan-wg` open specs (`v1.0.0`, Jul 2026); cited by IETF `draft-rampalli-pedigree`                    | Google research paper (NDSS 2014); multiple ad-hoc library dialects      |

### Mechanics of Offline Attenuation & Revocation

- **Eclipse Biscuit Block Chain**: Block 0 (the authority block) is signed by the issuer's root Ed25519 key and embeds an ephemeral next-block public key. The bearer holds the matching ephemeral private key to append a narrowing block (adding Datalog `check if` / `reject if` restrictions) and generates a fresh ephemeral pair. Calling **`seal()`** at the final hop (e.g., before handing a token to an untrusted MCP tool) destroys the ability to append further blocks. At verification time, the authorizer computes a deterministic **`revocation_id`** per block from its signature, enabling O(1) lookup against a compact deny list.
- **UCAN 1.0 Delegation vs. Invocation**: Every delegation (`ucan/dlg@1.0.0`) binds `iss`, `aud`, `sub`, `cmd`, `pol`, `nonce`, and `exp`. Exercising authority requires a signed invocation (`ucan/inv@1.0.0`) referencing the ordered proof chain `prf` (root CID first). Verifiers validate canonical DAG-CBOR round-trip encoding, `Varsig` signatures, principal alignment (`parent.aud == child.iss`), command containment, policy narrowing, and replay prevention via a store of unexpired invocation CIDs.
- **Macaroons**: Every caveat chains `sig_i = HMAC(sig_{i-1}, caveat_i)`. Verification is fast (microseconds of SHA-256), but any microservice that can verify a Macaroon can also mint arbitrary root Macaroons unless paired with asymmetric third-party discharge tokens.

## Trade-Offs, Failure Modes & Cloudflare Workers Wasm Considerations

### Failure Modes

1. **Revocation Propagation Lag (All Three Formats)**: Offline capability tokens trade instant centralized revocation for zero-RTT edge verification. Mitigate with **short-lived delegated tokens** (e.g., 5–15 min for MCP tool calls, <= 24h for interactive sessions) plus an edge-replicated deny list:
   - **Cloudflare Workers Revocation Design**: Publish revoked Biscuit `revocation_id`s (or UCAN CIDs) into **Cloudflare KV** (with edge caching) or a regional **Durable Object Bloom filter / SQLite table** updated via push on security events, keeping p99 revocation checks sub-millisecond at the edge.
2. **Datalog Evaluation DoS in Biscuit**: Adversarial or deeply chained Biscuit tokens can burn verifier CPU if Datalog limits are unconfigured. Always enforce strict authorizer execution limits (e.g., iteration cap of `1,000` and fact/time limits, matching the 2026 Agent Identity Protocol Advanced profile) and cap max delegation depth.
3. **Plaintext Visibility of Claims**: Biscuit has **no encrypted token mode**—facts and attenuation blocks are visible to the bearer and verifier. Never place secrets or sensitive PII inside Biscuit facts or UCAN `pol` arguments; redact full tokens from logs and emit only `revocation_id` / CID and allow/deny decisions.
4. **DAG-CBOR 64-Bit Integer Cap & Post-Quantum Bloat in UCAN**: DAG-CBOR integers cap at `2^64 - 1`, and FIPS 204 `ML-DSA` signatures add `2.4–4.6 KB` _per hop_, making 5-hop post-quantum UCAN chains exceed typical HTTP header/cookie limits (`8–16 KB`) unless carried in request bodies or `ucan-wg/container` bundles.

### Rust `wasm32` Bundle Size & Verification Latency (Evidence Status)

- **Verified Baseline Signals**: `biscuit-auth 6.0.0` (Jul 2026) ships as a `157 KB` crates.io source tarball with first-class `wasm32` support (`biscuit-wasm`), binary Protobuf decoding, and Ed25519 verification; UCAN 1.0 has Rust (`rs-ucan`, `pq-ucan`) and TypeScript (`ts-ucan`, `js-dag-ucan`) implementations.
- **Analytical Scaling Across 1-Hop, 3-Hop, and 5-Hop Chains**: Both Biscuit (Ed25519) and UCAN 1.0 (Ed25519) scale **linearly** in signature verifications (`N + 1` Ed25519 checks for an `N`-hop chain) plus policy evaluation (Datalog fixpoint in Biscuit vs. `pol` tree matching + canonical DAG-CBOR re-encoding in UCAN). However, **no controlled Cloudflare Workers `wasm32` microbenchmark** comparing exact brotli bundle KB and 1/3/5-hop verification microseconds for `biscuit-auth 6.0.0` vs. `rs-ucan` has been published in primary sources; this remains an open in-repo benchmark before locking edge CPU budgets.

## Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers / Browser (`id` Web & Edge)**: `biscuit-auth` compiles cleanly to `wasm32-unknown-unknown` and works identically across Rust backends, Cloudflare Workers, and browser playgrounds.
- **Android (`Launchpad`)**: `biscuit-auth` compiles natively to `aarch64-linux-android` via Rust/UniFFI (or `cargo-c`) with zero JVM serialization bloat, allowing Android clients to attenuate session tokens offline before delegating narrowly scoped capabilities to plugins or companion devices.

## Epistemic Boundaries

- **Verified Facts**:
  - Eclipse Biscuit (`Apache-2.0`, Incubating) is at Spec `v3.3` / `biscuit-auth 6.0.0`, uses Protobuf + Ed25519 (or `secp256r1`) + Datalog (`check if`, `check all`, `reject if`), supports `seal()`, third-party blocks, and signature-derived `revocation_id` facts, has no encrypted mode, and explicitly notes it is still seeking a formal third-party audit.
  - UCAN 1.0 (`ucan/dlg@1.0.0`, `ucan/inv@1.0.0`) uses strict canonical DAG-CBOR (`CIDv1`) + `Varsig` headers (supporting Ed25519, P-256, secp256k1, and FIPS 204 `ML-DSA` via `pq-ucan`), separates delegation from invocation, requires an unexpired invocation CID replay store, and caps DAG-CBOR integers at `2^64 - 1`.
  - Macaroons use symmetric chained HMACs verifiable only by holders of the root secret.
- **Vendor & Author Claims**:
  - Rollout guidance (audit-mode shadow verification for 2–4 weeks, sealing at terminal hops, wrapping attenuation in a single internal helper enforcing TTL and max depth) comes from practitioner capability-token architecture guides (Nov 2026).
- **Speculation & Open Questions**:
  - Exact Cloudflare Workers Wasm bundle size (brotli KB) and 1-hop / 3-hop / 5-hop verification latency (ms) for `biscuit-auth 6.0.0` vs. `rs-ucan` require a direct in-repo `wrangler` benchmark.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Primary Capability Token & Agent Delegation)**: Adopt **Eclipse Biscuit (`biscuit-auth 6.0.0`)** as the unified internal capability token for `id` APIs, Cloudflare Workers edge verification, and multi-hop MCP/AI-agent tool calls—wrapping attenuation in one Rust helper that enforces short TTLs, max hop depth, `seal()` on terminal hops, and a `1,000`-iteration Datalog cap. Reserve **UCAN 1.0** for external DID/IPLD federation bridges or future post-quantum `ML-DSA` boundaries.
- **`Fleet` (Service-to-Service Auth)**: Pair SPIFFE/SPIRE mTLS workload identity (identifying _who_ the service is) with Biscuit tokens (attenuating _what_ delegated action a request may perform) and replicate a compact `revocation_id` deny list via Cloudflare KV / Durable Objects + `Fleet` Redis/NATS.
- **`Launchpad` (Offline Mobile Attenuation)**: Embed `biscuit-auth` in the Rust core so Android devices can mint offline, path-restricted, short-TTL sub-tokens for local tools without calling home.
- **`Roc` & `Super` (Cartridge & Control-Plane Governance)**: Scope `Super` admin/automation actions and future `Roc` hosted-service API calls with auditable Biscuit `revocation_id` logs (rolling out verifiers in shadow/audit mode first before enforcing).

## Primary Citations

- [Eclipse Biscuit Docs — Official Specifications (`v3.3`, Datalog, Ed25519 / `secp256r1`)](https://doc.biscuitsec.org/reference/specifications)
- [OpenHaven — Eclipse Biscuit Protocol Profile (Oct 29, 2026)](https://openhaven.net/protocols/eclipse-biscuit/)
- [NHIMG — Capability Tokens: Macaroons, Biscuit and UCAN Explained (Nov 11, 2026)](https://nhimg.org/capability-tokens-macaroons-biscuits-and-ucan-guide)
- [FAUN — Biscuit vs. PASETO Token Format Analysis (2026)](https://faun.dev/toolbox/biscuit-vs-paseto/)
- [Ekayana Docs — UCAN 1.0 Authorization (`ucan/dlg@1.0.0`, DAG-CBOR, `Varsig`)](https://ekayana.ai/docs/ucan-authorization)
- [IETF Draft — Agent Identity Protocol (`draft-prakash-aip-02`, Oct 10, 2026, pinning Biscuit `v3.3`)](https://www.ietf.org/archive/id/draft-prakash-aip-02.html)
