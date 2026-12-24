# Research Library Status — Lane 2 Batch `b059`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b059`
- **Bundle**: `research-library-lane2-b059-v1`
- **Base Commit**: `0f23c184a701f085a526e13bb740093c8f87e3dc`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026` | HTTP/3 Bound UDP & NAT Traversal | `decentralization-and-protocols` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `masque-connect-udp-bind-firewall-and-dplpmtud-for-id-starter`, `quinn-rs-quic-proto-transport-for-iroh-and-http3-2026`, `wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026` | `Refs #20785` | `draft-ietf-masque-connect-udp-listen-10` (Secdir-accepted Jun 2026) adds `Connect-UDP-Bind: ?1`, `Proxy-Public-Address`, Context-ID compression capsules, and client firewalling (closing uncompressed context) as a STUN/TURN replacement; MTU shifts can disrupt DPLPMTUD | Prototype `Connect-UDP-Bind` with inner Iroh/QUIC DPLPMTUD |
| `iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026` | P2P Relay Security & Hardening | `decentralization-and-protocols` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `iroh-142-dependency-floor-and-relay-timeout-gate-for-id-starter`, `iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026`, `iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id` | `Refs #20785` | `GHSA-9cgq-f6jg-g7w6` (Nov 18, 2026) lets a malicious non-home relay wedge an endpoint's entire relay transport silently by ignoring WebSocket close; fixed in `iroh 1.4.2` (note `iroh-blobs 0.105.0` & `p2panda 0.8.0` pinned `1.4.1`) | Enforce `iroh >= 1.4.2` via `cargo-deny` & add mock-relay close-timeout test |
| `willow-protocol-codeberg-migration-willow-go-gomobile-and-test-vectors-2026-refresh` | Local-First Data Models & Interop | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `willow-test-vectors-conformance-and-rust-vs-go-for-id-starter`, `willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026`, `willow25-meadowcap-and-drop-format-for-id-offline-sync` | `Refs #20785` | Upstream Willow repos (`willowprotocol.org` Nov 4, 2026; `willow_test_vectors` Aug 2026) moved to Codeberg; `willow-go` passes all 3,592 vectors (`willow_rs v0.7.0` byte-compat) + 4-ABI Android `gomobile`; `iroh-willow` stalled on `iroh 0.34.0` | Repoint Nix/test-vector mirrors to Codeberg; run negative vectors in `id` CI |
| `masque-connect-udp-bind-firewall-and-dplpmtud-for-id-starter` | HTTP/3 Bound UDP | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026`, `quinn-rs-quic-proto-transport-for-iroh-and-http3-2026` | `Refs #20785` | Starter spec for `Connect-UDP-Bind` firewalling + DPLPMTUD testing | Pending `quinn`/`quiche` prototype |
| `iroh-142-dependency-floor-and-relay-timeout-gate-for-id-starter` | P2P Supply-Chain Security | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026`, `iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id` | `Refs #20785` | Starter spec for `cargo-deny` `iroh >= 1.4.2` floor + adversarial relay close test | Pending `Cargo.lock` audit |
| `willow-test-vectors-conformance-and-rust-vs-go-for-id-starter` | Willow Conformance | `decentralization-and-protocols` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `willow-protocol-codeberg-migration-willow-go-gomobile-and-test-vectors-2026-refresh`, `willow25-meadowcap-and-drop-format-for-id-offline-sync` | `Refs #20785` | Starter spec for 3,592-vector Codeberg conformance harness in `id` | Pending Nix pin to Codeberg vectors |

## Newly Queued Next-Batch Candidates (Lane 2)

1. `draft-ietf-quic-multipath-rev21-and-rust-quic-implementations-2026` — `draft-ietf-quic-multipath` rev-21 status across `quiche`, `quinn`/`noq`, and `iroh`.
2. `iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026` — Deep dive into `iroh-blobs` custom storage backends (`Store::from_client`) and `CrashConsistency` recovery guarantees.
3. `p2panda-discovery-confidential-topics-and-p2panda-blobs-2026` — Confidential topic discovery & large-file transfer mechanics in the `p2panda` workspace.
4. `bab-rs-william3-vs-blake3-bao-tree-verified-streaming-2026` — Comparing Willow's `bab_rs` / WILLIAM3 hash tree against `iroh-blobs`'s BLAKE3/Bao-tree streaming.
