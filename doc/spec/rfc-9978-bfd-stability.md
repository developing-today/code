# RFC 9978: Bidirectional Forwarding Detection (BFD) Stability

- **Document:** [RFC 9978](https://www.rfc-editor.org/info/rfc9978/)
- **Status:** Experimental (IETF Stream)
- **Working Group / Area:** BFD / Routing (RTG)
- **Published:** June 2026
- **DOI:** `10.17487/RFC9978`
- **Authors:** A. Mishra (Aalyria), M. Jethanandani (Arrcus), A. Saxena (Ciena), S. Pallagatti (Zscaler), M. Chen (Huawei)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Experimental Scope (Sections 1-4, Appendix A)

In base BFD (RFC 5880), a session remains `Up` as long as at least one BFD
Control packet arrives within the Detection Time; individual dropped BFD
packets inside that window go unrecorded. RFC 9978 specifies an experimental
mechanism to detect BFD control-packet loss using meticulously increasing
sequence numbers and exposes a per-session `lost-packet-count` leaf via the
`ietf-bfd-stability` YANG module. Combined with `receive-packet-count` from
RFC 9314, operators can measure BFD session stability and proactively trigger
OAM diagnostics (e.g., ITU-T Y.1731 CFM or RFC 6374 MPLS loss/delay
measurement) before a hard datapath failure occurs.

This document is Experimental (no known implementations at publication) and
applies strictly to BFD control packets, not general data-plane traffic.

## 2. NULL Auth Type (Section 5) and Loss Measurement (Section 6)

BFD Stability requires a **Meticulous** authentication type (sequence number
incremented by 1 on every transmitted BFD control packet): Meticulous Keyed
MD5/SHA-1 (RFC 5880), Meticulous Keyed ISAAC (RFC 9986), or the newly defined
**NULL Auth Type (`Auth Type = 6`)** for sessions that otherwise run without
cryptographic authentication.

### 2.1 NULL Auth Type Wire Format (`Auth Len = 8` bytes)

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Auth Type   |   Auth Len    |  Auth Key ID  |   Reserved    |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sequence Number                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- `Auth Type` (8 bits): `6` (`NULL`).
- `Auth Len` (8 bits): `8` bytes.
- `Auth Key ID` (8 bits) and `Reserved` (8 bits): MUST be set to `0` on
  transmit and MUST be ignored on receipt.
- `Sequence Number` (32 bits): meticulously incremented per transmitted packet
  (`bfd.XmitAuthSeq`).

### 2.2 Receiver Processing & Injection Safeguard

- **Bootstrap:** On the first valid BFD packet with a non-zero sequence number
  (`bfd.AuthSeqKnown == 0`), set `bfd.AuthSeqKnown = 1`, set
  `bfd.RcvAuthSeq = Sequence Number`, and accept the packet.
- **Loss Counting:** When `bfd.AuthSeqKnown == 1`, if received
  `Sequence Number != bfd.RcvAuthSeq + 1` (modulo 2^32), increment the loss
  counter by the circular difference and update `bfd.RcvAuthSeq`.
- **No Discard on NULL Auth:** Unlike RFC 5880 Section 6.7.3 (which discards
  packets outside `[bfd.RcvAuthSeq, bfd.RcvAuthSeq + 3 * Detect Multi]`), under
  `NULL` Auth Type the received sequence number **MUST NOT** be compared with
  `bfd.RcvAuthSeq` to discard packets; otherwise an unauthenticated attacker
  could jump the sequence number forward and tear down the legitimate session.
- **Out-of-Order Delivery (Section 6.2):** On LAG or ECMP paths, strict
  sequence comparisons can misclassify reordered packets as loss;
  implementations MAY buffer or window checks across an expected interval.

## 3. YANG Data Model (`ietf-bfd-stability`, Section 7) and IANA (Section 8)

- **Module:** `ietf-bfd-stability@2026-06-29.yang` (YANG 1.1), namespace
  `urn:ietf:params:xml:ns:yang:ietf-bfd-stability`, prefix `bfd-s`.
- **Feature & Identity:** Defines `feature stability` and
  `identity null-auth` (base `key-chain:crypto-algorithm`, RFC 8177).
- **Config Augmentation:** Adds `leaf stability` (`boolean`, default `false`,
  gated by `if-feature stability`, with `must "../authentication/meticulous = 'true'"`)
  to IP single-hop (`bfd-ip-sh`), IP multi-hop (`bfd-ip-mh`), LAG (`bfd-lag`),
  and MPLS (`bfd-mpls`) sessions/session-groups.
- **Operational State Augmentation:** Adds `leaf lost-packet-count`
  (`yang:counter64`, `if-feature stability`) to `session-statistics` for
  `bfd-ip-sh`, `bfd-ip-mh`, `bfd-lag` (`micro-bfd-ipv4` and `micro-bfd-ipv6`),
  and `bfd-mpls`.
- **IANA Registrations:**
  - `BFD Authentication Types`: `6` (`NULL`, RFC 9978).
  - `IETF XML` `ns` registry & `YANG Module Names`: `ietf-bfd-stability`
    (`bfd-s`, `urn:ietf:params:xml:ns:yang:ietf-bfd-stability`).

## 4. Security Considerations (Section 9)

- Cryptographic BFD authentication is RECOMMENDED over `NULL` Auth Type.
- `NULL` Auth Type offers zero integrity/authentication; spoofed packets can
  inflate `lost-packet-count` or reset unauthenticated sessions.
- YANG access via NETCONF (RFC 6241) or RESTCONF (RFC 8040) requires a secure
  mutually authenticated transport (SSH, TLS 1.3, QUIC) and NACM (RFC 8341)
  read controls on `lost-packet-count` to avoid exposing degraded links.
