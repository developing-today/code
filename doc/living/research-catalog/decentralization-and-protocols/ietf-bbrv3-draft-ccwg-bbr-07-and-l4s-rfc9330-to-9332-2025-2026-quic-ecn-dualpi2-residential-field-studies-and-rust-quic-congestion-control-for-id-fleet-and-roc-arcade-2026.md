# IETF `BBRv3` (`draft-ietf-ccwg-bbr-07`) & `L4S` (`RFC 9330`–`9332`, `2025`–`2026`): QUIC ECN, DualPI2 Residential Field Studies & Rust QUIC Congestion Control for `id`, `fleet`, and `roc-arcade`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b169`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [`quinn-rs` QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [`noq` QUIC & Iroh Blobs `1.0` Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
  - [Cloudflare `quiche` `0.26`–`0.30.2` (`boring5`, PQ & Zero-Copy Datagrams)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [`quic-go` `v0.56`–`v0.66`, `webtransport-go` & `masque-go`](./quic-go-v056-to-v066-webtransport-go-and-masque-go-2025-2026-fips140-3-qpack-dos-cves-and-vs-quinn-noq-quiche-and-neqo-for-id-and-fleet-2026.md)
  - [`RFC 10069` Multiple Paths for QUIC (`2026`)](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
  - [QUIC GSO/GRO, ECN & Multipath Tuning in Rust](./quic-gso-gro-ecn-and-multipath-tuning-in-rust-starter.md)
  - [WebTransport over HTTP/3 (`draft-17`), Safari `26.4` & MoQT (`draft-23`)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)

## 1. Executive Summary

Between 2025 and late 2026, low-latency congestion control over QUIC and HTTP/3 crossed from lab experiments into commercial residential broadband and active IETF Congestion Control Working Group (CCWG) convergence:

- **L4S (`RFC 9330`, `RFC 9331`, `RFC 9332`) in commercial residential access**: Comcast began rolling out L4S commercially in January 2025 ([Fora Soft, Oct 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/tcp-vs-udp-for-streaming)), and independent 2026 field measurements at PAM 2026 ([Schmitt et al., PAM 2026](https://pschmitt.net/docs/pam2026.pdf)) and IMC 2026 ([Columbia WiMNet, IMC 2026](https://wimnet.ee.columbia.edu/wp-content/uploads/2026/09/Measuring-Service-Congestion-Sharing-and-Pacing-in-a-Residential-Access-Network-IMC26.pdf)) confirmed consistent 99th-percentile (`p99`) tail-latency reductions for L4S-enabled Apple CDN downloads over residential Comcast links compared to classic congestion control.
- **BBRv3 (`draft-ietf-ccwg-bbr-07`, Nov 2, 2026)**: Still an **Experimental Internet-Draft** (not yet an RFC — distinguishing it from Standards Track CUBIC `RFC 9438` and the March 2025 CCWG evaluation bar `RFC 9743`; [IETF Datatracker `draft-ietf-ccwg-bbr`](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/), [Ransford's Notes, Dec 2026](https://ransfordsnotes.com/courses/network-models/applied/stage-summary)), BBRv3 converged significantly across `-04` (Oct 2025), `-06` (Jul 2026), and `-07` (Nov 2026). Revision `-07` restored the `10s` `ProbeRTT` interval, introduced `BBR.probe_rtt_cwnd = 0.5 * estimated_BDP`, and relaxed Startup high-loss exit ([IETF 127 CCWG Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00)).
- **Rust QUIC reality check**: `quinn` (`0.11`) and `noq` (Iroh's fork) expose pluggable congestion-control traits with `NewReno`, `CUBIC`, and experimental `BBR` (with community BBRv3 PRs in flight, e.g., [quinn-rs/quinn CI runs](https://github.com/quinn-rs/quinn/actions/runs/30626188967)), while Tencent's `TQUIC` ships `CUBIC`/`BBR`/`BBRv3`/`COPA` in Rust (`bbr3.rs`) but has had no tagged release since `1.6.0` (Feb 2025) and stalled issue triage ([FAUN Quinn vs. TQUIC, 2026](https://faun.dev/toolbox/quinn-vs-tquic/)). For `id`, `fleet`, and `roc-arcade`, the highest-leverage immediate win is **keeping `noq`/`quinn` on `CUBIC` + verified ECN/GSO** while monitoring upstream BBRv3 landing—and avoiding ad-hoc BBRv3 forks that risk transport `bytesInFlight` desync bugs.

## 2. Standards & Protocol Architecture

### 2.1 L4S Architecture (`RFC 9330`, `RFC 9331`, `RFC 9332`, `RFC 8311`)

Verified from [RFC 9330](https://www.rfc-editor.org/info/rfc9330/):

- **Core Problem**: Classic Active Queue Management (AQM) such as FQ-CoDel (`RFC 8290`), PIE (`RFC 8033`), and DOCSIS PIE (`RFC 8034`) maintains average queuing delays of roughly `5–20 ms` (`20–30 ms` at `p99`) because Classic loss-based congestion control (Reno/CUBIC) requires large sawtooth buffers to avoid link underutilization.
- **Relaxing Drop-Equivalence (`RFC 8311`)**: Standards Track `RFC 8311` relaxed `RFC 3168`'s rule that an Explicit Congestion Notification (ECN) Congestion Experienced (`CE`) mark must trigger the same severe multiplicative decrease as a packet drop, and reclassified `ECT(1)` (formerly the historic ECN nonce, `RFC 3540`) for experimental L4S use.
- **Dual-Queue Isolation (`RFC 9331` & `RFC 9332`)**:
  - Senders mark L4S-capable packets with IP ECN codepoint **`ECT(1)`** (versus `ECT(0)` for Classic ECN).
  - Bottleneck routers running **DualPI2** (`RFC 9332`) classify `ECT(1)` and `CE` packets into a shallow **Low-Latency (L) queue** separate from the **Classic (C) queue**, while coupling drop/mark probability between the two queues so Scalable flows do not starve Classic flows.
  - Because Scalable congestion controls (such as TCP Prague or L4S-aware BBRv3) respond proportionally to high-frequency `CE` marks rather than halving `cwnd`, routers can mark at the immediate onset of queue growth—keeping queuing delay sub-millisecond to low single-digit milliseconds without packet drops.
- **QUIC ECN Integration (`RFC 9000` §13.4)**: QUIC natively reports `ECT(0)`, `ECT(1)`, and `CE` counts in `ACK_ECN` frames on every ACK, giving QUIC congestion controllers exact per-round-trip ECN mark fractions without needing TCP's Accurate ECN (`AccECN`) option negotiation.

### 2.2 BBRv3 (`draft-ietf-ccwg-bbr-07`, Nov 2026)

Verified from [IETF Datatracker `draft-ietf-ccwg-bbr-07`](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/), [`draft-ietf-ccwg-bbr-04`](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/04/), and [IETF 127 CCWG Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00):

- **Design Goals**: Achieve full (or fair-share) throughput in $O(\log(\text{BDP}))$ time even at up to `1%` average packet loss while maintaining low queue pressure (low queuing delay and low packet loss).
- **Explicit Network Path Model**: Tracks both long-term estimates (`BBR.max_bw` max filter and `BBR.min_rtt`) and short-term bounds (`bw_shortterm`, `inflight_shortterm`) derived from delivery rate samples (`RS.delivery_rate`, `RS.delivered`) across packet-timed round trips (`BBR.round_count`). Effective sending bandwidth is `BBR.bw = min(max_bw, bw_shortterm)`.
- **State Machine**:
  - `Startup`: Exponentially probes bandwidth (`BBR.DefaultCwndGain = 2`) until `BBR.full_bw_count` indicates pipe saturation or high loss triggers exit.
  - `Drain`: Drains the startup queue down toward the estimated Bandwidth-Delay Product (`BDP`).
  - `ProbeBW`: Alternates between cruising, refilling, probing up for newly available capacity, and probing down to clear queues.
  - `ProbeRTT`: Periodically reduces inflight data to refresh `BBR.min_rtt`.
- **L4S Complementarity**: As noted in [RFC 9330](https://www.rfc-editor.org/info/rfc9330/) and [`draft-ietf-ccwg-bbr-04`](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/04/), L4S `CE` marking complements BBR's delay/bandwidth model by giving an explicit network signal for both fair-rate convergence and shallow queue targets rather than relying purely on inferred delay.

## 3. History & Evolution (`2024`–`2026`)

| Milestone                         | Date        | Status / Key Technical Shift                                                                                                                                                                                                                                                             | Source                                                                                                                                                                                       |
| :-------------------------------- | :---------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `RFC 9330`–`9332` (L4S)           | Jan 2023    | Experimental RFCs defining L4S architecture, `ECT(1)`/`CE` identifier, and DualPI2 coupled AQM                                                                                                                                                                                           | [RFC 9330](https://www.rfc-editor.org/info/rfc9330/)                                                                                                                                         |
| CCWG adopts `draft-ietf-ccwg-bbr` | Oct 2024    | Adopted from `draft-cardwell-ccwg-bbr-00` as CCWG Experimental RFC track item (Google + Meta editors)                                                                                                                                                                                    | [IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00)                                                                                         |
| Comcast L4S Commercial Rollout    | Jan 2025    | First major US residential DOCSIS ISP commercial L4S deployment                                                                                                                                                                                                                          | [Fora Soft](https://www.forasoft.com/learn/video-streaming/articles-streaming/tcp-vs-udp-for-streaming)                                                                                      |
| `RFC 9743`                        | Mar 2025    | Published CCWG criteria that any new congestion control algorithm must demonstrate before standardization                                                                                                                                                                                | [Ransford's Notes](https://ransfordsnotes.com/courses/network-models/applied/stage-summary)                                                                                                  |
| `draft-ietf-ccwg-bbr-06`          | Jul 6, 2026 | Aligned with Linux TCP BBRv3 patch series ("Precautionary Bandwidth Probing") and Chromium Google Quiche BBRv3 fork                                                                                                                                                                      | [draft-ietf-ccwg-bbr-06](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr-06), [IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00) |
| `draft-ietf-ccwg-bbr-07`          | Nov 2, 2026 | Restored `10s` `ProbeRTT` single filter window (fewer `ProbeRTT` interruptions on `5–10s` transfers), added `BBR.probe_rtt_cwnd = 0.5 * estimated_BDP`, relaxed Startup exit (`CheckStartupHighLoss()`, dropping strict 6-discontiguous-loss-range gate), defined `QuantizationBudget()` | [draft-ietf-ccwg-bbr-07](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/), [IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00)        |

**Fact vs. Status Clarification**:

- **Verified**: Mainline Linux's default `bbr` module remained BBRv1 as of late 2026 while the BBRv3 patch series tracks `draft-ietf-ccwg-bbr-06` ([Fora Soft, Dec 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/congestion-control-bbr-cubic-copa), [IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00)). Describing BBRv3 as a finalized RFC is inaccurate; it targets an Experimental RFC once multiple at-scale TCP + QUIC deployments demonstrate fair coexistence with Reno/CUBIC.

## 4. Field Studies, Benchmarks & Production Evidence (`2025`–`2026`)

- **Residential L4S Field Measurements (PAM 2026 & IMC 2026)**:
  - [Schmitt et al. (PAM 2026)](https://pschmitt.net/docs/pam2026.pdf) combined active probing, packet-level instrumentation, and application-layer telemetry inside Comcast's residential access network with commercial L4S-enabled Apple CDN downloads. Across all measured time-of-day periods, the empirical CDF of `p99` latency differences shifted consistently below zero—confirming real-world `p99` tail-latency reductions over classic congestion control in live broadband homes.
  - [Columbia WiMNet (IMC 2026)](https://wimnet.ee.columbia.edu/wp-content/uploads/2026/09/Measuring-Service-Congestion-Sharing-and-Pacing-in-a-Residential-Access-Network-IMC26.pdf) extended residential access measurements to examine cross-service congestion sharing and pacing interactions (e.g., `p99` queuing delay when directly overlapping with streaming workloads such as Netflix).
- **Cloudflare Edge Telemetry Framework**:
  - Cloudflare instruments per-connection transport telemetry (`proto`, `rtt`, `sent`, `recv`, `lost`, `delivery_rate`, `cwnd`, `unsent_bytes`) across its global edge (>80M peak RPS) to A/B-validate HTTP/3 prioritization and BBR rollouts before enabling them across plan tiers ([Cloudflare Blog](https://blog.cloudflare.com/new-standards/)). _Note_: Cloudflare's blog reports rigorous regression-gated experimentation rather than publishing a single universal speedup percentage across all workloads.
- **High-Loss & Tunnel Throughput (`quic-go` Issue `#4565`, Oct 2026)**:
  - Loss-based CUBIC collapses under modest non-congestive loss (a contributor noted `5%` background loss at `165 ms` RTT capping throughput near `~40 KB/s`).
  - An experimental `quic-go` BBRv3 port reached `924 Mbit/s` with `0.000%` loss across a `38.7 ms` internet path to a plain `quic-go` receiver, while through a `cloudflared` tunnel it averaged `0.73x` of HTTP/2 across 23 paired downloads—demonstrating that tunnel/proxy middleboxes can still constrain QUIC throughput independently of the sender's congestion controller ([quic-go #4565](https://github.com/quic-go/quic-go/issues/4565)).

## 5. Failure Modes, Security & Integration Traps

1. **L4S Cuts Queuing Delay, Not Head-of-Line (HoL) Blocking**:
   - Even with L4S DualPI2 eliminating `20–30 ms` bufferbloat, reliable in-order streams still stall on packet retransmission ([Fora Soft, Oct 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/tcp-vs-udp-for-streaming)). Sub-second interactive media or game state still requires independent QUIC streams or unreliable QUIC datagrams (`RFC 9221`).
2. **Classic AQM `ECT(0)` → `CE` Misclassification**:
   - Because both Classic and L4S queues share the single `CE` codepoint, a Classic AQM earlier on the path marking `ECT(0)` packets as `CE` causes a downstream DualPI2 router to classify those `CE` packets into the L4S queue. `RFC 9331` Appendix B analyzes why five simultaneous conditions are required for harm, leaving only a vanishingly small risk of spurious retransmission ([RFC 9330](https://www.rfc-editor.org/info/rfc9330/)).
3. **Middlebox ECN Bleaching / Blackholing & UDP-443 Blocking**:
   - QUIC stacks must validate ECN reachability (`RFC 9000` §13.4.2) and fall back cleanly to non-ECN if a path bleaches `ECT` bits or drops ECN-marked packets. Similarly, enterprise/public Wi-Fi firewalls blocking UDP/443 force HTTP/3 clients back to HTTP/2 over TCP.
4. **Transport ↔ Congestion Controller `bytesInFlight` Desync (Critical Engineering Pitfall)**:
   - Documented in [quic-go #4565 (Oct 2026)](https://github.com/quic-go/quic-go/issues/4565): when a QUIC transport decrements `bytesInFlight` without notifying the congestion controller (e.g., MTU probe packet loss, `QueueProbePacket`, `DropPackets`, `ResetForRetry`), any BBRv3 controller maintaining its own shadow `bytesInFlight` counter drifts upward. In the reported `quic-go` port, that drift trapped BBRv3 in `ProbeRTT` (which waits for inflight to drop below `0.5 * BDP`) for **`72%` of a download** over a `1.3 ms` path. Any custom `Controller` trait implementation in `quinn` or `noq` **must** read authoritative `bytes_in_flight` from the transport or require an explicit callback whenever bytes leave flight without an ACK or loss event.
5. **UDP Amplification / Pacing Burstiness**:
   - Without accurate kernel or userspace pacing (`C.pacing_rate` and `C.send_quantum` in `draft-ietf-ccwg-bbr-07`), BBR's `Startup` gain (`2x` cwnd) can burst-overflow shallow Wi-Fi/DOCSIS buffers. Combining `quinn-udp` GSO batching with `SO_TXTIME` / pacing quanta is essential.

## 6. Rust & Go QUIC Congestion Control Landscape (`2026`)

| Implementation               | Language         | Built-In Congestion Controllers                                              | Pluggable Trait / API                       | Production Maturity & Caveats (`2026`)                                                                                                                                                                                                                                       |
| :--------------------------- | :--------------- | :--------------------------------------------------------------------------- | :------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`quinn` (`0.11`)**         | Rust             | `NewReno`, `CUBIC`, experimental `BBR` (community BBRv3 PRs in progress)     | Yes (`quinn_proto::congestion::Controller`) | High maturity; `quinn-udp 0.6.3` (Sep 2026) supports Linux batched/offloaded UDP I/O; used by Hickory DNS ([FAUN](https://faun.dev/toolbox/quinn-vs-tquic/), [quinn CI](https://github.com/quinn-rs/quinn/actions/runs/30626188967))                                         |
| **`noq` (`iroh-quinn`)**     | Rust             | Inherits `quinn-proto` (`NewReno`, `CUBIC`, experimental `BBR`)              | Yes (`noq-proto` sans-IO state machine)     | Active `n0` fork focusing on QUIC Multipath, QAD, and QNT NAT traversal; supports Linux, macOS, Windows, Android, iOS, and Wasm ([zakura-core/iroh-quinn](https://github.com/zakura-core/iroh-quinn))                                                                        |
| **Cloudflare `quiche`**      | Rust (C FFI)     | `Reno`, `CUBIC`, `BBR` / `BBR2` (HyStart++)                                  | Internal enum/config                        | Battle-tested at Cloudflare edge scale; pairs with Cloudflare's transport telemetry pipeline ([Cloudflare Blog](https://blog.cloudflare.com/new-standards/))                                                                                                                 |
| **Tencent `TQUIC`**          | Rust (C/C++ FFI) | `CUBIC`, `BBR`, `BBRv3` (`bbr3.rs`), `COPA`                                  | Yes                                         | Only mainstream Rust QUIC repo shipping `bbr3.rs` out of the box, **but** no tagged release since `1.6.0` (Feb 2025) and 0/10 user issues replied to within 30 days between Aug 2025 and Oct 2026 — high maintenance risk ([FAUN](https://faun.dev/toolbox/quinn-vs-tquic/)) |
| **`quic-go`**                | Go               | `Reno` / `CUBIC` (experimental external `quic-go-bbr3` fork)                 | Not upstreamed as of Oct 2026               | Powers `cloudflared`; exposed the `bytesInFlight` drift hazard for third-party BBRv3 controllers ([quic-go #4565](https://github.com/quic-go/quic-go/issues/4565))                                                                                                           |
| **Google Quiche (Chromium)** | C++              | `CUBIC`, `BBRv1`, `BBRv2`, `BBRv3` (tracking `draft-ietf-ccwg-bbr-06`/`-07`) | Internal                                    | Reference QUIC BBRv3 implementation aligned with IETF CCWG editors ([IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00))                                                                                                    |

## 7. Cross-Platform, Wasm & Android Implications

- **Browser & Wasm Peers (`id` web / `roc-arcade` web)**:
  - WebAssembly running inside browsers cannot set IP `ECT(1)` bits or swap QUIC congestion controllers; WebTransport (`RFC 9221` datagrams + streams, Baseline since Safari `26.4` in March 2026; [Fora Soft](https://www.forasoft.com/learn/video-streaming/articles-streaming/tcp-vs-udp-for-streaming)) delegates congestion control to the browser engine (Chromium Quiche, Gecko Neqo, WebKit).
  - However, **server-to-browser** traffic (e.g., `id` sync snapshots or `roc-arcade` state updates pushed from Rust servers or Cloudflare edge) directly benefits from server-side BBRv3 and L4S `ECT(1)` marking whenever the client's residential ISP (e.g., Comcast) runs DualPI2.
- **Android Native Peers (`id` mobile via `iroh`/`noq`)**:
  - Cellular + Wi-Fi handoffs suffer both high jitter and bursty wireless loss—the exact regime where CUBIC over-backs-off and BBRv3's `1%` loss tolerance + `10s` `ProbeRTT` window (`draft-ietf-ccwg-bbr-07`) outperform loss-based controllers.
  - Android kernels expose ECN socket ancillary control messages (`IP_TOS` / `IPV6_TCLASS` / `IP_RECVTOS`), though carrier CGNATs frequently bleach ECN bits, making `RFC 9000` ECN validation mandatory before trusting `ECT(1)` feedback.

## 8. Concrete Relevance & Actionable Thresholds for `developing-today/code`

1. **`id` (Iroh / `noq` P2P Sync & Relay Paths)**:
   - **Default now**: Stay on `noq`/`quinn`'s `CUBIC` + ECN validation + Linux UDP GSO/GRO (`quinn-udp`). Do **not** switch to `TQUIC` solely for `bbr3.rs` given its stalled maintenance posture.
   - **Adoption gate for BBRv3**: Adopt BBRv3 in `id` only once `quinn-proto` / `noq-proto` merges an upstream `draft-ietf-ccwg-bbr-07`-aligned controller backed by automated `bytes_in_flight` invariant tests (specifically covering MTU probe loss and packet drops to prevent the `quic-go` `ProbeRTT` lockup).
   - **Multipath interaction**: When pairing `RFC 10069` QUIC Multipath with BBRv3 in `noq`, maintain strictly independent per-path `min_rtt`, `max_bw`, and `ProbeRTT` state machines so a high-RTT cellular path never poisons a low-RTT Wi-Fi path's `BDP` estimate.
2. **`fleet` & Homelab / Cloudflare Edge**:
   - Prefer **Cloudflare edge** (HTTP/3 + BBR experimentation + managed ECN/L4S termination) in front of public `fleet` endpoints rather than rolling custom userspace BBRv3 on origin proxies.
   - When routing bulk transfers through `cloudflared` tunnels, benchmark HTTP/2 vs. QUIC transport per ISP link (given the `0.73x` QUIC-over-`cloudflared` regression observed in `quic-go #4565`).
3. **`roc-arcade` (Low-Latency Multiplayer & Streaming)**:
   - Use **WebTransport unreliable datagrams (`RFC 9221`)** for real-time frame/input state so L4S-enabled residential links eliminate queuing delay without TCP/stream head-of-line blocking stalling frames.

## 9. Newly Discovered Related Items & Research Queue

- **IETF `RFC 9743` & `COPA` (Delay-Based Congestion Control)**: Evaluate `RFC 9743` (March 2025) congestion-control evaluation criteria and `COPA` vs. `BBRv3` for interactive `roc-arcade` / MoQ media streams where minimizing queuing delay outweighs squeezing the last 5% of bulk throughput.
- **TCP Prague (`draft-ietf-tsvwg-l4s-prague`) & Linux `DualPI2` Qdisc Deployment**: Evaluate deploying `sch_dualpi2` on homelab/router Linux gateways (`fleet`) to test L4S behavior locally between Talos nodes and residential clients.

## 10. Primary References

- [IETF Datatracker — `draft-ietf-ccwg-bbr-07` (BBR Congestion Control, Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/)
- [IETF Datatracker — `draft-ietf-ccwg-bbr-06` (Jul 6, 2026)](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr-06)
- [IETF Datatracker — `draft-ietf-ccwg-bbr-04` (Oct 20, 2025)](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/04/)
- [IETF 127 CCWG Slides — `draft-ietf-ccwg-bbr-07` Update (Cardwell, Swett, Beshay)](https://datatracker.ietf.org/meeting/127/materials/slides-127-ccwg-bbr-at-ccwg-00)
- [RFC Editor — `RFC 9330`: Low Latency, Low Loss, and Scalable Throughput (L4S) Internet Service: Architecture](https://www.rfc-editor.org/info/rfc9330/)
- [PAM 2026 — Measuring Low Latency at Scale: A Field Study of L4S in Residential Broadband (Schmitt et al.)](https://pschmitt.net/docs/pam2026.pdf)
- [IMC 2026 — Measuring Service Congestion, Sharing, and Pacing in a Residential Access Network (Columbia WiMNet)](https://wimnet.ee.columbia.edu/wp-content/uploads/2026/09/Measuring-Service-Congestion-Sharing-and-Pacing-in-a-Residential-Access-Network-IMC26.pdf)
- [Cloudflare Blog — New Standards for a Faster and More Private Internet (HTTP/3 Prioritization & QUIC Congestion Control Telemetry)](https://blog.cloudflare.com/new-standards/)
- [GitHub `quic-go/quic-go` Issue `#4565` — Implement BBRv3 (Oct 2026 `bytesInFlight` / `ProbeRTT` Integration Findings)](https://github.com/quic-go/quic-go/issues/4565)
- [GitHub `zakura-core/iroh-quinn` (`noq`) — Pure-Rust QUIC Transport](https://github.com/zakura-core/iroh-quinn)
- [FAUN — Quinn vs. TQUIC: QUIC Implementations Comparison (2026)](https://faun.dev/toolbox/quinn-vs-tquic/)
- [Fora Soft — TCP or UDP for Video Streaming (Oct 2026, L4S & WebTransport Baseline)](https://www.forasoft.com/learn/video-streaming/articles-streaming/tcp-vs-udp-for-streaming)
- [Fora Soft — BBR vs. CUBIC vs. Copa: Congestion Control Explained (Dec 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/congestion-control-bbr-cubic-copa)
- [Ransford's Notes — Applied Network Models (`RFC 9438`, `RFC 9743`, `draft-ietf-ccwg-bbr`, Dec 2026)](https://ransfordsnotes.com/courses/network-models/applied/stage-summary)
