# Cedar Policy (`v4.x`–`v4.12.0`, `2025`–`2026`, CNCF Sandbox): Cedarling Wasm/Android, `SymCert` Formal Verification & Hybrid AuthZ vs. OPA / SpiceDB

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [OPA `v1`–`v1.23` Rego Wasm & Partial Eval](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
  - [OPA `v1.23` vs. Cedar & Cerbos Starter](./opa-v123-wasm-and-partial-eval-vs-cedar-and-cerbos-for-fleet-and-id-starter.md)
  - [SpiceDB `v1.46`–`v1.56` Zanzibar ReBAC Deep Dive](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)
  - [Starter: Cedar `v4.12` & Cedarling Wasm/Android Agent Guardrails for `id` and `launchpad`](./starter-cedar-v412-and-cedarling-wasm-android-agent-guardrails-for-id-and-launchpad-2026.md)

## 1. Executive Summary

Originating at AWS and accepted as a **CNCF Sandbox project in October 2025**, **Cedar** is a Rust-implemented, formally verified authorization policy language designed for fast, deterministic RBAC + ABAC decisions ([cedar-awesome](https://github.com/cedar-policy/cedar-awesome)). By September 2026, the Cedar engine line reached **`v4.12.0`** ([cedar-py Releases](https://github.com/k9securityio/cedar-py/releases)), adding pre-parsed `PolicySet` handles, batch policy template linking, partial evaluation, and structured JSON `EntityUid` inputs. In parallel, 2026 saw two major ecosystem breakthroughs: **Cedarling** (Linux Foundation Janssen Project's embeddable Rust PDP shipping Wasm, Android, Kotlin, Go, Python, and OpenID AuthZEN sidecars) and widespread adoption of Cedar for **AI coding-agent guardrails** (including NVIDIA OpenShell).

## 2. Architecture, Formal Verification & `v4.12` Capabilities

- **Default-Deny, `forbid`-Overrides-`permit` Semantics**: Cedar policies are intentionally non-Turing-complete (no loops, bounded evaluation), guaranteeing fast, predictable microsecond latency and enabling automated reasoning via SMT solvers.
- **`SymCert` (2026)**: A 2026 formal-verification milestone (`SymCert: Verifying SMT-based policy analyses`) mathematically proves the soundness of Cedar's SMT-based policy analysis engine ([cedar-awesome](https://github.com/cedar-policy/cedar-awesome)), letting teams prove invariants like _"no non-admin principal can ever invoke `deleteCluster`"_ before deploying policy updates.
- **Engine Performance & Ergonomics (`v4.12.0`)**:
  - **Pre-Parsed `PolicySet` Handles**: Parse policies once (`PolicySet::from_str` / JSON EST) and reuse immutably across `is_authorized`, `is_authorized_batch`, and `is_authorized_partial`, eliminating repeated parsing overhead (the dominant per-call cost for static policies) ([cedar-py Releases](https://github.com/k9securityio/cedar-py/releases)).
  - **Template Linking**: Parameterized templates (`?principal`, `?resource`) can be batch-linked atomically using invariant `@id` annotations.
  - **Partial Evaluation**: Evaluates policies with unknown entities/attributes to emit residual constraints (useful for query pushdown).
- **Embeddable PDPs & Cross-Platform Bindings**:
  - `cedar-local-agent`: Official Rust crate for local file-backed hot-reloading PDPs.
  - **Cedarling** (LF Janssen): Embeds the Cedar Rust core with JWT validation across 10 targets—including **`@janssenproject/cedarling_wasm`** (browser/Cloudflare Workers), **`Cedarling-Android` / `Cedarling-Kotlin`**, `Cedarling-Rust`, `Cedarling-C`, and **`Cedarling-sidecar`** (OpenID AuthZEN REST server) ([cedar-awesome](https://github.com/cedar-policy/cedar-awesome)).

## 3. Comparative Matrix: Cedar `v4.12` vs. OPA `v1.23` vs. SpiceDB `v1.56`

| Dimension               | Cedar `v4.12`                                                        | OPA `v1.23` (Rego)                                        | SpiceDB `v1.56` (Zanzibar)                                    |
| :---------------------- | :------------------------------------------------------------------- | :-------------------------------------------------------- | :------------------------------------------------------------ |
| **Primary Paradigm**    | Entity-based RBAC + ABAC                                             | General-purpose policy-as-code (K8s admission, IaC, APIs) | Graph-based ReBAC (deep transitive relationships)             |
| **Runtime & Embedding** | Pure Rust core; native Rust, Wasm (`cedarling_wasm`), Android/Kotlin | Go server + Wasm compiled policies                        | Distributed Go service backed by Postgres/CockroachDB/Spanner |
| **Formal Analysis**     | First-class SMT verification (`SymCert` 2026)                        | Unit tests / partial eval (Turing-complete Datalog)       | Schema validation + `zed` YAML assertions                     |
| **Sweet Spot**          | In-process app/edge/mobile authZ, **AI agent tool-call guardrails**  | Kubernetes/Terraform/CI policy enforcement                | Multi-tenant document/folder/team sharing hierarchies         |

## 4. Failure Modes & Design Trade-Offs

- **Not a Graph Database**: Cedar requires all relevant entities/ancestors in memory during evaluation; modeling deep, rapidly changing multi-tenant sharing graphs directly in Cedar causes entity-hydration bloat. Pair **SpiceDB** (graph traversal) with **Cedar** (attribute/context/agent guardrails) instead of forcing either tool outside its lane.
- **Surface-Syntax Entity ID Quoting**: Untrusted entity IDs with special characters/newlines can fail surface-syntax parsing; always construct `EntityUid` via structured JSON/typed APIs rather than string interpolation ([cedar-py `#87`](https://github.com/k9securityio/cedar-py/releases)).

## 5. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers & Browser**: Because Cedar is pure Rust, both `cedar-policy` and `@janssenproject/cedarling_wasm` compile cleanly to Wasm for edge authorization on Cloudflare Workers with zero network round-trips to a central PDP.
- **Android (`id`)**: `Cedarling-Android` / `Cedarling-Kotlin` (or embedding `cedar-policy` directly in `id`'s Rust core via `cargo-ndk`) enables offline-capable local authorization checks on mobile devices.

## 6. Concrete Relevance to `developing-today/code`

- **`launchpad` & AI Agent Guardrails**: Following NVIDIA OpenShell and 2026 coding-agent authorization patterns, Cedar `v4.12` is an ideal deterministic policy gate in `launchpad` to constrain which tools, repos, or homelab actions an autonomous agent can execute—backed by SMT proofs that forbidden destructive operations are unreachable.
- **Hybrid `id` / `fleet` AuthZ**: Run SpiceDB for tenant/org/resource membership graphs and embed `cedar-policy` in-process (Rust / Cloudflare Workers Wasm / Android) for low-latency attribute and capability checks.
