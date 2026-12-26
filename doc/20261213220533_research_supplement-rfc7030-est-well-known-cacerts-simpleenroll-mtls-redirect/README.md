# Research Supplement: RFC 7030 -- Enrollment over Secure Transport (`EST`) & PKI Profiles

- **Batch**: `21513-b129` (`code-producer-seat`)
- **Track / Cells**: Track E (`E169`-`E171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Enrollment over Secure Transport (`EST`) endpoints, TLS authentication and trust-anchor rules, HTTP redirect handling, and modern constrained/high-assurance profiles from [RFC 7030: Enrollment over Secure Transport](https://www.rfc-editor.org/info/rfc7030/), [RFC 8295: EST Extensions](https://www.rfc-editor.org/info/rfc8295/), [RFC 9148: EST-coaps](https://www.rfc-editor.org/info/rfc9148/), and [RFC 9152: SODP Server Interfaces](https://www.rfc-editor.org/info/rfc9152/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Well-Known URI Layout & Core PKI Operations

- **Canonical Endpoint Prefix**: EST defines the well-known HTTPS URI prefix `/.well-known/est` with dedicated path components: `/cacerts` (CA certificate distribution), `/csrattrs` (server-dictated CSR attributes), `/simpleenroll` (initial PKCS#10 CSR enrollment returning PKCS#7), `/simplereenroll` (rekey/renewal), `/fullcmc`, and `/serverkeygen` (optional server-side key generation).
- **Extensions & Constrained Transport**: RFC 8295 adds discovery/package paths such as `/pal` (Package Availability List) and `/eecerts`, while RFC 9148 (`EST-coaps`) maps EST operations onto DTLS + CoAP with short paths (`/sen`, `/sren`, `/skg`, `/skc`) and CoAP block-wise transfers for IoT devices.

### 2.2 Mutual TLS, Explicit Trust Anchors & HTTP Redirect Rejection

- **Mutual TLS & Server Authorization**: In high-assurance profiles (RFC 9152, RFC 9148), clients authenticate strictly via TLS client certificates rather than HTTP Basic/Digest, validate servers against an **explicit Trust Anchor (TA) database** (RFC 7030 Section 3.6.1), and verify the server certificate carries the `id-kp-cmcRA` Extended Key Usage (`EKU`) when acting as an RA.
- **No Automatic 3xx Redirect Following**: Per RFC 7030 Section 3.2.1 (and reinforced in RFC 9152 Section 3.1), EST clients receiving HTTP `3xx` redirection responses on enrollment operations must **terminate the connection** rather than silently following redirects to an untrusted host.
- **Server-Side Keygen Risk**: RFC 7030 and RFC 9148 warn that `/serverkeygen` introduces private-key transport exposure and recommend CMS encryption on top of TLS when server-side key generation is unavoidable.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                                                 | Guardrail                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Enrollment hijacking via HTTP redirect              | Using a default HTTP client that automatically follows `301`/`302`/`307` redirects on `/.well-known/est/*` | Disable automatic HTTP redirects in EST clients and fail closed on any `3xx` response per RFC 7030 Section 3.2.1 |
| Trusting arbitrary WebPKI CAs for device enrollment | Validating EST servers against the OS global root store instead of an explicit TA database                 | Pin an explicit EST Trust Anchor database and enforce `id-kp-cmcRA` EKU on EST/RA server certificates            |
| Private key exposure during provisioning            | Defaulting to `/serverkeygen` instead of on-device key generation                                          | Generate private keys locally on the device (ideally in TPM/HSM) and use `/simpleenroll` + `/simplereenroll`     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7030: Enrollment over Secure Transport -- RFC Editor](https://www.rfc-editor.org/info/rfc7030/)
- [RFC 8295: EST Extensions -- RFC Editor](https://www.rfc-editor.org/info/rfc8295/)
- [RFC 9148: EST-coaps -- RFC Editor](https://www.rfc-editor.org/info/rfc9148/)
- [RFC 9152: SODP Server Interfaces -- RFC Editor](https://www.rfc-editor.org/info/rfc9152/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Enrollment hijacking via HTTP redirect | Using a default HTTP client that automatically follows `301`/`302`/`307` redirects on `/.well-known/est/*` | Disable automatic HTTP redirects in EST clients and fail closed on any `3xx` response per RFC 7030 Section 3.2.1 |
  | Trusting arbitrary WebPKI CAs for device enrollment | Validating EST servers against the OS global root store instead of an explicit TA database | Pin an explicit EST Trust Anchor database and enforce `id-kp-cmcRA` EKU on EST/RA server certificates |
  | Private key exposure during provisioning | Defaulting to `/serverkeygen` instead of on-device key generation | Generate private keys locally on the device (ideally in TPM/HSM) and use `/simpleenroll` + `/simplereenroll` |
