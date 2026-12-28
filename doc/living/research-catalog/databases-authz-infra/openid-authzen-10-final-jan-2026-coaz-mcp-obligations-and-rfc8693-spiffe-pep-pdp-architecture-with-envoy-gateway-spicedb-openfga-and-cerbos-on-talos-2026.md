# OpenID AuthZEN 1.0 Final Specification (Jan 2026), Obligations, `COAZ-MCP`, and OAuth `RFC 8693` / SPIFFE PEP-PDP Architecture with Envoy Gateway, SpiceDB, OpenFGA, and Cerbos on Talos

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`Refs #20785`)
- **Scope**: **OpenID AuthZEN Authorization API `1.0` Final Specification** (Jan 11–12, 2026), active 2026 **Obligations** & **`COAZ-MCP`** drafts, **two-layer API Gateway + service PEP** enforcement (`Envoy Gateway` `ext_authz`), **OAuth `RFC 8693` Token Exchange + `draft-ietf-oauth-spiffe-client-auth`**, and late-2026 **Zanzibar / ReBAC & ABAC PDP trade-offs** (`SpiceDB`, `OpenFGA`, `Cerbos`, `OPA`, `Cedar`, `Permify`) for `developing-today/code` (`id`, `fleet`, `launchpad`, Talos/Kubernetes).

## 1. Executive Summary

On **January 12, 2026**, the OpenID Foundation membership approved **AuthZEN Authorization API `1.0`** as a **Final Specification**, establishing the first widely adopted, policy-language-neutral JSON-over-HTTPS contract between **Policy Enforcement Points (PEPs)** (API gateways, services, IdPs) and **Policy Decision Points (PDPs)** (ReBAC/Zanzibar, ABAC, Cedar, Rego/OPA) ([OpenID AuthZEN 1.0 Spec](https://openid.net/specs/authorization-api-1_0.html); [AuthZEN Guide](https://authzen.guide/)).

Three concrete architectural realities define AuthZEN adoption in late 2026:

1. **Decoupling the Wire Contract from the Engine—Without Hiding Consistency Semantics**: AuthZEN standardizes **Access Evaluation** (single check), **Access Evaluations** (boxcarred batch checks with `execute_all`, `deny_on_first_deny` (`&&`), and `permit_on_first_permit` (`||`) short-circuiting), **Search APIs** (Resource, Subject, and Action search), and **`/.well-known/authzen-configuration`** discovery. However, AuthZEN intentionally leaves **policy language, relationship storage, and Zanzibar consistency tokens (`ZedTokens`) out of band**—meaning switching PDPs behind AuthZEN eliminates proprietary PEP client lock-in, but does **not** eliminate dual-write synchronization or read-after-write consistency design.
2. **Two-Layer PEP Pattern (Gateway Medium-Grained + Service Fine-Grained)**: As formalized in the OpenID AuthZEN API Gateway Interop specification ([AuthZEN Interop](https://authzen-interop.net/docs/scenarios/api-gateway/)), an edge proxy such as **Envoy Gateway (`ext_authz`)** performs **medium-grained (functional/route) authorization** (`can subject invoke HTTP method on route`), while the **application service** performs **fine-grained object/ReBAC authorization** where entity ownership, database state, and Zanzibar consistency tokens live. When requests cross microservice hops, **OAuth `RFC 8693` Token Exchange** paired with **`draft-ietf-oauth-spiffe-client-auth`** ([IETF OAuth Roadmap Apr 2026](https://datatracker.ietf.org/doc/draft-chen-oauth-roadmap/00/)) binds workload identity (SPIFFE/SPIRE) and delegated user claims before populating `subject.properties` in AuthZEN calls.
3. **2026 Follow-On Drafts (`Obligations` & `COAZ-MCP`) and PDP Governance Shifts**: Beyond `1.0` Final, the AuthZEN Working Group is drafting an **Obligations specification** (normative Obligation Types + PDP/PEP capability negotiation) and **`COAZ` / `COAZ-MCP`** (mapping **Model Context Protocol JSON-RPC** messages directly into AuthZEN subject-action-resource-context payloads) ([OpenID AuthZEN Specs](https://openid.net/wg/authzen/specifications/); [AuthZEN Guide](https://authzen.guide/)). Meanwhile, among Zanzibar PDPs in late 2026, **OpenFGA** reached **CNCF Incubating** (Oct 28, 2025, Apache-2.0), **SpiceDB** remains the gold standard for per-request Zanzibar **new-enemy** consistency (with CockroachDB `fully_consistent` caveats), and **Permify** exhibited repeated license churn (reverting to **AGPL-3.0** in May 2025) ([Zanzibar Implementations Late 2026](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf)).

## 2. OpenID AuthZEN Authorization API 1.0 Final Specification

### 2.1 Core Data Model & Discovery

- **Discovery (`/.well-known/authzen-configuration`)**: PDPs publish metadata advertising `policy_decision_point`, `access_evaluation_endpoint`, `access_evaluations_endpoint`, and Search endpoints so PEPs configure dynamically without hardcoded URLs ([AuthZEN Guide](https://authzen.guide/)).
- **Four-Tuple Request**: Every evaluation passes `subject` (`type`, `id`, optional `properties`), `action` (`name`, optional `properties`), `resource` (`type`, `id`, optional `properties`), and optional `context` (time, IP, request metadata, or consistency hints).
- **Response Contract**: Returns `{ "decision": true | false, "context": { ... } }`, where `context` may carry reason codes or structured obligations.
- **Transport & Authentication**: Normative **HTTPS/JSON** binding (Section 10); gRPC profiles are deferred to future profiles. PEP-to-PDP authentication is out of scope, with **OAuth 2.0 (`RFC 6749`)** recommended (and mTLS/SPIFFE common inside Kubernetes clusters) ([OpenID AuthZEN 1.0 Spec](https://openid.net/specs/authorization-api-1_0.html)).

### 2.2 Endpoints & Evaluation Semantics

| Spec Section | Endpoint / Capability | Operational Use Case |
| --- | --- | --- |
| **Section 6** | **Access Evaluation API** | Single fine-grained decision (*"Can Alice view document #123 right now?"*). |
| **Section 7** | **Access Evaluations API (Boxcarred Batch)** | Multiple checks in one HTTPS call with 3 normative semantics: **`execute_all`** (parallel, returns every result), **`deny_on_first_deny`** (`&&` short-circuit on false/error), and **`permit_on_first_permit`** (`||` short-circuit on true). Essential for UI list rendering and composite mutations. |
| **Section 8** | **Resource / Subject / Action Search APIs** | Reverse/list queries (*"Which documents can Alice view?"*, *"Who can view document #123?"*, *"What actions can Alice perform on #123?"*). Replaces ad-hoc SQL permission joins when backed by Zanzibar/ReBAC indices. |
| **2026 Draft** | **Obligations Specification** | Defines Obligation object model, PEP compliance semantics (fail-closed if PEP cannot fulfill a mandatory obligation), normative Obligation Types, and PDP/PEP negotiation ([OpenID AuthZEN Specs](https://openid.net/wg/authzen/specifications/)). |
| **2026 Draft** | **`COAZ` & `COAZ-MCP`** | Maps external protocols—specifically **Model Context Protocol (MCP) JSON-RPC** tool/resource invocations—into AuthZEN subject-action-resource-context evaluations ([AuthZEN Guide](https://authzen.guide/)). |

## 3. Two-Layer PEP-PDP Architecture: Envoy Gateway, `RFC 8693` & SPIFFE on Talos

1. **Layer 1 — Edge / Gateway PEP (Medium-Grained Functional AuthZ)**:
   - **Envoy Gateway** (`ext_authz`) validates the inbound JWT/OIDC token (issued by Kanidm or Keycloak), extracts identity claims into `subject.properties`, and calls the AuthZEN PDP (or a thin Rust/Go `ext_authz`-to-AuthZEN sidecar) to verify **route-level permissions** (`HTTP method` + `route`). This blocks unauthorized traffic before it hits backend workloads without requiring the gateway to query application databases ([AuthZEN Interop](https://authzen-interop.net/docs/scenarios/api-gateway/)).
2. **Layer 2 — Service / Application PEP (Fine-Grained Object & ReBAC AuthZ)**:
   - Backend services (`fleet`, `id`, `launchpad`) invoke the PDP's **Access Evaluation**, **Boxcarred Evaluations**, or **Resource Search** endpoints with entity IDs, ownership metadata, and Zanzibar consistency tokens.
   - **Hot-Path Latency Rule (Verified Dec 2026)**: If an authorization check sits inside a single-digit-millisecond hot path, an **in-process library or local sidecar** (e.g., embedded **Cedar** / **OPA Wasm** / local **Cerbos** sidecar) beats a remote network hop regardless of PDP engine ([Open Source Authorization 2026](https://startwithidentity.com/articles/top-7-open-source-authorization-tools/)).
3. **East-West Delegation (`RFC 8693` Token Exchange + SPIFFE)**:
   - When Service A acts on behalf of User X calling Service B, **OAuth `RFC 8693` Token Exchange** swaps the incoming user token + Service A's **SPIFFE SVID** (`draft-ietf-oauth-spiffe-client-auth`) for a down-scoped, audience-restricted token carrying both actor (`act`) and subject (`sub`) claims—preventing confused-deputy privilege escalation across `fleet` microservices on Talos Kubernetes.

## 4. Late-2026 PDP Engine Comparison Behind AuthZEN

| Engine | Model & Governance | Verified 2025–2026 Strengths | Critical Gotchas & Trade-Offs |
| --- | --- | --- | --- |
| **AuthZed SpiceDB** | Zanzibar ReBAC; Apache-2.0 core + AuthZed Dedicated | Closest to Zanzibar **new-enemy / ZedToken** consistency; cleanly separates stored `relation` from computed `permission`; conditional permissionship returns missing caveat fields ([DEV Late 2026](https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf)). | On CockroachDB, `fully_consistent` does **not** guarantee read-after-write; precomputed group index & Event Streams require AuthZed Dedicated; operational DB tuning needed. |
| **OpenFGA** | Zanzibar ReBAC; **CNCF Incubating** (Oct 28, 2025), Apache-2.0 | Neutral foundation governance (vendor exit safe); clean DSL & developer tooling; native AuthZEN support. | Default `--datastore-engine` is **`memory`** (data lost on restart unless PostgreSQL/MySQL/SQLite configured); missing caveat fields error out rather than returning conditional hints. |
| **Cerbos** | Stateless ABAC/RBAC (YAML); Apache-2.0 | Horizontally scalable stateless sidecar; zero dual-write relationship store; recognized in Gartner 2026 Hype Cycle AuthZEN category ([Cerbos Oct 2026](https://www.cerbos.dev/blog/spicedb-alternatives)). | Not a Zanzibar relationship store—caller must supply attributes/graph facts. |
| **OPA / Rego (`v1.x`)** | General-purpose policy (Rego + Wasm); **CNCF Graduated** | Spans K8s admission + app AuthZ; Wasm compilation & partial evaluation. | Steep Rego learning curve; awkward for deep ReBAC graphs; no clear commercial steward since 2025 ([Open Source AuthZ 2026](https://startwithidentity.com/articles/top-7-open-source-authorization-tools/)). |
| **Permify / Ory Keto / Oso** | ReBAC / Mixed | Keto integrates tightly with Ory Kratos/Hydra. | **Permify** changed its `LICENSE` 5 times, reverting to **AGPL-3.0** (May 12, 2025); **Oso** open-source library deprecated (Dec 2023; hosted Oso Cloud only). |

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`, Talos)

1. **Standardize Internal PEP Clients on AuthZEN `1.0` JSON Schema**: Build a single lightweight Rust `authzen-client` crate for `fleet` and `launchpad` supporting `/.well-known/authzen-configuration`, Section 6 single checks, Section 7 boxcarred evaluations (`execute_all` / `deny_on_first_deny`), and Section 8 Resource Search—so `fleet` can run **OpenFGA** (Apache-2.0, CNCF Incubating) or **SpiceDB** (when strict Zanzibar new-enemy consistency is mandatory) behind the same client contract.
2. **Adopt Two-Layer Enforcement on Talos Kubernetes**: Put **Envoy Gateway `ext_authz`** at the edge for medium-grained route enforcement (backed by Kanidm OIDC + SPIFFE mTLS) and keep fine-grained object checks inside `fleet` / `id` services where entity ownership and consistency tokens are known.
3. **Fail Closed on Conditional/Error Responses & Explicit Datastores**: Never rely on OpenFGA's default `memory` datastore in Talos manifests (pin CloudNativePG PostgreSQL), and explicitly handle SpiceDB's conditional permissionship vs. OpenFGA errors so both fail closed by design, not by accident.
4. **Track `COAZ-MCP` for Agentic Tool Authorization**: As `id` and `launchpad` expose MCP servers to AI agents, `COAZ-MCP` provides a clean standards-track blueprint for mapping every MCP tool/resource call directly into an AuthZEN `1.0` PDP check with auditable obligations.

## 6. Related Research Catalog Entries

- [AuthZed SpiceDB Materialize & OpenFGA AuthZEN (2026 Refresh)](./authzed-spicedb-materialize-and-openfga-authzen-2026-refresh.md)
- [Envoy Gateway `1.6`–`1.9.1` & AI Gateway (2025–2026): CVE-2026-47775, SDS Timeout, `ext_authz`, and Policy Merging vs. Cilium & Istio on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [Kanidm `1.5`–`1.12` (2025–2026): Rust IAM, OpenSSL Removal, `aws-lc-rs`, `RFC 8693` OIDC, and TPM `unixd`](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)
- [Cedar Policy `v4`–`v4.12` (2025–2026): CNCF Sandbox, Cedarling Wasm/Android, SymCert, and Hybrid ReBAC vs. OPA & SpiceDB](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
- [`cert-manager` `v1.22` & `csi-driver-spiffe` vs. SPIRE on Talos Kubernetes for `fleet` and `launchpad`](./cert-manager-v122-and-csi-driver-spiffe-vs-spire-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)
- [OPA `v1`–`v1.23`: Rego v1, Wasm Compiler, Partial Eval, and 2026 Advisories](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)

## 7. Primary Sources

| Source | Focus | URL |
| --- | --- | --- |
| OpenID Foundation (`authorization-api-1_0.html`, Jan 11, 2026) | AuthZEN Authorization API `1.0` Final Specification (Sections 6, 7, 8, 10) | https://openid.net/specs/authorization-api-1_0.html |
| OpenID Foundation AuthZEN WG | Final Specifications, Obligations draft, draft history (`00`–`03`) | https://openid.net/wg/authzen/specifications/ |
| AuthZEN Guide (Nov 3, 2026) | `/.well-known/authzen-configuration`, `COAZ` & `COAZ-MCP`, RAR + AuthZEN | https://authzen.guide/ |
| OpenID AuthZEN Interop | API Gateway medium-grained vs. App fine-grained two-layer PEP payload spec | https://authzen-interop.net/docs/scenarios/api-gateway/ |
| IETF Datatracker (`draft-chen-oauth-roadmap-00`, Apr 30, 2026) | OAuth `2.0` Roadmap: `RFC 8693` Token Exchange & `draft-ietf-oauth-spiffe-client-auth` | https://datatracker.ietf.org/doc/draft-chen-oauth-roadmap/00/ |
| DEV Community (Nov 14, 2026) | Zanzibar implementations compared: SpiceDB, OpenFGA (CNCF Incubating), Permify AGPL-3.0 churn, CockroachDB gotcha | https://dev.to/kanywst/zanzibar-implementations-compared-late-2026-spicedb-openfga-permify-keto-topaz-warrant-43nf |
| Start With Identity (Dec 1, 2026) | Top 7 open-source AuthZ tools (2026): OpenFGA, SpiceDB, OPA, Cerbos, Keto, Casbin, Oso | https://startwithidentity.com/articles/top-7-open-source-authorization-tools/ |
| Cerbos Blog (Oct 11, 2026) | SpiceDB alternatives, dual-write sync trade-offs, Gartner 2026 AuthZEN category | https://www.cerbos.dev/blog/spicedb-alternatives |
