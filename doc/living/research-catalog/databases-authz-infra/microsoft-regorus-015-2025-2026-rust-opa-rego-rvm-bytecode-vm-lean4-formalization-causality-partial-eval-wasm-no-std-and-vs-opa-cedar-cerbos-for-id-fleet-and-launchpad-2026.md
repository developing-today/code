# Microsoft Regorus (`0.15.x`, 2025–2026): Rust OPA Rego Interpreter & RVM Bytecode VM, Lean 4 Formalization, Causality & Partial Evaluation, `no_std`/Wasm/FFI Embeddings, and Comparison vs. OPA, Cedar & Cerbos for `id`, `fleet` & `launchpad`

- **Category**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Last Verified**: 2026-12-30
- **Primary Sources**: [microsoft/regorus README & Architecture](https://github.com/microsoft/regorus), [microsoft/regorus CHANGELOG](https://github.com/microsoft/regorus/blob/main/CHANGELOG.md), [microsoft/regorus Issues (2026)](https://github.com/microsoft/regorus/issues), [microsoft/regorus Pull Requests (2026)](https://github.com/microsoft/regorus/pulls), [Issue #604 — Partial Evaluation & Causality (Feb–May 2026)](https://github.com/microsoft/regorus/issues/604), [Issue #781 — RVM Suspendable Partial-Rule Parity & `else_bodies` Safety (Aug 2026)](https://github.com/microsoft/regorus/issues/781)
- **Related Catalog Entries**:
  - [OPA v1 to v1.23 — Rego v1, Wasm Compiler, Partial Eval & 2026 Advisories](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
  - [Cedar Policy v4–v4.12 — CNCF Sandbox, Cedarling Wasm/Android, SymCert & Hybrid ReBAC](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
  - [Cerbos ePDP Wasm PBAC & Query Plan](./cerbos-epdp-wasm-pbac-query-plan-2026.md)
  - [Zanzibar ReBAC Late 2026 — SpiceDB 1.57.1, OpenFGA 1.22.1, Permify 1.7.6 & Ory Keto 26.2.0](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [Apache Casbin (Incubating, 2026) — Go v3, `casbin-rs` & AI Agent Zero-Trust](./apache-casbin-incubating-2026-go-v3-casbin-rs-perm-metamodel-ai-agent-zero-trust-whitepaper-and-vs-spicedb-openfga-cedar-for-id-and-fleet-2026.md)
  - [OpenID AuthZEN 1.0 Final (2026) — PEP/PDP Wire API & Discovery](./openid-authzen-10-final-2026-pep-pdp-wire-api-discovery-batch-search-openfga-cerbos-keycloak-268-spicedb-gaps-and-agentic-iam-for-fleet-and-id-2026.md)

## 1. Executive Summary & Architectural Thesis

**Microsoft Regorus** (`microsoft/regorus`, `0.15.x` as of December 2026) is a fast, lightweight, platform-agnostic **Rust** implementation of the Open Policy Agent (OPA) **Rego** policy language originally engineered for **Confidential Computing** (enclaves/TEEs where strict code-surface control, deterministic memory/execution budgets, and zero-Go-runtime footprints are mandatory) ([`microsoft/regorus`](https://github.com/microsoft/regorus)). Over 2025–2026, Regorus evolved well beyond a basic AST interpreter into a dual-engine policy runtime featuring the **Regorus Virtual Machine (RVM)** bytecode engine, **Lean 4 formalization of its `Value` lattice and RVM core semantics** ([PR #819, Sep 2026](https://github.com/microsoft/regorus/pulls)), **causality reporting and "assume unknown input" partial evaluation** ([Issue #604](https://github.com/microsoft/regorus/issues/604); [PR #835](https://github.com/microsoft/regorus/pulls)), and first-class polyglot FFI + `no_std` + **WebAssembly (`wasm-pack`)** embeddings.

For `developing-today/code` (`id`, `fleet`, `launchpad`), Regorus is the single strongest option **if** a subsystem must evaluate **OPA Rego** policies in-process inside a **Rust binary**, **Cloudflare Worker (Wasm)**, or **Android/JNI/Wasm client** without paying the Go runtime sidecar penalty or OPA's Wasm-compilation pipeline overhead. Conversely, for greenfield authorization where OPA/Rego compatibility is not required, **Cedar** (cleaner policy ergonomics + symbolic verification) and **SpiceDB/OpenFGA** (graph ReBAC) remain stronger defaults—especially given Regorus's active `0.15.x` OPA edge-case divergences and non-published third-party FFI package distribution model.

## 2. Architecture: Dual Engine (Interpreter + RVM), `no_std` & Polyglot FFI

1. **Dual Execution Backends (AST Interpreter + RVM Bytecode VM)**:
   - **Interpreter**: Executes parsed Rego ASTs directly with full OPA v1.2.0 test-suite validation (with explicit, documented grammar restrictions such as rejecting direct negated `=` and `:=`, requiring `not x == value`) ([`microsoft/regorus`](https://github.com/microsoft/regorus)).
   - **RVM (Regorus Virtual Machine)**: Compiles Rego policies into a compact bytecode `Program` (with JSON/binary round-trip serialization, malformed-blob validation landed in [PR #847](https://github.com/microsoft/regorus/pulls), and instance-scoped builtin policies in [PR #842](https://github.com/microsoft/regorus/pulls)). Supports both default `RunToCompletion` and experimental `Suspendable` (host-await) execution modes with preserved memory budgets ([PR #830](https://github.com/microsoft/regorus/pulls)).
2. **Confidential Computing & Granular Feature Gating**:
   - Every optional builtin group and subsystem can be enabled/disabled via Cargo features to minimize trusted computing base (TCB) size; the default example binary with all features enabled is **6.3 MB** ([`microsoft/regorus`](https://github.com/microsoft/regorus)).
   - Supports explicit **memory and execution limits** ([Issue #560](https://github.com/microsoft/regorus/issues)), optional vendored **`regorus-mimalloc`** (`v2.2.10`, `no_std`-compatible) ([Lib.rs](https://lib.rs/wasm)), and a **freestanding C (`no_std`, no libc)** binding target (`bindings/c_no_std`).
3. **Polyglot Bindings Matrix (Source-Built)**:
   - **C / C++** (`cbindgen` + `corrosion-rs` for CMake), **C freestanding** (`bindings/c_no_std`), **C#** (`csbindgen`), **Go** (CGo over C bindings), **Python** (`pyo3` + `maturin`), **Java** (`jni-rs`), **Ruby** (`magnus`), and **JavaScript / Wasm** (`wasm-pack`, `bindings/wasm`, with `Engine.clone()` and explicit `Engine.prepare()` warm-up added in [PR #722, May 2026](https://github.com/microsoft/regorus/pulls)).
   - **Operational Caveat**: Microsoft explicitly notes it **does not publish** prebuilt FFI packages to npm, PyPI, NuGet, or Maven Central to avoid operational overhead—integrators must build bindings from source in CI (e.g., NuGet publication remained an open community request in [Issue #676](https://github.com/microsoft/regorus/issues)).
4. **Lean 4 Formal Verification (Sep 2026)**:
   - In September 2026, collaborator Anand Krishnamoorthi opened [PR #819](https://github.com/microsoft/regorus/pulls) introducing a **Lean 4 formalization of the `Value` lattice and RVM core semantics**, narrowing the formal-methods gap with [AWS Cedar's Lean/SymCert verification](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md).
5. **Causality Reporting & Partial Evaluation (2026)**:
   - Unlike OPA's full AST-to-residual-Rego partial evaluator, Regorus's 2026 partial evaluation ([Issue #604](https://github.com/microsoft/regorus/issues/604); [PR #835](https://github.com/microsoft/regorus/pulls)) implements an **"Assume unknown input"** mode that evaluates rules optimistically over missing input fields, returns structured **causality reasons** and **residual queries**, and suppresses residuals whenever a complete rule resolves definitively without assumptions. A separate prototype demonstrated Rego-to-KQL compilation (`anakrish/regorus@dsl/tests/kql_codegen/cases`) for database pushdown.

## 3. Benchmarks & Performance Profile (Verified vs. Vendor Claims)

- **RVM vs. Cedar (Vendor Benchmark, 2026)**: Per the [`microsoft/regorus` README](https://github.com/microsoft/regorus), **Regorus RVM achieved 1.35–2.15x faster median authorization than Cedar** on adapted GDrive, GitHub, and TinyTodo benchmarks from Cutler et al. (*Cedar: A New Language for Expressive, Fast, Safe, and Analyzable Authorization*, 2024) across 5–50 and 100–500 entities per type.
  - *Verification note*: This is a **vendor-reported benchmark** specifically testing the **compiled RVM** (not the AST interpreter) on adapted workloads; independent third-party latency/p99 comparisons against Cedar v4.12 and Go OPA v1.23 in Wasm/Cloudflare Workers should be benchmarked on our own policy shapes before making performance-only decisions.
- **Cold-Start & Wasm Ergonomics**: Because Regorus compiles directly to Rust/Wasm without a Go garbage collector and supports `Engine.prepare()` + `Engine.clone()` ([PR #722](https://github.com/microsoft/regorus/pulls)), it avoids Go-Wasm binary bloat and per-request policy re-parsing when embedded in Cloudflare Workers or edge proxies.

## 4. Documented 2026 Failure Modes, Security Issues & OPA Divergences

A review of `microsoft/regorus` open issues and PRs through December 2026 highlights concrete operational hazards in `0.15.x` that teams must guard against before deploying Regorus as a drop-in OPA replacement:

| Issue / PR (2026) | Subsystem | Concrete Failure Mode / Divergence |
| :--- | :--- | :--- |
| [#1025 (Dec 2026)](https://github.com/microsoft/regorus/issues) | Builtins (`count()`) | `count()` on strings counted **UTF-16 code units** (`encode_utf16().count()`) instead of **Unicode code points** (`chars().count()`), diverging from OPA on non-BMP characters. |
| [#1030 (Dec 2026)](https://github.com/microsoft/regorus/issues) | Builtins | `strings.replace_n`, `sprintf`, and `yaml.is_valid` produced results differing from OPA on edge cases. |
| [#1010 (Dec 2026)](https://github.com/microsoft/regorus/issues) | Evaluator (`0.15.x`) | `MAX_NATIVE_EVALUATION_DEPTH` is hardcoded/non-configurable, breaking deeply nested rules in `0.15.x`. |
| [#932 (Nov 2026)](https://github.com/microsoft/regorus/issues) | RVM Error Semantics | RVM evaluated errors and conflicts in rule bodies to `undefined` even when strict builtin errors were enabled. |
| [#781 (Aug 2026)](https://github.com/microsoft/regorus/issues/781) | RVM Suspendable & Metadata | `Suspendable` execution mode skipped later successful bodies of partial rules (`PartialSet`/`PartialObject`); deserialized programs with missing `else_bodies` metadata silently defaulted to `false`; `json.patch` accepted non-RFC6902 escapes/indices. |
| [#706 (May 2026)](https://github.com/microsoft/regorus/issues) | Security / DoS | **Regex size-limit bypass** via `json.match_schema` and Azure RBAC `StringMatches`—critical if evaluating untrusted policies or patterns. |
| [#743 (Jun 2026)](https://github.com/microsoft/regorus/issues) | Multi-Policy Cycles | Cyclic references across multiple policies behaved differently from OPA. |

## 5. Comparison: Regorus vs. OPA v1.23, Cedar v4.12, Cerbos ePDP & SpiceDB

| Dimension | Microsoft Regorus (`0.15.x`) | Go OPA (`v1.23`) | AWS Cedar (`v4.12`) | Cerbos ePDP (Wasm) | SpiceDB / OpenFGA |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Language / Runtime** | Rust (`no_std`, Wasm, polyglot FFI) | Go (sidecar or Rego-to-Wasm) | Rust (Wasm, Android/UniFFI) | Go PDP / Wasm ePDP | Go server + DB (Postgres/Spanner) |
| **Policy Model** | OPA Rego (ABAC/PBAC/RBAC) | OPA Rego (canonical reference) | Typed ABAC/RBAC (non-Turing-complete) | YAML PBAC + query plans | Zanzibar ReBAC (relationship graph) |
| **Formal Verification** | Lean 4 `Value`/RVM formalization (Sep 2026) | None (reference test suite) | Lean 4 + SMT SymCert (mature) | Schema/test validation | Consistency tokens (ZedTokens) |
| **Partial Eval / DB Pushdown** | "Assume unknown input" causality + residuals; KQL prototype | Full residual Rego AST generation | Partial evaluation + entity slicing | Native SQL/ORM query-plan output | `LookupResources` / `LookupSubjects` |
| **Edge / Wasm / Android Fit** | Excellent (native Rust/Wasm/JNI, `no_std`, `Engine.prepare()`) | Medium (compile-time Wasm only, limited builtins) | Excellent (`cedar-policy` + Cedarling) | High (ePDP Wasm bundle) | Remote RPC (or local edge cache) |
| **Main Caveat** | `0.15.x` OPA/RVM edge-case divergences; source-built FFI | Go sidecar overhead or Wasm subset limits | No Rego compatibility; not a graph store | Commercial/enterprise features for scale | Separate stateful graph infrastructure |

## 6. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`)

1. **In-Process Rust / Wasm Rego Evaluation for `fleet` & `launchpad`**: Whenever `fleet` (Kubernetes/Talos admission or Nix/artifact policies) or `launchpad` (Cloudflare Workers edge gates) needs to reuse existing **OPA Rego** policies—such as Kubernetes Gatekeeper/Conftest rules or Azure/cloud compliance bundles—Regorus RVM compiled into Rust or Wasm eliminates the need to run a Go OPA sidecar while providing bounded memory and execution limits.
2. **Keep Cedar + Zanzibar ReBAC as Primary AuthZ Architecture for `id` and `super`**: For greenfield application-level authorization, **Cedar** (stronger static typing, mature SymCert, no Turing-complete recursion traps like `#1010`) paired with **SpiceDB/OpenFGA** (for multi-hop relationship graphs) remains cleaner than adopting Rego from scratch. Use Regorus specifically at the **OPA/Rego interoperability boundary**.
3. **Production Guardrails if Embedding Regorus (`0.15.x`)**:
   - Pin Cargo features to the minimal builtin set required (disabling `json.match_schema` / unused regex-heavy builtins until `#706` is verified fixed in your pinned revision).
   - Run differential CI tests against `opa eval` on every policy bundle to catch Rego edge-case divergences (`#1025` UTF-16 `count()`, `#1030` `sprintf`/`replace_n`, `#932` RVM strict builtin errors).
   - Stay on `RunToCompletion` mode in RVM (avoiding `Suspendable` until `#781` parity lands) and call `Engine.prepare()` once at Worker/service startup before cloning per-request evaluators (`#722`).
