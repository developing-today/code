# `nsc` & `nats auth`: Offline Ed25519 Operator/Account/User JWT Tooling for NATS

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`nats-decentralized-jwt-nkeys-accounts-leaf-auth.md`](../protocols-standards/nats-decentralized-jwt-nkeys-accounts-leaf-auth.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**`nsc`** and the integrated **`nats auth`** CLI manage NATS Operator Mode key hierarchies, generating Ed25519 NKeys (`O...`, `A...`, `U...`, private seeds `S...`), signing hierarchical JWTs, creating `.creds` files, backing up encrypted operator stores, and pushing Account JWTs to NATS server resolvers ([NATS Decentralized Auth Docs](https://docs.nats.io/learn/security/decentralized-auth), [NATS Operator Mode Docs](https://docs.nats.io/learn/security/operator-mode)).

## 2. Architecture / Mechanics (Starter Summary)

- **Core lifecycle**: `nats auth operator add` → `nats auth account add` → scoped signing keys → `nats auth user add --credential` → `nats auth account push`.
- **Pending deep research**: Declarative GitOps management of Account JWTs (OpenTofu/Terraform NATS provider vs. `nsc` + SOPS/Age encrypted backups), automated short-lived credential minting in Rust (`nkeys`/`jwt`), and zero-downtime signing-key rotation runbooks.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`nats-decentralized-jwt-nkeys-accounts-leaf-auth.md`](../protocols-standards/nats-decentralized-jwt-nkeys-accounts-leaf-auth.md) for managing `Fleet` multi-tenant NATS credentials safely without leaking `S...` seeds.

## 4. Primary Citations & Links

- [Decentralized Authentication — NATS Docs](https://docs.nats.io/learn/security/decentralized-auth)
- [Operator Mode — NATS Docs](https://docs.nats.io/learn/security/operator-mode)
