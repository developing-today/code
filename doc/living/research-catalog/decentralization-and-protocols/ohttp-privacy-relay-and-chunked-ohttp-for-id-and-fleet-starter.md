# Starter Draft: Oblivious HTTP (OHTTP) Telemetry & Private API Proxy for id & Fleet

- **Slug**: `ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Oblivious HTTP (RFC 9458) & Binary HTTP (RFC 9292): Double-Blind HPKE Privacy Relays (2026)](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)

## Open Questions to Verify in Next Pass

1. **Relay + Gateway Operator Split**: Evaluate pairing a third-party OHTTP Relay (e.g., Fastly) with Cloudflare's OHTTP Gateway — or Cloudflare's OHTTP Relay with a self-hosted Rust OHTTP gateway in Fleet — to preserve strict non-collusion.
2. **Rust `ohttp` + `bhttp` Crate Audit**: Evaluate `ohttp` / `bhttp` Rust crates for `id` desktop, Android, and Wasm clients, including chunked OHTTP streaming support.
3. **OHTTP + Privacy Pass Composition**: Design an IP-blind, unlinkable telemetry endpoint combining OHTTP outer encapsulation with a Privacy Pass `PrivateToken` inner header.
