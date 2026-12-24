# IETF RFC 8888: RTP Control Protocol (RTCP) Feedback for Congestion Control

- **Track / Cells**: Track C (`C790-C792`)
- **Batch**: `21513-b596` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [IETF RFC 8888 -- RTCP Feedback for Congestion Control](https://datatracker.ietf.org/doc/html/rfc8888)

## 1. Purpose and Design Goals

Interactive real-time media senders (using RMCAT algorithms such as NADA, SCReAM, or GCC) require frequent, per-packet arrival timestamps, loss indicators, and Explicit Congestion Notification (ECN) markings from receivers to estimate queueing delay and bottleneck capacity accurately. Standard RTCP Receiver Reports (RFC 3550) aggregate statistics over long intervals and lack per-packet timing and ECN granularity.

IETF RFC 8888 standardizes a compact, algorithm-agnostic **Congestion Control Feedback (CCFB)** RTCP transport-layer feedback message so any sender-side congestion controller can interoperate cleanly with any compliant RTP receiver without proprietary header extensions.

## 2. Wire Format (`PT=205`, `FMT=11`)

CCFB is carried as an RTPFB (Transport-Layer Feedback) packet under RFC 4585 with:

- **Payload Type (`PT`)**: `205` (RTPFB)
- **Feedback Message Type (`FMT`)**: `11` (CCFB)
- **Packet Sender SSRC**: SSRC of the feedback originator (receiver of the media)
- **Media Source SSRC**: Set to `0` (unused; per-SSRC blocks follow in the body)

### 2.1 Per-SSRC Report Blocks

Each reported media SSRC contains:

1. **SSRC of media source** (32 bits)
2. **`begin_seq`** (16 bits) and **`num_reports`** (16 bits): Defines the contiguous RTP sequence number range `[begin_seq, begin_seq + num_reports)` covered by the block (wrapping modulo 65536).
3. **Per-packet 16-bit metric entries** (one 16-bit word per packet in the sequence range, padded with 16 zero bits if `num_reports` is odd):
   - **`R` (1 bit)**: Received flag (`1` if packet arrived, `0` if missing/lost).
   - **`ECN` (2 bits)**: IP ECN codepoint observed on arrival (`00` Not-ECT, `01` ECT(1), `10` ECT(0), `11` CE) when `R=1`.
   - **`ATO` (13 bits)**: Arrival Time Offset relative to the trailing 32-bit `Report Timestamp` (expressed in units of `1/1024` second, i.e., ~0.977 ms resolution; `0x1FFE` indicates arrival before the representable window, `0x1FFF` indicates unavailable).
4. **Report Timestamp** (32 bits, trailing the packet): Compact NTP format (middle 32 bits of 64-bit NTP timestamp) establishing the reference instant for all `ATO` offsets in the feedback packet.

## 3. SDP Signaling and Feedback Cadence

- **SDP negotiation**: Advertised via `a=rtcp-fb:* ack ccfb` (or per payload type). Endpoints supporting RFC 8888 negotiate CCFB during offer/answer and avoid redundant proprietary feedback extensions (such as `transport-cc`) when CCFB is selected.
- **Overhead budget**: RFC 8888 recommends sending CCFB once per video frame or roughly every 100 ms (or ~1 RTT for low-RTT links), bounded by the standard RTCP 5% session bandwidth share (typically 1-2% of media bitrate at high rates).
- **Duplicate and reordered packets**: If duplicate copies of an RTP sequence number arrive, the receiver reports the earliest arrival; if a packet arrives after an earlier CCFB already marked `R=0`, a subsequent overlapping range may update its state.

## 4. Engineering Relevance

- **Decoupled sender-side innovation**: Standardizing receiver feedback lets senders iterate on delay-based and ECN/L4S-aware congestion control without upgrading receivers.
- **Native L4S / ECN readiness**: Unlike legacy `transport-cc`, RFC 8888 carries per-packet 2-bit ECN codepoints directly in each 16-bit report word, enabling low-latency L4S (RFC 9330) congestion control over WebRTC/RTP.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary RFC URL resolves (`https://datatracker.ietf.org/doc/html/rfc8888`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
