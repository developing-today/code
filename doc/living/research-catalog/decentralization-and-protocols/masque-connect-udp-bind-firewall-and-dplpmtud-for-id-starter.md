# MASQUE `Connect-UDP-Bind` Firewalling & DPLPMTUD Prototype for `id` (Starter Draft)

- **Slug**: `masque-connect-udp-bind-firewall-and-dplpmtud-for-id-starter`
- **Category**: HTTP/3 Bound UDP Proxying & NAT Traversal
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [MASQUE `CONNECT-UDP-Listen` (`draft-ietf-masque-connect-udp-listen`)](./masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Using `Connect-UDP-Bind: ?1` with compressed Context IDs and a closed uncompressed context lets `id` native clients replace custom TURN relays with standard HTTP/3 edges while blocking unsolicited UDP packets at the proxy.

## Open Questions & Prototype Plan

1. Verify how inner Iroh/QUIC `DPLPMTUD` behaves when transitioning a peer from uncompressed to compressed Context IDs.
2. Confirm Context ID cap enforcement and stream-abort recovery in `quinn`/`quiche` MASQUE prototypes.
