# NATS NKeys, Operator Mode JWTs & Auth Callout

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

NATS **Operator Mode** eliminates server-side user lists through a 3-link Ed25519 **NKey** + signed **JWT** trust chain (**Operator → Account → User**) verified dynamically via a server-generated connect nonce ([NATS Decentralized Authentication](https://docs.nats.io/learn/security/decentralized-auth), [NATS Operator Mode](https://docs.nats.io/learn/security/operator-mode)). For external IdPs (OIDC/LDAP) or custom policy engines, **Auth Callout** delegates authorization over `$SYS.REQ.USER.AUTH` using one-time `user_nkey` anti-replay tokens ([NATS Auth Callout](https://docs.nats.io/learn/security/auth-callout)).

## Research Questions for `r2` Promotion

1. **Scoped Signing Keys & Instant Revocation**: Benchmark revocation propagation across super-clusters and leaf nodes when pushing updated account JWTs.
2. **Auth Callout + XKey Encryption**: Verify ADR-26 `xkey` payload encryption so `$SYS.REQ.USER.AUTH` credentials are never visible in plaintext inside the callout account.
3. **Short-Lived User Creds vs. Browser `jwt_cookie`**: Design a zero-seed browser/mobile token refresh flow compatible with Cloudflare Access / OIDC.

## Related Catalog Entries

- [NATS JetStream, Superclusters & Leaf Nodes](../software-tools/nats-jetstream-leaf-nodes-edge-messaging.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Initial Sources

- [NATS Documentation — Decentralized Authentication](https://docs.nats.io/learn/security/decentralized-auth)
- [NATS Documentation — Operator Mode](https://docs.nats.io/learn/security/operator-mode)
- [NATS Documentation — Auth Callout](https://docs.nats.io/learn/security/auth-callout)
