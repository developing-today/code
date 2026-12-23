# Eclipse Biscuit (`biscuit-auth 6.0.0`, Spec v3.3, 2025–2026): Ed25519 Offline-Attenuatable Datalog Capability Tokens in Rust & WebAssembly

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Biscuit vs. UCAN 1.0 vs. Macaroons Capability Tokens (Starter)](./biscuit-vs-ucan-vs-macaroons-capability-tokens-starter.md)
  - [UCAN 1.0 Delegation & Invocation (DAG-CBOR, Varsig, Offline Capabilities)](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)

## 1. Executive Summary & Scope

Eclipse Biscuit (Apache 2.0, Eclipse Foundation Incubating) is a cryptographic authorization token format blending **Ed25519 public-key verification** (no shared symmetric secrets across verifiers), **Macaroon-style offline attenuation** via append-only signed Protobuf blocks, and a **Datalog policy language** for expressive, bounded-execution authorization checks. By mid-2026, the Rust reference crate reached **`biscuit-auth 6.0.0`** (July 2026, Specification `v3.3`), compiling to WebAssembly for browsers/Cloudflare Workers and C via `cargo-c`, and gaining traction in multi-hop AI agent delegation (notably as the chained-mode primitive in the 2026 Agent Identity Protocol for MCP/A2A) and decentralized service-to-service auth.

## 2. Architecture & Design Mechanics

- **Append-Only Block Chain & Ed25519 Attenuation**: Every Biscuit starts with an **Authority Block (Block 0)** signed by the issuer's root Ed25519 private key and carries an ephemeral next-block public key. Any holder can **attenuate** (strictly narrow, never widen) the token completely offline by appending a new Protobuf block signed with the previous ephemeral private key and embedding a fresh ephemeral public key—making it cryptographically impossible to strip caveats without invalidating the signature chain.
- **Datalog Authorizer Engine**: Each block carries Datalog **facts** (e.g., `user("alice")`, `right("doc:42", "read")`), **rules**, and **checks** (e.g., `check if time($t), $t < 2026-12-31T00:00:00Z`). When a verifier receives a token, it verifies the Ed25519 chain using only the issuer's public key, loads the verifier's own local facts/policies (current time, resource ID, operation), and runs the Datalog evaluator within strict iteration/fact limits (preventing Turing-complete DoS).
- **Third-Party Blocks**: Later Biscuit `v3.x` specs allow trusted third parties (e.g., an external identity or compliance oracle) to sign additional blocks scoped to their own public key, enabling federated attestations without giving them root issuer authority.
- **Wire Format & Tooling**: Binary Protobuf serialization (base64url-encoded for HTTP headers) with a published cross-language test vector suite spanning nine languages (Rust, JS/Wasm, Go, Java, Python, Haskell, C, C#).

## 3. History & 2025–2026 Evolution

- **2019–2024**: Designed by Geoffroy Couprie (initially at Clever Cloud), migrated to the Eclipse Foundation (`eclipse-biscuit`), and standardized through `v2.x` -> `v3.0` (Apr 2023) -> `v3.3`.
- **2025–2026 (`biscuit-auth 6.0.0`, Jul 1, 2026)**:
  - Rust crate `biscuit-auth` reached `6.0.0` (`157 KB` crate tarball on crates.io/MacPorts mirrors, Jul 2026), maintaining first-class Rust, WebAssembly, and `cargo-c` native FFI targets.
  - **Agentic & Multi-Hop Delegation (2026)**: The March 2026 **Agent Identity Protocol (AIP)** paper (`arXiv:2603.24775v1`) adopted Biscuit as its chained-mode cryptographic primitive for multi-hop MCP and A2A delegation (bounding chain depth via `max_depth` and enforcing subset/budget checks in Datalog with a `1,000`-iteration cap in its Advanced profile).
  - **Ecosystem Adoption**: Used in emerging zero-JWT identity/auth services (e.g., `hessra.net` offline-delegatable API tokens and banking/service-delegation stacks pairing SPIRE SVIDs with Biscuit tokens).

## 4. Design Trade-Offs & Failure Modes

| Dimension                        | Strength                                                                                                               | Trade-Off / Failure Mode                                                                                                                                                    |
| :------------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Offline Attenuation**          | Holders can mint narrower sub-tokens (e.g., read-only, 5-min TTL, single path) with zero round-trips to an auth server | Revocation is **not** built into the token; immediate revocation requires short TTLs or an out-of-band revocation-ID check (cache/Bloom filter) at verifiers                |
| **Datalog Policy Language**      | Far more expressive than flat OAuth scopes or JWT claims; deterministic termination                                    | Steeper learning curve than JSON/YAML; poorly written rules or missing iteration caps can cause CPU spikes under adversarial tokens                                         |
| **Pure Token Format**            | Zero coupling to DIDs, OIDC, or HTTP transport; tiny verifier footprint                                                | Defines **no** key discovery/rotation protocol, **no** identity resolution, and **no** W3C DID/VC mapping (must be layered by the application)                              |
| **Post-Quantum & Audit Posture** | Clean Ed25519 construction avoids JOSE/JWT `alg: none` footguns                                                        | Eclipse project documentation notes Biscuit is still seeking a formal third-party cryptographic audit; currently Ed25519-only (no native `ML-DSA` yet unlike UCAN `Varsig`) |
| **Token Size**                   | Compact for 1–3 blocks                                                                                                 | Long multi-hop delegation chains grow linearly in size and Ed25519 verification cost per block                                                                              |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - `biscuit-auth 6.0.0` was published by July 1, 2026 ([MacPorts cargo-crates index](https://distfiles.macports.org/cargo-crates/)).
  - Eclipse Biscuit is Apache-2.0, Incubating at the Eclipse Foundation, at Specification `v3.3`, using Protobuf + Ed25519 + Datalog across 9 language implementations, and explicitly notes it is not an IETF/W3C standard and is still seeking a formal audit ([OpenHaven Eclipse Biscuit Profile, Oct 2026](https://openhaven.net/pt-BR/protocols/eclipse-biscuit/)).
  - AIP (`arXiv:2603.24775v1`, Mar 2026) adopts Biscuit for chained multi-hop MCP/A2A delegation, reporting `0.049 ms` compact Rust verification and Datalog iteration limits (`1,000`) ([AIP Paper](https://arxiv.org/html/2603.24775v1)).
- **Speculation / Open Questions**:
  - Timeline for a formal third-party cryptographic audit and whether Biscuit `v4.x` will add post-quantum (`ML-DSA`) signature agility.

## 6. Cross-Platform, Wasm & Android Implications

- **WebAssembly / Cloudflare Workers**: `biscuit-auth` compiles cleanly to `wasm32-unknown-unknown`, enabling zero-network-hop offline token verification and attenuation directly inside Cloudflare Workers and browser apps.
- **Android / Rust / Native**: Pure-Rust `biscuit-auth` embeds directly in Rust/Android (`UniFFI`/JNI) or C-ABI hosts (`cargo-c`) with no external runtime dependencies—making it ideal for offline-first mobile and edge peers.

## 7. Relevance to `developing-today/code` (`id`, `Super`, `Fleet`, Cloudflare Workers)

- **Offline Capability Delegation for `id` & `Fleet`**: Pair SPIFFE/SPIRE (workload identity) or `id` keypairs with Biscuit tokens when a node or user needs to delegate a time-bounded, path-scoped capability (e.g., "read blob prefix `X` until timestamp `T`") to a Cloudflare Worker, CI runner, or peer without hitting a central database.
- **Biscuit vs. UCAN 1.0**: Choose **Biscuit** when you want rich relational Datalog checks inside the token and compact Rust/Wasm ergonomics; choose **UCAN 1.0** (`b038`) when you need IPLD/DAG-CBOR native interop, `did:key` identity binding, or `Varsig` post-quantum (`ML-DSA`) readiness.

## 8. Primary Citations

1. [Eclipse Biscuit Protocol & Governance Profile (OpenHaven, Oct 2026)](https://openhaven.net/pt-BR/protocols/eclipse-biscuit/)
2. [AIP: Agent Identity Protocol for Verifiable Delegation Across MCP and A2A (`arXiv:2603.24775v1`, Mar 2026)](https://arxiv.org/html/2603.24775v1)
3. [MacPorts Cargo Crates Index (`biscuit-auth-6.0.0.crate`, Jul 2026)](https://distfiles.macports.org/cargo-crates/)
