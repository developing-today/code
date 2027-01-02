# RFC 9767: Grant Negotiation and Authorization Protocol (GNAP) Resource Server Connections

- **Track / Cells**: Track B (`B913-B915`)
- **Batch**: `21513-b690` (`offset-producer-seat`)
- **Primary Source**: [RFC 9767](https://www.rfc-editor.org/info/rfc9767/) -- J. Richer, Ed., F. Imbault, IETF GNAP WG, April 2025, Proposed Standard (DOI `10.17487/RFC9767`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Role Separation

RFC 9767 extends the core Grant Negotiation and Authorization Protocol (GNAP, RFC 9635) for loosely coupled deployments where Resource Servers (RSs) and Authorization Servers (ASs) are operated independently. It defines:

1. A general-purpose access token data model mapped to both structured tokens (such as JWT per RFC 7519) and token introspection responses.
2. Four optional RS-facing AS APIs: RS-facing discovery, token introspection, resource set registration, and downstream token derivation (token chaining).
3. Strict separation of AS-specific access tokens (continuation, token management, and RS management tokens) from RS-bound access tokens.

## 2. General-Purpose Access Token Model

Each access token carries a unique wire `value` within an AS security domain, opaque to the client instance, and models the following attributes:

| Model Attribute  | JWT Claim           | Introspection Field | Normative Notes                                                              |
| ---------------- | ------------------- | ------------------- | ---------------------------------------------------------------------------- |
| Issuer           | `iss`               | `iss`               | Grant endpoint URL of issuing AS (REQUIRED in active introspection response) |
| Audience         | `aud`               | `aud`               | Intended RS identifier(s); `access[].locations` may further narrow audience  |
| Key Binding      | `cnf`               | `key`               | Bound key plus proofing mechanism; MUST NOT be present for bearer tokens     |
| Flags            | --                  | `flags`             | Processing hints (e.g., `bearer`, `durable`)                                 |
| Access Rights    | --                  | `access`            | Subset of grant rights for this RS; may be filtered or empty array `[]`      |
| Validity Window  | `iat`, `exp`, `nbf` | `iat`, `exp`, `nbf` | Integer seconds since UNIX Epoch                                             |
| Token Identifier | `jti`               | --                  | Unique internal identifier for stateless/structured tokens                   |
| Resource Owner   | `sub`               | `sub`               | Authorizing RO identity (distinct from End User when async approval occurs)  |
| Client Instance  | `client_id`         | `instance_id`       | Client instance identifier issued the token                                  |
| Label            | --                  | `label`             | Unique within a grant request, not globally unique                           |

### AS-Specific Token Separation

- The AS MUST separate continuation access tokens, token management access tokens, and resource server management access tokens from RS access tokens.
- An RS MUST reject any AS-specific access token presented to it, and an AS MUST NOT return `active: true` for an AS-specific token on the RS introspection endpoint.

## 3. RS-Facing APIs

All RS-to-AS calls MUST run over TLS (BCP 195) and MUST be signed using a GNAP Section 7 signature method with the RS's own key (identified by value via `resource_server.key` or by reference via `resource_server` instance identifier). If the AS issues resource server management access tokens, the RS MUST present them alongside RS key authentication.

### 3.1 RS-Facing Discovery (`/.well-known/gnap-as-rs`)

Published at the same scheme (`https`) and authority as the grant request endpoint, returning a JSON object with:

- `grant_request_endpoint` (string, REQUIRED): `https` URL with no fragment.
- `introspection_endpoint` (string, REQUIRED if introspection supported): `https` URL with no fragment.
- `resource_registration_endpoint` (string, REQUIRED if registration supported): `https` URL with no fragment.
- `token_formats_supported` (array of strings, OPTIONAL): registered values from `GNAP Token Formats`.
- `key_proofs_supported` (array of strings, OPTIONAL): registered values from `GNAP Key Proofing Methods`.

### 3.2 Token Introspection

- **Request**: POST JSON with `access_token` (string, REQUIRED), `resource_server` (object/string, REQUIRED), `proof` (string, RECOMMENDED), and optional `access` (array of strings/objects specifying minimum required rights).
- **Active Predicate**: An AS MUST return `active: true` only if the token was issued by the processing AS, is not revoked, is not expired, is bound with the indicated `proof` method, is appropriate for the identified RS, and satisfies any presented `access` filter. If any check fails or any parameter cannot be processed, the AS MUST return `{"active": false}` with all other fields omitted.
- **Response**: When `active: true`, includes `access` (REQUIRED), `iss` (REQUIRED), `key` (REQUIRED if key-bound, MUST NOT be included for bearer tokens), plus optional `flags`, `exp`, `iat`, `nbf`, `aud`, `sub`, `instance_id`. MUST NOT echo the access token value itself.

### 3.3 Resource Set Registration

- **Request**: POST JSON with `access` (REQUIRED), `resource_server` (REQUIRED), and optional `token_formats_supported` and `token_introspection_required` (boolean). If the AS cannot satisfy the requested token formats or introspection requirement, it MUST return an error.
- **Response**: JSON with `resource_reference` (opaque string handle, REQUIRED) plus optional `instance_id` and `introspection_endpoint`. Clients use `resource_reference` as a string access reference in grant requests.

### 3.4 Error Responses

Errors return HTTP `400 Bad Request` with JSON `{"error": "<code>"}` or `{"error": {"code": "<code>", "description": "..."}}`. Standard codes: `invalid_request`, `invalid_resource_server`, `invalid_access`.

### 3.5 Downstream Token Derivation (Token Chaining)

An RS acting as a client instance (`RS1` calling `RS2`) posts to the AS grant request endpoint with its own key in `client` and passes the incoming token in `existing_access_token` (string). The AS MUST verify that the incoming token is valid for `RS1` before issuing a narrowly scoped, `RS1`-key-bound downstream token for `RS2`.

## 4. IANA Registries Established

- Well-Known URI suffix: `gnap-as-rs` (Permanent).
- GNAP Grant Request Parameter: `existing_access_token` (string).
- `GNAP Token Formats` (Specification Required): `jwt-signed`, `jwt-encrypted`, `macaroon`, `biscuit`, `zcap`.
- `GNAP Token Introspection Request` and `GNAP Token Introspection Response` (Specification Required).
- `GNAP Resource Set Registration Request Parameters`, `GNAP Resource Set Registration Response Parameters`, and `GNAP RS-Facing Discovery Document Fields` (Expert Review).
- `GNAP RS-Facing Error Codes` (Specification Required): `invalid_request`, `invalid_resource_server`, `invalid_access`.

## 5. Verification Contract (Landing Side)

This document is strictly additive and docs-only (`compiled_by_producer: false`). Landing verification should confirm:

1. Markdown formatting, strict ASCII encoding, and unbroken references to RFC 9767 sections and IANA registry tables.
2. Zero unintended edits outside `doc/living/spec-gen/21513-b690/track-b-gnap-rs-connections-rfc9767.md`.

## 6. Related Governance

- Fleet scheduler governance and Surface 9 OpenClaw trial / Surface 4 workflow inventory are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md).
