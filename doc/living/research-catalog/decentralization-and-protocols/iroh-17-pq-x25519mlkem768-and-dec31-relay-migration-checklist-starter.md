# Starter Draft: Iroh `v1.7.0` PQ (`X25519MLKEM768`) & Dec 31, 2026 Relay Migration Checklist

- **Slug**: `iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter`
- **Category**: P2P Transport & Modular Protocols
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Iroh 1.0–1.7 Modular Protocols Refresh](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- **Tracking**: `Refs #20785`

## Migration Checklist

1. **Audit `Cargo.lock` across `id` / `fleet` / `super`**: Confirm zero crates remain on `iroh 0.35.x` (public relay sunset **December 31, 2026**) or `0.9x`/`1.0.0-rcX` (ended September 30, 2026).
2. **Bump to `iroh v1.7.0`**: Gain default `X25519MLKEM768` PQ key exchange, Relay Protocol v3 (`X-Iroh-Endpoint-Id`), `noq 1.7.0`, `Connection::handshake_completed()` 0-RTT fix, and `RUSTSEC-2026-0346..0349` / `0385` / `0386` patches.
3. **Verify Crypto Backend in Nix & Android NDK Builds**: Confirm `aws-lc-rs` builds cleanly in Nix/Android CI or explicitly configure `tls-ring-ml-kem`.
4. **Upgrade Self-Hosted Relays**: Roll `iroh-relay v1.7.0` and `iroh-dns-server v1.7.0` with IPv6 `/64` pkarr rate limits and `X25519MLKEM768`.
