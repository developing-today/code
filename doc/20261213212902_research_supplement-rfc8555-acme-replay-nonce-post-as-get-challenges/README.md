# Research Supplement: RFC 8555 -- `ACME` `Replay-Nonce`, `POST-as-GET` & Domain Validation Challenges

- **Batch**: `21513-b127` (`code-producer-seat`)
- **Track / Cells**: Track E (`E166`-`E168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes automated certificate issuance workflows, JWS anti-replay nonces, `POST-as-GET` authentication, and challenge token entropy requirements from [RFC 8555: Automatic Certificate Management Environment (ACME)](https://www.rfc-editor.org/info/rfc8555/) and [RFC 9444: ACME for Subdomains](https://www.rfc-editor.org/info/rfc9444/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Order Workflow, `POST-as-GET` & `Replay-Nonce`

- **Issuance State Machine**: An ACME client submits a signed `newOrder` `POST` listing requested domain identifiers; the server responds (`201 Created`) with an order object containing `status` (`pending`), expiration timestamps, links to per-identifier **authorization** objects, and a **`finalize`** URI where the client submits its CSR once authorizations succeed.
- **`POST-as-GET` Authenticated Reads**: To ensure even resource fetches (orders, authorizations, certificates) are authenticated by the account key rather than anonymous HTTP `GET`, ACME uses **`POST-as-GET`** -- a JWS-signed `POST` with an empty payload (`""`).
- **`Replay-Nonce` Anti-Replay**: Every ACME server response includes a fresh single-use `Replay-Nonce` HTTP header (e.g., `Replay-Nonce: MYAuvOpaoIiywTezizk5vw`). Clients embed a server-issued nonce inside each JWS protected header so captured requests cannot be replayed.

### 2.2 `http-01` / `dns-01` Challenge Token Entropy

- **128-Bit Minimum Entropy**: Both `http-01` and `dns-01` validation methods require the ACME server to generate a random challenge `token` containing **at least 128 bits of entropy**.
- **Security Rationale**: High-entropy, server-chosen tokens prevent clients or attackers from influencing token values to reuse a domain owner's prior challenge responses across new authorization requests, and prevent predictable precomputation of key-authorization proofs.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                                                 | Guardrail                                                                                                                                         |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `badNonce` retry storms under concurrent ACME certificate renewals | Sharing a single cached `Replay-Nonce` across parallel client workers                                      | Maintain a per-worker nonce pool (consuming each `Replay-Nonce` header once) and implement bounded `badNonce` retry with fresh `newNonce` fetches |
| Domain validation hijacking via stale challenge records            | Leaving static `/.well-known/acme-challenge/` files or `_acme-challenge` TXT records behind after issuance | Clean up `http-01` files and `dns-01` TXT records immediately after authorization completes                                                       |
| Rate-limit lockouts on production ACME CAs                         | Testing client deployments directly against production CA directories                                      | Validate renewal automation against staging directories first and persist account keys + order state across restarts                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8555: Automatic Certificate Management Environment (ACME) -- RFC Editor](https://www.rfc-editor.org/info/rfc8555/)
- [RFC 9444: Automated Certificate Management Environment (ACME) for Subdomains -- RFC Editor](https://www.rfc-editor.org/info/rfc9444/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `badNonce` retry storms under concurrent ACME certificate renewals | Sharing a single cached `Replay-Nonce` across parallel client workers | Maintain a per-worker nonce pool (consuming each `Replay-Nonce` header once) and implement bounded `badNonce` retry with fresh `newNonce` fetches |
  | Domain validation hijacking via stale challenge records | Leaving static `/.well-known/acme-challenge/` files or `_acme-challenge` TXT records behind after issuance | Clean up `http-01` files and `dns-01` TXT records immediately after authorization completes |
  | Rate-limit lockouts on production ACME CAs | Testing client deployments directly against production CA directories | Validate renewal automation against staging directories first and persist account keys + order state across restarts |
