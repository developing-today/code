# NATS Decentralized JWT & Ed25519 NKeys Auth: Operator/Account/User Trust Chains

- **Status:** `Deep Research Complete (r2)`
- **Category:** `protocol-standard`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`nsc-nats-nkeys-jwt-tooling.md`](../software-tools/nsc-nats-nkeys-jwt-tooling.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

NATS Operator Mode eliminates centralized user databases and server-side secret storage by organizing identities into a **three-tier Ed25519 cryptographic trust chain**: **Operator → Account → User**, encoded as signed **NATS JWTs** paired with **NKeys** (public keys prefixed `O...`/`A...`/`U...` and private seeds prefixed `S...`) ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth), [NATS Operator Mode Docs](https://docs.nats.io/learn/security/operator-mode)). NATS servers never store user definitions or private keys; instead, clients prove possession of their user seed at connect time via a fresh server-generated nonce challenge.

## 2. Architecture, Mechanics & Trust Chain

### 2.1 Three-Tier Verification Flow

1. **Operator (`O...`)**: Root of trust embedded directly in `nats-server` config (`operator` JWT + `system_account` + `resolver_preload`). Signs Account JWTs and enforces cluster-wide topology/limits ([NATS Operator Mode Docs](https://docs.nats.io/learn/security/operator-mode)).
2. **Account (`A...`)**: Multi-tenant isolation boundary (isolated subject namespace, JetStream quotas, cross-account exports/imports, and revocation list). Account JWTs are pushed to the server's resolver directory (`nats auth account push`) — **never** individual user JWTs ([NATS Operator Mode Docs](https://docs.nats.io/learn/security/operator-mode)).
3. **User (`U...`)**: Packaged as a `.creds` file containing both the signed User JWT and the user's private NKey seed (`SU...`). On connect, `nats-server` sends a fresh random nonce; the client signs it with the user seed and presents the User JWT. The server verifies: (a) nonce signature matches user public key, (b) User JWT was signed by the Account (or a delegated **scoped signing key**), and (c) Account JWT from the resolver was signed by the Operator ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth)).

### 2.2 Scoped Signing Keys & Revocation

- **Scoped signing keys (ADR-14)**: Instead of signing users directly with the Account's root identity key (where permissions live per-user and a leaked key can mint unrestricted users), NATS supports **scoped account signing keys** bound to a fixed role name and subject permission set. Every user signed by that key automatically inherits that exact scope ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth)).
- **Live revocation**: Adding a user's public key (with timestamp) to the Account JWT revocation list and pushing the Account JWT immediately rejects future connections _and_ disconnects currently connected sessions using that revoked identity ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth)).

### 2.3 Delegated Multi-Team & Edge Leaf-Node Operations

- Because Operator keys and Account signing keys can be held by separate teams, platform administrators can govern tenant quotas via Operator-signed Account JWTs while application teams or automated signup services mint short-lived User JWTs programmatically without touching `nats-server` configs ([NATS JWT Docs](https://github.com/nats-io/nats.docs/blob/master/running-a-nats-service/nats_admin/jwt.md)).
- Leaf nodes running on edge devices or remote `Fleet` sites connect into a hub cluster using a single Account `.creds` file, isolating local traffic while selectively bridging subjects across WAN links.

## 3. Failure Modes & Operational Gotchas

1. **Losing the Operator seed (`SO...`)**: Without the offline Operator seed, you cannot add or re-sign any Account JWT. Always create an encrypted offline backup (`nats auth operator backup --key <curve-nkey>`) before deploying ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth)).
2. **Editing an Account locally without pushing**: `nats auth account edit` only mutates the local workstation store; until pushed to the server resolver, running servers silently enforce the stale Account JWT ([NATS Operator Mode Docs](https://docs.nats.io/learn/security/operator-mode)).
3. **Treating scoped-key removal as an "in-place edit"**: NATS CLI does not edit a scoped signing key's permissions in place; removing and re-adding the role mints a new key and **mass-revokes** every existing user signed by the old key (`nats: Authorization Violation`) ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth)).
4. **Leaking `S...` seeds or `.creds` files**: Any `S`-prefixed string is a raw private seed; never paste it into configs, logs, or container images (enforce `0600` secret mounts and use short-lived user JWT expirations where possible).

## 4. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm & Android clients**: Ed25519 nonce signing is lightweight (`< 50 µs` in Wasm/Rust/Kotlin) and works cleanly over NATS WebSocket (`wss://`) endpoints without requiring client-side X.509 mTLS certificate provisioning on mobile devices.
- **Offline-first edge**: Local leaf nodes validate User JWTs offline against cached Account JWTs with zero external IdP round-trips.

## 5. Evidence Quality & Source Separation

- **Verified facts**: Three-tier Operator/Account/User Ed25519 NKey chain, nonce challenge verification, server-side Account resolver vs. client-presented User JWTs, scoped signing keys (ADR-14), live disconnect on account push revocation, and the four documented operational pitfalls are verified directly from official `docs.nats.io` security documentation.
- **Architectural synthesis**: Mapping NATS multi-account isolation and leaf-node `.creds` to `Fleet`/`Super` is design guidance for `developing-today/code`.

## 6. Related Entities for Recursive Discovery

- [`nsc-nats-nkeys-jwt-tooling.md`](../software-tools/nsc-nats-nkeys-jwt-tooling.md) — `nsc` and `nats auth` CLI workflows & programmatic JWT minting.
- **NATS Callout Auth (`auth_callout`)** — Delegating external OIDC/JWT/SpiceDB verification to a stateless auth service while still issuing NATS User JWTs.
- **SPIFFE / SPIRE Workload Identity** — Complementary X.509/JWT-SVID workload attestation for Kubernetes/Talos pods.

## Supplemental: Relevance to `developing-today/code`

- **`Fleet` & `Super` multi-tenant messaging**: Running NATS in Operator Mode lets `Fleet` isolate `Super`, `Launchpad`, and `id` into separate cryptographic Accounts with scoped signing keys, zero central auth DB SPOF, and instant edge leaf-node bridging.

## 7. Primary Citations & Links

- [Decentralized Authentication — NATS Docs](https://docs.nats.io/learn/security/decentralized-auth)
- [Operator Mode — NATS Docs](https://docs.nats.io/learn/security/operator-mode)
- [Decentralized Authentication/Authorization Using JWT — `nats-io/nats.docs` (GitHub)](https://github.com/nats-io/nats.docs/blob/master/running-a-nats-service/nats_admin/jwt.md)
