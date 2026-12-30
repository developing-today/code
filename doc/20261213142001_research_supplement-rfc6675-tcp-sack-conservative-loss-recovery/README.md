# Research Supplement: RFC 6675 -- Conservative SACK-Based Loss Recovery for TCP

- **Batch**: `21513-b113` (`code-producer-seat`)
- **Track / Cells**: Track B (`B148`-`B150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the SACK-based TCP loss recovery algorithm specified in [RFC 6675: A Conservative Loss Recovery Algorithm Based on Selective Acknowledgment (SACK) for TCP](https://www.rfc-editor.org/info/rfc6675/) (obsoleting RFC 3517), focusing on scoreboard tracking, pipe estimation, and multi-segment loss recovery within a single flight of data.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Scoreboard Variables & SACK Duplicate ACK Definition

- **SACK Duplicate ACK**: Under RFC 6675, an incoming segment is counted as a duplicate acknowledgment whenever it carries a SACK block identifying previously unacknowledged and un-SACKed octets between `HighACK` and `HighData` -- even if it carries new data, changes the advertised window, or advances the cumulative acknowledgment point (differing from RFC 5681).
- **Key State Variables**:
  - `HighACK`: Highest sequence number cumulatively acknowledged.
  - `HighData`: Highest sequence number transmitted so far.
  - `HighRxt`: Highest sequence number retransmitted during the current loss recovery phase.
  - `RescueRxt`: Highest sequence number optimistically retransmitted as a last-resort rescue retransmission to avoid stalling the ACK clock on tail loss when no new data is available.
  - `DupThresh`: Duplicate ACK threshold triggering fast retransmit (default `3`).

### 2.2 Core Scoreboard Routines (`IsLost`, `SetPipe`, `NextSeg`)

- **`IsLost(SeqNum)`**: Returns true when either at least `DupThresh` discontiguous SACKed sequences have arrived above `SeqNum`, or more than `(DupThresh - 1) * SMSS` octets with sequence numbers greater than `SeqNum` have been SACKed.
- **`SetPipe()`**: Recomputes `pipe` (estimated unacknowledged octets still in flight) across `[HighACK, HighData]`: every un-SACKed octet where `IsLost()` is false increments `pipe`, and every un-SACKed octet `<= HighRxt` also increments `pipe` (accounting for both original and retransmitted copies in flight).
- **`NextSeg()`**: Selects the next segment to transmit in strict priority order:
  1. Lowest un-SACKed sequence `S2 > HighRxt` below the highest SACKed byte where `IsLost(S2)` is true.
  2. New unsent data starting at `HighData + 1` if receiver window (`rwnd`) allows.
  3. Last-resort retransmission of un-SACKed sequence `S3 > HighRxt` below the highest SACKed byte (even if `IsLost` is false).
  4. Rescue retransmission when `HighACK > RescueRxt`, transmitting the highest outstanding un-SACKed segment and setting `RescueRxt = RecoveryPoint` without advancing `HighRxt`.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                           | Guardrail                                                                                                                     |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- |
| RTO timeout on multiple losses in one RTT            | NewReno recovers at most one lost segment per RTT without SACK scoreboard state      | Enable SACK (RFC 2018) and RFC 6675 scoreboard recovery so multiple lost segments retransmit within one recovery phase        |
| Tail-loss ACK clock stall when no new data is queued | Remaining un-SACKed tail segment cannot accumulate `DupThresh` SACKs above it        | Rely on RFC 6675 Rule 4 (`RescueRxt`) and modern RACK-TLP to prevent full RTO stalls on tail loss                             |
| Spurious duplicate retransmissions during recovery   | Failing to advance `HighRxt` and `RescueRxt` on initial `HighACK + 1` retransmission | Set both `HighRxt` and `RescueRxt` to the highest sequence number of the initial retransmitted segment per RFC 6675 Section 5 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6675: A Conservative Loss Recovery Algorithm Based on Selective Acknowledgment (SACK) for TCP](https://www.rfc-editor.org/info/rfc6675/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | RTO timeout on multiple losses in one RTT | NewReno recovers at most one lost segment per RTT without SACK scoreboard state | Enable SACK (RFC 2018) and RFC 6675 scoreboard recovery so multiple lost segments retransmit within one recovery phase |
  | Tail-loss ACK clock stall when no new data is queued | Remaining un-SACKed tail segment cannot accumulate `DupThresh` SACKs above it | Rely on RFC 6675 Rule 4 (`RescueRxt`) and modern RACK-TLP to prevent full RTO stalls on tail loss |
  | Spurious duplicate retransmissions during recovery | Failing to advance `HighRxt` and `RescueRxt` on initial `HighACK + 1` retransmission | Set both `HighRxt` and `RescueRxt` to the highest sequence number of the initial retransmitted segment per RFC 6675 Section 5 |
