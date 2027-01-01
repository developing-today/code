# IETF WISH `draft-ietf-wish-whep-05` vs. RFC 9725 (WHIP): Counter-Offer Semantics, Trickle ICE ETags, and Interop Traps for `id` and `fleet` (2026)

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`#20785`)
- **Batch:** `research-library-lane2-b230-v1`
- **Snapshot date:** 2027-01-01 (latest IETF datatracker state as of late 2026)
- **Scope:** Specification status and protocol-level differences between `draft-ietf-wish-whep-05` (playback/egress signaling) and RFC 9725 (WHIP, ingest signaling), plus operational interoperability traps for `id` and `fleet` WebRTC media gateways.

## Executive Summary

**WHIP** is finalized as [RFC 9725](https://www.rfc-editor.org/info/rfc9725/) (Proposed Standard, published March 26, 2025, 28 pages; history at [datatracker.ietf.org/doc/rfc9725/history/](https://datatracker.ietf.org/doc/rfc9725/history/)). **WHEP** remains an Internet-Draft in the [IETF WISH Working Group](https://datatracker.ietf.org/wg/wish/): [`draft-ietf-wish-whep-05`](https://datatracker.ietf.org/doc/draft-ietf-wish-whep/) (dated October 12, 2026, header date October 11, 2026, last updated October 15, 2026, expires April 14, 2027, 41 pages). While submitted to the IESG for Proposed Standard publication (shepherd write-up by Sean Turner updated October 23, 2026; responsible AD Mike Bishop), its IESG state is **`AD Evaluation::Revised I-D Needed`**, and its HTTPDIR Early Review due November 2, 2026 is marked `Incomplete` (following a prior `Not ready` HTTPDIR review of `-00` by Julian Reschke).

For `id` and `fleet` gateway code, the sharpest behavioral trap is the **initial offer flow**: `draft-ietf-wish-whep-05` removes the legacy empty-POST server-offer flow that existed in early `draft-murillo-whep-01` implementations. Players must **always** send an initial SDP offer via `HTTP POST`, and servers that need to dictate codecs or media layout must answer with `406 Not Acceptable` carrying an SDP counter-offer (`Content-Type: application/sdp; valid-until="..."`).

## Specification Status Comparison

| Dimension               | WHIP (`RFC 9725`)                                                           | WHEP (`draft-ietf-wish-whep-05`)                                                |
| ----------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Document status         | Proposed Standard (`RFC 9725`), published 2025-03-26                        | Internet-Draft (`-05`), submitted to IESG; `AD Evaluation::Revised I-D Needed`  |
| Length / replaced draft | 28 pages; replaced `draft-ietf-wish-whip-16`                                | 41 pages; replaced `draft-murillo-whep`                                         |
| Authors / editors       | S. Garcia Murillo, A. Gouaillard                                            | S. Garcia Murillo, C. Chen, D. Jenkins (Ed.); contributors J. Birmé, D. Liu     |
| WG milestone context    | Completed                                                                   | Original WG milestone was December 2024 (~22 months overdue)                    |
| HTTPDIR review state    | Completed prior to RFC publication                                          | `-00` review by Julian Reschke: `Not ready`; Nov 2, 2026 review: `Incomplete`   |
| Registered IANA URNs    | `urn:ietf:params:whip`, `urn:ietf:params:whip:ext`, `Link` rel `ice-server` | `urn:ietf:params:whep`, `urn:ietf:params:whep:ext` (Specification Required)     |
| Updates                 | Updates RFC 8840 and RFC 8842                                               | Builds on RFC 9725 (`rel="ice-server"`), RFC 8840, RFC 8842, RFC 7675, RFC 6750 |

## Core Protocol Mechanics in `draft-ietf-wish-whep-05`

### 1. Initial Offer & `406` Counter-Offer Flow (§3–§4.3)

- **Player-initiated offer only:** The client sends `HTTP POST` with `Content-Type: application/sdp` containing the initial SDP offer. Unlike legacy `draft-murillo-whep-01` §4.2, there is **no empty-POST mode** in `-05`.
- **Standard accept:** Server responds `201 Created` with an `application/sdp` answer, a `Location` session resource URL, and an optional `ETag` (required if the server supports ICE restarts).
- **Server counter-offer (`406 Not Acceptable`):** If the server cannot accept the player's offer (for example, codec/media mismatch), it may respond `406 Not Acceptable` with `Location` and a server SDP counter-offer (`Content-Type: application/sdp; valid-until="..."`; default validity is **30 seconds** if `valid-until` is omitted).
- **Strict `406` disambiguation:** Clients must treat `406 Not Acceptable` as a counter-offer **only** when `Content-Type: application/sdp` and a syntactically valid SDP offer are present; otherwise, treat it as a generic HTTP error.
- **Counter-offer answer:** The player replies via `HTTP PATCH` with `Content-Type: application/sdp` and receives `204 No Content`.
- **Partial media acceptance (§4.3.4):** Either side may reject individual `m=` lines by setting the port to `0` with no codec/format details, provided at least one audio or video `m=` line is accepted.
- **No post-setup SDP renegotiation (§3, §4.5.3):** `m=` sections cannot change after the initial exchange. Sending `application/sdp` via `PATCH` outside the `406` counter-offer handshake **must** return `422 Unprocessable Content`. Wrong `Content-Type` returns `415 Unsupported Media Type`.

### 2. Discoverability, Directionality, and WebRTC Constraints (§4.2, §4.3.6, §4.6)

- **Profile discovery (`HEAD`):** `HEAD` returns `200 OK`, `Content-Type: application/sdp`, `Link: <urn:ietf:params:whep>; rel="profile"`, and `Content-Length: 0`. Players **must not** infer WHEP support from `Content-Type` alone.
- **Media direction:**
  - Player initial offer: `SHOULD` be `recvonly` (`MAY` be `sendrecv`).
  - Server answer: `MUST` be `sendonly`.
  - Server counter-offer: `SHOULD` be `sendonly` (`MAY` be `sendrecv`).
  - Player counter-offer answer: `MUST` be `recvonly`.
- **Strict WebRTC media constraints:**
  - `max-bundle` (RFC 9143 / RFC 9429).
  - `rtcp-mux-only` (RFC 8858).
  - **Single `MediaStream`** (RFC 8830), maximum one track per media kind.

### 3. Trickle ICE, ETags, and ICE Restarts (§4.5)

- Post-setup `HTTP PATCH` uses `application/trickle-ice-sdpfrag` (RFC 8840) exclusively for ICE updates.
- **Precondition enforcement:** Missing `ETag`/`If-Match` triggers `428 Precondition Required`; stale `ETag` triggers `412 Precondition Failed`.
- **Server gathering constraint:** Servers cannot trickle additional ICE candidates after returning the SDP answer; all server candidates must be gathered before responding.
- **ICE restart:** Uses `If-Match: "*"` and returns `200 OK` with a new `ETag` and a full replacement candidate set.

### 4. Load Balancing, Lifecycle, Auth, and Extensions

- **Redirects:** Load balancers must use `307 Temporary Redirect` (**must not** use `301`/`302` for `POST`).
- **Backpressure & offline events:** `409 Conflict` with `Retry-After` when no live publish event exists; `503 Service Unavailable` with `Retry-After` on overload.
- **Teardown:** `DELETE` on the session `Location` URL terminates playback, supplemented by RFC 7675 ICE consent freshness and DTLS close cleanup.
- **CORS & ICE servers:** `OPTIONS` preflight CORS is mandatory and exposes `Accept-Post: application/sdp`. STUN/TURN servers are advertised via `Link` headers with `rel="ice-server"` (defined in RFC 9725).
- **Authentication & extensions:** Bearer token auth (RFC 6750) is mandatory to implement. Extensions register URNs under `urn:ietf:params:whep:ext` (Specification Required; designated expert monitors `wish@ietf.org`).

## Security & Operational Interop Traps

1. **Legacy empty-POST mismatch:** Older servers and clients targeting `draft-murillo-whep-01` expect an empty `POST` for server-initiated offers. As noted in [Trembit's October 2026 CTO guide](https://trembit.com/blog/whip-whep-explained-for-ctos/), this remains a common real-world interop trap; `id` and `fleet` clients should target the `-05` player-offer + `406` counter-offer model exclusively (or gate legacy fallback behind an explicit compatibility flag).
2. **TURN credential leakage on CORS preflight:** [Fora Soft's November 2026 analysis](https://www.forasoft.com/blog/article/whip-whep-replace-rtmp-live-streaming-2026) highlights a practical security pitfall where servers accidentally emit TURN credentials inside unauthenticated `OPTIONS` preflight responses. Keep `Link: rel="ice-server"` emission behind authenticated responses (`201`/`406`/`200`) unless public anonymous TURN is explicitly intended.
3. **Session IDOR & flooding (`§6`):** Session `Location` URLs must use CSPRNG/UUIDv4 (RFC 9562) entropy to prevent IDOR termination or candidate injection. Apply rate limiting/avalanche control to both `POST` session creation and `PATCH` trickle-ICE endpoints.
4. **Cloudflare Stream WebRTC caveat:** Third-party reports ([Fora Soft](https://www.forasoft.com/blog/article/whip-whep-replace-rtmp-live-streaming-2026), [Trembit](https://trembit.com/blog/whip-whep-explained-for-ctos/)) note Cloudflare Stream WebRTC billing changes effective October 15, 2026 and pairing constraints between WHIP and WHEP endpoints, reinforcing the value of keeping `id`/`fleet` signaling strictly standards-compliant and relay-portable.

## Related Lane 2 Research

- [WebTransport HTTP/3 draft-17, Safari 26.4, MOQT draft-23 vs. WHIP RFC 9725](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- [MediaMTX and go2rtc v1.11.0 (2025–2026) Gateway Lessons](./mediamtx-and-go2rtc-v1110-2025-2026-media-over-quic-8892-8893-hybrid-h2-h3-webtransport-webrtc-whep-wish-srt-nut-pipes-and-homelab-gateway-lessons-for-fleet-and-id-2026.md)
- [iroh-live and moq 0.22 (Dec 2026) vs. iroh-roq and WebRTC](./iroh-live-and-moq-022-dec-2026-moq-lite-07-moq-transport-noq-rcan-access-android-ahardwarebuffer-and-vs-iroh-roq-webrtc-for-id-and-roc-arcade-2026.md)
- [Cloudflare MOQ draft-18 and moq-rs vs. HLS and WebRTC](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)
- [Rust sans-I/O WebRTC Late 2026: webrtc-rs 0.21 / rtc-core vs. str0m and dimpl DTLS](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)

## Proposed Follow-Up Issues (`Refs #20785`)

- Audit any `id`/`fleet` WHEP client code for `406 Not Acceptable` counter-offer handling (`valid-until` expiry check, `Content-Type: application/sdp` verification, `PATCH` answer -> `204`).
- Ensure `HEAD` profile discovery checks `Link: <urn:ietf:params:whep>; rel="profile"` rather than `Content-Type` alone, and confirm `OPTIONS` preflight never leaks TURN credentials.
- Verify Trickle ICE `PATCH` handlers enforce `428` (missing ETag), `412` (stale ETag), `422` (post-setup `application/sdp` PATCH), and `415` (wrong `Content-Type`).

## Sources

- IETF Datatracker — [`draft-ietf-wish-whep`](https://datatracker.ietf.org/doc/draft-ietf-wish-whep/) (`-05`, 2026-10-12)
- IETF Datatracker — [WISH Working Group](https://datatracker.ietf.org/wg/wish/)
- RFC Editor — [RFC 9725 (WHIP)](https://www.rfc-editor.org/info/rfc9725/) (Published 2025-03-26)
- IETF Datatracker — [RFC 9725 History](https://datatracker.ietf.org/doc/rfc9725/history/)
- Fora Soft — [WHIP & WHEP Replace RTMP for Live Streaming in 2026](https://www.forasoft.com/blog/article/whip-whep-replace-rtmp-live-streaming-2026) (2026-11-01)
- Trembit — [WHIP and WHEP Explained for CTOs](https://trembit.com/blog/whip-whep-explained-for-ctos/) (2026-10-21)
