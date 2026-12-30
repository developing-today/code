---
slug: media-over-quic-moqt-draft-23-webtransport-and-sub-second-cdn-streaming-2026
title: "Media over QUIC Transport (draft-ietf-moq-transport-23, Nov 2, 2026): Pub/Sub over QUIC & WebTransport Closing the Sub-Second vs. CDN Gap"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - moqt-draft-23-vs-cloudflare-hls-for-lan-bot-streaming.md
---

# `Media over QUIC Transport` (`draft-ietf-moq-transport-23`, Nov 2, 2026): Pub/Sub over `QUIC` & `WebTransport` Closing the Sub-Second vs. CDN Gap

## Summary

IETF's **`Media over QUIC Transport` (`MOQT`, `draft-ietf-moq-transport-23`, Nov 2, 2026; IESG publication milestone Dec 31, 2026)** defines a cache-friendly publish/subscribe protocol over **QUIC and `WebTransport`** that breaks the classic _"CDN economics OR sub-second latency, pick one"_ trade-off—delivering **`200–500 ms` one-way live streams** through stateless edge relays at CDN cost rather than per-viewer WebRTC SFU cost.

## Architecture & Evolution

- **IETF `moq` Working Group Roadmap (Late 2026–Early 2027)**:
  - `draft-ietf-moq-transport-23` (Nov 2, 2026, eds. Google/Meta): Core pub/sub transport over QUIC & `WebTransport`, targeting IESG publication **Dec 31, 2026**.
  - `draft-ietf-moq-c4m`: Authentication using Common Access Tokens (milestone **Dec 31, 2026**).
  - `draft-ietf-moq-loc`: Low Overhead Media Container (milestone **Mar 31, 2027**).
- **Decision Thresholds (2026 Production Guide)**:
  - **Audience**: `< 1k` concurrent -> WebRTC is fine; `1k–10k` -> MoQ vs. SFU trade-off; `> 10k` -> MoQ relay model wins decisively.
  - **Latency**: `< 250 ms` two-way conversational -> WebRTC; `200–500 ms` one-way -> **MoQ**; `2 s+` acceptable -> **HLS** (save engineering effort).

## Design Trade-Offs & Failure Modes (5 Real-World 2026 Pitfalls)

1. **Single-Stream Head-of-Line Blocking**: Packing audio and video onto one QUIC stream stalls everything on a lost packet—production deployments must isolate tracks/groups across separate QUIC streams.
2. **No Standardized Server-Side ABR Yet**: Client-side ABR (picking 720p vs. 1080p from the track catalog) works today, but relay-driven server-side ABR remained unfinished as of Sep 2026.
3. **E2EE != DRM**: `draft-ietf-moq-secure-objects` provides per-object E2E encryption, not Widevine/PlayReady/FairPlay DRM (though CMSF carries CMAF segments).
4. **Sparse Observability**: Lacks WebRTC's mature `getStats()` counters—operators must instrument per-track RTT, group delivery time, and late-object rates themselves.
5. **Fast Wire-Format Churn**: Five transport drafts (`-18` to `-22`) shipped between May and Oct 2026 (now `-23`), forcing teams (including Meta/Instagram) to pin exact draft revisions across clients and relays.

## Cross-Platform, Wasm & Android Implications

- Runs natively over QUIC (`quinn`/`iroh` in Rust, Android/iOS) and in browsers via **`WebTransport`**, enabling one relay protocol across web Activities and native apps.

## Concrete Relevance to `developing-today/code`

- **LAN-to-Edge Live Streaming**: Compare **[`MOQT draft-23` vs. Cloudflare HLS for LAN bot / Discord Activity streaming](moqt-draft-23-vs-cloudflare-hls-for-lan-bot-streaming.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `draft-ietf-moq-transport-23` (Nov 2, 2026), IETF `moq` WG milestones (`draft-ietf-moq-transport` & `draft-ietf-moq-c4m` Dec 31, 2026; `draft-ietf-moq-loc` Mar 31, 2027), and the 5 production migration caveats (stream isolation, client-only ABR, E2EE vs. DRM, sparse stats, `-18` to `-22` draft churn) are verified from `datatracker.ietf.org` and `forasoft.com` (Nov 3, 2026).

## Primary Citations

- [IETF Datatracker — `draft-ietf-moq-transport-23`: Media over QUIC Transport (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [IETF Datatracker — Media Over QUIC (`moq`) Working Group Charter & Milestones](https://datatracker.ietf.org/group/moq/about/)
- [Fora Soft — Media over QUIC Architecture 2026: Build & Migration Guide (Nov 3, 2026)](https://www.forasoft.com/blog/article/moq-application-development-architecture)
