# RFC 10092: OAuth Identity and Authorization Chaining Across Domains

- **Document:** RFC 10092 (Proposed Standard, December 2026)
- **Authors:** A. Schwenkschuster, P. Kasselman, K. Burgin, M. J. Jenkins, B. Campbell, A. Parecki
- **Working Group / Area:** Web Authorization Protocol (OAUTH) / Security Area (SEC)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10092/
- **DOI:** https://doi.org/10.17487/RFC10092
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10092 defines a standard pattern for preserving user identity, authorization context, and call-chain provenance across separate OAuth 2.0 trust domains. It composes two existing OAuth 2.0 specifications:

1. **Intra-domain Token Exchange (RFC 8693):** A client in Trust Domain A exchanges a locally held `subject_token` with Authorization Server A (`AS-A`) to obtain a signed **JWT Authorization Grant** targeted at Authorization Server B (`AS-B`).
2. **Cross-domain JWT Authorization Grant (RFC 7523):** The client presents that JWT Authorization Grant (`grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`) to `AS-B`, which validates `AS-A`'s signature (via preconfigured trust or `AS-A`'s RFC 8414 `jwks_uri`) and issues an access token for Protected Resource B (`RS-B`).

Chaining across more than two trust domains repeats the same pattern at each domain boundary. Deployments MAY also acquire the JWT Authorization Grant from `AS-A` via a proprietary intra-domain interface, but MUST present it to `AS-B` per Section 2.4.

## 2. Protocol Flow and Processing Rules (Sections 2.1-2.4)

### 2.1 Discovery (Section 2.2)

Clients may discover `AS-B` using `authorization_servers` from OAuth 2.0 Protected Resource Metadata (RFC 9728), static configuration, or other out-of-band means.

### 2.2 Intra-Domain Token Exchange Request & Response (Section 2.3)

- **Required targeting:** One of `resource` (URI of `AS-B`) or `audience` (logical name of `AS-B`) is REQUIRED in the RFC 8693 request. Optional `scope` requests downscoped or tailored claims.
- **Denial:** `AS-A` MUST deny invalid requests or unknown/disallowed `resource`/`audience` per RFC 8693 Section 2.2.2.
- **Audience restriction:** The `aud` claim of the returned JWT Authorization Grant MUST identify `AS-B` (RFC 7523 Section 3). While multi-audience grants are syntactically permitted when trust exists, restricting `aud` to a **single** `AS-B` is RECOMMENDED so `AS-B` cannot replay the grant to a third-party `AS-C`.
- **Response fields:** Returns `token_type: "N_A"`, `issued_token_type: "urn:ietf:params:oauth:token-type:jwt"`, `access_token` (the JWT grant), and `expires_in`.

### 2.3 Cross-Domain JWT Authorization Grant Exchange (Section 2.4)

- **Request:** `grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`, `assertion=<JWT grant>`, plus optional `scope` or `resource` (RFC 8707) identifying `RS-B`.
- **Validation by `AS-B`:** MUST validate per RFC 7523 Sections 3 and 3.1; `aud` MUST match `AS-B`'s token endpoint or RFC 8414 issuer identifier; MUST deny if unable to identify the subject; MAY deny per local trust policy.
- **Response:** Standard RFC 6749 Section 5.1 access token response for `RS-B`.

## 3. Claims Transcription and Deployment Patterns (Section 2.5, Appendix B)

- **Claims transcription (`AS-A` and `AS-B`):** Servers may add, map, or drop claims for (1) subject identifier translation across domains (e.g., `johndoe@a.example` -> `doe.john@b.example`), (2) data minimization across lower-trust boundaries, (3) downscoping via `scope` (verifying requested scopes never exceed `subject_token` privileges), and (4) copying grant claims into `AS-B`'s access token.
- **Resource Server as Client (Appendix B.1):** `RS-A` discovers `AS-B` via RFC 9728, exchanges with `AS-A`, and presents the grant to `AS-B`.
- **Authorization Server as Client (Appendix B.2):** `AS-A` acts as client to `AS-B` on behalf of a client in Domain A that lacks direct network reachability or client credentials at `AS-B`.
- **Delegated Key Binding (Appendix B.3):** When `AS-A` acts as client, it can verify client key proof-of-possession and pass a `requested_cnf` claim in the JWT grant so `AS-B` binds the issued access token (`cnf` claim) to the original client's key for DPoP or mTLS at `RS-B`.

## 4. Authorization Server Metadata & IANA Considerations (Sections 3-4)

IANA registered one parameter in the `OAuth Authorization Server Metadata` registry (RFC 8414):

- **Metadata Name:** `identity_chaining_requested_token_types_supported` (OPTIONAL)
- **Value:** JSON array of Token Type Identifiers supported as `requested_token_type` in an Identity and Authorization Chaining Token Exchange request. Servers MAY omit values for information-disclosure reasons; absence does not imply lack of support.

## 5. Security and Privacy Considerations (Sections 5-6)

- **Client auth & sender constraining:** Follow RFC 9700 Section 2.5 for client authentication and sender-constrained tokens.
- **Authorized subject token use:** `AS-A` should authenticate the client and verify it is authorized to present `subject_token` to block lateral movement with stolen tokens.
- **No cross-domain refresh tokens:** `AS-B` SHOULD NOT issue refresh tokens to clients in Domain A (prevents Domain B access after Domain A session logout/revocation; clients instead re-present a valid grant or request a fresh grant from `AS-A`).
- **Grant replay mitigation:** Because JWT grants are bearer assertions, mitigate replay via short lifetimes, single-use enforcement, and client authentication at `AS-B`.
- **Privacy:** Enforce data minimization and aligned cross-domain privacy policies.
