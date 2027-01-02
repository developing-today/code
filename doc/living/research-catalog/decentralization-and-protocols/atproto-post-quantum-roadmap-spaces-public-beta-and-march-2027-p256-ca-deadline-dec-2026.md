# Post-Quantum ATProto & Spaces Public Beta (Dec 2026): ECC Audit, Chrome March 2027 P-256 CA Deadline, and `X25519MLKEM768` Transport Migration

- **Date:** 2027-01-01
- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b242-v1`)
- **Tracking:** Refs #20785
- **Scope:** Analysis of AT Protocol's December 2026 post-quantum cryptography posture (`Post-Quantum Atproto`, Dec 4, 2026), Spaces Public Beta launch (Dec 1, 2026), Spring 2027 stabilization roadmap (Dec 23, 2026), and concrete transport/identity implications for `id`, `fleet`, and `launchpad`.

## 1. December 2026 Milestones & Triggering Context

December 2026 brought two major inflection points for AT Protocol ([AT Protocol Blog](https://atproto.com/blog)):

1. **Spaces Public Beta (Dec 1, 2026)** — Graduated **atproto Spaces** (permissioned, non-public data repositories with Jetstream-style sync and moderation primitives) from August 2026 alpha to public beta, followed by **Product Guidelines for Building on the Protocol** (Dec 17) and **AT Protocol Roadmapping (Spring 2027)** (Dec 23, shifting 2027 focus back to developer stability).
2. **Post-Quantum ATProto (Dec 4, 2026)** — Published by Daniel Holmgren in response to early-December 2026 cryptography advisories (including an NSA call to accelerate post-quantum adoption and Google's announcement that **Chrome will stop trusting P-256 certificate authorities starting March 15, 2027**, alongside a CIRG assessment that an Anthropic PQ-weakening paper is not a practical blocker to PQ migration) ([Post-Quantum Atproto](https://atproto.com/blog/post-quantum-atproto), [AT Protocol Developers post](https://bsky.app/profile/atproto.com/post/3n3uldfjzqs22)).

## 2. Cryptographic Inventory: PQ-Safe vs. ECC Surfaces

Holmgren's audit draws a sharp boundary between ATProto's symmetric/hash primitives and its elliptic-curve surfaces ([Post-Quantum Atproto](https://atproto.com/blog/post-quantum-atproto)):

### Unaffected (Considered Post-Quantum Secure)

- **SHA-256** hashes across content addressing and protocol structures.
- **Merkle Search Tree (MST)** used for public broadcast repositories.
- **LtHash** homomorphic cryptographic commitment used for Spaces repositories.
- **HMAC-SHA256 / HKDF-SHA256** used to authenticate Spaces repositories.

### Elliptic-Curve Surfaces Requiring Migration (No RSA Used)

- **ECDSA signatures** on public broadcast repository commits.
- **ECDSA signatures** on `did:plc` operations.
- **ECDSA signatures** on OAuth credentials, service auth tokens, and Spaces credentials.
- **ECDH** used to establish a shared secret for Spaces repository HMACs.

### Store-Now-Decrypt-Later (SNDL) Threat Model Distinction

- **Protocol layer:** ATProto carries **no protocol-level ciphertext**; ECDH is used only to derive shared secrets for HMAC authentication rather than payload encryption, so ATProto itself is not exposed to SNDL decryption at the protocol layer ([Post-Quantum Atproto](https://atproto.com/blog/post-quantum-atproto), [Daniel Holmgren clarification](https://bsky.app/profile/dholms.xyz?ref=atprotocol.dev)).
- **Transport layer (immediate priority):** Because ATProto relies on HTTPS/TLS for transport confidentiality, Bluesky is upgrading its infrastructure to hybrid post-quantum TLS key exchange (**`X25519MLKEM768`**) and urging all Atmosphere service operators to do the same ahead of the **March 15, 2027** Chrome P-256 CA distrust cutoff ([Post-Quantum Atproto](https://atproto.com/blog/post-quantum-atproto)).

## 3. Architecture, Trade-Offs & Open Migration Gaps

- **Dual-signature transition vs. historical provenance:** Adding post-quantum signatures (such as ML-DSA) alongside legacy ECDSA keys allows forward-looking authentication and `did:plc` rotation, but community discussion flags an unresolved provenance trade-off: independent verification of historical `did:plc` genesis and pre-rotation commits remains anchored to classical ECDSA unless opting into a new PQ-native DID with a redirect ([AT Protocol Developers thread](https://bsky.app/profile/atproto.com/post/3n3uldfjzqs22), [Atpota.to summary](https://atpota.to/blog/3n43o46mvkk7o)).
- **Spaces confidentiality boundary:** Because Spaces currently authenticates via `LtHash` + `HMAC-SHA256` over TLS rather than end-to-end protocol-level encryption, private Spaces data depends strictly on **transport PQ TLS (`X25519MLKEM768`)** and trusted PDS/host enforcement — unlike E2EE-by-construction systems such as **Keyhive** or **Willow + Meadowcap** encrypted payloads.
- **Chrome March 15, 2027 CA deadline:** Any self-hosted PDS, AppView, relay, or Cloudflare/edge termination serving browser clients must verify its certificate chain is free of distrusted P-256 CA roots and negotiates `X25519MLKEM768` before March 15, 2027.

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`)

1. **`id` cryptographic agility & TLS floor:** Ensure `id` HTTPS/QUIC endpoints (via `rustls 0.23+` / `0.24` and Cloudflare edge termination) enable **`X25519MLKEM768`** and audit all CA chains ahead of **March 15, 2027**.
2. **Protocol selection (`id` private spaces vs. E2EE):** ATProto Spaces Public Beta is strong for federated, permissioned server-enforced data with PQ-safe commitments (`LtHash`), whereas zero-trust E2EE local-first sync in `id` still requires client-side encryption (e.g., Keyhive/BeeKEM or Willow + PQ KEM/HPKE).
3. **DID & key-rotation audit:** Track ATProto's Spring 2027 PQ signature spec (`ML-DSA` alongside ECDSA in `did:plc` and OAuth/service auth tokens) so `id`'s identity bridge avoids hard-coding single-algorithm P-256/K-256 assumptions.

## 5. Related Research Catalog Notes

- [atproto-spaces-alpha-zds-zig-pds-and-rust-pds-cloudflare-durable-objects-for-id-2026.md](atproto-spaces-alpha-zds-zig-pds-and-rust-pds-cloudflare-durable-objects-for-id-2026.md)
- [atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md](atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
- [atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026.md](atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026.md)
- [rsky-rust-atproto-pds-router-and-atproto-spaces-alpha-lthash-permissioned-data-for-id-and-cloudflare-2026.md](rsky-rust-atproto-pds-router-and-atproto-spaces-alpha-lthash-permissioned-data-for-id-and-cloudflare-2026.md)
- [rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md](rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md](ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
