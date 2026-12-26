# Supplement — QUIC, WebTransport, 0-RTT Replay Hazards, and `ID-ENV/1` Stream-vs-Datagram Lanes

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track E record, §2.3 & §3 (`IDEA-0454`) — [`doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`](../2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md)
- **Cells covered:** `E7`–`E9` (batch `21513-b9`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or documentation URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track E defines ID's transport-independent canonical envelope (`ID-ENV/1`, §2.3) and quantitative per-transport latency budgets (§3, `IDEA-0454`). A term census of the frozen Track E record (`2026-12-11`) highlights three concrete gaps in the modern multiplexed transport layer: `WebTransport` appears **0** times, `congestion` appears **0** times, `0-RTT` appears only **2** times, `head-of-line` appears **2** times, and `RFC 9000` appears **3** times. Because ID's native P2P layer runs on Iroh/QUIC while browser clients currently fall back to TCP-backed WebSockets, closing these gaps is essential for both real-time world state and safe low-latency mutations.

## 2. QUIC (RFC 9000), unreliable datagrams (RFC 9221), and W3C WebTransport

### History and purpose

- **QUIC (RFC 9000, source S1)** replaces TCP+TLS with encrypted, UDP-based multiplexed streams, eliminating cross-stream head-of-line (HoL) blocking and supporting connection migration across IP/NAT changes.
- **QUIC Unreliable Datagrams (RFC 9221, source S2)** extend QUIC with congestion-controlled, encrypted, non-retransmitted datagram frames ideal for ephemeral state (cursor positions, avatar movement, audio/telemetry ticks) where stale retransmissions harm tail latency.
- **W3C WebTransport (source S3)** exposes QUIC bidirectional/unidirectional streams and unreliable datagrams directly to web browsers over HTTP/3, giving `id-web` the same two-lane transport shape as native Iroh clients (source S5).

### Extracted useful ideas and learnings

- **Explicit two-lane mapping for `ID-ENV/1`.** Rather than multiplexing every envelope over a single ordered byte stream (which reintroduces HoL blocking on packet loss), `ID-ENV/1` headers should declare a delivery class: `reliable_ordered` (journal appends, capability grants, chat -> QUIC stream) vs. `ephemeral_latest` (ECS state deltas, cursor/presence -> RFC 9221 datagram with sequence number, falling back to latest-wins coalescing over WebSocket).
- **Congestion-aware shedding under relay fallback.** When Iroh falls back from direct hole-punched QUIC to a DERP/relay path (source S5), available bandwidth drops sharply while RTT rises. Because RFC 9221 datagrams are still congestion-controlled by QUIC, ephemeral frames can be shed cleanly without stalling reliable capability or journal streams.

## 3. 0-RTT early-data replay hazards (RFC 8470)

### Mechanism and failure mode

QUIC and TLS 1.3 allow clients to send **0-RTT early data** on connection resumption to shave a full round-trip off reconnect latency. However, as **RFC 8470** (source S4) documents, 0-RTT payloads are **not forward-secret against replay**: a network attacker can capture and replay 0-RTT packets multiple times before the 1-RTT handshake completes.

- **Failure mode for `ID-ENV/1`:** Allowing non-idempotent graph mutations (e.g., minting a capability, appending a journal entry without a unique client nonce/idempotency key, or decrementing a quota) inside 0-RTT data enables silent duplication attacks.
- **Required contract:** Only strictly read-only queries (`GET`/pre-flight probe) or envelopes carrying a cryptographically bound, server-deduplicated `idempotency_key` (Track E already emphasizes idempotency 17 times) may travel in 0-RTT; all other mutating `ID-ENV/1` frames MUST wait for 1-RTT confirmation or be rejected with a retryable `425 Too Early` equivalent (RFC 8470 §5.2).

## 4. Extracted ideas — mapping to ID

| Precedent mechanism                     | Track E counterpart            | Verdict for ID                                                            |
| --------------------------------------- | ------------------------------ | ------------------------------------------------------------------------- |
| RFC 9000 independent QUIC streams       | §2.3 `ID-ENV/1` framing        | **Steal** per-scope streams to eliminate cross-world HoL blocking         |
| RFC 9221 QUIC unreliable datagrams      | §3.2 real-time latency budgets | **Steal** for ephemeral ECS/presence updates with latest-wins WS fallback |
| W3C WebTransport                        | §1.4 WebSocket browser audit   | **Adopt** as progressive browser upgrade path alongside WebSocket         |
| RFC 8470 `Early-Data` / `425 Too Early` | §2.3 `ID-ENV/1` idempotency    | **Steal** strict 0-RTT replay guard for non-idempotent mutations          |
| Iroh direct-vs-relay path probing       | §3.2 per-transport budgets     | **Adapt** automatic shedding of ephemeral datagrams on relay fallback     |

## 5. Annotations on the frozen Track E record

- **Annotation E7 (Track E §1.4 & §3.2 — Missing W3C WebTransport browser path):** `WebTransport` appears **0** times in Track E. Auditing only REST, WebSocket, and GraphQL misses the W3C standard that brings QUIC streams and RFC 9221 datagrams to browsers, harmonizing `id-web` with native Iroh transports.
- **Annotation E8 (Track E §2.3 — Missing 0-RTT replay guard for `ID-ENV/1`):** Track E mentions `0-RTT` twice without specifying replay protection. Per RFC 8470, `ID-ENV/1` must forbid non-idempotent mutations in 0-RTT early data and define a retryable `TooEarly` refusal when a server requires 1-RTT freshness.
- **Annotation E9 (Track E §3.2 — Missing congestion-control and lane-shedding rules):** `congestion` appears **0** times in Track E. Latency budgets must distinguish reliable ordered streams from sheddable ephemeral datagrams so relay fallback or mobile packet loss never starves capability/control frames.

## 6. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** IETF RFC 9000 — QUIC: A UDP-Based Multiplexed and Secure Transport: <https://www.rfc-editor.org/info/rfc9000/>
- **S2.** IETF RFC 9221 — An Unreliable Datagram Extension to QUIC: <https://www.rfc-editor.org/info/rfc9221/>
- **S3.** W3C WebTransport Working Draft: <https://www.w3.org/TR/webtransport/>
- **S4.** IETF RFC 8470 — Using Early Data in HTTP (`425 Too Early` and 0-RTT replay semantics): <https://www.rfc-editor.org/info/rfc8470/>
- **S5.** Iroh documentation (QUIC hole-punching and relay fallback): <https://docs.iroh.computer/>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md` (§2.3, §3).
  | Precedent mechanism | Track E counterpart | Verdict for ID |
  | --- | --- | --- |
  | RFC 9000 independent QUIC streams | §2.3 `ID-ENV/1` framing | **Steal** per-scope streams to eliminate cross-world HoL blocking |
  | RFC 9221 QUIC unreliable datagrams | §3.2 real-time latency budgets | **Steal** for ephemeral ECS/presence updates with latest-wins WS fallback |
  | W3C WebTransport | §1.4 WebSocket browser audit | **Adopt** as progressive browser upgrade path alongside WebSocket |
  | RFC 8470 `Early-Data` / `425 Too Early` | §2.3 `ID-ENV/1` idempotency | **Steal** strict 0-RTT replay guard for non-idempotent mutations |
  | Iroh direct-vs-relay path probing | §3.2 per-transport budgets | **Adapt** automatic shedding of ephemeral datagrams on relay fallback |
