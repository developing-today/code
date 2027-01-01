---
title: "iroh-live & MoQ 0.22 (Dec 2026): moq-lite-07, kuic/rind, moq-transport-noq, rcan Access Control, Android AHardwareBuffer Zero-Copy & vs. iroh-roq/WebRTC for id and roc-arcade (2026)"
slug: iroh-live-and-moq-022-dec-2026-moq-lite-07-moq-transport-noq-rcan-access-android-ahardwarebuffer-and-vs-iroh-roq-webrtc-for-id-and-roc-arcade-2026
lane: decentralization-and-protocols
status: completed
last_researched_at: 2026-12-31
next_refresh_at: 2027-06-30
refs:
  - "#20785"
---

# `iroh-live` & MoQ 0.22 (Dec 2026): `moq-lite-07`, `kuic`/`rind`, `moq-transport-noq`, `rcan` Access Control & Android Zero-Copy Media (2026)

## Executive Summary

December 2026 marked a decisive architectural split—and maturation—in the Rust **Media over QUIC (MoQ)** and **Iroh** streaming ecosystem. On December 8, 2026, **MoQ 0.22** (`moq.dev`) shipped a massive release (5,241 commits, +1.44M / -406k lines) that finalized **`moq-lite-07`** with transport-layer timestamps, introduced a custom multi-core sans-IO QUIC stack (**`kuic`** + **`rind`** crypto + **`kongest`** congestion control), added native hardware video/audio crates (**`kodecs-*`**), and **removed built-in `iroh` transport and WASM support** (`#7345`, `#8271`, `#7475`), explicitly delegating P2P NAT-traversed Iroh streaming to **`n0-computer/iroh-live`**.

In turn, **`n0-computer/iroh-live`** (Apache-2.0/MIT, early tech preview, git dependencies on `moq` and `rcan`) rebased onto **MoQ 0.22** and **`moq-lite-07`** (`#171`, `#190`), layering **`moq-transport-noq`** and **`moq-transport-iroh`** over `moq-net`'s generic transport trait. It now ships a complete P2P media stack—CLI (`irl`), browser bridge relay (`iroh-live-relay` with `@moq/watch` & `@moq/publish` 0.22), multi-party rooms (`iroh-live-rooms`), capability-based access (`moq-ext-access` via `rcan`), and a verified **Android hardware H.264 + zero-copy EGL `AHardwareBuffer` demo** (`demos/android`).

For `developing-today/code` (**`id`**, **`roc-arcade`**, **`fleet`**, and homelab LAN/Discord Activity streaming), **`iroh-live` + `moq-lite-07`** is now the clearest path for unified P2P voice/video/screen-share and low-latency spectator streams over existing Iroh endpoints—without maintaining a separate WebRTC/ICE/TURN stack—while MoQ 0.22's `moq-relay` + `kuic` stack remains the right tool when multi-viewer CDN/relay fanout is the primary goal.

---

## 1. Architecture & The Dec 2026 MoQ 0.22 / `iroh-live` Split

### 1.1 Why Upstream MoQ 0.22 Removed `iroh`—and How `iroh-live` Bridges It

In the [MoQ 0.22 release announcement (Dec 8, 2026)](https://moq.dev/blog/update-022), author Luke Curley (`@kixelated`) explained why upstream `moq-relay` / `moq-native` dropped built-in Iroh support: MoQ's primary design target is **relay-driven fanout** over the internet (with native P2P only on local networks), whereas Iroh hole-punching is optimized for direct peer-to-peer connectivity rather than large-scale fanout. Rather than hard-wiring Iroh into `moq`, `moq-net` exposes a generic transport trait that **`n0-computer/iroh-live`** implements externally:

- **`moq-transport-noq` & `moq-transport-iroh`**: Decoupled transport adapters built on `noq` and Iroh endpoints, speaking **`moq-lite-07` only** between Iroh peers (`#190`).
- **`iroh-live` & `iroh-live-node`**: Core facade and node runtime (`crypto-rind` optional behind `#182`) multiplexing each video rendition and audio track onto independent QUIC streams so a lost video packet never head-of-line blocks audio.
- **`iroh-live-cli` (`irl`)**: Rolling-release CLI (`irl publish`, `irl publish --test-source`, `irl watch <TICKET>`, `irl call`) printing a shareable ticket and QR code; OpenH264 software fallback is optional behind the default `openh264` feature.
- **`iroh-live-relay`**: Media relay bridging Iroh P2P streams to web browsers (`http://localhost:4443/?name=<TICKET>` via `@moq/watch` and `@moq/publish` 0.22). Notably, `#194` temporarily dropped `--auth-url` until external grants can be safely clamped.
- **`iroh-live-rooms`**: Multi-party room primitives with leave-on-drop semantics, member presence, and shared `Pending` state (`#151`).
- **Extension crates**: `moq-ext-access` (`rcan` capability access), `moq-ext-adaptive` (rendition selection), `moq-ext-sources`, `moq-ext-player`, `moq-ext-publisher`, `moq-ext-json`, and `moq-ext-egui`.

### 1.2 `moq-lite-07` Wire Innovations (Dec 2026)

MoQ 0.22 finalized **`draft-lcurley-moq-lite-07`** (roughly a quarter the size of IETF `moq-transport`, with core race conditions checked via TLA+) alongside 12 companion drafts (`moq-hang-04`, `moq-timestamp-02`, `moq-flate-01`, `moq-cluster-02`, `moq-e2ee-01`, `qmux-websocket-01`, etc.):

1. **Transport-Layer Timestamps**: Groups are keyed and addressed by their first frame's monotonic timestamp (bounded to $2^{61} - 1$; JS uses `BigInt` past $2^{53}$). Applications can subscribe from `Delay { min, max }` or fetch historical time ranges (`Anchor::Oldest`), and relays can drop stale frames based on encode time rather than receive time. For IETF `moq-transport` (drafts 18, 20, 22 default; draft 23 opt-in) interoperability, `moq-timestamp-02` encodes timestamps into Group ID + Object ID.
2. **Range-Based Subscriptions & `FETCH` Removal**: `FETCH` is removed from `moq-lite-07`; bounded `SUBSCRIBE` ranges (`SUBSCRIBE_START`, `SUBSCRIBE_UPDATE` by range ID) serve past groups and may start mid-group so route switches resend nothing. `TRACKS` enables live track discovery in addition to broadcast discovery.
3. **Native Per-Group DEFLATE Compression (`moq-flate-01`)**: Using `Z_SYNC_FLUSH` to share compression dictionaries across frames within a group (`compressed: true`), benchmarks reported in the [MoQ 0.22 release notes](https://moq.dev/blog/update-022) show:

| Payload Strategy         | No DEFLATE | DEFLATE per Frame | DEFLATE per Group (`Z_SYNC_FLUSH`) |
| :----------------------- | :--------: | :---------------: | :--------------------------------: |
| **Raw JSON (No deltas)** |  0% saved  |     39% saved     |           **89% saved**            |
| **JSON Merge Patch**     | 58% saved  |     72% saved     |           **91% saved**            |

This makes `moq-lite-07` compelling not only for audio/video, but also for **live telemetry, cursor/presence streams, and game-state snapshots** (including Protobuf or JSON tracks).

---

## 2. `kuic`, `rind`, `kongest` & Performance Engineering

Upstream MoQ 0.22 replaced `quinn`/`noq` inside its relay/client stack with **`kuic`** (a sans-IO QUIC v1 state machine forked from `quinn-proto`, running on `moq-tokio` and `moq-uring`), specifically tuned for real-time latency parity with WebRTC:

- **Multi-Core Sharding**: Opt-in per-core QUIC endpoint sharding on Linux (`[runtime] workers`), steering packets to owning cores via QUIC-LB server IDs (addressing `quinn`'s single-socket bottleneck).
- **Memory & Crypto Gains**: Idle connection state dropped from **187 KB** (previously 1+ MB) down to **93 KB** (with a ~1 KiB QUIC event queue), and crypto is reported **~1.4x faster** via **`rind`** (vendor-reported benchmark in [MoQ 0.22](https://moq.dev/blog/update-022); `iroh-live-rooms` also gates `rind` behind `crypto-rind`).
- **Real-Time Congestion & Extensions**: Defaults to **BBR3** tuned for real-time (**KBR** with forward-delay bound and app-limited ProbeRTT skip), exposes pluggable congestion controllers via **`kongest`** (with **GCC** and **SCReAMv2** behind a lab feature), and implements `draft-ietf-quic-receive-ts`, `draft-ietf-quic-ack-frequency`, `draft-ietf-quic-reliable-stream-reset`, plus early **RFC 10069** multipath QUIC frame/CID groundwork (not yet active end-to-end).
- **Relay Operations**: Zero-drop draining restarts via socket handover, automatic 10% free-memory guard, single TCP port multiplexing HTTP/RTMP/RTMPS/`tls://` and single UDP port for QUIC/WebRTC, WebSocket fallback (`qmux-websocket`) that upgrades back to QUIC when UDP becomes available, and NixOS cluster mTLS peer authentication (`#9403`, `#8301`).

---

## 3. Native Hardware Media, Android Zero-Copy & Security Model

### 3.1 `moq-video`, `kodecs-*` & `demos/android`

MoQ 0.22 eliminated FFmpeg wrappers in favor of Rust-native hardware codec bindings (`moq-dev/kodecs`: `kodecs-h264`, `kodecs-h265`, `kodecs-opus`, `kodecs-nvenc`, `kodecs-vaapi`, `kodecs-v4l`, `kodecs-pipewire`, `kodecs-alsa`, `kodecs-srt`, `kodecs-rtmp`):

- **Encode**: VideoToolbox (macOS), Media Foundation (Windows), NVENC + VA-API (Linux), MediaCodec (Android), and opt-in OpenH264 software fallback.
- **Decode & Zero-Copy Render**: VideoToolbox, Media Foundation/DXVA, NVDEC/VA-API, MediaCodec (plus libvpx VP8/VP9 and AV1 on NVDEC/MediaCodec), rendered zero-copy into **`wgpu`** wherever the GPU can import the decoded surface.
- **`iroh-live/demos/android`** ([README](https://github.com/n0-computer/iroh-live/blob/main/demos/android/README.md)): Verified two-way audio/video between an Android device (`arm64-v8a`, `minSdk 26` for AAudio, `targetSdk 34`, `compileSdk 35`) and Linux desktop. Kotlin captures frames via **CameraX** and pushes NV12 buffers through `IrohBridge.pushCameraNv12` into Rust `iroh-live`; hardware H.264 uses `MediaCodec` (OpenH264 fallback), decoded frames render **without a CPU copy via EGL `AHardwareBuffer` import**, and `aec` handles acoustic echo cancellation. Built with `cargo-ndk` + `cargo-make`.
- **`iroh-live/demos/pi-zero`**: Raspberry Pi camera publisher with an e-paper QR display and GLES2 viewer—validating embedded/SBC viability.

### 3.2 Auth, Access Control & Failure Modes

- **Prefix-Only Grants (No Wildcards)**: MoQ 0.22 removed `moq-pattern` wildcard grants (`meeting/**/alice.*`) because wildcards break dynamic mesh routing; grants are now strict path prefixes signed by ES256 or EdDSA keys with nested bitrate caps and inline token refresh.
- **Grant Clamping Hazard (`iroh-live-relay` `#194`)**: `iroh-live-relay` explicitly removed `--auth-url` until external authorization responses can be clamped to scoped permissions—a critical reminder not to trust unclamped webhook grants on public relays.
- **API Volatility & Packaging**: `iroh-live` is explicitly marked **early tech preview**, relies on git dependencies (`moq`, `rcan`), and is **not yet published on `crates.io`**. Upstream MoQ 0.22 also **removed Rust-to-WASM compilation** (`#7475`), meaning browser clients must use the TypeScript `@moq/net` / `@moq/watch` / `@moq/publish` packages talking to a relay (or WebTransport/WebSocket fallback) rather than compiling `iroh-live` to Wasm directly.

---

## 4. Comparison: `iroh-live` (`moq-lite-07`) vs. `iroh-roq`, WebRTC & MoQ Relay

| Dimension                 | `iroh-live` (`moq-lite-07` over Iroh)                   | `iroh-roq` (`callme` / RTP over QUIC) | WebRTC (`str0m` / `webrtc-rs` / browser) | MoQ 0.22 Relay (`kuic` + `moq-relay`)              |
| :------------------------ | :------------------------------------------------------ | :------------------------------------ | :--------------------------------------- | :------------------------------------------------- |
| **Primary Topology**      | Direct P2P (Iroh NAT traversal + Iroh relays)           | Direct P2P (Iroh)                     | Direct P2P (ICE/STUN/TURN) or SFU        | Relay-mesh / CDN fanout (LAN P2P only)             |
| **Wire Protocol**         | `moq-lite-07` over `noq`/Iroh QUIC streams              | RTP-over-QUIC (stalled WGLC)          | SRTP/DTLS/SCTP/ICE                       | `moq-lite-07` & `moq-transport` 18/20/22/23        |
| **Browser Support**       | Via `iroh-live-relay` + `@moq/watch` 0.22               | Poor (no native browser RoQ)          | Native in all browsers                   | Native WebTransport + `qmux-websocket` fallback    |
| **Simulcast / Adaptive**  | Built-in (`moq-ext-adaptive`, per-track QUIC streams)   | Manual RTP layer                      | Built-in (SVC/simulcast)                 | Built-in + bitrate-capped grants + `moq-archive`   |
| **Android Hardware Path** | Verified `MediaCodec` + EGL `AHardwareBuffer` zero-copy | Audio-focused (`callme`)              | Mature (`libwebrtc`), heavy C++ dep      | Kotlin bindings (`maven.moq.dev`) + `MediaCodec`   |
| **Stability (Dec 2026)**  | Early tech preview (git deps, not on `crates.io`)       | Niche / experimental                  | Mature standard, complex signaling       | Fast-moving 0.22 (breaking releases, 5.2k commits) |

---

## 5. Concrete Relevance to `developing-today/code` (`id`, `roc-arcade`, `fleet`, Homelab)

1. **`id` (P2P Audio/Video Calls & Screen Share)**: `iroh-live` reuses the exact Iroh endpoint identity, NAT traversal, and relay infrastructure `id` already targets—avoiding a parallel ICE/TURN/SDP stack. Its `demos/android` architecture (`CameraX` -> JNI NV12 -> Rust `iroh-live` -> `MediaCodec` + EGL `AHardwareBuffer` zero-copy + `AAudio` AEC) is a ready-made blueprint for `id`'s Android client once `iroh-live` stabilizes onto `crates.io`.
2. **`roc-arcade` (Low-Latency Spectator Streaming & State Tracks)**: `moq-lite-07`'s independent QUIC streams per track plus native per-group `Z_SYNC_FLUSH` DEFLATE (**89%–91% JSON reduction**) allow streaming both hardware-encoded gameplay video and compressed input/state telemetry on a shared transport timestamp clock without video loss stalling audio or state updates.
3. **Homelab / Multi-Viewer LAN Streaming (e.g., Discord Activity / 50+ Viewers)**: Because `iroh-live` is P2P-first while `moq-relay` (`kuic`, 93 KB/idle conn, `moq-hls`, `qmux-websocket`) is built for fanout, hybrid deployments can ingest from a LAN/Pi/workstation publisher into a local `moq-relay` (or `iroh-live-relay` for browser `@moq/watch` viewers) with `moq-hls` as a universal fallback.
4. **Adoption Gate**: Do **not** take a hard production dependency on `iroh-live` in `id` yet while it pins git commits of `moq` and `rcan` and lacks `crates.io` releases; instead, prototype behind an isolated workspace spike crate and track `iroh-live` `0.1` crates.io publication and `iroh-live-relay` grant-clamping (`#194`).

---

## 6. Related Research & Cross-Links

- [Cloudflare MoQ Draft-18 & `moq-rs` vs. HLS/WebRTC](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)
- [WebTransport HTTP/3 Draft-17, Safari 26.4, MoQT Draft-23 vs. WHIP (RFC 9725)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- [IETF RTP over QUIC (RoQ) Draft-14 & Why MoQ and WebRTC Win for `id` and `roc-arcade`](./ietf-rtp-over-quic-roq-draft-14-and-sdp-roq-2025-2026-stalled-wglc-datagram-vs-stream-mux-imquic-and-why-moq-and-webrtc-win-for-id-and-roc-arcade-2026.md)
- [`iroh-h3-axum`, RFC 9220 & `iroh-roq` P2P HTTP/3 and Media Protocols](./iroh-h3-axum-050-octoii-rfc9220-and-iroh-roq-rtp-over-quic-p2p-http3-and-media-protocols-for-id-and-fleet-2026.md)
- [Iroh 1.0 & `iroh-blobs` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [RFC 10069 Multiple Paths for QUIC & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [Rust Sans-IO WebRTC Late 2026 (`webrtc-rs` vs. `str0m` / `dimpl`)](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)

---

## 7. Primary Sources & Citations

- [MoQ 0.22 Release Notes — "Zero point twenty two" (Dec 8, 2026)](https://moq.dev/blog/update-022) — verified `moq-lite-07` transport timestamps, `kuic` (93 KB idle, BBR3/KBR, `rind` ~1.4x crypto, `kongest`), `kodecs-*`, DEFLATE per-group JSON benchmarks (89%/91%), `iroh`/WASM removal, and 12 companion IETF drafts.
- [`n0-computer/iroh-live` GitHub Repository](https://github.com/n0-computer/iroh-live) — verified crate architecture (`moq-transport-noq`, `moq-transport-iroh`, `iroh-live-relay`, `iroh-live-rooms`, `moq-ext-access`), Dec 2026 `moq-lite-07` switch (`#190`), `--auth-url` removal (`#194`), optional `crypto-rind` (`#182`), and Apache-2.0/MIT licensing.
- [`iroh-live/demos/android/README.md`](https://github.com/n0-computer/iroh-live/blob/main/demos/android/README.md) — verified CameraX -> `IrohBridge.pushCameraNv12` -> `MediaCodec` H.264 + EGL `AHardwareBuffer` zero-copy rendering, `AAudio` + AEC, `minSdk 26` / `targetSdk 34` / `compileSdk 35`.
- [Iroh Docs: Streaming Protocols](https://docs.iroh.computer/protocols/streaming) — verified official positioning of `iroh-live` (MoQ) vs. `iroh-roq` / `callme` (RTP over QUIC).
- [`adamo-tech/adamoq` README](https://github.com/adamo-tech/adamoq/blob/main/README.md) — verified `moq-lite` compatibility with `moq-transport` CDNs (e.g., Cloudflare) and `iroh://` / `h3+iroh://` URI conventions.
