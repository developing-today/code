# Open Policy Agent (OPA) v1.0–v1.23.2+ (2025–2026): Rego v1 Defaults, Wasm Compiler, Partial Evaluation & Critical 2026 Advisories

- **Slug**: `opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [OPA v1.23 Wasm & Partial Eval vs Cedar and Cerbos for Fleet & id (Starter)](./opa-v123-wasm-and-partial-eval-vs-cedar-and-cerbos-for-fleet-and-id-starter.md)
  - [Cerbos ePDP Wasm PBAC & Query Plan](./cerbos-epdp-wasm-pbac-query-plan-2026.md)
  - [SPIFFE/SPIRE Workload Identity on K8s & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)

## 1. Architecture & Policy Language (`Rego v1`)

Open Policy Agent (OPA) is a **CNCF Graduated** general-purpose policy engine (Apache-2.0, written in Go) that decouples policy decisions from application, proxy, Kubernetes, CI/CD, and AI-agent runtimes ([Open Policy Agent](https://openpolicyagent.org/)).

- **Datalog-Inspired Declarative Semantics**: Rego extends Datalog to arbitrary hierarchical JSON documents, evaluating rules against two inputs: per-request `input` JSON and out-of-band `data` JSON documents ([Policy Language Docs](https://openpolicyagent.org/docs/policy-language), [Tim Hinrichs on OPA Design](https://www.openpolicyagent.org/blog/authors/timhinrichs)).
- **Rego v1 Mandatory Defaults (OPA 1.0+)**: Released December 20, 2024 and carried through the `v1.x` series in 2025–2026, OPA 1.0 made Rego `v1` the default syntax: `if` is mandatory on all rule definitions, `contains` is mandatory for multi-value set rules, `every` and `in` keywords are built-in without imports, and strict mode (forbidding duplicate or shadowed imports) is enabled by default. Automated migration uses `opa check --v0-v1 --strict`, `opa fmt --write --v0-v1`, and the `regal lint` static analyzer ([Announcing OPA 1.0](https://openpolicyagent.org/blog/announcing-opa-1-0-a-new-standard-for-policy-as-code-a6d8427ee828)).
- **Optimization Pipeline**:
  1. **Automatic Multi-Dimensional Indexing (GA)**: OPA analyzes unordered Rego rules and builds a trie to select only applicable rules at runtime.
  2. **Partial Evaluation (GA)**: Compiles a policy against known `data` and unknown `input` into simplified residual rules, enabling policy pushdown into SQL/search data filters or constant-time specialization ([Tim Hinrichs on OPA Design](https://www.openpolicyagent.org/blog/authors/timhinrichs)).
  3. **WebAssembly (Wasm) Compiler**: `opa build` (or Go's `rego` package) compiles Rego policies to standalone `.wasm` binaries runnable in Node.js, Java, Rust/Wasmtime, browsers, or edge workers without embedding a Go runtime ([OPA Releases](https://github.com/open-policy-agent/opa/releases)).

## 2. Ecosystem & Integration Surfaces (2025–2026)

- **Envoy `ext_authz` & SPIFFE/SPIRE**: Native integration with Envoy's External Authorization API (`package envoy.http.public`) and SPIRE workload identities for zero-trust L7 service-to-service enforcement ([Open Policy Agent](https://openpolicyagent.org/)).
- **Kubernetes Admission Control**: Enforces cluster policies via validating admission webhooks (standalone OPA or Gatekeeper).
- **AI Agent Tool-Calling Guardrails**: Official 2026 OPA docs highlight fine-grained Rego policies gating which tools an AI agent may invoke and which parameters are permitted ([Open Policy Agent](https://openpolicyagent.org/)).
- **Native Language Ports**: Alongside Go SDKs and Wasm runtimes, the ecosystem expanded with **Swift OPA** for native Apple-platform policy evaluation ([Announcing OPA 1.0 / Blog Index](https://openpolicyagent.org/blog/announcing-opa-1-0-a-new-standard-for-policy-as-code-a6d8427ee828)).

## 3. Critical 2026 Correctness & Security Advisories (`v1.23.x`)

Three subtle, high-impact compiler/evaluator bugs disclosed in December 2026 (`OPA v1.23.2` / `v1.23.3`) underscore the complexity cost of Rego's full-featured compiler and partial evaluator ([OPA GitHub Releases, Dec 2026](https://github.com/open-policy-agent/opa/releases)):

1. **Wasm `json.is_valid` Cross-Request Corruption (`>= 0.37.0` through `1.23.2`)**: Wasm modules compiled from policies calling `json.is_valid` on user-controlled input could corrupt internal Wasm VM state, causing subsequent unrelated evaluations on the same instance (e.g., `opa run` with Wasm bundle, Node.js/Java SDKs) to return wrong or undefined results. Host memory is unaffected, and Rego interpreter / IR evaluators are unaffected, **but all affected Wasm bundles must be recompiled**.
2. **Partial Evaluation Multi-Entrypoint Support-Rule Collision**: Partial evaluation generates negated support rules named by internal counters (e.g., `data.partial.__not1_0_2__`). Because the optimizer reset counters per entrypoint, merging two entrypoints could silently overwrite an earlier support rule—potentially turning a **deny** into an **allow**.
3. **Interned Empty-Set Mutation Leak (`>= 0.56.0` through `1.23.1`, process-wide from `1.5.0`, fixed in `1.23.2`)**: Combining a set-valued single-value rule and a `contains` rule at the same reference where a shared/interned empty set was returned could leak mutations across evaluations, breaking `count(...) > 0`, emptiness, or membership checks in authorization/admission policies.

## 4. Design Trade-offs vs. Cedar, Cerbos & ReBAC (SpiceDB/OpenFGA)

- **Strengths**: Unmatched generality (Kubernetes admission, CI/CD, Terraform, Envoy, API authz, AI tool calls) under neutral CNCF Graduated governance, plus full Wasm compilation and partial-evaluation pushdown.
- **Weaknesses**: Rego is Turing-rich enough that it lacks **Cedar's** SMT-backed formal verification guarantees; unlike **SpiceDB/OpenFGA**, OPA stores external `data` in memory (no distributed Zanzibar relation graph or ZedToken new-enemy protection); and the December 2026 Wasm/partial-eval bugs show that compiler optimizations require strict regression testing and bundle-recompilation hygiene.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm (`opa build -t wasm`)**: Ideal for Cloudflare Workers, browser clients, and Rust hosts (`wasmtime` / `wasmer`), provided teams pin a patched OPA compiler (`>= 1.23.3` for `json.is_valid`) and track bundle-recompilation digests in CI.
- **Android / Mobile**: Either embed a lightweight Wasm runtime running compiled Rego bundles or evaluate policies in-process via Rust/JNI; unlike server-side OPA, Wasm bundles avoid shipping a Go binary on mobile while keeping offline policy evaluation deterministic.

## 6. Concrete Relevance to Our Projects (`Fleet`, `Super`, `Launchpad`, `id`)

- **`Fleet` & Talos Homelab**: Use OPA `v1.23.3+` (with Rego `v1` strict mode + `regal lint`) for Kubernetes admission control and Envoy/Cilium Gateway API `ext_authz` paired with SPIFFE IDs, while keeping relationship graphs in SpiceDB/OpenFGA.
- **`Super` & AI Agent Tool Guardrails**: Rego `v1` policies offer a clean, auditable layer for constraining agent tool calls and parameter shapes, emitting replayable decision logs.
- **`id` & Cloudflare Edge**: Wasm-compiled Rego bundles can run at Cloudflare Workers edge or inside `id` peers, but **must** enforce a CI policy requiring recompilation whenever OPA compiler advisories land (and compare bundle size/latency against `cedar-policy` Rust native/Wasm).

## 7. Primary Citations & Links

1. [Open Policy Agent Official Homepage](https://openpolicyagent.org/)
2. [Announcing OPA 1.0: A New Standard for Policy as Code (Dec 2024)](https://openpolicyagent.org/blog/announcing-opa-1-0-a-new-standard-for-policy-as-code-a6d8427ee828)
3. [OPA Policy Language Documentation (Rego v1)](https://openpolicyagent.org/docs/policy-language)
4. [open-policy-agent/opa GitHub Releases (`v1.23.x` Dec 2026 Advisories)](https://github.com/open-policy-agent/opa/releases)
5. [Tim Hinrichs — OPA Architecture, Indexing, Partial Evaluation & Wasm](https://www.openpolicyagent.org/blog/authors/timhinrichs)
