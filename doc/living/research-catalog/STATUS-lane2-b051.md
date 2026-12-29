# Research Library Status — Lane 2 (`decentralization-and-protocols`) — Batch `b051`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Published At**: `2026-12-24T06:25:00Z`
- **Base Commit**: `9c20b01da3016639ea3bb8de8c829d4ca93c815e`
- **Bundle**: `research-library-lane2-b051-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b051`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `automerge-012-hexane-v1-samod-015-subduction-iroh-and-keyhive-beekem-2026` | Local-First & CRDTs | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `automerge-3-5-vs-loro-1-20-...`, `iroh-1-0-june-2026-...`, `subduction-iroh-v1-and-cloudflare-durable-objects-with-keyhive-for-id` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | Automerge `0.11`–`0.12` landed **Hexane v1** (2–9x faster, sealed API), `get_marks` 5,650x speedup (`9.05 ms -> 1.6 us`), **Author Provenance** + **Masking Changes by Author**, **`samod v0.15.0`** (JS wire-compatible Rust repo), **`automerge-repo v3.0.0-alpha.1`** on **Subduction** (`iroh v1.0`, `subduction_hyper`/Axum, `redb`, Cloudflare Durable Objects WIP), and **Keyhive** (`Keyline`, hardened `BeeKEM`, `keyhive_content` causal encryption, canonical codec). | `automerge-repo v3.0` and `automerge-repo-keyhive v0.8` are still alpha; Wasm size of combined `automerge 0.12 + keyhive` unmeasured; browser Iroh still limited. |
| `http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026` | HTTP/3 & P2P Relays | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `iroh-1-0-june-2026-...`, `wtransport-06-to-072-...`, `masque-connect-udp-and-quic-proxy-vs-iroh-relays-for-fleet-and-homelab` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **MASQUE** (`RFC 9298` CONNECT-UDP, `RFC 9484` CONNECT-IP, `draft-ietf-masque-quic-proxy-09` short-header forwarding without double encryption) tunnels UDP/QUIC/IP inside standard HTTP/3 on port 443 (Apple iCloud Private Relay, Cloudflare/Zscaler). Contrasted with **Iroh 1.0** public-key hole-punching relays (~95% direct); flagged **Dec 31, 2026** EOL for `iroh 0.35x` public relays. | Rust `quiche` vs. `quinn`/`h3` MASQUE server throughput and MTU clamping benchmarks needed. |
| `media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026` | QUIC Media & Pub-Sub | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `wtransport-06-to-072-...`, `http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026`, `cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Cloudflare MoQ Relays** are free in beta (Nov 2026) recommending **MoQT `draft-18`** with open-source Rust **`cloudflare/moq-rs`** (`draft-18-dev`), enabling sub-second CDN-style fan-out over QUIC/WebTransport without WebRTC SFU costs; C4M & Privacy Pass will replace URL-path tokens. | Pre-RFC wire churn across drafts (`14`/`16`/`18`); Safari & Discord Activity webview WebTransport coverage needs live verification. |

## Starter Drafts Added (`b051`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `subduction-iroh-v1-and-cloudflare-durable-objects-with-keyhive-for-id` | Local-First & CRDTs | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `automerge-012-hexane-v1-samod-015-subduction-iroh-and-keyhive-beekem-2026` |
| `masque-connect-udp-and-quic-proxy-vs-iroh-relays-for-fleet-and-homelab` | HTTP/3 & P2P Relays | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026` |
| `cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams` | QUIC Media & Pub-Sub | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026` |

## Newly Queued Items for Lane 2 (`lane2-b052+`)

1. **`backstitch-automerge-godot-collab-and-pushwork-directory-sync-2026`** (`queued`, priority: high) — Deep-dive Ink & Switch's **Backstitch** (local-first Godot collaboration alongside Git) and **Pushwork `3.0.0-sk.0`** (directory sync over Subduction + Keyhive) for `id` and ROC Arcade workflows.
2. **`privacy-pass-rfc9576-to-rfc9578-and-c4m-for-moq-and-edge-auth-2026`** (`queued`, priority: high) — Study Privacy Pass anonymous tokens (`RFC 9576`–`9578`) and C4M in-band auth for Cloudflare MoQ, MASQUE relays, and `id` edge services.
3. **`oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026`** (`queued`, priority: medium) — Evaluate Oblivious HTTP (OHTTP) alongside two-hop MASQUE for privacy-preserving telemetry and metadata-hiding API calls.
4. **`loro-1x-to-2x-and-diamond-types-2026-refresh`** (`queued`, priority: medium) — Refresh Loro and Diamond Types late-2026 benchmarks against Automerge `0.12` Hexane v1 and `yrs 0.28.2`.
