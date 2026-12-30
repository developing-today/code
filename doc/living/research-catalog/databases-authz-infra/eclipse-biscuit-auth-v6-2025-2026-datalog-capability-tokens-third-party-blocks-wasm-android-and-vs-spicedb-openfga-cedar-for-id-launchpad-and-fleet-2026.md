# Eclipse Biscuit (`biscuit-auth` `v6.0.0`–`v7.0.0` & `biscuit-capi` `7.0.1`, `2025`–`2026`): Datalog Capability Tokens, Third-Party Blocks, Wasm/Android & Hybrid AuthZ vs. SpiceDB / OpenFGA / Cedar

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`research-library-lane4-b168-v1`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Cedar Policy `v4.x`–`v4.12.0` CNCF Sandbox & Cedarling Wasm/Android](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
  - [OPA `v1`–`v1.23` Rego Wasm & Partial Eval](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
  - [SpiceDB `1.57.2` & `1.58.0` (Dec 2026) Hardening](./spicedb-1572-and-1580-dec-2026-ghsa-4342-cache-collision-signal-query-planner-batched-lookup-and-pg-crdb-hardening-for-fleet-and-id-2026.md)
  - [OpenFGA `1.15` to Late 2026 Querier AST & AuthZEN](./openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026.md)
  - [OpenID AuthZEN `1.0` Final (Jan 2026) & SPIFFE PEP/PDP Architecture](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md)
  - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
  - [Apache Casbin Incubating (2026) & AI Agent Zero-Trust](./apache-casbin-incubating-2026-go-v3-casbin-rs-perm-metamodel-ai-agent-zero-trust-whitepaper-and-vs-spicedb-openfga-cedar-for-id-and-fleet-2026.md)

## 1. Executive Summary

**Eclipse Biscuit** (formerly `biscuit-auth`, transitioned to the **Eclipse Foundation** as an Apache-2.0 incubating project via its [February 2025 creation review](https://projects.eclipse.org/projects/reviews/creation-review-9)) is a public-key, Protobuf-serialized bearer capability token with **offline cryptographic attenuation** and an embedded **Datalog** policy engine ([Eclipse Biscuit Specifications](https://doc.biscuitsec.org/reference/specifications), [OpenHaven Eclipse Biscuit Profile](https://openhaven.net/protocols/eclipse-biscuit/)). Unlike JWTs or PASETO tokens—which carry static claims—any holder of a Biscuit token can append a new signed block containing Datalog checks that strictly narrow the token's rights (by path, HTTP method, expiry, body hash, or tenant) without contacting the original issuer.

Between July 2025 and December 2026, the Rust reference implementation (`eclipse-biscuit/biscuit-rust`) shipped two major releases ([`biscuit-rust` Releases](https://github.com/eclipse-biscuit/biscuit-rust/releases)):

- **`biscuit-auth 6.0.0`** (July 16, 2025): Added **Biscuit Datalog v3.3** (`reject if`, lenient equality, `any` closures), **ECDSA `secp256r1` (P-256)** signatures alongside Ed25519, PEM/DER key serialization with explicit algorithm prefixes, `AuthorizerBuilder` API separation, policy snapshots, and split `biscuit-capi` into a standalone workspace crate ([Issue #287](https://github.com/eclipse-biscuit/biscuit-rust/issues/287), [`biscuit-cli` CHANGELOG](https://github.com/eclipse-biscuit/biscuit-cli/blob/main/CHANGELOG.md)).
- **`biscuit-auth 7.0.0` & `biscuit-capi 7.0.0` / `7.0.1`** (December 2026, alongside `biscuit-parser 0.3.0`/`0.4.0` and `biscuit-cli 0.7.0`): Added **`secp384r1` (P-384)** curve support, deterministic **`max_steps`** Datalog execution limits, and structured `snake_case` adjacently tagged JSON error outputs ([`biscuit-rust` Releases](https://github.com/eclipse-biscuit/biscuit-rust/releases), [`biscuit-cli` CHANGELOG](https://github.com/eclipse-biscuit/biscuit-cli/blob/main/CHANGELOG.md)).

In parallel, 2026 IETF drafts and AI-agent security papers—including the **Agent Identity Protocol** ([`draft-prakash-aip-01`](https://datatracker.ietf.org/doc/draft-prakash-aip/01/), [`draft-prakash-aip-02`](https://www.ietf.org/archive/id/draft-prakash-aip-02.html), [arXiv:2603.24775](https://arxiv.org/html/2603.24775v1)) and OAuth agent-delegation proposals ([`draft-niyikiza-oauth-attenuating-agent-tokens-02`](https://www.ietf.org/archive/id/draft-niyikiza-oauth-attenuating-agent-tokens-02.html))—adopted Biscuit as the reference "chained mode" format for multi-hop, cryptographically attenuated agent delegation across MCP and A2A boundaries.

## 2. Architecture, Cryptography & Datalog Semantics

### 2.1 Token Structure & Cryptographic Attenuation

A Biscuit token is a binary Protocol Buffers chain of append-only signed blocks, typically base64url-encoded for HTTP headers or cookies ([Specifications](https://doc.biscuitsec.org/reference/specifications)):

1. **Authority Block (Block 0)**: Signed by the issuer's root private key (Ed25519 by default; `secp256r1` since `v6.0.0`; `secp384r1` since `v7.0.0`). Declares baseline facts (e.g., `user("1234")`, `right("/docs/a", "read")`) and optional checks.
2. **Attenuation Blocks (Blocks 1..N)**: Appended offline by any holder using ephemeral chained keypairs. Removing or tampering with any block breaks the signature chain, enforcing **monotonic attenuation**—a delegated token can only lose rights, never gain them.
3. **Third-Party Blocks**: Signed by an external keypair (e.g., a tenant directory, billing service, or approval gateway) rather than the root issuer. By default, non-authority blocks are **trust-isolated**: facts asserted by Block 1+ cannot satisfy authorizer policies or other blocks' checks unless a rule, check, or policy explicitly names that third party's public key ([Datalog Authorization Policies](https://doc.biscuitsec.org/getting-started/authorization-policies.html)).
4. **Sealing**: Any holder can seal a token to prevent further block appends before passing it to an untrusted downstream consumer.

### 2.2 Datalog v3.1–v3.3 & Deterministic Evaluation (`max_steps`)

Biscuit embeds a non-Turing-complete Datalog variant without unrestricted negation ([Specifications](https://doc.biscuitsec.org/reference/specifications)):

- **Checks** (can live in any block or the authorizer; **all** must pass):
  - `check if` — succeeds if at least one matching fact set satisfies the query.
  - `check all` (Datalog `v3.1+`) — succeeds if every matching fact set satisfies the expression.
  - `reject if` (Datalog `v3.3+`, shipped in `biscuit-auth 6.0.0`) — succeeds only if **no** fact set matches.
- **Policies** (authorizer-only; evaluated in order after all checks pass; first match wins, default-deny): `allow if ...` and `deny if ...`.
- **v3.3 Expressions**: Lenient equality/inequality across types and `any` closures (`term -> boolean`) over sets, arrays, and maps ([Specifications](https://doc.biscuitsec.org/reference/specifications)).
- **Deterministic DoS Bounds (`max_steps`)**: Datalog fact generation and expression evaluation increment a deterministic step counter independent of wall-clock jitter. `biscuit-auth 7.0.0` / `biscuit-cli 0.7.0` expose `max_steps` directly so verifiers cap worst-case CPU work per untrusted token ([Specifications](https://doc.biscuitsec.org/reference/specifications), [`biscuit-cli` CHANGELOG](https://github.com/eclipse-biscuit/biscuit-cli/blob/main/CHANGELOG.md)).

### 2.3 Security History & Supply-Chain Advisories (Verified Facts)

- **`CVE-2022-31053` / `GHSA-75rw-34q6-72cr` (CVSS 9.8, Historical — Fixed in v2+)**: Biscuit v1's Γ-signature scheme allowed signature forgery; eliminated permanently in spec v2+ and all `biscuit-auth >= 2.0.0` releases ([OpenCVE `CVE-2022-31053`](https://app.opencve.io/cve/CVE-2022-31053)).
- **`RUSTSEC-2022-0093` (Historical — Fixed in `biscuit-auth 4.0.0`)**: Inherited from `ed25519-dalek` v1's keypair API misuse hazard; resolved by migrating to `ed25519-dalek` v2 ([Issue #185](https://github.com/eclipse-biscuit/biscuit-rust/issues/185)).
- **`CVE-2024-41948` (`biscuit-java >= 3.0.0, < 4.0.0`)**: Public key confusion vulnerability in `biscuit-java`; underscores that non-Rust implementations carry independent audit risk ([Cloudflare Radar `CVE-2024-41948`](https://radar.cloudflare.com/zero-wire/cves/CVE-2024-41948)).
- **`RUSTSEC-2026-0387` (Active in late 2026 for P-256 path)**: Timing side-channel in `crypto-bigint 0.5.5`, reachable through `biscuit-auth`'s `secp256r1` (P-256) signing path while Ed25519 remains unaffected ([`foundry-mcp-gateway` CHANGELOG](https://github.com/wanoo/foundry-mcp-gateway/blob/main/CHANGELOG.md), [Spice.ai OSS Advisory Summary](https://spiceai.org/releases/authors/sgrebnov)). **Actionable mitigation**: Default strictly to **Ed25519** keys unless FIPS/P-256/P-384 interoperability is explicitly mandated, and track `p256` / `crypto-bigint` upgrades in `cargo-deny`.

## 3. Comparative Matrix: Biscuit `v7.0` vs. SpiceDB / OpenFGA vs. Cedar `v4.12` vs. OPA `v1.23`

| Dimension                             | Eclipse Biscuit (`v6`–`v7.0`)                                                                                                              | SpiceDB (`1.58`) / OpenFGA (`1.22`)                              | Cedar (`v4.12` / Cedarling)                                              | OPA (`v1.23`, Rego)                                        |
| :------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :----------------------------------------------------------------------- | :--------------------------------------------------------- |
| **Core Paradigm**                     | Decentralized capability tokens (offline Datalog attenuation)                                                                              | Centralized Zanzibar ReBAC relationship graph                    | Embeddable entity RBAC/ABAC with SMT verification                        | General-purpose policy-as-code (K8s, IaC, APIs)            |
| **Offline Verification & Delegation** | Native: any holder attenuates offline; verifier needs only root public key                                                                 | Requires network round-trip (or local materialized cache) to PDP | Local verification via embedded `PolicySet`, no bearer attenuation chain | Local or sidecar Wasm/Go eval; no native token attenuation |
| **Revocation Model**                  | Short TTLs + per-block `revocation_identifiers` checked against a revocation list                                                          | Immediate tuple deletion (ZedToken / causal consistency)         | External token/session invalidation                                      | External data bundle push                                  |
| **Confidentiality**                   | **Signed only (no encrypted mode)**—facts are readable by any holder                                                                       | Graph stays server-side (never exposed to client)                | Policies/entities stay server-side or inside PDP                         | Policies/data stay server-side                             |
| **Rust / Wasm / Android**             | Pure Rust (`biscuit-auth`), Wasm (`biscuit-wasm`, `biscuit-component-wasm`), C ABI (`biscuit-capi 7.0.1`), `biscuit-java` (lags v3.1–v3.3) | Go server + gRPC/HTTP clients (AuthZEN)                          | Pure Rust core + `cedarling_wasm` + `Cedarling-Android`                  | Go core + compiled Rego Wasm bundles                       |

## 4. Design Trade-Offs & Failure Modes

- **No Built-In Encryption**: Biscuit tokens are Protobuf-encoded and signed, not encrypted ([Biscuit vs. PASETO 2026](https://faun.dev/toolbox/biscuit-vs-paseto/)). Never embed PII, secrets, or sensitive tenant metadata in block facts; carry opaque IDs instead.
- **Offline Revocation Is Fundamentally Bounded**: As formalized in the September 2026 _ZeroGate_ analysis ([arXiv:2609.25443](https://arxiv.org/html/2609.25443v1)), Biscuit's `revocation_identifiers` still require verifiers to learn which IDs were revoked; an isolated offline verifier cannot detect an unseen remote revocation. Mitigate by pairing **short TTLs** (under 1 hour for interactive/agent sessions, matching [`draft-prakash-aip-01`](https://datatracker.ietf.org/doc/draft-prakash-aip/01/)) with a push-replicated revocation list (e.g., Cloudflare KV or NATS JetStream) for emergency root-key or high-privilege token kills.
- **Cross-Language Parity Gaps**: While `biscuit-rust` (`v7.0.0`) and `biscuit-capi` (`7.0.1`) track the latest spec, ecosystem reviews note that native Java and Go implementations lag parts of Datalog `v3.1`–`v3.3` ([Biscuit vs. PASETO 2026](https://faun.dev/toolbox/biscuit-vs-paseto/)). Prefer the Rust core directly (or via `biscuit-capi` / UniFFI / `wasm-pack`) over pure-Java/Go ports when Datalog `v3.3` features (`reject if`, `any` closures) are required.
- **No Built-In Identity Resolution or Protocol Binding**: As noted by the 2026 AIP paper ([arXiv:2603.24775](https://arxiv.org/html/2603.24775v1)), Biscuit specifies token crypto and Datalog semantics—not key discovery, DID/SPIFFE resolution, or HTTP/MCP framing. Pair Biscuit with **SPIFFE/SPIRE** or OIDC JWKS for root public-key distribution.
- **Datalog Learning Curve & Policy Linting**: Lax authorizer `allow if` rules can over-authorize if they fail to bind all required resource/operation predicates; enforce authorizer unit tests and strict `max_steps` budgets in CI.

## 5. Benchmarks, Token Size & Cross-Platform (Wasm / Android) Implications

- **Performance & Size**: Upstream documentation notes that full parsing, signature verification, and Datalog evaluation in `biscuit-rust` completes in sub-millisecond to low-millisecond ranges for typical policies, with binary Protobuf tokens sized to fit comfortably inside HTTP headers/cookies ([Authorization Performance](https://doc.biscuitsec.org/recipes/authorization-performance.html), [Biscuit vs. PASETO 2026](https://faun.dev/toolbox/biscuit-vs-paseto/)). _Note (evidence distinction)_: Upstream does not publish standardized cross-implementation microbenchmarks; per-workload latency scales with block count (Ed25519 signature checks per block) and Datalog rule fan-out, so benchmark with realistic attenuation depths (e.g., 3–5 hops) and enforce `max_steps`.
- **Cloudflare Workers & Browser (Wasm)**: `eclipse-biscuit/biscuit-wasm` and [`eclipse-biscuit/biscuit-component-wasm`](https://github.com/eclipse-biscuit/biscuit-component-wasm) (actively tracking `biscuit-auth 7.0.0-alpha.1` in December 2026) compile the Rust core via `wasm-pack`. Cloudflare Workers can verify and attenuate tokens at the edge with zero origin round-trips, checking revocation IDs asynchronously against Workers KV or Durable Objects only for high-risk mutations.
- **Android (`id`)**: Rather than relying on `biscuit-java` (which historically trailed spec versions and suffered `CVE-2024-41948`), embed `biscuit-auth` directly inside `id`'s Rust core compiled via `cargo-ndk` (or expose `biscuit-capi 7.0.1` `arm64` artifacts) so Android clients can mint attenuated offline sub-tokens (e.g., read-only share links or single-document sync tokens) with identical Datalog `v3.3` semantics to the server.

## 6. Concrete Relevance to `developing-today/code` (`id`, `Launchpad`, `Fleet`, `Super`)

1. **`id` (Local-First / P2P & Android Capability Delegation)**: `id` can mint root Ed25519 Biscuit tokens for user sessions and let mobile/desktop clients **attenuate them offline** into scoped capabilities (e.g., _"read-only access to document `X` until `T`"_ or _"append-only sync for space `Y`"_), eliminating a mandatory central authZ round-trip during offline or peer-to-peer handoffs.
2. **`Launchpad` (Cloudflare Workers Edge AuthZ & AI Agent Sub-Delegation)**: Combine **SpiceDB** (source of truth for org/project/resource membership graphs) with **short-lived Biscuit tokens** minted at login or agent spawn. A `Launchpad` orchestrator can attenuate an agent's Biscuit per tool call (binding exact repo, branch, HTTP method, and 5-minute TTL) so Cloudflare Workers or `Fleet` runners verify every hop locally in Wasm/Rust without hitting SpiceDB on every sub-request.
3. **`Fleet` & `Super` (SPIFFE + Biscuit Layered Defense)**: Use **SPIFFE/SPIRE** (or `cert-manager` CSI SPIFFE on Talos) to authenticate workload-to-workload transport and distribute root public keys, while carrying **Biscuit** tokens at Layer 7 to preserve end-user and multi-hop agent attenuation across service boundaries (preventing confused-deputy privilege escalation).
4. **Key-Curve & Audit Guardrail**: Pin `biscuit-auth` to **Ed25519** keys by default across `id`, `Launchpad`, and `Fleet` to avoid `RUSTSEC-2026-0387` (`crypto-bigint 0.5.5` on `secp256r1`), set explicit `max_steps` limits on all authorizers, and document token revocation TTL bounds (<1 hour for agentic tokens).

## 7. Primary Sources & References

- [Eclipse Biscuit Rust Releases (`biscuit-auth 6.0.0`, `7.0.0`, `biscuit-capi 7.0.1`)](https://github.com/eclipse-biscuit/biscuit-rust/releases)
- [Eclipse Biscuit Rust Repository](https://github.com/eclipse-biscuit/biscuit-rust)
- [`biscuit-auth 6.0.0` Release Plan (Issue #287)](https://github.com/eclipse-biscuit/biscuit-rust/issues/287)
- [`biscuit-cli` CHANGELOG (`0.6.0` / `0.7.0`, `max_steps`, `secp384r1`)](https://github.com/eclipse-biscuit/biscuit-cli/blob/main/CHANGELOG.md)
- [`eclipse-biscuit/biscuit-component-wasm` Repository](https://github.com/eclipse-biscuit/biscuit-component-wasm)
- [Eclipse Foundation Creation Review (Feb 2025)](https://projects.eclipse.org/projects/reviews/creation-review-9)
- [Eclipse Biscuit Official Specifications](https://doc.biscuitsec.org/reference/specifications)
- [Eclipse Biscuit Datalog Authorization Policies](https://doc.biscuitsec.org/getting-started/authorization-policies.html)
- [Eclipse Biscuit Authorization Performance Guide](https://doc.biscuitsec.org/recipes/authorization-performance.html)
- [OpenCVE `CVE-2022-31053` (v1 Γ-signature forgery)](https://app.opencve.io/cve/CVE-2022-31053)
- [`biscuit-rust` Issue #185 (`RUSTSEC-2022-0093`)](https://github.com/eclipse-biscuit/biscuit-rust/issues/185)
- [Cloudflare Radar `CVE-2024-41948` (`biscuit-java`)](https://radar.cloudflare.com/zero-wire/cves/CVE-2024-41948)
- [`RUSTSEC-2026-0387` (`crypto-bigint 0.5.5` P-256 path) — `foundry-mcp-gateway` CHANGELOG](https://github.com/wanoo/foundry-mcp-gateway/blob/main/CHANGELOG.md)
- [IETF `draft-prakash-aip-01` (Agent Identity Protocol — Chained Mode)](https://datatracker.ietf.org/doc/draft-prakash-aip/01/)
- [IETF `draft-prakash-aip-02` (Oct 2026)](https://www.ietf.org/archive/id/draft-prakash-aip-02.html)
- [arXiv:2603.24775 — _Agent Identity Protocol for Verifiable Delegation Across MCP and A2A_ (Mar 2026)](https://arxiv.org/html/2603.24775v1)
- [IETF `draft-niyikiza-oauth-attenuating-agent-tokens-02` (Oct 2026)](https://www.ietf.org/archive/id/draft-niyikiza-oauth-attenuating-agent-tokens-02.html)
- [arXiv:2609.25443 — _ZeroGate: Trust-Preserving Fast Paths for Governed AI Agent Runtimes_ (Sep 2026)](https://arxiv.org/html/2609.25443v1)
- [OpenHaven Eclipse Biscuit Profile (Oct 2026)](https://openhaven.net/protocols/eclipse-biscuit/)
- [Biscuit vs. PASETO Comparison (2026)](https://faun.dev/toolbox/biscuit-vs-paseto/)
