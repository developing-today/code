# RFC 9985: Optimizing Bidirectional Forwarding Detection (BFD) Authentication

- **Status:** Experimental (IETF Stream; no known implementations at publication; intentionally not RFC 5880 compliant per Appendix B)
- **Working Group / Area:** BFD / RTG
- **Published:** June 2026
- **Authors:** M. Jethanandani (Arrcus), A. Mishra (Aalyria), J. Haas (HPE), A. Saxena (Ciena), M. Bhatia (Google)
- **DOI:** 10.17487/RFC9985
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9985/

## 1. Overview and Scope

RFC 9985 defines an experimental optimization for Bidirectional Forwarding Detection (BFD) authentication to reduce CPU overhead on high-rate BFD keepalive sessions. Instead of applying strong cryptographic authentication to every BFD Control packet, it partitions authentication into two modes:

- **More Computationally Intensive (MCI):** Strong authentication required for all "significant changes" (`AdminDown`, `Down`, and `Init` states; state transitions; Demand mode `D` bit changes; Poll `P`/`F` sequences; and non-poll parameter changes such as `bfd.DetectMult`).
- **Less Computationally Intensive (LCI):** Lightweight authentication (currently Meticulous Keyed ISAAC, defined in RFC 9986) used for unchanged `Up` keepalive packets.

## 2. MCI and LCI Protocol Rules (Sections 2-6)

### 2.1 Packet Invariance in `Up` State

- The contents of an `Up` BFD Control packet MUST NOT change outside the Authentication Section unless MCI mode is used.
- Any state transition, `P`/`F` poll exchange, `D` bit change, or non-poll parameter modification MUST be authenticated using MCI (`Opt. Mode = 1`).

### 2.2 Session Bootstrap and LCI Transition (Section 7.2)

1. After a BFD session transitions to `Up`, the sender MUST remain in MCI mode for at least one Detection Time so the LCI mechanism (such as ISAAC) can synchronize and bootstrap.
2. Switching to LCI (`Opt. Mode = 2`) after that initial Detection Time is RECOMMENDED.
3. Implementations are RECOMMENDED to defer notifying upper-layer clients that the BFD session is `Up` until the transition to LCI succeeds.

### 2.3 Periodic MCI Reauthentication (Section 5)

- A sender SHOULD periodically initiate a BFD Poll (`P`) sequence authenticated with MCI to guard against path-in-the-middle (PITM) attacks during prolonged LCI operation.
- If the sender does not receive an MCI-authenticated Final (`F`) packet within `2 * Detect Interval` (as calculated by the receiver), the session is deemed compromised and MUST be brought down.

## 3. Common Optimized Authentication Section Wire Format (Section 7)

```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Auth Type   |   Auth Len    |  Auth Key ID  |   Opt. Mode   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sequence Number                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                Authentication Specific Data ...               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- `Auth Type`: Identifies the optimized authentication mechanism.
- `Auth Len`: Total length in bytes of the Authentication Section (mode-dependent).
- `Auth Key ID`: Key identifier in use for the session.
- `Opt. Mode`: `1` = MCI, `2` = LCI.
- `Sequence Number`: 32-bit unsigned sequence number.
- `Authentication Specific Data`: Variable-length digest/authentication payload defined by the selected `Auth Type` and `Opt. Mode`.

### 3.1 Receiver Validation Rules

A receiver MUST discard an incoming BFD Control packet if any of the following hold:

1. The Authentication Section is absent or `Auth Type` is unsupported.
2. `Opt. Mode` is neither `1` (MCI) nor `2` (LCI).
3. Session state is `AdminDown`, `Down`, or `Init`, and `Opt. Mode != 1`.
4. Session state is `Up`, the packet carries a significant change, and `Opt. Mode != 1`.
5. `Auth Len` does not match the expected length for the indicated `Opt. Mode`.
6. `bfd.AuthSeqKnown == 1` and `Sequence Number` falls outside the window `[bfd.RcvAuthSeq + 1, bfd.RcvAuthSeq + 3 * Detect Mult]` (modulo 2^32).

## 4. YANG Data Model (Section 8)

RFC 9985 defines the YANG 1.1 module `ietf-bfd-opt-auth@2026-06-19.yang`:

- **Namespace:** `urn:ietf:params:xml:ns:yang:ietf-bfd-opt-auth`
- **Prefix:** `bfd-oa`
- **Feature:** `optimized-auth`
- **Grouping:** `bfd-opt-auth-config`
  - `leaf reauth-interval`: `type uint32; units "seconds"; default "60";`
  - Value `0` disables periodic MCI reauthentication; implementations SHOULD apply jitter to periodic reauthentication timers.
- **Augmentations:** Augments the `authentication` containers of `bfd-ip-sh` (single-hop IP), `bfd-ip-mh` (multi-hop IP), `bfd-lag` (LAG), and `bfd-mpls` (MPLS).

## 5. IANA Considerations (Section 9)

1. Registers XML namespace URI `urn:ietf:params:xml:ns:yang:ietf-bfd-opt-auth` in the IETF XML Registry.
2. Registers `ietf-bfd-opt-auth` (prefix `bfd-oa`, revision `2026-06-19`) in the YANG Module Names Registry.

## 6. Security Considerations (Section 10)

- **Control-Plane Protection:** MCI protects session establishment, teardown, and parameter negotiation against spoofing and injection.
- **Keepalive Protection:** LCI prevents off-path attackers from keeping a failed link artificially `Up`, while periodic MCI reauthentication bounds the exposure window of a PITM attacker to `reauth-interval` (default 60 seconds).
- **Management Plane:** `reauth-interval` is security-sensitive; setting it to `0` or an excessively large value weakens PITM resistance. Deployments MUST protect write access via NETCONF/RESTCONF secure transport and NACM (RFC 8341).

## 7. Implementation Checklist

- [ ] Implement the Common Optimized BFD Authentication Section parser/encoder (`Opt. Mode` 1=MCI, 2=LCI).
- [ ] Enforce all 6 mandatory packet-discard checks, including modular 32-bit sequence window validation.
- [ ] Enforce MCI-only transmission during `AdminDown`/`Down`/`Init`, any significant change, and for at least one Detection Time after entering `Up`.
- [ ] Implement periodic jittered MCI Poll (`P`) reauthentication with teardown if no MCI `F` packet arrives within `2 * Detect Interval`.
- [ ] Implement `ietf-bfd-opt-auth@2026-06-19.yang` across `bfd-ip-sh`, `bfd-ip-mh`, `bfd-lag`, and `bfd-mpls` with NACM protection.
- [ ] Pair with RFC 9986 (Meticulous Keyed ISAAC) for LCI mode execution.
