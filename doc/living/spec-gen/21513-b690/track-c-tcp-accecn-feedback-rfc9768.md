# RFC 9768: More Accurate Explicit Congestion Notification (AccECN) Feedback in TCP

- **Track / Cells**: Track C (`C913-C915`)
- **Batch**: `21513-b690` (`offset-producer-seat`)
- **Primary Source**: [RFC 9768](https://www.rfc-editor.org/info/rfc9768/) -- B. Briscoe, M. Kuehlewind, R. Scheffenegger, IETF TCPM WG, April 2026, Proposed Standard; updates RFC 3168 (DOI `10.17487/RFC9768`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Scope and Architecture

RFC 9768 updates Classic TCP ECN feedback (RFC 3168), which conveys at most one congestion signal per RTT, with **More Accurate ECN (AccECN)** to support congestion controllers such as DCTCP, L4S, and ConEx. AccECN is a wire-protocol feedback mechanism independent of congestion response and splits into two complementary layers:

1. **Essential feedback (TCP header)**: Reassigns bit offset 7 (formerly Historic ECN-nonce `NS`) as `AE` (Accurate ECN) and overloads `(AE, CWR, ECE)` after handshake as a 3-bit wrap-around `ACE` packet counter for CE marks.
2. **Supplementary feedback (TCP Options)**: Optional variable-length options `AccECN0` (Kind `172`) and `AccECN1` (Kind `174`) carrying up to three 24-bit byte counters (`EE0B`, `ECEB`, `EE1B`). AccECN MUST continue operating via `ACE` alone if options are stripped.

## 2. Three-Way Handshake Negotiation and Compatibility

- **Client SYN**: MUST set `(AE, CWR, ECE) = (1, 1, 1)` and MUST NOT include an AccECN Option on the SYN.
- **Server SYN/ACK**: Enters AccECN mode on both half-connections and encodes the IP-ECN codepoint received on the SYN:

| SYN IP-ECN Received | SYN/ACK `(AE, CWR, ECE)` | Client Mode Entered      |
| ------------------- | ------------------------ | ------------------------ |
| `Not-ECT` (`0b00`)  | `0 1 0`                  | AccECN (`Not-ECT` SYN)   |
| `ECT(1)` (`0b01`)   | `0 1 1`                  | AccECN (`ECT(1)` on SYN) |
| `ECT(0)` (`0b10`)   | `1 0 0`                  | AccECN (`ECT(0)` on SYN) |
| `CE` (`0b11`)       | `1 1 0`                  | AccECN (`CE` on SYN)     |

- **Fallback**: `(0, 0, 1)` -> Classic ECN (RFC 3168); `(0, 0, 0)` -> Not ECN; `(1, 1, 1)` (broken reflection) -> Not ECN; `(1, 0, 1)` (reserved) -> forward-compatible AccECN.
- **Mode Immutability & RST Rules**: Once a host enters a feedback mode from Table 2, it MUST NOT switch modes. Hosts MUST NOT mix Classic ECN `(0, 1, 1)`/`(0, 0, 1)` and AccECN handshake packets on the same connection and MUST emit `RST` if both are received during the same handshake.
- **SACK/D-SACK**: Implementing AccECN alongside SACK (RFC 2018) is RECOMMENDED; if SACK is implemented with AccECN, D-SACK (RFC 2883) MUST also be implemented.

## 3. Counters, ACE Field, and Handshake Encoding

Each Data Receiver maintains four counters (`r.cep`, `r.ceb`, `r.e0b`, `r.e1b`) and each Data Sender maintains four mirror counters (`s.cep`, `s.ceb`, `s.e0b`, `s.e1b`):

- **Initialization**: `r.cep = s.cep = 5`, `r.e0b = s.e0b = 1`, `r.e1b = s.e1b = 1`, `r.ceb = s.ceb = 0` (non-zero initial values support stateless SYN cookies and zeroing detection).
- **Counting Rules**: `r.cep` increments by 1 for every Acceptable (RFC 9293 + RFC 5961) CE-marked packet (including control packets and retransmissions, excluding `SYN=1, ACK=0`). Byte counters (`r.ceb`, `r.e0b`, `r.e1b`) increment by TCP payload octets only (excluding TCP headers/options and SYN payload).
- **Pure ACK of SYN/ACK Exception**: A pure ACK with `SYN=0` and no SACK blocks uses the handshake encoding (`0b010` Not-ECT, `0b011` ECT(1), `0b100` ECT(0), `0b110` CE with `r.cep`/`s.cep` incremented from `5` to `6`). Receiving `0b000` in `SYN-RCVD` disables sending ECT and responding to AccECN feedback while keeping mechanistic receiver reflection active.
- **No CWR Flag**: Data Senders in AccECN mode MUST NOT set `CWR` to acknowledge congestion response.
- **ACE Wrap Safety**: Receivers SHOULD emit Change-Triggered ACKs when CE arrives after non-CE and MUST emit Increment-Triggered ACKs after `n` CE marks (`n` SHOULD be `2` with unacked data, `n` SHOULD be `3` and MUST be `>= 3` without unacked data, and `n <= 7` always).

## 4. AccECN TCP Options (`Kind 172` / `Kind 174`)

Two opposite-order 24-bit big-endian option layouts allow tail truncation of unchanged counters:

| Length | `AccECN0` (Kind `172`, Order 0) | `AccECN1` (Kind `174`, Order 1) |
| ------ | ------------------------------- | ------------------------------- |
| `11`   | `EE0B`, `ECEB`, `EE1B`          | `EE1B`, `ECEB`, `EE0B`          |
| `8`    | `EE0B`, `ECEB`                  | `EE1B`, `ECEB`                  |
| `5`    | `EE0B`                          | `EE1B`                          |
| `2`    | empty (path test)               | empty (path test)               |

- **Precedence**: When option space is constrained and SACK is negotiated, the receiver MUST give precedence to at least two SACK blocks (18 octets) over AccECN Options. If changed counters do not fit, omit the entire AccECN Option.
- **Consistency Check**: If `s.ceb` increases while `s.cep` does not (with no wrap ambiguity), the Data Sender MUST disable sending ECT (`Not-ECT`) for the remainder of the half-connection.
- **Middlebox / Offload Rules**: Transparent middleboxes and normalizers MUST NOT modify `ACE` or AccECN Option fields. TSO hardware must not mask out the `CWR` bit (part of `ACE`) on split segments.

## 5. IANA Assignments and RFC 3168 Updates

- TCP Header Flag Bit `7`: `AE` (Accurate ECN), replacing Historic `NS`.
- TCP Option Kind `172`: `Accurate ECN Order 0 (AccECN0)`; Kind `174`: `Accurate ECN Order 1 (AccECN1)` (superseding experimental Option 254 ExIDs `0xACC0`, `0xACC1`, `0xACCE`).
- Updates RFC 3168 Sections 6.1.1, 6.1.2, 6.1.3 (except final paragraph), and 6.1.5 acceptability checks.

## 6. Verification Contract (Landing Side)

This document is strictly additive and docs-only (`compiled_by_producer: false`). Landing verification should confirm:

1. Markdown formatting, strict ASCII encoding, and accurate RFC 9768 bit-level tables and IANA assignments.
2. Zero unintended edits outside `doc/living/spec-gen/21513-b690/track-c-tcp-accecn-feedback-rfc9768.md`.

## 7. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 7 Cloudflare Worker cron triggers L980–L1013, 18 rows listed under 17 entries heading; Surface 4 GitHub Actions schedules L768–L887 matching 105/106 top-level `on.schedule` workflows across 201 `.github/workflows/*.yml` files at `9198632c1d2f`; `.github/workflows/tofu-cloudflare.yml` unregistered).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
