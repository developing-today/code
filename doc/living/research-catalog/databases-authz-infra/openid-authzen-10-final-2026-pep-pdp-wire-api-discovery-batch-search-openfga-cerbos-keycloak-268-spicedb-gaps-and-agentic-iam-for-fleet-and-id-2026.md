# OpenID AuthZEN Authorization API `1.0` Final (Jan 2026): Normative PEP–PDP Wire Protocol, Discovery, Batch & Search APIs, Zanzibar/ReBAC Gaps, and Agentic IAM for `Fleet`, `Super`, and `id`

- **Category**: Databases, AuthZ & Infra — Fine-Grained Authorization Standards, PEP/PDP Interoperability, Zanzibar/ReBAC Boundaries, and Agentic IAM
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: `Fleet`, `Super`, `Launchpad`, `id`, Research Library (`#20785`)
- **Primary Upstream**: [OpenID AuthZEN Authorization API `1.0` Final Specification (Jan 11–12, 2026)](https://openid.net/specs/authorization-api-1_0.html), [OpenFGA AuthZEN Experimental Docs](https://openfga.dev/docs/interacting/authzen), [IETF 127 WIMSE — OpenID AuthZEN and OAuth](https://datatracker.ietf.org/meeting/127/materials/slides-127-wimse-sessb-openid-authzen-oauth-01)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Relevance to `developing-today/code`

On **January 11–12, 2026**, the OpenID Foundation finalized **AuthZEN Authorization API `1.0`**—the first widely backed, vendor-neutral REST/JSON standard decoupling **Policy Enforcement Points (PEPs)** (API gateways, Envoy filters, microservices, MCP tool wrappers) from **Policy Decision Points (PDPs)** (SpiceDB, OpenFGA, Cerbos, OPA, Cedar, Topaz, Keycloak). AuthZEN deliberately standardizes **only the wire contract** (`Subject`, `Action`, `Resource`, `Context` -> `Decision` or Search results) and leaves policy language, data storage, and authentication out of scope.

For `developing-today/code`, AuthZEN `1.0` is immediately relevant as the **common PEP interface** across `Fleet` gateways, `Super`/`Launchpad` APIs, and MCP/agentic tool brokers—letting services switch or layer PBAC/ABAC engines (Cerbos, Cedar, OPA) and ReBAC engines (OpenFGA, SpiceDB) without rewriting every enforcement middleware. However, a close reading of the normative specification and late-2026 implementations exposes **three critical Zanzibar/ReBAC gaps** (no standard consistency/ZedToken field, no standard contextual tuples, and non-atomic search pagination) that dictate a hybrid adoption strategy rather than blind replacement of native ReBAC APIs.

## 2. Normative Protocol Architecture (`Authorization API 1.0`)

Primary source: [OpenID Authorization API `1.0` Final](https://openid.net/specs/authorization-api-1_0.html) (Editors: O. Gazitt / Aserto, D. Brossard / Axiomatics, A. Tulshibagwale / SGNL).

### 2.1 Information Model (Section 5)

Every evaluation revolves around five JSON objects adhering to **I-JSON (`RFC 7493`)** (UTF-8 without unpaired surrogates, integers within IEEE 754 double precision, unique member names, and omitting `null` properties):

- **`subject`** (`REQUIRED`): `{ "type": "<string>", "id": "<string>", "properties": { ... } }`
- **`resource`** (`REQUIRED`): `{ "type": "<string>", "id": "<string>", "properties": { ... } }`
- **`action`** (`REQUIRED`): `{ "name": "<string>", "properties": { ... } }`
- **`context`** (`OPTIONAL`): Arbitrary environment object (time, IP, PEP capabilities, schema URI, or agent delegation context).
- **`decision`** (`REQUIRED` in response): Boolean `true` (permit) or `false` (deny), plus optional `context` carrying structured reasons (`reason_admin`/`reason_user`), obligations/advice, or step-up authentication hints (`acr_values`/`amr_values`).

### 2.2 The Five Normative HTTPS Endpoints & Discovery (Sections 6–10)

All API calls use `HTTPS POST` with `Content-Type: application/json`, optional `X-Request-ID` correlation echoed by the PDP, and **strictly separate transport errors (`400`/`401`/`403`/`500`) from policy denials (`200 OK` with `{"decision": false}`)**.

| API Endpoint                        | Default Path                             | Metadata Key                               | Purpose & Key Semantics                                                                                                                                                                                                                                                                                |
| :---------------------------------- | :--------------------------------------- | :----------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **PDP Discovery**                   | `GET /.well-known/authzen-configuration` | _(root discovery)_                         | Publishes `policy_decision_point` (exact-match mix-up defense), endpoint URLs, IANA `authzen` capability URNs, and optional JWS `signed_metadata` (JWT, RFC 7515/7519) taking precedence over unsigned JSON. Supports multi-tenant path suffixes (e.g., `/.well-known/authzen-configuration/tenant1`). |
| **Access Evaluation**               | `POST /access/v1/evaluation`             | `access_evaluation_endpoint` (`REQUIRED`)  | Single `(subject, action, resource, context)` -> `{"decision": true                                                                                                                                                                                                                                    | false, "context": {...}}`. |
| **Access Evaluations (Boxcarring)** | `POST /access/v1/evaluations`            | `access_evaluations_endpoint` (`OPTIONAL`) | Batches multiple evaluations with top-level default inheritance (`subject`/`action`/`resource`/`context` overridden per item) and `options.evaluations_semantic`: `execute_all` (default), `deny_on_first_deny` (`&&` short-circuit), or `permit_on_first_permit` (`                                   |                            | ` short-circuit). Per-item failures fail closed (`"decision": false`). |
| **Subject Search**                  | `POST /access/v1/search/subject`         | `search_subject_endpoint` (`OPTIONAL`)     | Omits `subject.id`; returns authorized subjects for `(action, resource)` with opaque cursor pagination (`page.token`, `page.limit`, `page.next_token == ""` termination).                                                                                                                              |
| **Resource Search**                 | `POST /access/v1/search/resource`        | `search_resource_endpoint` (`OPTIONAL`)    | Omits `resource.id`; returns authorized resources for `(subject, action)`.                                                                                                                                                                                                                             |
| **Action Search**                   | `POST /access/v1/search/action`          | `search_action_endpoint` (`OPTIONAL`)      | Omits `action` key; returns authorized actions for `(subject, resource)`.                                                                                                                                                                                                                              |

### 2.3 Security & Trust Boundaries (Section 11)

- **PEP Authentication**: Out of scope in the core spec; OAuth 2.0 (`RFC 6749`), mTLS, or API keys are expected so unauthenticated callers cannot probe internal policy logic (`401` + `WWW-Authenticate` on failure).
- **PDP Trusts the PEP**: Because the PEP enforces the decision, the PDP assumes PEP-supplied attributes are authentic; untrusted browser/mobile clients must **never** call an AuthZEN PDP directly without a trusted PEP or signed token boundary.
- **Response Integrity Across Intermediaries**: TLS protects hop-by-hop transport; Section 11.6 notes that PDPs may digitally sign responses when proxies/gateways sit between PEP and PDP.

## 3. Late-2026 Implementation Landscape & Zanzibar/ReBAC Gaps

Primary sources: [OpenFGA AuthZEN Docs (Sep 28, 2026)](https://openfga.dev/docs/interacting/authzen), [Cerbos vs. SpiceDB (Oct 10, 2026)](https://www.cerbos.dev/blog/cerbos-vs-spicedb), [Keycloak `26.7`/`26.8` AuthZEN Analysis (Oct 1, 2026)](https://skycloak.io/blog/keycloak-authzen-pdp-openid-authorization-api/), and [`awesome-authorization`](https://github.com/kanywst/awesome-authorization).

| Engine / PDP                    | AuthZEN `1.0` Status (Late 2026)                                         | Activation / Auth Model                                                               | Notable Strengths & Limitations                                                                                                                                                                  |
| :------------------------------ | :----------------------------------------------------------------------- | :------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Cerbos**                      | **Supported** (native PDP API)                                           | Stateless sidecar/service/Wasm ePDP; native AuthZEN endpoint.                         | Strong fit for ABAC/PBAC + gateway integration; no authorization datastore to operate.                                                                                                           |
| **OpenFGA**                     | **Experimental** (`--experimentals=authzen`)                             | Requires canonical base URL for discovery; native OAuth/preshared key auth.           | Explicitly documents two spec gaps: requires vendor header `Openfga-Authorization-Model-Id` to pin model versions, and **cannot express Contextual Tuples** over AuthZEN (must call native API). |
| **Keycloak (`26.7` -> `26.8`)** | **Experimental** (`--features=authzen`)                                  | Fronts existing UMA/Authorization Services per realm; supports all 3 batch semantics. | **Breaking auth shift in `26.8.0`**: user access tokens accepted in `26.7` are rejected in `26.8+`; PEPs must use a confidential authorization-enabled client credentials grant.                 |
| **Topaz**                       | **Supported** (evaluation API)                                           | Hybrid OPA + Zanzibar directory authorizer.                                           | Bridges Rego policies and directory relationships behind one AuthZEN interface.                                                                                                                  |
| **SpiceDB (AuthZed)**           | **Not natively supported** (as of Nov 2026 docs)                         | Native gRPC & HTTP APIs only (Envoy `ext_authz` also remains an open request).        | Requires a thin PEP-side adapter to speak AuthZEN; native API still mandatory for ZedTokens, caveats, and streaming `LookupResources`.                                                           |
| **OPA / Cedar**                 | Via thin adapter / vendor wrappers (e.g., Permit.io PDP, custom sidecar) | Native Rego/Cedar APIs or embedded Wasm/Rust libraries.                               | Embedding Cedar (`cedarling`) or OPA Wasm in-process avoids network hops entirely when latency <1 ms is required.                                                                                |

### 3.1 Three Structural Failure Modes for Zanzibar/ReBAC & High-Scale Systems

1. **No standard Zanzibar consistency token ("New Enemy" risk)**: AuthZEN `1.0` defines no normative header or field for SpiceDB `ZedToken` / Zanzibar `zookie` snapshots. Calling a ReBAC PDP over vanilla AuthZEN without a registered capability extension or vendor header forces either slower `fully_consistent` reads on every check or risks stale-cache authorization after a permission revocation.
2. **No contextual tuples or partial-evaluation query plans**: AuthZEN answers boolean decisions or enumerated entity IDs (`search/resource`), not SQL `WHERE`-clause filter pushdowns (like Cerbos `PlanResources` or OPA Partial Eval). Enumerating `100,000` permitted resource IDs over paginated JSON to filter a database query is an anti-pattern—and Section 8.2 explicitly warns that **AuthZEN search pagination is non-atomic**, so concurrent writes can duplicate or skip items across pages.
3. **JSON/HTTPS serialization overhead on hot paths**: For sub-millisecond in-cluster checks (e.g., `Fleet` internal RPCs or `id` local-first checks), HTTPS+JSON adds noticeable latency and allocation overhead compared to SpiceDB gRPC, embedded Cedar/OPA Wasm, or offline capability tokens (Biscuit/UCAN/Meadowcap).

## 4. Emerging Frontier: AuthZEN `1.0` in Agentic IAM, OAuth & MCP (Late 2026)

In late 2026 (highlighted at **IETF 127 WIMSE**, Nov 2026, and in MCP authorization labs), AuthZEN `1.0` has rapidly become the glue between **workload/agent identity** and **runtime tool authorization**:

- **IETF WIMSE + OAuth `RFC 8693` + AuthZEN composition**: Instead of inventing a new agent authorization protocol, drafts compose **SPIFFE/WIMSE** (workload identity), **OAuth 2.1 / `RFC 8693` Token Exchange** (delegation), **Transaction Tokens**, and **AuthZEN `1.0`** (runtime policy evaluation).
- **Real-world delegation broker blueprint**: [Zalando Incubator's `agentic-identity-broker` (`#289`, Oct 2026)](https://github.com/zalando-incubator/agentic-identity-broker/issues/289) implements `GET /.well-known/authzen-configuration` and `POST /access/v1/evaluation` where `subject.type = "urn:ietf:params:oauth:token-type:jwt"`, `action.name = "urn:ietf:params:oauth:grant-type:token-exchange"`, `resource.type = "protected_resource"`, and `context.agent` anchors the acting AI agent—returning effective scopes and `Cache-Control: private, max-age=min(60, ttl)` on permit or `consent_url` on deny.
- **MCP PEP wrappers**: Wrapping Model Context Protocol (MCP) tool invocations in a thin AuthZEN PEP lets teams enforce Zero Standing Permissions, per-tool risk tiers, and centralized decision logs regardless of whether the backing PDP is OPA, Cedar, Cerbos, or OpenFGA.

## 5. Concrete Relevance & Recommendations for `developing-today/code`

1. **Adopt AuthZEN `1.0` at the `Fleet` / `Launchpad` edge & MCP tool gateway**: Use `POST /access/v1/evaluation` and `POST /access/v1/evaluations` (`deny_on_first_deny`) as the standard PEP contract for edge gateways (Cilium/Envoy external authz adapters) and agentic/MCP tool brokers so backing PDPs can evolve without touching service middleware.
2. **Keep native gRPC/embedded APIs for ReBAC consistency & SQL pushdown**: When `Super` or `Fleet` needs SpiceDB `ZedToken` consistency, OpenFGA contextual tuples, or Cerbos/OPA SQL query-plan pushdown for large list views, call the engine's native API (or pass explicit consistency extensions) rather than forcing `10k+`-row `search/resource` pagination over AuthZEN.
3. **Never expose AuthZEN PDPs to untrusted `id` clients**: For `id` local-first/P2P authorization on Android and Wasm, stick to offline-verifiable capabilities (Meadowcap/UCAN/Biscuit) or embedded Cedar (`cedarling` Wasm); reserve AuthZEN for server-side PEP-to-PDP calls authenticated via SPIFFE mTLS or OAuth 2.0 confidential client credentials (mirroring Keycloak `26.8`'s hardened posture).
4. **Enforce `X-Request-ID` & `200 OK` vs. `4xx/5xx` fail-closed tests**: In any Rust/Go PEP client written for `Fleet`, treat any non-`200` status, malformed JSON, or unrecognized mandatory `context` obligation as an automatic fail-closed deny (`false`).

## 6. Related Research Catalog Entries

- [Zanzibar & ReBAC (Late 2026): SpiceDB `1.57.1`, OpenFGA `1.22.1`, Permify `1.7.6`, Ory Keto `26.2.0` & Postgres FDW](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
- [SpiceDB `1.56.2`: Security, Embedded Mode, Materialize GA & Spanner/CRDB Fixes](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)
- [OpenFGA (CNCF Incubating, 2025–2026): Zanzibar ReBAC, AuthZEN Standard, Rust SDK Roadmap & SpiceDB Comparison](./openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md)
- [Cedar Policy `v4` to `v4.12` (2025–2026): CNCF Sandbox, Cedarling Wasm/Android, SymCert & Hybrid ReBAC vs. OPA/SpiceDB](./cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
- [Cerbos ePDP: Wasm PBAC & Query Plan Pushdown](./cerbos-epdp-wasm-pbac-query-plan-2026.md)
- [OPA `v1` to `v1.23`: Rego v1, Wasm Compiler, Partial Eval & 2026 Advisories](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
- [Kanidm `1.12` OIDC + SpiceDB/OpenFGA & SPIFFE Auth Boundary for Fleet & Homelab](./kanidm-112-oidc-plus-spicedb-openfga-and-spiffe-auth-boundary-for-fleet-and-homelab-2026.md)

## 7. Primary Sources

1. [OpenID Foundation — Authorization API `1.0` Final Specification (Published Jan 11, 2026)](https://openid.net/specs/authorization-api-1_0.html)
2. [OpenFGA Documentation — AuthZEN API (Experimental) (Sep 28, 2026)](https://openfga.dev/docs/interacting/authzen)
3. [IETF 127 WIMSE Session B — OpenID AuthZEN and OAuth Slides (Nov 18, 2026)](https://datatracker.ietf.org/meeting/127/materials/slides-127-wimse-sessb-openid-authzen-oauth-01)
4. [Zalando Incubator `agentic-identity-broker` Issue `#289` — Broker AuthZEN Access Evaluation Endpoint (Oct 26, 2026)](https://github.com/zalando-incubator/agentic-identity-broker/issues/289)
5. [Cerbos — Cerbos vs. SpiceDB & AuthZEN Support (Oct 10, 2026)](https://www.cerbos.dev/blog/cerbos-vs-spicedb)
6. [Keycloak `26.7.0` Release Notes (Jul 9, 2026)](https://www.keycloak.org/2026/07/keycloak-2670-released)
7. [Skycloak — Keycloak `26.7`–`26.8` as an AuthZEN Policy Decision Point (Oct 1, 2026)](https://skycloak.io/blog/keycloak-authzen-pdp-openid-authorization-api/)
8. [Janssen Server Documentation — Access Evaluation & `/.well-known/authzen-configuration`](https://docs.jans.io/head/janssen-server/auth-server/endpoints/access-evaluation/)
9. [`kanywst/awesome-authorization` — AuthZEN `1.0` & Agentic IAM Curated Index](https://github.com/kanywst/awesome-authorization)
