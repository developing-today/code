# Research Supplement: IETF RFC 3611 -- RTP Control Protocol Extended Reports (RTCP XR)

- **Batch**: `21513-b640` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B847-B849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - RFC Editor info page (T. Friedman, R. Caceres, A. Clark, Eds., Proposed Standard, November 2003): https://www.rfc-editor.org/info/rfc3611/
  - Full RFC 3611 specification text: https://www.ietf.org/proceedings/73/RFCs/rfc3611.txt

## Overview

RFC 3611 defines the Extended Report (`XR`) packet type for the RTP Control Protocol (RTCP), conveying fine-grained per-packet and summary quality metrics beyond standard RTCP Sender Reports (SR) and Receiver Reports (RR).

## Packet Framing and Extensibility

- **RTCP Packet Type**: `PT = 207` (IANA registered as `XR`).
- **Header layout**: Standard 4-octet RTCP common header (`V=2`, `P`, `reserved=0`, `PT=207`, `length` in 32-bit words minus one) followed by the 32-bit `SSRC` of the packet originator and zero or more stacked **Report Blocks**.
- **Report Block header**: Each block is 32-bit word aligned and begins with `BT` (8-bit Block Type), `type-specific` (8-bit field), and `block length` (16-bit length in 32-bit words excluding the block header). Receivers skip unknown `BT` values using `block length`.

## Defined Report Block Types (Types 1--7)

1. **Loss RLE Report Block (`BT=1`)**: Compact per-packet loss/receipt vector over `[begin_seq, end_seq)` with thinning factor `T` (`0..15`, reporting sequence numbers divisible by `2^T`). Encoded as 16-bit chunks: Run Length chunks (`chunk type = 0`, 1-bit run value `R`, 14-bit run length `1..16383`), Bit Vector chunks (`chunk type = 1`, 15 packet bits), and Terminating Null chunks (`0x0000`).
2. **Duplicate RLE Report Block (`BT=2`)**: Same chunk encoding as `BT=1`, reporting duplicate packet arrivals.
3. **Packet Receipt Times Report Block (`BT=3`, Section 4.3)**: Records 32-bit RTP-clock arrival timestamps for individual packets over `[begin_seq, end_seq)` with thinning `T`.
4. **Receiver Reference Time Report Block (`BT=4`, Section 4.4)**: Carries a 64-bit NTP timestamp from a non-sending receiver so senders can echo delay information back.
5. **DLRR Report Block (`BT=5`, Section 4.5)**: Delay since Last Receiver Report -- paired with `BT=4` (`RRTR`) to allow non-sending RTP receivers to measure round-trip time (RTT).
6. **Statistics Summary Report Block (`BT=6`)**: Aggregated loss, duplicate, jitter, and TTL/hop-limit min/max/mean/dev metrics over a sequence-number range.
7. **VoIP Metrics Report Block (`BT=7`)**: Loss/discard rates, burst/gap density and duration, round-trip and end-system delay, signal/noise/RERL levels, R-factor, external R-factor, MOS-LQ/MOS-CQ, and jitter-buffer configuration parameters.

## Applicability to `developing-today/code`

Use RFC 3611's `PT=207` framing, `RRTR`/`DLRR` (`BT=4`/`BT=5`) RTT measurement pair, and 16-bit RLE/bit-vector chunk rules when specifying or parsing real-time media telemetry and RTCP diagnostics.
