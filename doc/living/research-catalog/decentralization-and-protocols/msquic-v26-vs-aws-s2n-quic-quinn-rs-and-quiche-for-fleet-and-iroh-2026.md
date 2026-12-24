# MsQuic `v2.6` vs. AWS `s2n-quic`, `quinn-rs` & `cloudflare/quiche` for `fleet` & Iroh

- **Slug**: `msquic-v26-vs-s2n-quic-quinn-quiche-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Microsoft MsQuic (`v2.5`–`v2.6`, 2025–2026) Deep Dive](./msquic-v25-to-v26-2025-2026-cross-platform-c-quic-windows-kernel-smb-over-quic-and-noms-2026-dpdk-2026.md)
  - [AWS `s2n-quic` (`1.93.0`, 2025–2026)](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)
  - [AWS `s2n-quic 1.93` vs. `quinn-rs` & `cloudflare/quiche`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)

## QUIC Stack Matrix

| Stack                   | Language & License         | Key Strength                                                           | Primary Limitation                                                               | Best Role for Us                               |
| :---------------------- | :------------------------- | :--------------------------------------------------------------------- | :------------------------------------------------------------------------------- | :--------------------------------------------- |
| **MsQuic `v2.6`**       | C/C++ (MIT)                | Windows kernel `msquic.sys`, SMB over QUIC, `.NET`, pluggable datapath | C memory-safety surface; Schannel kernel lacks 0-RTT; separate Linux `libmsquic` | Windows/homelab SMB over QUIC & `.NET` interop |
| **`quinn-rs`**          | Pure Rust (MIT/Apache-2.0) | First-class Rust async + Iroh P2P NAT traversal                        | No Windows kernel mode                                                           | `id` & Iroh P2P transport                      |
| **AWS `s2n-quic 1.93`** | Pure Rust (Apache-2.0)     | Kani formal verification harnesses                                     | Watch Dec 2026 DoS advisories; narrower P2P ecosystem                            | Hardened Rust QUIC server/edge services        |
| **`cloudflare/quiche`** | Rust + BoringSSL (BSD-2)   | Battle-tested Cloudflare HTTP/3 edge                                   | BoringSSL C build coupling                                                       | Cloudflare Workers / HTTP/3 edge parity        |
