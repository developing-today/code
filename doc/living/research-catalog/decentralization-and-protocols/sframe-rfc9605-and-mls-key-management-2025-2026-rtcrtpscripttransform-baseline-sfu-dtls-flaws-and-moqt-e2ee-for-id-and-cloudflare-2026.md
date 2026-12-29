# SFrame (`RFC 9605`) & MLS Key Management (2025–2026): `RTCRtpScriptTransform` Baseline, SFU DTLS Flaws, and `MoQT` E2EE for `id` and Cloudflare

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Last Verified**: 2026-12-26
- **Related Issue**: `Refs #20785`
- **Companion Entries**:
  - [WebTransport HTTP/3 Draft-17, Safari 26.4, MoQT Draft-23 vs. WHIP RFC 9725](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
  - [Cloudflare `moq-rs` Draft-18 vs. `moq.dev` `moq-lite` and WebTransport WGLC Wire Interop](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
  - [`moq-dev/web-transport` Workspace (`web-transport-iroh`, `noq`, `qmux`, UniFFI) vs. `wtransport` for `id`](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
  - [Rust Sans-IO WebRTC Late 2026 (`webrtc-rs` 0.21 `rtc-core` vs. `str0m` + `dimpl` DTLS)](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)
  - [MLS (`RFC 9420`), Post-Quantum, and MIMI Interoperable Messaging](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)
  - [`OpenMLS` 0.7–0.9 and `RFC 9420` (2025–2026): TreeKEM, `libcrux` PQ Interop Breaks, and Storage Migration](./openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026.md)
  - [Privacy Pass (`RFC 9576`–`RFC 9578`) Anonymous Tokens for Edge and MoQ](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)

## Executive Summary

End-to-end encrypted (E2EE) real-time audio and video over untrusted relays has moved from experimental browser hooks to a standardized, cross-browser architecture built on **Secure Frame (`SFrame`, `RFC 9605`)**, **Messaging Layer Security (`MLS`, `RFC 9420`)**, and the W3C **`RTCRtpScriptTransform`** worker API. Two 2025–2026 developments make inner frame-level encryption mandatory for `id`, `roc-arcade`, and Cloudflare edge fan-out:

1. **SFU Transport Security Is Insufficient on Its Own**: A USENIX Security 2026 study (Bach et al.) audited 33 WebRTC media server implementations across 24 providers and found **19 with flaws breaking DTLS authentication**—including 9 production systems serving hundreds of millions of users where an active MitM could intercept call media ([ForaSoft WebRTC Security 2026, Nov 19, 2026](https://www.forasoft.com/blog/article/webrtc-security-in-plain-language-495)). Treating DTLS-SRTP or QUIC TLS as the sole confidentiality boundary exposes media whenever a Selective Forwarding Unit (SFU) or edge relay is compromised, misconfigured, or operated by a third party.
2. **Cross-Browser Encoded Transform Baseline & Transport-Agnostic Framing**: `RTCRtpScriptTransform` reached cross-browser Baseline across Safari, Firefox, and Chrome (`Chrome 141`, 2025), replacing Chrome-only `createEncodedStreams` ([ForaSoft, Nov 19, 2026](https://www.forasoft.com/blog/article/webrtc-security-in-plain-language-495); [GetStream E2EE Video Calls, Oct 15, 2026](https://getstream.io/blog/e2ee-video-calls/)). Because `RFC 9605` encrypts encoded media frames above the transport layer, the exact same SFrame key schedule and framing format protects both **WebRTC interactive sessions** (through SFUs) and **Media over QUIC (`MoQT`) low-latency broadcast fan-out** (200–800 ms across untrusted Cloudflare/edge relays) ([ForaSoft WebRTC/MoQ Guide](https://www.forasoft.com/learn/webrtc-architecture-production-systems); [TrueConf RTC](https://trueconf.com/blog/reviews-comparisons/real-time-communication-rtc)).

## Protocol Architecture: `RFC 9605` SFrame Internals

Published as **RFC 9605** (Proposed Standard, August 2024; authors Emad Omara, Justin Uberti, Sergio Garcia Murillo, Richard Barnes, and Youenn Fablet), SFrame decouples media frame encryption from both the media transport (RTP/SRTP, QUIC/MoQT) and the group key-management layer ([IETF draft-ietf-sframe-enc](https://datatracker.ietf.org/doc/html/draft-ietf-sframe-enc)).

### Compact Variable-Length Header (Section 4.3)

SFrame minimizes per-frame bandwidth overhead so voice packets and high-framerate video stay lean. Every encrypted frame begins with a 1-byte configuration header (`X` extended `KID` flag, 3-bit `K`, `Y` extended `CTR` flag, 3-bit `C`):

| Header Mode    | `X` / `Y` Flags | `KID` Encoding                       | `CTR` Encoding                       | Total Header Size |
| :------------- | :-------------- | :----------------------------------- | :----------------------------------- | :---------------- |
| Ultra-compact  | `X=0, Y=0`      | Inline 3-bit (`KID < 8`)             | Inline 3-bit (`CTR < 8`)             | **1 byte**        |
| Extended `CTR` | `X=0, Y=1`      | Inline 3-bit (`KID < 8`)             | 1–8 bytes big-endian (`C + 1` bytes) | 2–9 bytes         |
| Extended `KID` | `X=1, Y=0`      | 1–8 bytes big-endian (`K + 1` bytes) | Inline 3-bit (`CTR < 8`)             | 2–9 bytes         |
| Full extended  | `X=1, Y=1`      | 1–8 bytes big-endian (`K + 1` bytes) | 1–8 bytes big-endian (`C + 1` bytes) | 3–17 bytes        |

Normative security invariants from [IETF draft-ietf-sframe-enc](https://datatracker.ietf.org/doc/html/draft-ietf-sframe-enc):

- **Strict `(KID, CTR)` Nonce Uniqueness**: Each `(KID, CTR)` pair MUST be used for at most one encryption operation under a given `base_key`. Nonce reuse breaks AES-GCM and AES-CTR confidentiality immediately.
- **Constant-Time Decryption**: Decryption implementations MUST execute in constant time with respect to authentication success or failure to prevent timing side channels across media pipelines.
- **Header Integrity via AAD**: The serialized SFrame header (plus optional application metadata) is authenticated as Additional Authenticated Data (AAD), preventing relays from tampering with `KID` or `CTR` routing fields.

### IANA Cipher Suites & HKDF Key Derivation (Sections 4.4–4.5)

SFrame 1.0 defines five IANA-registered cipher suites covering both standard AES-GCM and bandwidth-optimized synthetic encrypt-then-MAC (`AES-CTR` + `HMAC-SHA2`) suites ([CslibFrontier SFrame Spec](https://www.cslib.io/cslib-frontier/CslibFrontier/Crypto/Protocols/SFrame/Spec.html); [IETF draft-ietf-sframe-enc](https://datatracker.ietf.org/doc/html/draft-ietf-sframe-enc)):

- **Short Authentication Tags for Audio**: AES-CTR + truncated HMAC-SHA2 suites support 32-bit tags for voice frames (4 bytes overhead) and 80-bit tags for video frames (10 bytes overhead), avoiding full 16-byte AES-GCM tag inflation on 20 ms Opus frames.
- **Per-`KID` HKDF Expansion**: From a shared `base_key`, `HKDF` derives `sframe_key` and `sframe_salt` bound to an 8-byte big-endian `KID` and a 2-byte big-endian `cipher_suite` identifier, ensuring cryptographic separation across senders and suites.

## MLS (`RFC 9420`) to SFrame Key Management

SFrame intentionally omits group membership and key agreement. Pairing SFrame with **MLS (`RFC 9420`)** provides forward secrecy, post-compromise security, and deterministic sender key isolation without custom ad-hoc key-distribution servers ([IETF draft-ietf-sframe-enc](https://datatracker.ietf.org/doc/html/draft-ietf-sframe-enc)):

1. **Per-Epoch Secret Export**: On each MLS epoch transition (member join, leave, or key update), every participant invokes the MLS `export_secret` interface to derive the epoch's `base_key`.
2. **Collision-Free 64-Bit `KID` Layout**: Each sender encodes its `KID` deterministically as:

```text
KID = (context << (S + E)) + (sender_index << E) + (epoch % (1 << E))
```

where `sender_index` is the member's MLS leaf index (width `S` bits), `epoch % (1 << E)` disambiguates recent epochs during in-flight packet reordering (width `E` bits), and `context` optionally separates tracks or substreams. Because every member owns a disjoint `sender_index` slice, concurrent senders never collide on `(KID, CTR)` nonces even during bursty group calls. 3. **Graceful Epoch Overlap**: Retaining the previous `2`–`3` epoch `base_key`s in a bounded ring buffer prevents frame drops while MLS `Commit` messages propagate across heterogeneous latencies, while evicting old epochs bounds post-compromise exposure.

## 2025–2026 Browser & WebRTC Security Landscape

### Cross-Browser `RTCRtpScriptTransform` Baseline

Historically, browser E2EE required Chrome-only `createEncodedStreams()`, leaving Safari and Firefox on divergent or unencrypted paths. With **`RTCRtpScriptTransform`** now Baseline across Safari (since 2022), Firefox, and Chrome (`Chrome 141`, 2025), web clients execute SFrame encryption and decryption inside a dedicated Web Worker off the main thread ([ForaSoft, Nov 19, 2026](https://www.forasoft.com/blog/article/webrtc-security-in-plain-language-495); [GetStream, Oct 15, 2026](https://getstream.io/blog/e2ee-video-calls/)).

Key implementation constraints for browser workers:

- **Codec Payload Awareness**: SFrame must encrypt codec payloads while leaving minimal unencrypted codec framing headers intact when SFUs need packetization metadata (e.g., VP8/VP9/AV1/H.264 dependency descriptors or RTP header extensions) to perform simulcast/SVC layer switching without decrypting media.
- **SDP `a=fingerprint` Pinning**: Even with inner SFrame E2EE, clients MUST enforce strict SDP `a=fingerprint` verification against signaling to prevent active transport-layer MitM interference highlighted by the USENIX Security 2026 SFU audit ([ForaSoft, Nov 19, 2026](https://www.forasoft.com/blog/article/webrtc-security-in-plain-language-495)).

### 2026 WebRTC CVE Velocity & DTLS 1.3 Transition

The 2026 WebRTC security cycle underscores why defense-in-depth (inner SFrame + patched transport stacks) is non-negotiable ([ForaSoft, Nov 19, 2026](https://www.forasoft.com/blog/article/webrtc-security-in-plain-language-495)):

- **Rapid AI-Assisted Bug Discovery**: High-severity WebRTC stack vulnerabilities landed steadily throughout 2026, including Chrome 146 (`CVE-2026-4444`, `CVE-2026-4445`, `CVE-2026-4446`, `CVE-2026-4463`, March 2026), `pjproject <= 2.16` (`CVE-2026-29068`), Chrome 156 (`CVE-2026-113303`, October 20, 2026), and Firefox 159 (6 WebRTC security fixes).
- **Uneven DTLS 1.3 (`RFC 9147`) Rollout**: While Chrome BoringSSL and `libwebrtc` began post-quantum DTLS field trials in April 2025, interoperability across heterogeneous SFUs and embedded stacks still requires keeping **DTLS 1.2 as the negotiated compatibility floor** while preferring DTLS 1.3 where mutually supported.

## Pure-Rust Ecosystem & `MoQT` Broadcast Fan-Out

### Rust Crates & Emerging MLS+SFrame Patterns

- **`sframe` Crate (`v2.1.1`)**: A pure-Rust implementation of `RFC 9605` is tracked on [Lib.rs Cryptography](https://lib.rs/cryptography), enabling shared SFrame framing across native Rust clients (`id`, desktop/mobile via UniFFI) and `wasm32` browser workers inside `RTCRtpScriptTransform`.
- **MLS + SFrame in Decentralized Rust Apps**: Emerging decentralized messaging projects (such as the Marmot/White Noise ecosystem's early MIP design for voice and video over SFrame paired with MLS) demonstrate the viability of running OpenMLS epoch export directly into SFrame for peer-to-peer and relay-assisted group media ([White Noise Blog, Mar 1, 2026](https://www.whitenoise.chat/blog/naddr1qvzqqqr4gupzqawhxlp5wfr3q2wyfpmtxvxj9ppg3fp80x6erghdfk4pcmq8a7hhqyt8wumn8ghj7un9d3shjtnswf5k6ctv9ehx2aqpp4mhxue69uhkummn9ekx7mqpremhxue69uhhyetvv9ujuet49emks6t5v4hx76tnv5hxx6rpwsq3uamnwvaz7tmjv4kxz7fww4ejuamgd96x2mn0d9ek2tnrdpshgqg4waehxw309aex2mrp0yhx5etxvenjuenedyqzkmtpwfkk7apdwpex7ar0vdhkcttddah8g6rv0ykhyetrv9cz6en9vfe82ctj0yknyvpjxc5275dg)).

### Dual-Transport Pattern: WebRTC Interactive + `MoQT` Fan-Out

Production real-time systems in 2026 increasingly split media delivery into two tiers that share a single SFrame encryption layer ([ForaSoft WebRTC/MoQ Guide](https://www.forasoft.com/learn/webrtc-architecture-production-systems); [TrueConf RTC](https://trueconf.com/blog/reviews-comparisons/real-time-communication-rtc)):

| Delivery Tier                                      | Transport                                                 | Target Latency | Relay Role                                                         | SFrame E2EE Role                                                             |
| :------------------------------------------------- | :-------------------------------------------------------- | :------------- | :----------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Small interactive rooms (voice/video calls, co-op) | WebRTC (`str0m` / `webrtc-rs` / browser)                  | `< 150 ms`     | SFU forwards RTP/SRTP packets by header metadata                   | Protects frames against compromised SFUs or DTLS-auth bugs                   |
| Large-scale live broadcast / spectator fan-out     | `MoQT` over HTTP/3 & WebTransport (e.g., Cloudflare edge) | `200–800 ms`   | Edge relays cache and fan out QUIC media objects by track/group ID | Keeps media opaque to untrusted CDN/edge relays while preserving CDN caching |

Because `MoQT` relays route on track namespace, group ID, and object ID without inspecting payload bytes, wrapping each `MoQT` media object payload in an `RFC 9605` SFrame envelope preserves full CDN fan-out efficiency while denying edge operators access to plaintext media.

## Architectural Recommendations for `developing-today/code` (`id`, `roc-arcade`, Cloudflare)

1. **Adopt `RFC 9605` SFrame as the Unified Media E2EE Envelope**: Use one shared pure-Rust SFrame framing module (native + `wasm32` inside `RTCRtpScriptTransform` workers) for both WebRTC SFU paths (`str0m` / `webrtc-rs`) and `MoQT` broadcast tracks (`moq-rs` / `web-transport-iroh`).
2. **Bind SFrame `base_key`s to `OpenMLS` (`RFC 9420`) Epochs**: Derive epoch secrets via MLS `export_secret` and enforce the RFC 9605 `KID` bit-packing `(context << (S + E)) + (sender_index << E) + (epoch % (1 << E))` so every sender has a provably disjoint nonce space with zero extra coordination round trips.
3. **Never Rely Solely on SFU DTLS-SRTP**: Pair inner SFrame encryption with strict SDP `a=fingerprint` pinning and automated dependency updates for WebRTC/DTLS engines, keeping DTLS 1.2 as the interoperability floor until DTLS 1.3 + PQ support matures across all target peers.
4. **Separate Audio and Video Cipher Suite Profiles**: Evaluate AES-CTR + truncated HMAC-SHA2 (32-bit tags for Opus audio, 80-bit tags for video) versus AES-GCM-128 based on target bitrate budgets, ensuring constant-time verification and monotonic `CTR` enforcement across worker restarts.
5. **Pair `MoQT` Fan-Out with Privacy Pass (`RFC 9576`–`9578`)**: For spectator or public-edge fan-out through Cloudflare relays, combine SFrame payload confidentiality with Privacy Pass anonymous authorization tokens so relays neither see media plaintext nor correlate viewer identities.

## Verification Checklist for Future Implementation PRs

- [ ] Unit test vectors verifying `RFC 9605` 1-byte, extended-`KID`, extended-`CTR`, and full-extended header serialization/deserialization.
- [ ] Property tests proving `(KID, CTR)` monotonicity and zero nonce reuse across MLS epoch transitions and worker restarts.
- [ ] Interop test exchanging SFrame-encrypted frames between a native Rust (`str0m` / `moq-rs`) peer and a browser `RTCRtpScriptTransform` worker.
- [ ] Negative security tests verifying tampered SFrame AAD headers, truncated tags, and wrong-epoch `KID`s fail in constant time without panicking.
