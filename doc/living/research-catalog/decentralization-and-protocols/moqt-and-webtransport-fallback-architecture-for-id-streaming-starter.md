# MOQT & WebTransport Fallback Architecture for id Streaming (Starter Draft)

- **Slug**: `moqt-and-webtransport-fallback-architecture-for-id-streaming-starter`
- **Category**: Real-Time Transport & Fallback Design
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [WebTransport over HTTP/3 (draft-17), Safari 26.4 Baseline & MOQT (draft-23) vs. WHIP (RFC 9725) (2026)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Define a concrete transport selection and fallback ladder for `id` web clients and live media features:

1. **Primary Browser Pipe**: WebTransport over HTTP/3 (Baseline since Safari 26.4) for multiplexed streams + datagrams to Rust edge/origin servers.
2. **UDP/443 Fallback Telemetry**: Detect corporate/carrier UDP/443 blocks cleanly and fall back to WebSockets (data) or WHIP/LL-HLS (media), recording fallback rates.
3. **2027 MOQT Migration Path**: Track `draft-ietf-moq-transport` and Cloudflare `moq-rs` for unified sub-second pub/sub fan-out.
