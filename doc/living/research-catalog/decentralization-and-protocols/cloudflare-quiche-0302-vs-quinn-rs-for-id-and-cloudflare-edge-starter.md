# Cloudflare `quiche` `0.30.2` vs. `quinn-rs` for `id` & Cloudflare Edge — Starter Draft

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick decision guide comparing **Cloudflare `quiche` `0.30.2`** (Dec 2026) against [Quinn (`quinn-rs`)](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) for Rust/C QUIC & HTTP/3 workloads.

## Key Takeaways

- **`0.28`–`0.30.2` Highlights**: Zero-copy `BufFactory` DATAGRAM APIs, MSRV Rust 1.88, Boring 5 post-quantum default (`ClientHello` may span multiple Initial packets), C FFI UAF fixes (`0.29.2`), HTTP/3 `SETTINGS_MAX_FIELD_SECTION_SIZE` 32 KiB default & `PathEvent` DoS bounding (`0.29.3`), and Dec 2026 connection-migration stall fixes (`0.30.2`) ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).
- **When to Pick Which**: Keep `quinn-rs` for pure-Rust `iroh`/`id`/Android/Nix portability; look to `quiche` for Cloudflare-edge parity, C FFI embedding, or strict sans-I/O custom packet-loop integration.
- **Next Step**: Read [cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md) for the complete breaking-change and security matrix.
