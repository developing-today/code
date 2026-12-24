# Starter Draft: Privacy Pass Anonymous Rate Limiting on Cloudflare Workers for id & Launchpad

- **Slug**: `privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Privacy Pass (RFC 9576–RFC 9578): Anonymous Blind-Signature Tokens for Edge, Workers & Relay Auth (2026)](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)

## Open Questions to Verify in Next Pass

1. **Cloudflare Workers Redemption Ergonomics**: Test verifying `PrivateToken` headers from Cloudflare's public `RFC 9578` issuer inside a Launchpad Worker and measure per-request CPU overhead.
2. **Spent-Token Replay Window**: Design a low-cost replay cache (e.g., short-TTL Durable Object or KV bloom filter) scoped per challenge epoch.
3. **Rust Client Issuance**: Audit Rust Blind RSA (`RFC 9578` token type 2) crates for embedding Privacy Pass issuance inside native/Wasm `id` clients.
