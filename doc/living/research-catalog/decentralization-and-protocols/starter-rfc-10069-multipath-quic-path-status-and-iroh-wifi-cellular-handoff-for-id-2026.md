# Starter Draft: `RFC 10069` Multipath QUIC `PATH_STATUS` & Wi-Fi/Cellular Handoff for `id`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`RFC 10069` Multiple Paths for QUIC Deep Dive](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)

## Concrete Design Notes for `id` & `iroh`

1. **Active + Standby Path Policy**: On Android/mobile `id` clients, keep Wi-Fi as `PATH_STATUS_AVAILABLE` and cellular/Iroh-relay as `PATH_STATUS_BACKUP` once `quinn`/`iroh` expose `RFC 10069` path controls, avoiding stall windows during handoff.
2. **Backoff on Failed Path Probes**: Because failed path validations consume monotonic `Path ID`s and require explicit `PATH_ABANDON`, rate-limit interface-change probes to avoid exhausting `MAX_PATH_ID`.
3. **Cipher Suite Audit**: Confirm all QUIC TLS 1.3 cipher suites in `id`/`fleet` use >=12-byte AEAD nonces (standard AES-GCM / ChaCha20-Poly1305 satisfy `RFC 10069`'s 96-bit PPN nonce rule).
