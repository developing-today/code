# Research Supplement: Petname Systems, Attenuated Capability Tokens, and OCapN (Track E: E22-E24)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E22 Petname systems and decentralized naming UI, E23 Macaroons and Biscuit offline-attenuable tokens, E24 OCapN object-capability networking)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement examines how decentralized naming and offline-attenuable capability tokens support safe sharing and delegation without centralized identity authorities:

1. How do Petname Systems resolve Zooko's Triangle in user interfaces by separating cryptographic keys, self-chosen nicknames, and local user-assigned petnames?
2. How do Macaroons and Biscuit tokens enable holders to attenuate (narrow) authority offline before delegating to another peer or service?
3. How does OCapN standardize cross-host object-capability references and promise pipelining over decentralized transports?

## 2. Primary Source Findings

### 2.1 Petname Systems and Decentralized Naming UI (E22)

Marc Stiegler's Petname Model separates naming into three distinct roles so users can refer to cryptographic entities safely without a global registry (see [An Introduction to Petname Systems](http://www.skyhunter.com/marcs/petnames/IntroPetNames.html)):

- **Key (globally unique, decentralized, not human-meaningful)**: The underlying public key or cryptographic identifier.
- **Nickname (human-meaningful, self-chosen, not unique)**: A display name proposed by the remote entity itself, treated as untrusted until bound by the user.
- **Petname (human-meaningful, locally unique, user-assigned)**: A private label assigned by the local user (similar to a phone contact entry) that maps strictly 1-to-1 to a specific key.

UI design implications:

- **Visual separation prevents spoofing**: Interfaces clearly distinguish user-confirmed petnames from unverified remote nicknames (for example, via color, badge, or layout position) so an impersonator cannot mimic a trusted contact by copying their display name.
- **Edge names / introductions**: When a trusted contact introduces a new peer, the UI can display the referrer's edge label ("Alice's Bob") until the user assigns their own petname.

### 2.2 Macaroons and Biscuit Attenuated Tokens (E23)

Traditional bearer tokens grant all-or-nothing authority and require calling a central issuer to mint a narrower scope. Two capability token families solve offline attenuation differently:

- **Macaroons** (see [Macaroons: Cookies with Contextual Caveats](https://research.google/pubs/macaroons-cookies-with-contextual-caveats-for-decentralized-authorization-in-the-cloud/)): Chain HMAC-SHA256 signatures over an ordered list of caveats (first-party local predicates such as expiration or path prefix, plus third-party caveats discharged by an external service). Any holder can append a new caveat offline, but verification requires the root symmetric secret on the issuing service.
- **Biscuit** (see [Biscuit Documentation](https://www.biscuitsec.org/) and [Biscuit Repository](https://github.com/biscuit-auth/biscuit)): Uses public-key signatures (Ed25519) with chained ephemeral keys and a Datalog-based authorization policy language. Any holder can attenuate a token offline by appending a new signed block of Datalog checks, and any service holding only the issuer's public key can verify the token without sharing a symmetric secret.

### 2.3 OCapN Object-Capability Networking (E24)

OCapN (Object Capability Network) specifies a protocol suite (CapTP, Netlayers, and Syrup canonical serialization) for passing live object capabilities across machines and programming languages (see [OCapN Specification Site](https://ocapn.org/)).

Key properties:

- **Swiss numbers / sturdyrefs**: Unforgeable, revocable references used to bootstrap live sessions across restarts or transport changes.
- **Promise pipelining**: Messages targeting the result of an in-flight call can be sent in the same network round trip before the first result returns, cutting multi-hop latency.
- **Three-party handoffs**: Peer A can introduce Peer B to an object hosted on Peer C without proxying all subsequent traffic through Peer A.

## 3. Comparative Summary

| Primitive     | Cryptographic Basis                    | Offline Attenuation          | Decentralized Verification  | Primary Role in ID                        |
| ------------- | -------------------------------------- | ---------------------------- | --------------------------- | ----------------------------------------- |
| Petname Model | Local map: Petname <-> Public Key      | N/A (naming layer)           | Local per-user trust        | Anti-phishing contact and space labels    |
| Macaroons     | Chained HMAC (symmetric)               | Yes (append caveats)         | Issuer-only (shared secret) | Single-service scoped API leases          |
| Biscuit       | Ed25519 chained blocks + Datalog       | Yes (append check blocks)    | Any holder of public key    | Cross-node delegated capabilities         |
| OCapN / CapTP | Unforgeable object refs over Netlayers | Via membrane / facet objects | Peer-to-peer session        | Live remote object messaging and handoffs |

## 4. Design Takeaways for ID

1. **Bind UI identity badges to local petnames**: Display user-assigned petnames distinctly from remote self-declared nicknames so shared spaces resist lookalike impersonation.
2. **Prefer public-key attenuable tokens for multi-node delegation**: Biscuit-style Ed25519 + Datalog tokens allow offline scope narrowing (read-only, path prefix, TTL) and verification by edge relays without distributing root secrets.
3. **Use OCapN-style sturdyrefs for revocable invitations**: Separating bootstrap sturdyrefs from live session capabilities lets users revoke an invitation link without disrupting already-established peer sessions.

## 5. References

1. [An Introduction to Petname Systems](http://www.skyhunter.com/marcs/petnames/IntroPetNames.html)
2. [Macaroons: Cookies with Contextual Caveats](https://research.google/pubs/macaroons-cookies-with-contextual-caveats-for-decentralized-authorization-in-the-cloud/)
3. [Biscuit Documentation](https://www.biscuitsec.org/)
4. [Biscuit Repository](https://github.com/biscuit-auth/biscuit)
5. [OCapN Specification Site](https://ocapn.org/)
   | Primitive | Cryptographic Basis | Offline Attenuation | Decentralized Verification | Primary Role in ID |
   | --- | --- | --- | --- | --- |
   | Petname Model | Local map: Petname <-> Public Key | N/A (naming layer) | Local per-user trust | Anti-phishing contact and space labels |
   | Macaroons | Chained HMAC (symmetric) | Yes (append caveats) | Issuer-only (shared secret) | Single-service scoped API leases |
   | Biscuit | Ed25519 chained blocks + Datalog | Yes (append check blocks) | Any holder of public key | Cross-node delegated capabilities |
   | OCapN / CapTP | Unforgeable object refs over Netlayers | Via membrane / facet objects | Peer-to-peer session | Live remote object messaging and handoffs |
