---
slug: cedar-413-plus-spicedb-hybrid-authz-for-fleet-and-id
title: "Evaluating Embedded Rust Cedar 4.13–4.16 + SpiceDB Hybrid AuthZ for Fleet & id"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - cedar-413-vs-openfga-121-and-opa-formal-verification-rebac-abac-2026.md
---

# Evaluating Embedded Rust `Cedar 4.13`–`4.16` + `SpiceDB` Hybrid AuthZ for `Fleet` & `id`

- **Revision**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Tracking**: `Refs #20785`
- **Related**: [Cedar 4.13 vs. OpenFGA 1.2.1 & OPA Formal Verification / ReBAC / ABAC (2026)](cedar-413-vs-openfga-121-and-opa-formal-verification-rebac-abac-2026.md)

## 1. Executive Summary & Architectural Split

Pure attribute-based access control (ABAC) struggles to traverse arbitrary multi-hop object graphs (folders, workspaces, org hierarchies, delegated shares), whereas pure relationship-based access control (ReBAC) bloats relationship tuples when encoding rich request context (tool-call budgets, IP allowlists, MFA freshness, branch-protection rules). Pairing **embedded Rust `Cedar`** (`cedar-policy` `4.13`–`4.16.0`, Cedar Language `4.7`) with **`SpiceDB`** (AuthZed's Google Zanzibar-inspired ReBAC engine) splits authorization cleanly into two orthogonal planes:

1. **Relationship & Graph Plane (`SpiceDB`)**: Answers _who holds what relationship to which resource_ (`CheckPermission`, `BulkCheckPermission`, `LookupResources`, `LookupSubjects`) with causal consistency guarded by opaque `ZedToken`s (`at_least_as_fresh`, `at_exact_snapshot`, `minimize_latency`, `fully_consistent`) to prevent the New Enemy Problem ([AuthZed — Consistency](https://authzed.com/docs/spicedb/concepts/consistency), [AuthZed — Google Zanzibar](https://authzed.com/docs/spicedb/concepts/zanzibar)).
2. **Stateless Policy & Guardrail Plane (Embedded Rust `Cedar`)**: Evaluates fast, deterministic, deny-by-default (`Allow` / `Deny` / `NoDecision` with explicit `forbid` override) ABAC policies in-process—natively in Rust services (`Fleet`, `id`) or compiled to WebAssembly (`wasm32-unknown-unknown` / `wasm32-wasi`) at the edge (`Launchpad` / Cloudflare Workers)—and statically verifies policy diffs in CI via the **Symbolic Cedar Compiler (`cedar-policy-symcc` `v0.10.0`)** ([Cedar Releases](https://github.com/cedar-policy/cedar/releases), [cedar-policy-symcc Docs](https://docs.rs/cedar-policy-symcc/latest/cedar_policy_symcc/)).

## 2. History & Evolution (2023–Late 2026)

- **Cedar Formal Verification & Lean 4 Lineage**: AWS open-sourced Cedar with a formal specification in **Lean 4**, proving soundness and security properties of its evaluator, validator, and symbolic compiler; no Cedar release ships unless its Lean model, proofs, and differential tests pass ([Lean Use Case — Cedar at AWS](https://lean-lang.org/use-cases/cedar/)).
- **Cedar `4.13` → `4.16.0` & `cedar-policy-symcc` `0.10.0` (Dec 2026)**: Recent `4.x` releases added partial schemas via the `external` keyword (`Schema::schema_link`, `Schema::is_complete`), vendored the minimal `chrono 0.4.45` datetime subset into `cedar-policy-core` to drop the external `chrono` dependency, accelerated `EntityUid::from_str()` by `~15–30x` on normalization benchmarks, improved Type-aware Partial Evaluation (`PolicySet::tpe`) by `~1.4x` on 25,000-policy sets, and shipped `cedar-policy-symcc` `0.9.x`–`0.10.0` (MSRV Rust `1.89.0`, `cvc5 1.3.1`) with `CompiledSchema` reuse and reduced SMT constraint footprints ([Cedar Releases](https://github.com/cedar-policy/cedar/releases), [crates.io — cedar-policy-symcc](https://crates.io/crates/cedar-policy-symcc)).
- **SpiceDB & Caveats**: AuthZed evolved SpiceDB beyond Google's original Zanzibar protobuf Namespace Configs by introducing a dedicated Schema Language, reverse-index APIs (`LookupResources`, `LookupSubjects`), and **Caveats**—cached conditional CEL-like predicates attached to relationship tuples for focused temporal, network, or session-bound ABAC checks ([AuthZed — ABAC meets Zanzibar with SpiceDB Caveats](https://authzed.com/blog/abac-example)).

## 3. Mechanics, Protocols & State Models

### 3.1 Hybrid Request Evaluation Flow

| Stage                      | Component                           | State & Consistency Model                                                                                            | Failure Behavior                                                                                  |
| :------------------------- | :---------------------------------- | :------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------ |
| 1. Causal Token Lookup     | App / Resource DB                   | Stores `ZedToken` (`text` or `varchar(1024)`) updated on resource create, content change, or permission grant/revoke | Missing token falls back to `fully_consistent` (higher latency) or bounded quantization window    |
| 2. Graph Check             | `SpiceDB` (gRPC)                    | `CheckPermission` with `at_least_as_fresh: ZedToken`; optional Caveats for tuple-level expiry/CIDR                   | Fail-closed (`Deny`); stale-read race prevented by `ZedToken`                                     |
| 3. Contextual Policy Check | Embedded `Cedar` (`Authorizer`)     | Stateless per-request `Request` + bounded `Entities` slice + `Context` (tool args, payload hash, MFA age, rate tier) | Deny-by-default; explicit `forbid` always overrides `permit`; policy errors skip offending policy |
| 4. CI Policy Diff Gate     | `cedar-policy-symcc` + `cvc5 1.3.1` | Compiles `old_policies` and `new_policies` against `CompiledSchema` to SMT-LIB                                       | Blocks PR if `check_implies(new, old)` fails, emitting concrete counterexample (`SymEnv`)         |

### 3.2 CI Guardrails with `Cedar Analysis` (`cedar-policy-symcc`)

To prevent accidental privilege escalation in policy PRs (for example, an agent or contributor loosening a `Fleet` tool-call guardrail):

1. Compile the schema once into `CompiledSchema` and both the `main` and PR policy sets into `CompiledPolicySet`.
2. Assert **non-broadening subsumption** via `CedarSymCompiler::check_implies_with_counterexample(pr_set, main_set)` (every request permitted by `pr_set` was already permitted by `main_set`). Any counterexample synthesizes a concrete `(principal, action, resource, context)` tuple showing the newly allowed access.
3. Assert **invariant `forbid` floors** via `check_always_denies_opt` or `check_disjoint_opt` against high-risk actions (e.g., modifying `.github/workflows/**`, bypassing human approval, or exfiltrating secrets) and **error-freedom** via `check_never_errors_opt` ([cedar-policy-symcc Docs](https://docs.rs/cedar-policy-symcc/latest/cedar_policy_symcc/)).

## 4. Trade-Offs, Failure Modes & Benchmarks

- **Performance & Benchmarks**:
  - AWS / Lean case-study data reports Cedar's Rust evaluator executing differential test cases in `~7 microseconds` per case (Lean reference model `~5 microseconds`) ([Lean Use Case — Cedar at AWS](https://lean-lang.org/use-cases/cedar/)).
  - Cedar `4.x` release notes report `~15–30x` faster `EntityUid::from_str()` parsing and `~1.4x` faster `PolicySet::tpe` on a 25,000-policy benchmark ([Cedar Releases](https://github.com/cedar-policy/cedar/releases)).
  - SpiceDB caches both graph sub-problems and computed caveat expressions, but `fully_consistent: true` bypasses read quantization caches; production workloads should persist `ZedToken`s alongside resources and query with `at_least_as_fresh` ([AuthZed — Consistency](https://authzed.com/docs/spicedb/concepts/consistency)).
- **Key Failure Modes**:
  1. **New Enemy Problem on Stale `ZedToken`**: Using `minimize_latency: true` exclusively after revoking a peer's workspace access can momentarily serve newly written content to a revoked user. Always update the stored `ZedToken` on permission revocation and content mutation.
  2. **Entity-Store Bloat in Embedded Cedar**: Cedar evaluates against an in-memory `Entities` slice. Pushing an entire multi-tenant graph into Cedar defeats the hybrid split; keep Cedar's `Entities` strictly scoped to the current request's principal, target resource, and `SpiceDB`-resolved effective roles/relations.
  3. **Supply-Chain Substitution of Wasm Policy Bundles**: A tampered `.wasm` policy module at the edge could unconditionally return `Allow`. Policy `.wasm` artifacts and `.cedar` bundles must be content-addressed, signed at CI build time, and verified before instantiation ([Systems Hardening — WASM Policy Engines](https://www.systemshardening.com/articles/wasm/wasm-policy-engines/)).
  4. **Incomplete Schema Validation**: Cedar `4.x` rejects `Validator::validate` on partial schemas containing unresolved `external` declarations (`ValidationError::IncompleteSchema`); CI must link partial schemas (`Schema::schema_link`) into a complete schema before running `symcc`.

## 5. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers / Edge (`wasm32-unknown-unknown`)**: Because `cedar-policy` is pure Rust (and `4.16.0` dropped external `chrono` in favor of minimal vendored datetime logic), it compiles to `wasm32-unknown-unknown` and `wasm32-wasi` with zero ambient OS/socket authority and deterministic evaluation ([Systems Hardening — WASM Policy Engines](https://www.systemshardening.com/articles/wasm/wasm-policy-engines/), [Cedar Releases](https://github.com/cedar-policy/cedar/releases)). A minimal ABI (`evaluate(input_ptr, input_len) -> (output_ptr, output_len)`) lets a Cloudflare Worker enforce `id` edge guardrails in-isolate without a network round-trip to a central PDP.
- **Native Rust & Android (`id` / `Super`)**: Embedding `cedar-policy` natively in Rust allows offline-capable local policy enforcement (e.g., validating local tool/capability boundaries before invoking remote peers), while `SpiceDB` remains a centralized/regional server-side dependency reachable over gRPC/HTTP when online.
- **Unmeasured Wasm Bundle Budget**: Exact stripped+gzipped `cedar-policy` `4.16.0` `.wasm` size with `opt-level = "z"`, `lto = true`, and disabled unused features (`partial-eval`, `tpe`, `protobufs`) still requires an in-repo `wasm32-unknown-unknown` benchmark against Cloudflare Workers' script-size and cold-start limits.

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - `cedar-policy` `4.16.0` (Cedar Language `4.7`) and `cedar-policy-symcc` `0.10.0` (MSRV Rust `1.89.0`, `cvc5 1.3.1`) are published on crates.io and GitHub, with `symcc` providing `check_implies`, `check_equivalent`, `check_disjoint`, `check_always_allows`, `check_always_denies`, `check_never_errors`, and `*_with_counterexample` ([Cedar Releases](https://github.com/cedar-policy/cedar/releases), [cedar-policy-symcc Docs](https://docs.rs/cedar-policy-symcc/latest/cedar_policy_symcc/)).
  - SpiceDB supports four consistency modes (`minimize_latency`, `at_least_as_fresh`, `at_exact_snapshot`, `fully_consistent`), `ZedToken`s, `LookupResources`/`LookupSubjects`, and conditional Caveats ([AuthZed — Consistency](https://authzed.com/docs/spicedb/concepts/consistency), [AuthZed — Google Zanzibar](https://authzed.com/docs/spicedb/concepts/zanzibar)).
- **Vendor / Author Claims**:
  - AWS / Lean authors report `~7 us` Rust evaluation and `~5 us` Lean execution per differential test case, and `~15–30x` `EntityUid::from_str()` speedup in Cedar `4.x` ([Lean Use Case — Cedar at AWS](https://lean-lang.org/use-cases/cedar/), [Cedar Releases](https://github.com/cedar-policy/cedar/releases)).
  - AuthZed states that caching caveat expressions preserves Zanzibar-grade latency while covering common temporal/network/session ABAC patterns ([AuthZed — ABAC meets Zanzibar with SpiceDB Caveats](https://authzed.com/blog/abac-example)).
- **Speculation & Unverified Hypotheses**:
  - Whether a stripped `cedar-policy` `4.16.0` `wasm32-unknown-unknown` module stays under `300–500 KiB` gzipped and `< 1 ms` p95 inside a Cloudflare Worker isolate for `Launchpad` / `id` edge checks is unmeasured locally and requires a dedicated CI benchmark.
  - Whether `SpiceDB` Caveats alone could eliminate the need for `Cedar` on simple `id` share grants—leaving `Cedar` exclusively for `Fleet` agent tool-call policies—depends on how complex `id` capability delegation rules become.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet`**: Primary adopter of embedded Rust `Cedar` + `cedar-policy-symcc` in CI. Every agent tool call (`git push`, workflow edits, secret reads, budget caps) maps naturally to Cedar `(principal = Agent, action = ToolCall, resource = RepoPath, context = {payload_hash, risk_tier, human_approved})`, with GitHub Actions running `check_implies_with_counterexample` to block any PR that silently broadens agent permissions.
- **`id`**: Use `SpiceDB` (or `id`'s local capability graph when offline) for multi-hop workspace/document/namespace sharing with `ZedToken` causal consistency, and embed `Cedar` for deterministic contextual guardrails (rate limits, device trust, expiry, read-only guest modes) at both native Rust nodes and edge gateways.
- **`Launchpad`**: Compile a minimal-feature `cedar-policy` `wasm32-unknown-unknown` bundle (signed in CI) for edge pre-flight authorization in Cloudflare Workers before routing to Durable Objects or origin services.
- **`Roc` & `Super`**: Low direct runtime need for `SpiceDB` in local arcade/desktop loops, though `Super` control planes managing multi-user rooms, remote play, or plugin capability manifests can reuse the same Cedar schema and CI `symcc` policy gate.

## 8. Primary Citations

- [Cedar Policy Releases (`v4.16.0`, `cedar-policy-symcc v0.10.0`) — GitHub](https://github.com/cedar-policy/cedar/releases)
- [`cedar_policy_symcc` API Documentation — Docs.rs](https://docs.rs/cedar-policy-symcc/latest/cedar_policy_symcc/)
- [`cedar-policy-symcc` Crate Metadata — crates.io](https://crates.io/crates/cedar-policy-symcc)
- [Lean Powers Secure Software at AWS: Cedar's Journey — lean-lang.org](https://lean-lang.org/use-cases/cedar/)
- [SpiceDB Consistency & `ZedToken`s — AuthZed Docs](https://authzed.com/docs/spicedb/concepts/consistency)
- [Google Zanzibar & SpiceDB Architecture — AuthZed Docs](https://authzed.com/docs/spicedb/concepts/zanzibar)
- [ABAC Meets Zanzibar with SpiceDB Caveats — AuthZed Blog](https://authzed.com/blog/abac-example)
- [WASM Policy Engines: Beyond OPA — Systems Hardening (May 7, 2026)](https://www.systemshardening.com/articles/wasm/wasm-policy-engines/)
- [Gluu — `Cedar` vs. `OpenFGA` vs. `Rego` (Dec 6, 2026)](https://gluu.org/topics/cedar-policy-languages)
