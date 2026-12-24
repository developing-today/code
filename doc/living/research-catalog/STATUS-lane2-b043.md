# Research Library Status — Lane 2 (Decentralization & Protocols) — Batch 043

- **Batch ID**: `research-library-lane2-b043-v1`
- **Base Commit**: `64bbffc54c87ead27485877ec14d6c340202a502`
- **Date**: 2026-12-23
- **Tracking Refs**: `Refs #20785`
- **Catalog Overlap**: Verified zero duplicate slugs against `origin/main` across all catalog directories.

## Entries Added in Batch 043

| Topic                                                   | `r2` Deep Dive                                                                                                                                                                                                        | `r1` Starter Draft                                                                                                                                                                            | Primary Focus                                                                                                                                                                                          |
| :------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Slack Nebula `v1.9.7`–`v1.12.0` & Dec 2026 PQ Trunk** | [slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md](./decentralization-and-protocols/slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)               | [slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md](./decentralization-and-protocols/slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md) | TUN TSO/USO & UDP GSO/GRO offloads, 128-packet `sendmmsg`, CGO-free Go FIPS 140-3, `local_api` `/v1/identity`, `CVE-2025-62820`/`GHSA-69x3-g4r3-p962`, Android 11+ fix, and Dec 2026 `Noise_IX1+mlkem` |
| **Cloudflare `quiche` `0.26.0`–`0.30.2`**               | [cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md](./decentralization-and-protocols/cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)     | [cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md](./decentralization-and-protocols/cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md)         | Boring 5 PQ default & multi-packet `ClientHello`, zero-copy `BufFactory` DATAGRAMs, MSRV 1.88, C FFI UAF fixes, HTTP/3 DoS hardening, and Dec 2026 migration-stall fixes                               |
| **Braid-HTTP `draft-05` & `braid-subscriptions-00`**    | [braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md](./decentralization-and-protocols/braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md) | [braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md](./decentralization-and-protocols/braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md) | DAG `Version`/`Parents` headers, `Subscribe: stream, long-poll` + `209 Multiresponse` + `Incremental: ?1` + `105 Origin-Status`, pluggable `Merge-Type` (`simpleton`/`dt`), and Rust `braid_http_rs`   |

## Next Batch Queue

- Next Lane 2 batch number: **`lane2-b044`**.
