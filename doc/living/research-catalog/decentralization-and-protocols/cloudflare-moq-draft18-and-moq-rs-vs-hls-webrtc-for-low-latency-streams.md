# Starter Draft: Cloudflare MoQ `draft-18` & `moq-rs` vs. HLS / WebRTC for Low-Latency Streams

- **Slug**: `cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Media over QUIC Transport (`MoQT` `draft-18`) and Cloudflare `moq-rs` Relays (2026)](./media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026.md)
- **Related Articles**:
  - [Starter: WTransport Browser-to-Rust HTTP/3 Streams & Datagrams for `id`](./starter-wtransport-browser-to-rust-http3-streams-and-datagrams-for-id-2026.md)

## Evaluation Scope

Test **`cloudflare/moq-rs` (`draft-18-dev`)** publishing a single LAN H.264/Opus stream to **Cloudflare MoQ Relays** (free beta) and subscribing from 50+ browser WebTransport tabs — measuring glass-to-glass latency, token rotation, and HLS fallback behavior for Discord Activity / ROC Arcade spectating.

## Open Questions to Verify in Next Pass

1. **Safari & Embedded WebView Support**: Verify WebTransport compatibility inside Discord Activity webviews (desktop, iOS, Android) vs. automatic HLS fallback.
2. **Short-TTL Token Minting**: Prototype a Cloudflare Worker endpoint that mints short-lived MoQ relay connection tokens per viewer until C4M / Privacy Pass lands.
