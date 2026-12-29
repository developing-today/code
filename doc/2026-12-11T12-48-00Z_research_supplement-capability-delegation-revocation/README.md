# Supplement — Capability Lifecycle: Offline Attenuation, Delegation Chains & Distributed Revocation

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track C record, §3.3 & §3.4 — [`doc/2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md`](../2026-12-02T19-30-00Z_research_track-c-graph-query-ocap/README.md)
- **Cells covered:** `C19`–`C21` (batch `21513-b17`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track C §3.3–3.4 outlines the full capability lifecycle across local-first P2P peers and heavy hubs: **minting**, **offline attenuation**, **multi-hop delegation**, **sender binding**, and **distributed revocation**. This supplement compares five primary cryptographic authorization standards to ground ID's wire-encoded capability tokens.

## 2. Offline attenuation & delegation chains — Macaroons, UCAN & Biscuit (`C19`)

| Token System  | Cryptographic Primitive                                                              | Offline Attenuation Mechanism                                                                               | Verification Model                                                                                | Source |
| :------------ | :----------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------ | :----- |
| **Macaroons** | Chained HMACs (symmetric root key)                                                   | Any holder appends first-party or third-party caveats (`mac' = HMAC(mac, caveat)`)                          | Only the minting service holding the root symmetric key can verify                                | S3     |
| **UCAN**      | Asymmetric signatures over DAG-linked capability claims (`iss`, `aud`, `att`, `prf`) | Delegatee signs a new token referencing parent proof CID(s) with strictly narrower resource/ability scope   | Any offline verifier with the root issuer's public key validates the full proof chain             | S1     |
| **Biscuit**   | Public-key Ed25519 signature chain + embedded Datalog facts/checks                   | Any holder appends a new signed Datalog block adding restricting `check if ...` rules (monotonic narrowing) | Public-key offline verification via deterministic Datalog evaluation with bounded execution steps | S2     |

- **Inference for ID:** Because ID supports Shape A local-first P2P peers without a central minting server, **public-key verifiable delegation** (UCAN or Biscuit style) is strongly preferable over symmetric Macaroons for cross-peer capabilities, while Biscuit's Datalog check blocks align cleanly with Track D's structured capability-requirement predicates.

## 3. Sender-constrained tokens — RFC 9449 DPoP (`C20`)

- **OAuth 2.0 Demonstrating Proof-of-Possession / DPoP (RFC 9449, source S5):** Binds a bearer token to a client-held asymmetric key pair by requiring each HTTP request to carry a fresh signed proof JWT (`htm`, `htu`, `iat`, `jti`, `ath` token hash). Even if a token string is copied from logs or an intermediary, it cannot be replayed without the bound private key.
- **Inference for ID:** For non-ID REST gateways (Track C §4.1), sender-constraining delegated capability tokens via DPoP-style per-request key proofs (or UCAN invocations signed by the `aud` key) closes token-replay risk over plain HTTP without requiring mTLS client certificates.

## 4. Distributed revocation tradeoffs — RFC 7009 vs. short leases & revocation logs (`C21`)

- **OAuth 2.0 Token Revocation (RFC 7009, source S4):** Defines a synchronous server endpoint where a client notifies the authorization server to invalidate an active token immediately — effective for centralized Shape 3/4 hubs, but unavailable when two Shape A laptops sync offline.
- **Hybrid revocation contract for ID (inference):**
  1. **Short-lived capability leases by default:** Keep routine delegated tokens short-lived (minutes to hours) with automatic renewal so passive expiry bounds exposure even across partitioned P2P links.
  2. **Signed revocation tombstones in the world journal:** When an owner explicitly revokes a long-lived delegation (`revoked_token_cid`, `effective_seq`, `owner_sig`), replicate the tombstone through the normal world journal/sync channel; verifiers reject any delegation chain containing a revoked ancestor CID.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** UCAN Working Group — _UCAN Specification_: <https://github.com/ucan-wg/spec>
- **S2:** Biscuit Authorization — _Specification & Documentation_: <https://www.biscuitsec.org/>
- **S3:** Google Research (Birgisson et al., NDSS 2014) — _Macaroons: Cookies with Contextual Caveats for Decentralized Authorization in the Cloud_: <https://research.google/pubs/macaroons-cookies-with-contextual-caveats-for-decentralized-authorization-in-the-cloud/>
- **S4:** IETF RFC 7009 — _OAuth 2.0 Token Revocation_: <https://datatracker.ietf.org/doc/html/rfc7009>
- **S5:** IETF RFC 9449 — _OAuth 2.0 Demonstrating Proof of Possession (DPoP)_: <https://datatracker.ietf.org/doc/html/rfc9449>
  | Token System | Cryptographic Primitive | Offline Attenuation Mechanism | Verification Model | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Macaroons** | Chained HMACs (symmetric root key) | Any holder appends first-party or third-party caveats (`mac' = HMAC(mac, caveat)`) | Only the minting service holding the root symmetric key can verify | S3 |
  | **UCAN** | Asymmetric signatures over DAG-linked capability claims (`iss`, `aud`, `att`, `prf`) | Delegatee signs a new token referencing parent proof CID(s) with strictly narrower resource/ability scope | Any offline verifier with the root issuer's public key validates the full proof chain | S1 |
  | **Biscuit** | Public-key Ed25519 signature chain + embedded Datalog facts/checks | Any holder appends a new signed Datalog block adding restricting `check if ...` rules (monotonic narrowing) | Public-key offline verification via deterministic Datalog evaluation with bounded execution steps | S2 |
- **S1:** UCAN Working Group — _UCAN Specification_: <https://github.com/ucan-wg/spec>
- **S2:** Biscuit Authorization — _Specification & Documentation_: <https://www.biscuitsec.org/>
- **S3:** Google Research (Birgisson et al., NDSS 2014) — _Macaroons: Cookies with Contextual Caveats for Decentralized Authorization in the Cloud_: <https://research.google/pubs/macaroons-cookies-with-contextual-caveats-for-decentralized-authorization-in-the-cloud/>
- **S4:** IETF RFC 7009 — _OAuth 2.0 Token Revocation_: <https://datatracker.ietf.org/doc/html/rfc7009>
- **S5:** IETF RFC 9449 — _OAuth 2.0 Demonstrating Proof of Possession (DPoP)_: <https://datatracker.ietf.org/doc/html/rfc9449>
