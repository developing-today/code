# IETF WIMSE (2025–2026) & GNAP (RFC 9635 / RFC 9767): Workload Identity Tokens, HTTP Message Signatures, AIMS & Resource Server Chaining vs. SPIFFE and UCAN 1.0 for `id` and `fleet`

- **Status**: Researched (2026-12-27)
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Program Alignment**: Research Library (`Refs #20785`), `pkgs/id` (cryptographic identity & delegation), `fleet` (workload-to-workload authn/authz & agentic workflows)
- **Standards Covered**: IETF WIMSE (`draft-ietf-wimse-*` Nov–Dec 2026), RFC 9635 (GNAP Core), RFC 9767 (GNAP RS Connections), RFC 9421 (HTTP Message Signatures)
- **Next Refresh**: 2027-06-27

## 1. Executive Summary & Verdict for `id` and `fleet`

Two IETF standardization tracks now define the modern post-bearer-token landscape for service-to-service, multi-system, and AI-agent authorization:

1. **IETF WIMSE (Workload Identity in Multi-System Environments, late 2026)**: Standardizes how software workloads authenticate across trust boundaries without static API keys or bearer tokens. As of **December 2026**, WIMSE has **zero published RFCs yet**, but two documents have reached IESG evaluation (`draft-ietf-wimse-http-signature-09` and `draft-ietf-wimse-workload-identity-practices-09`), backed by modular WG drafts for **Workload Identity Tokens (WIT)** (`application/wit+jwt`), **Workload Proof Tokens (WPT)**, **Workload Identity Certificates (WIC)**, `wimse://` (and `spiffe://`-compatible) identifiers, and **AIMS** (`draft-ietf-wimse-aims-01`, AI Identity Management System).
2. **IETF GNAP (Concluded WG — Proposed Standards `RFC 9635` & `RFC 9767`)**: Unlike WIMSE, GNAP's core specifications are **published Proposed Standard RFCs**—`RFC 9635` (Oct 2024, core JSON grant negotiation with mandatory proof-of-possession key binding) and **`RFC 9767`** (Apr 22, 2025, loosely coupled AS-to-RS introspection, structured access tokens, and **chained RS downstream token derivation**), with fresh Dec 2026 individual drafts (`draft-mithran-gnap-agent-operations-02`) extending GNAP to task-bound AI agents.

**Verdict for `developing-today/code` (`id`, `fleet`, `launchpad`)**:

- **For `fleet` service-to-service identity**: Keep **SPIFFE/SPIRE** (or `cert-manager` CSI SPIFFE) as the operational workload identity foundation—WIMSE explicitly builds on `spiffe://` URIs rather than replacing them—and adopt WIMSE's **`WIT` + RFC 9421 HTTP Message Signatures** pattern once `draft-ietf-wimse-http-signature` clears RFC publication for HTTP calls crossing L7 proxies/gateways where mTLS terminates.
- **For `id` decentralized/offline delegation**: Keep **UCAN 1.0 / Meadowcap / Biscuit** for offline-verifiable, peer-to-peer capability attenuation; neither WIMSE nor GNAP replaces offline P2P capability chains because both assume an online Trust Domain CA or Authorization Server.
- **For `launchpad` / external API grants**: Do **not** build a custom GNAP AS unless a partner requires `RFC 9635`/`RFC 9767`; standard OAuth 2.1/OIDC + DPoP/mTLS retains vastly broader client ecosystem support, though `RFC 9767`'s chained-RS token derivation model is a clean reference pattern for multi-hop `fleet` APIs.

## 2. IETF WIMSE Architecture & Late-2026 Draft Status

WIMSE replaced its earlier monolithic `draft-ietf-wimse-s2s-protocol` (stopped at `-07`, Oct 16, 2025) with a composable suite of building blocks:

- **Trust Domain & Workload Identifier (`draft-ietf-wimse-identifier-04`, Oct 2026)**: Scopes identities to an FQDN trust domain via `wimse://<trust-domain>/<path>` while explicitly allowing `spiffe://` URIs. Relying parties must compare full normalized URIs and never trust an identifier outside a validated credential.
- **Workload Identity Token (`WIT`, `draft-ietf-wimse-workload-creds-03`, Oct 2026)**: A JWS-signed JWT with header `typ: wit+jwt` (media type `application/wit+jwt`), traveling in the `Workload-Identity-Token` HTTP header. Required claims: `sub` (single workload identifier), `exp` (hours-scale lifetime), and `cnf.jwk` (workload's public key). `ES256` is mandatory; `alg: none` is forbidden. Critically, **`WIT` MUST NOT be used as a bearer token**—every presentation requires Proof-of-Possession (PoP).
- **Three Proof-of-Possession Mechanisms**:
  1. **RFC 9421 HTTP Message Signatures (`draft-ietf-wimse-http-signature-09`, Nov 20, 2026 — IESG AD Evaluation)**: Signs HTTP request components with the `cnf.jwk` key, surviving L7 reverse proxies and Cloudflare/Envoy gateways where mTLS terminates. Accompanied by `draft-miao-wimse-http-signature-test-vectors-02` (Dec 10, 2026).
  2. **Workload Proof Token (`WPT`, `draft-ietf-wimse-wpt-02`, Aug 2026)**: Detached JWT proof binding optional OAuth Transaction Tokens (`tth`) to propagate user/request context across internal hops.
  3. **Mutual TLS (`WIC` + `draft-ietf-wimse-mutual-tls-03`, Oct 2026)**: X.509 Workload Identity Certificates over mTLS.
- **AI Agent Wave (`draft-ietf-wimse-aims-01`, Nov 2, 2026)**: Authored by Zscaler, Ping Identity, OpenAI, and Okta, AIMS proposes best practices for AI agent authn/authz (short-lived credentials for fresh posture re-assessment, long-lived streams), surrounded by 20+ late-2026 individual drafts (e.g., `draft-chandra-wimse-partition-tolerant-renewal-01`, `draft-das-wimse-cap-lifecycle-00`, `draft-durga-wimse-ctx-isolation-00`).

| Document / RFC                                        | Date         | IETF Status (Dec 2026)               | Role                                                     |
| ----------------------------------------------------- | ------------ | ------------------------------------ | -------------------------------------------------------- |
| **`draft-ietf-wimse-http-signature-09`**              | Nov 20, 2026 | **Submitted to IESG (AD Eval)**      | W2W auth using WIT + RFC 9421 HTTP Message Signatures    |
| **`draft-ietf-wimse-workload-identity-practices-09`** | Nov 23, 2026 | **IESG Evaluation (Last Call done)** | Operational BCP for workload identity & token delivery   |
| **`draft-ietf-wimse-arch-09`**                        | Nov 16, 2026 | WG Draft (behind Jul 2026 milestone) | Trust domains, context propagation, OAuth Txn Tokens     |
| **`draft-ietf-wimse-workload-creds-03`**              | Oct 30, 2026 | WG Draft                             | `WIT` (`wit+jwt`, `cnf.jwk`, non-bearer) & `WIC` (X.509) |
| **`draft-ietf-wimse-identifier-04`**                  | Oct 23, 2026 | WG Draft                             | `wimse://` URI scheme & `spiffe://` compatibility        |
| **`draft-ietf-wimse-aims-01`**                        | Nov 2, 2026  | WG Informational Draft               | AI Identity Management System (agent authn/authz)        |
| **`RFC 9635` (GNAP Core)**                            | Oct 2024     | **Proposed Standard RFC** (187 pp.)  | JSON grant negotiation, mandatory PoP, client instances  |
| **`RFC 9767` (GNAP RS Connections)**                  | Apr 22, 2025 | **Proposed Standard RFC** (35 pp.)   | Loosely coupled AS-RS introspection & chained RS tokens  |

## 3. GNAP (`RFC 9635` & `RFC 9767`) Architecture & Evolution

The IETF GNAP working group concluded after publishing two Proposed Standards:

- **`RFC 9635` (Core Protocol)**: Replaces OAuth 2.0's front-channel redirect complexity with a single JSON grant-request API (`POST` to the AS), explicit interaction-mode negotiation (redirect, user-code, app), first-class client-instance key registration, and **key-bound access tokens by default** (HTTP Message Signatures, mTLS, or detached JWS).
- **`RFC 9767` (Resource Server Connections, Apr 2025)**: Solves the multi-RS enterprise gap by standardizing how loosely coupled Resource Servers introspect opaque tokens, parse a common structured token model, and **derive downstream tokens for calling chained Resource Servers** without forwarding over-privileged upstream credentials.
- **2026 Agentic Extensions**: Individual draft `draft-mithran-gnap-agent-operations-02` (Dec 15, 2026) maps GNAP's explicit grant-negotiation loop onto task-bound AI agent operations.

## 4. Design Trade-offs, Failure Modes & Cross-Platform Implications

1. **WIMSE Pre-RFC Churn & Charter Slippage**: WIMSE's architecture draft missed its July 2026 IESG milestone and `s2s-protocol` was already retired in favor of four split drafts. Building production code against non-IESG drafts (`wpt-02`, `aims-01`, or the 20+ individual AI drafts) risks wire-format churn.
2. **GNAP Ecosystem Adoption Gap**: Despite `RFC 9635` and `RFC 9767` being clean, finalized standards, mainstream IdPs (Keycloak, Kanidm, Auth0, Google Cloud IAM) remain heavily invested in OAuth 2.1 + OIDC + DPoP + SPIFFE rather than GNAP—making GNAP a high-maintenance choice for third-party integrations.
3. **Bearer-Token Downgrade Failure Mode**: If a gateway strips the `Signature` / `Signature-Input` headers and trusts `Workload-Identity-Token` alone, `WIT` degrades into a replayable bearer token—violating `workload-creds-03`'s explicit `MUST NOT` rule.
4. **Cross-Platform / Wasm / Android Fit**: Both WIMSE (`ES256` JWS + RFC 9421 HTTP Signatures) and GNAP are pure HTTP/JSON/JOSE protocols, making them straightforward to implement in Rust (`ring`/`aws-lc-rs`, `wasm32`, Android JNI) without OS-specific TLS stack hooks—unlike mTLS, which struggles behind Cloudflare Workers or browser Wasm fetch APIs.

## 5. Comparative Matrix: WIMSE vs. GNAP vs. SPIFFE/SPIRE vs. UCAN 1.0

| Dimension                           | IETF WIMSE (`2026` Drafts)                  | IETF GNAP (`RFC 9635` / `9767`)                   | SPIFFE / SPIRE                                | UCAN 1.0 / Meadowcap                      |
| ----------------------------------- | ------------------------------------------- | ------------------------------------------------- | --------------------------------------------- | ----------------------------------------- |
| **Maturity (Dec 2026)**             | 2 drafts in IESG; 0 RFCs yet                | **2 Proposed Standard RFCs**                      | Production CNCF Graduated                     | Community spec (`1.0`)                    |
| **Primary Use Case**                | Multi-system workload-to-workload authn     | User/client-to-AS grant negotiation & RS chaining | Cluster/mesh workload identity (`SVID`)       | Offline-first P2P capability delegation   |
| **Offline Verification**            | Partial (cached JWKS/CA; short `exp`)       | No (grant negotiation requires online AS)         | Partial (short-lived X.509/JWT SVID)          | **Full** (self-contained DAG-CBOR chains) |
| **Survives L7 Proxies / Wasm**      | **Yes** (`WIT` + RFC 9421 HTTP Sig / `WPT`) | **Yes** (RFC 9421 HTTP Sig / JWS PoP)             | JWT-SVID yes; X.509 mTLS terminates at L7     | **Yes** (application-layer tokens)        |
| **Role in `developing-today/code`** | Future L7 HTTP layer atop SPIFFE in `fleet` | Reference pattern for chained RS tokens           | **Primary** `fleet` / Talos workload identity | **Primary** `id` offline P2P delegation   |

## 6. Actionable Recommendations for `developing-today/code`

1. **Keep SPIFFE/SPIRE + UCAN 1.0 Split Clean**: Use `spiffe://` URIs for `fleet` workloads (future-proofing directly into WIMSE `identifier-04`) and UCAN 1.0 / Meadowcap for `id` offline peer-to-peer capabilities.
2. **Enforce Non-Bearer PoP on All HTTP Workload Tokens**: When `fleet` services authenticate over HTTP across Cloudflare Tunnel or Envoy/Cilium gateways, pair tokens with RFC 9421 HTTP Message Signatures (using `draft-miao-wimse-http-signature-test-vectors-02` once `http-signature` lands as an RFC) and reject bare `WIT`-only requests.
3. **Treat AI Agent WIMSE Drafts as Experimental**: Watch `draft-ietf-wimse-aims-01`, but avoid locking `fleet` agentic workflows to individual `-00`/`-01` drafts that lack IETF working-group consensus.

## 7. Fact vs. Claim vs. Speculation Audit

- **Verified Facts**: WIMSE WG document states (`http-signature-09` Nov 20, 2026 in AD Evaluation; `workload-identity-practices-09` Nov 23, 2026 in IESG Evaluation; `arch-09` Nov 16, 2026; `workload-creds-03` Oct 30, 2026; `identifier-04` Oct 23, 2026; `aims-01` Nov 2, 2026; zero published WIMSE RFCs as of Dec 2026); GNAP WG concluded with `RFC 9635` (Oct 2024) and `RFC 9767` (Apr 22, 2025), plus `draft-mithran-gnap-agent-operations-02` (Dec 15, 2026).
- **Speculation / Forward-Looking**: `draft-ietf-wimse-http-signature` and `draft-ietf-wimse-workload-identity-practices` are positioned to become the first WIMSE RFCs in 2027, while the 20+ individual AI-agent WIMSE drafts will likely consolidate substantially before WG adoption.

## 8. Related Research Catalog Articles

- [RFC 9421 HTTP Message Signatures, FEP-8b32 & Web Bot Auth](./rfc-9421-http-message-signatures-fep-8b32-object-integrity-proofs-and-fedify-2317-cloudflare-workers-web-bot-auth-and-mldsa-for-id-and-launchpad-2026.md)
- [UCAN 1.0 Delegation & Invocation (DAG-CBOR, Varsig, Offline Capabilities)](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [UCAN 1.0 Delegation vs. Meadowcap & NATS JWT for `id` and `fleet`](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
- [SD-JWT (RFC 9901), SD-CWT & `did:webvh` vs. `did:plc` and UCAN](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
- [W3C Verifiable Credentials 2.0, BBS Unlinkable Proofs & PQ Cryptosuites](./w3c-verifiable-credentials-20-2025-2026-data-integrity-11-bbs-unlinkable-proofs-bitstring-status-list-pq-cryptosuites-and-vc-jose-cose-vs-sd-jwt-and-ucan-for-id-2026.md)
- [Biscuit vs. UCAN vs. Macaroons Capability Tokens (Starter)](./biscuit-vs-ucan-vs-macaroons-capability-tokens-starter.md)

## 9. Primary Sources

- [IETF WIMSE Working Group Documents (Datatracker)](https://datatracker.ietf.org/group/wimse/)
- [IETF WIMSE Charter & Milestones](https://datatracker.ietf.org/wg/wimse/about/)
- [`draft-ietf-wimse-arch-09`: WIMSE Architecture (Nov 16, 2026)](https://datatracker.ietf.org/doc/draft-ietf-wimse-arch/)
- [`draft-ietf-wimse-aims-01`: AI Identity Management System (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-wimse-aims/)
- [WIMSE Explained: IETF Workload Identity Standards (Nov 30, 2026)](https://startwithidentity.com/standards/wimse/)
- [IETF GNAP Concluded Working Group (Datatracker)](https://datatracker.ietf.org/group/gnap/)
- [RFC 9767: GNAP Resource Server Connections (Apr 22, 2025)](https://www.rfc-editor.org/info/rfc9767/)
