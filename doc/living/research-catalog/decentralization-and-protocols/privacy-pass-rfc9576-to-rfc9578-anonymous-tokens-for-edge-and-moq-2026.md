# Privacy Pass (RFC 9576–RFC 9578): Anonymous Blind-Signature Tokens for Edge, Workers & Relay Auth (2026)

- **Slug**: `privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Oblivious HTTP (RFC 9458) & Binary HTTP (RFC 9292) Privacy Relays (2026)](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)
  - [UCAN 1.0 Delegation vs. Meadowcap & NATS JWT for id & Fleet](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
  - [Starter: Privacy Pass Anonymous Rate Limiting on Cloudflare Workers for id & Launchpad](./privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter.md)

## Executive Summary

**Privacy Pass** (`RFC 9576` Architecture, `RFC 9577` HTTP Authentication Scheme, `RFC 9578` Issuance Protocols — published June 2024 as IETF Proposed Standards) defines a cryptographic token protocol that lets an **Origin** verify that a **Client** passed an attestation or entitlement check without learning who the Client is or linking two requests from the same Client ([RFC 9576](https://www.rfc-editor.org/info/rfc9576/), [IETF Privacy Pass WG](https://datatracker.ietf.org/wg/privacypass/)).

By late 2026, **Cloudflare** operates shared public `RFC 9578` Blind RSA issuers (`token type 2`), offers native token redemption at the edge and inside **Cloudflare Workers**, and maintains the open-source `@cloudflare/privacypass-ts` library — while active IETF drafts (**Batched Token issuance**, **ARC issuance**, and **Privacy Pass Reverse Flow**) expand the protocol from anti-bot attestation into **anonymous rate limiting** and relay metering ([Cloudflare Privacy Pass Docs](https://developers.cloudflare.com/privacy-pass/), [Privacy Pass Getting Started](https://developers.cloudflare.com/privacy-pass/getting-started/)).

## Architecture & Security Properties (Verified)

### Four-Role Split & Unlinkability Goals (`RFC 9576`)

1. **Client**: Holds blinded inputs, requests issuance after receiving a `WWW-Authenticate` `TokenChallenge`, unblinds the signature, and presents `Authorization: PrivateToken token=...` to the Origin.
2. **Origin**: Issues challenges and verifies redeemed tokens against the expected Issuer's public key (plus replay protection per challenge).
3. **Issuer**: Signs blinded token requests using Blind RSA (`RFC 9578`, token type 2) without ever seeing the client's challenge or nonce.
4. **Attester**: Verifies client eligibility (device attestation, account entitlement, human check) before forwarding blinded issuance requests to the Issuer.

`RFC 9576` formalizes four unlinkability guarantees — **Origin-Client**, **Issuer-Client**, **Attester-Origin**, and **Redemption-context unlinkability** — backed by three cryptographic requirements: **unconditional input secrecy (blindness)**, **one-more forgery security**, and **concurrent security** ([RFC 9576](https://www.rfc-editor.org/info/rfc9576/)).

## Design Trade-Offs & Failure Modes

| Dimension                       | Privacy Pass (`RFC 9576`–`9578`)                                     | UCAN / Capability JWTs                     | API Keys / Bearer Sessions     |
| ------------------------------- | -------------------------------------------------------------------- | ------------------------------------------ | ------------------------------ |
| **Cross-Request Unlinkability** | Strong (blind signatures prevent origin/issuer correlation)          | Linkable via issuer DID / delegation chain | Fully linkable                 |
| **Offline / Edge Verification** | Publicly verifiable Blind RSA (`token type 2`) in Workers            | Public-key signature verification          | Requires DB/KV lookup or HMAC  |
| **Replay Prevention**           | Requires per-challenge nonce / spent-token tracking at Origin        | Short TTL or revocation list               | Server-side session revocation |
| **Anonymity-Set Risk**          | Small issuer key sets or rare challenge strings shrink anonymity set | N/A                                        | N/A                            |

- **Operational Gotchas**:
  - **Key Rotation vs. Anonymity Set**: Rotating Issuer keys too frequently or issuing per-origin private keys collapses the anonymity set; using a shared public Issuer (like Cloudflare's) preserves a large anonymity set.
  - **CORS & Attester Boundary**: Browser clients cannot talk directly to production issuers without an authenticated Attester proxy ([Privacy Pass Getting Started](https://developers.cloudflare.com/privacy-pass/getting-started/)).
  - **Rate-Limiting Maturity**: Cloudflare explicitly notes that Privacy Pass anonymous rate limiting (`Batched Token`, `ARC`, `Reverse Flow` drafts) is still evolving in production ([Cloudflare Privacy Pass Docs](https://developers.cloudflare.com/privacy-pass/)).

## Relevance to `developing-today/code` (`id`, Launchpad, Fleet, Cloudflare)

- **Zero-Tracking Public Edge Metering**: Combining **Cloudflare Workers** native Privacy Pass redemption with **Oblivious HTTP** gives **id** and **Launchpad** a clean way to gate public relays, telemetry endpoints, or free-tier APIs against abuse without storing user IP addresses or persistent tracking cookies.
- **Complementary to UCAN / ReBAC**: Use Privacy Pass for _anonymous anti-abuse / quota tokens_ at the edge, while keeping UCAN/SpiceDB/Keyhive for _authenticated capability delegation_ inside workspaces.

## Primary Citations

1. [RFC 9576: The Privacy Pass Architecture (RFC Editor, June 2024)](https://www.rfc-editor.org/info/rfc9576/) — Four roles, four unlinkability goals, blindness, one-more forgery, and concurrent security.
2. [IETF Privacy Pass Working Group (Datatracker)](https://datatracker.ietf.org/wg/privacypass/) — `RFC 9577` (HTTP Authentication Scheme) and `RFC 9578` (Issuance Protocols).
3. [Cloudflare Privacy Pass Developer Docs (updated Dec 11, 2026)](https://developers.cloudflare.com/privacy-pass/) — Native Workers redemption, shared public `RFC 9578` issuer, Batched/ARC/Reverse Flow rate-limiting drafts.
4. [Getting Started · Cloudflare Privacy Pass Docs (July 22, 2026)](https://developers.cloudflare.com/privacy-pass/getting-started/) — Blind RSA (`token type 2`), `PrivateToken` header, `@cloudflare/privacypass-ts` runnable local example.
