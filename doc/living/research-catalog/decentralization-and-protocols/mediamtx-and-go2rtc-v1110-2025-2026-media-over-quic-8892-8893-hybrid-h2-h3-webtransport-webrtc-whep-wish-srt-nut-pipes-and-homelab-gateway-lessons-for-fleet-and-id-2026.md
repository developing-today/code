# MediaMTX & go2rtc v1.11.0 (2025–2026): Native Media-over-QUIC (`:8892`/`:8893`), Hybrid HTTP/2 + HTTP/3 WebTransport, WebRTC `WHEP` → `WISH`, SRT, NUT Pipes, & Real-Time Media Gateway Architecture for Fleet, `id`, & Homelab

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`#20785`)
- **Primary Upstreams**: [`bluenviron/mediamtx`](https://github.com/bluenviron/mediamtx) ([docs](https://mediamtx.org/docs/features/publish-and-read), [MoQ read](https://mediamtx.org/docs/read/moq), [MoQ publish](https://mediamtx.org/docs/publish/moq-clients)) & [`AlexxIT/go2rtc`](https://github.com/AlexxIT/go2rtc) (`v1.10.0` Nov 29, 2026 → `v1.11.0` Dec 16, 2026; [releases](https://github.com/AlexxIT/go2rtc/releases), [WebRTC README](https://github.com/AlexxIT/go2rtc/blob/master/internal/webrtc/README.md))
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

Both **MediaMTX** (`bluenviron/mediamtx`, formerly RTSP Simple Server) and **go2rtc** (`AlexxIT/go2rtc`) are single-binary, zero-dependency Go real-time media routers that bridge camera/ingest protocols (`RTSP`, `RTMP`, `SRT`, `ONVIF`, `MPEG-TS`, `RTP`, vendor camera protocols) into browser-native delivery (`WebRTC`, `LL-HLS`/`HLS`, `MSE`, and—in MediaMTX—**Media-over-QUIC**). Despite overlapping defaults (both bind `8554` for RTSP), they represent sharply distinct architectural models relevant to **Fleet**, **homelab camera/stream routing**, **`id`**, and **Discord/LAN-to-Cloudflare streaming pipelines**:

1. **MediaMTX as an Always-On, Multi-Protocol Media Router + Native MoQ Server**: MediaMTX connects to configured sources immediately, supports continuous recording to `fMP4` or `MPEG-TS` with bounded `/get` and `/list` playback APIs, enforces per-path internal/HTTP/JWT authentication, exposes Prometheus metrics and a Control API, and ships built-in **Media-over-QUIC (MoQ)** using a pragmatic **hybrid HTTP/2 (`:8892/TCP`) + HTTP/3 WebTransport (`:8892/UDP`) + native QUIC (`:8893/UDP`)** listener design so self-signed certificates work cleanly in browsers via `serverCertificatesHashes`.
2. **go2rtc (`v1.11.0`, Dec 16, 2026) as a Lazy, Low-Memory Restreamer with Two-Way Audio**: go2rtc waits until a viewer subscribes before pulling from a source (dropping to idle when the last viewer leaves), negotiates codecs bidirectionally across multiple sources, supports two-way audio across 14+ camera protocols (`doorbird`, `ring`, `tapo`, `unifi`, `wyze`, `xiaomi`, `webrtc`, `rtsp`, etc.), and in `v1.11.0` switched FFmpeg transcoding pipes and `exec` backchannels to **NUT over pipes** by default alongside CLI media I/O (`#2865`).
3. **Protocol Transition Signal (`WHEP` → `WISH` & MoQ Adoption)**: go2rtc notes that `WebRTC/WHEP` is being replaced by `WebRTC/WISH` for playback while retaining backward-compatible `WHEP` and its own async WebSocket WebRTC signaling (`webrtc:ws://.../api/ws`). Meanwhile, MediaMTX's native MoQ support confirms real-world convergence toward **QUIC/WebTransport/WebCodecs** over legacy RTMP/RTSP for browser-native live media.

---

## 2. Side-by-Side Architecture & Protocol Matrix

| Dimension                  | MediaMTX (`bluenviron/mediamtx`)                                                                                                                                | go2rtc (`AlexxIT/go2rtc`, `v1.11.0`)                                                                                                                             |
| :------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Runtime & Distribution** | Single Go binary; zero runtime deps; official Docker images dropped ARMv6 (`#6510`)                                                                             | Single Go binary (~5.9 MB `linux_amd64`); Docker adds FFmpeg + Python; `.tar.gz` added for Linux/macOS/FreeBSD in `v1.10.0`                                      |
| **Default Ports**          | `8554` RTSP (UDP `8000`/`8001`), `1935` RTMP, `8888` HLS, `8889`/`8189` WebRTC, `8890/UDP` SRT, `8892/TCP+UDP` MoQ Web/WebTransport, `8893/UDP` native MoQ QUIC | `1984` Web UI/API, `8554` RTSP, `8555/TCP+UDP` WebRTC, `8443` HomeKit                                                                                            |
| **Source Lifecycle**       | Always-on (connects on startup, optional `alwaysAvailable` synthetic tracks)                                                                                    | Lazy / on-demand (connects on first viewer, disconnects when last leaves; push/ingest stays active)                                                              |
| **Native Protocols**       | MoQ, WebRTC (`WHIP`/`WHEP`), SRT, RTSP, RTMP, LL-HLS/HLS, MPEG-TS, RTP                                                                                          | RTSP, RTMP, WebRTC (`WHIP`/`WHEP`/async WS), HomeKit, ONVIF, FFmpeg/NUT pipes, OpenIPC, Kinesis/SwitchBot, Ring/Tapo/Wyze/Xiaomi/Tuya/UniFi                      |
| **Two-Way Audio**          | Not supported                                                                                                                                                   | Supported across 14+ ecosystems (browser WebRTC mic requires HTTPS)                                                                                              |
| **Recording & Playback**   | Native `fMP4` / `MPEG-TS` recording + bounded `/get` & `/list` HTTP playback API                                                                                | None (delegated to Frigate, Home Assistant, or downstream consumers)                                                                                             |
| **Auth & Admin Surface**   | Per-path internal, HTTP, and JWT auth; Control API & Prometheus metrics on localhost by default                                                                 | Single password for Web UI/API and single password for RTSP (localhost skips RTSP auth); companion HA WebRTC card `v3.7.x` added stricter entity RBAC (Dec 2026) |

---

## 3. MediaMTX Deep Dive (2025–2026): Native MoQ & Hardening

### 3.1 Hybrid HTTP/2 + HTTP/3 MoQ Architecture (`:8892` & `:8893`)

Per [MediaMTX MoQ Publish](https://mediamtx.org/docs/publish/moq-clients) and [MoQ Read](https://mediamtx.org/docs/read/moq) documentation:

- **Codec Support**: Video `AV1`, `VP9`, `VP8`, `H265`, `H264`; Audio `Opus`, `MPEG-4 Audio (AAC)` for publish, plus `FLAC`, `G711 (PCMA/PCMU)`, and `LPCM` on read.
- **Self-Signed Certificate Workaround**: Pure HTTP/3 endpoints cannot rely on browser prompts for self-signed TLS certs. MediaMTX solves this with a **hybrid listener**: web pages are served over **HTTP/2 on `:8892/TCP`**, while the **WebTransport endpoint runs over HTTP/3 on `:8892/UDP`**, using `serverCertificatesHashes` in the browser client so local LAN/homelab deployments work without external ACME DNS challenges.
- **Native QUIC Clients**: Non-browser MoQ publishers and readers connect directly to `moqQUICAddress` (default `:8893/UDP`).
- **Browser Capability Asymmetry**: Publishing requires WebTransport, WebCodecs, and `MediaStreamTrackProcessor` (the docs note Chrome-only for `MediaStreamTrackProcessor`), while reading requires WebTransport + WebCodecs.
- **Ecosystem Origin**: WINK Streaming also open-sourced early MoQ bridging work for MediaMTX (`winkmichael/mediamtx-moq`, Aug 2025; [press release](https://www.wink.co/press/August24-2025-MoQ-MediaMTX.php)).

### 3.2 Recent Reliability & Security Hardening (2026 Releases)

From [`bluenviron/mediamtx/releases`](https://github.com/bluenviron/mediamtx/releases):

- **Bounded Recording Reads & Crash Safety**: `/get` now uses a bounded fMP4 parser (rejects malformed metadata instead of crashing; skips zero-sized samples without allocation, `#6603`/`#6664`/`#6666`), and `/list` agrees with `/get` on in-progress recordings while capping concurrent segment reads at 16 to prevent exhausting OS threads on slow storage (`#6564`/`#6446`/`#6447`).
- **Credential & Redirect Hygiene**: Secrets are redacted from forwarding destination URLs and HTTP `Link` headers (`#6629`/`#6630`); HLS, WebRTC, and MoQ endpoints strip leading control characters to block open redirects (`#6520`); `authHTTPExclude`, `authJWTExclude`, and admin `AllowOrigins` flags (`apiAllowOrigins`, `metricsAllowOrigins`, `pprofAllowOrigins`) are deprecated in favor of reverse proxies.
- **Always-Available & Config Validation**: Strict validation of `alwaysAvailableTracks` and non-finite env floats (`NaN`/`Inf` rejected, `#6532`/`#6533`); catch-all paths can no longer override stricter credentials on a more specific path (`#6578`).
- **Regression Watchpoint (`v1.16`+ H.265)**: [Issue `#6512`](https://github.com/bluenviron/mediamtx/issues/6512) (Nov 2026) documents a behavioral shift since `v1.16`: MediaMTX now always decodes RTP packets, so cameras emitting H.265 streams exceeding the max NALU count (e.g., 22) can drop frames even for RTSP-only readers waiting seconds for the next IDR frame (unlike `v1.15.6`).

---

## 4. go2rtc Deep Dive (`v1.10.0` → `v1.11.0`, Nov–Dec 2026)

From [`AlexxIT/go2rtc/releases`](https://github.com/AlexxIT/go2rtc/releases) and [`internal/webrtc/README.md`](https://github.com/AlexxIT/go2rtc/blob/master/internal/webrtc/README.md):

- **`v1.11.0` ("A second wind", Dec 16, 2026)**:
  - **NUT over Pipes by Default**: FFmpeg transcoding for named streams and the `exec` backchannel now default to **NUT over pipes** instead of RTSP or raw PCM (opt back via `#input=rtsp`/`#output=rtsp` or `#format=pcm`/`#format=wav`). NUT eliminates local RTSP TCP socket setup overhead and preserves framing/timestamps cleanly across stdin/stdout pipes.
  - **CLI Media I/O (`#2865`)**: Added direct CLI media input/output support for `NUT`, `MP4`, `WAV`, `MJPEG`, and two-way audio; console logs redirected to `stderr`.
  - **Concurrency & Codec Fixes**: Fixed data races in stream/producer serialization (`8f709e6`) and concurrent `streams` map access (`5b3a7ef`), prevented blocking consumers during producer reconnects (`cf9d19f`), and added extra H.265 SPS profiles (`dd5aa0a`) plus safer MJPEG RTP depacketizing.
- **`v1.10.0` (Nov 29, 2026)**: Replaced Ace with **Monaco** config editor with schema validation/autocomplete/tooltips (`#1980`), expanded `.tar.gz` release archives (Linux, macOS, FreeBSD), and added missing network request timeouts.
- **WebRTC NAT, `WHEP`/`WISH`, & Codec Negotiation**:
  - Multi-source bidirectional codec negotiation automatically matches browser WebRTC/MSE capabilities and repacks `PCMA`/`PCMU`/`PCM` → `FLAC` for MSE/MP4/HLS (including Apple QuickTime compatibility).
  - By default, go2rtc **excludes Docker bridge candidates (`172.16.0.0/12`)** and cannot be toggled off—preventing unroutable LAN ICE leaks.
  - Notes that ~20% of STUN-only external users fail due to Symmetric NAT, reinforcing why **TURN/relay** (or QUIC/MoQ/Iroh relays) remains essential outside a LAN.
  - Companion Home Assistant integration (`AlexxIT/WebRTC` `v3.7.0`/`v3.7.1`, Dec 2026) tightened WebSocket authorization and restricted arbitrary stream URLs, templates, and custom servers to admins by default.

---

## 5. Benchmarks, Failure Modes & Verification Labels

- **Verified Facts (from primary docs/releases)**: Default ports, codec matrices, MediaMTX hybrid `:8892/TCP` + `:8892/UDP` + `:8893/UDP` MoQ design, `v1.16` H.265 NALU decoding change (`#6512`), go2rtc `v1.11.0` NUT-over-pipes default, `172.16.0.0/12` candidate exclusion, and `WHEP` → `WISH` transition note.
- **Third-Party Measurements (non-lab, single-host)**:
  - [coderslegacy.com (Dec 26, 2026)](https://coderslegacy.com/mediamtx-vs-go2rtc/): go2rtc used ~50–60% of MediaMTX's RAM during active playback (0% idle due to lazy connect); steady-state transcoding latency converged around ~275 ms for both, with first-frame startup ~1.4 s (go2rtc) vs. ~3.0 s (MediaMTX).
  - [aomway.com (2026)](https://www.aomway.com/post/1856.html): Reports MediaMTX passthrough of 64 concurrent streams at ~8% CPU / <800 MB RAM vs. ~80% CPU for 16 re-encoded 1080p streams—_vendor/blog claim; benchmark on target homelab hardware before sizing_.
- **Failure Modes to Guard Against**:
  1. Port collision on `8554` when co-locating MediaMTX and go2rtc on one host.
  2. Firewall/NAT misconfiguration dropping `:8892/UDP` while allowing `:8892/TCP` (breaks MoQ WebTransport silently while loading the HTTP/2 player page).
  3. Unauthenticated localhost RTSP access in go2rtc (do not expose host network namespace to untrusted sidecars).
  4. Re-encoding H.265→H.264 on low-power ARM boards (both tools recommend camera-side H.264 when possible).

---

## 6. Comparative Context & Sibling Protocols

- **MoQ Relay & Draft Evolution**: See [`media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026.md`](./media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026.md) and [`webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md`](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md) for how MediaMTX's production MoQ listener relates to Cloudflare `moq-rs` and IETF MoQT/WHIP specs.
- **Why MoQ & WebRTC Beat RoQ**: See [`ietf-rtp-over-quic-roq-draft-14-and-sdp-roq-2025-2026-stalled-wglc-datagram-vs-stream-mux-imquic-and-why-moq-and-webrtc-win-for-id-and-roc-arcade-2026.md`](./ietf-rtp-over-quic-roq-draft-14-and-sdp-roq-2025-2026-stalled-wglc-datagram-vs-stream-mux-imquic-and-why-moq-and-webrtc-win-for-id-and-roc-arcade-2026.md) and [`iroh-h3-axum-050-octoii-rfc9220-and-iroh-roq-rtp-over-quic-p2p-http3-and-media-protocols-for-id-and-fleet-2026.md`](./iroh-h3-axum-050-octoii-rfc9220-and-iroh-roq-rtp-over-quic-p2p-http3-and-media-protocols-for-id-and-fleet-2026.md).
- **Pure-Rust DTLS-SRTP & Relay Alternatives**: Compare against [`dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md`](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md) and [`http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md`](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md).

---

## 7. Actionable Lessons for Fleet, `id`, & Homelab

1. **Composable Two-Stage Pipeline (MediaMTX → go2rtc)**: Rather than forcing one gateway to do everything, ingest/record/authenticate cameras and OBS/FFmpeg sources with **MediaMTX** (per-path JWT/HTTP auth, bounded `fMP4` recordings, MoQ `:8892`/`:8893`), and point **go2rtc** at MediaMTX only for lazy browser/two-way-audio edge consumption (remapping one service off `:8554`).
2. **Adopt Hybrid HTTP/2 + HTTP/3 + `serverCertificatesHashes` for Local WebTransport**: MediaMTX's `:8892/TCP` + `:8892/UDP` split is a battle-tested pattern for **`id`**, **Fleet** local admin UIs, and homelab services that want browser WebTransport with self-signed certs and zero public-PKI dependency.
3. **Prefer Pipe-Framed Containers (`NUT`) Over Loopback RTSP for Local Subprocesses**: go2rtc `v1.11.0`'s switch to `NUT` over stdin/stdout pipes removes local port allocation, auth bypass quirks, and TCP jitter when orchestrating FFmpeg workers—a clean pattern for LAN-to-Cloudflare HLS/MoQ streaming bots.
4. **Always Budget Symmetric-NAT Relay Fallback & Dual-Stack Firewall Rules**: Both projects reinforce that ~20% of residential/mobile peers fail direct ICE/STUN. Any Fleet or `id` media deployment should pair MoQ/WebRTC with an explicit relay/TURN fallback and automated UDP-reachability probes.

---

## 8. Primary Sources

- MediaMTX Repository & Releases: <https://github.com/bluenviron/mediamtx> | <https://github.com/bluenviron/mediamtx/releases>
- MediaMTX Publish & Read Docs: <https://mediamtx.org/docs/features/publish-and-read>
- MediaMTX Media-over-QUIC Docs: <https://mediamtx.org/docs/read/moq> | <https://mediamtx.org/docs/publish/moq-clients>
- MediaMTX H.265 NALU Issue (`#6512`): <https://github.com/bluenviron/mediamtx/issues/6512>
- go2rtc Repository & Releases (`v1.11.0`): <https://github.com/AlexxIT/go2rtc> | <https://github.com/AlexxIT/go2rtc/releases>
- go2rtc WebRTC Internals README: <https://github.com/AlexxIT/go2rtc/blob/master/internal/webrtc/README.md>
- WINK Streaming MoQ for MediaMTX: <https://www.wink.co/press/August24-2025-MoQ-MediaMTX.php>
- MediaMTX vs go2rtc Benchmark/Comparison (Dec 2026): <https://coderslegacy.com/mediamtx-vs-go2rtc/>
