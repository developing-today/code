# RFC 9869: DPLPMTUD for UDP Options

- **Status:** Proposed Standard (October 2025)
- **Authors:** G. Fairhurst, T. Jones (University of Aberdeen)
- **Working Group / Area:** IETF TSVWG, Web and Internet Transport (WIT) Area
- **DOI:** `10.17487/RFC9869`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9869/
- **Program Tracking:** Refs #21513, Refs #18437, Refs #20785 (Track I, I943-I945)

## 1. Purpose and Architectural Scope (Sections 1, 3)

RFC 9869 specifies how a UDP Options endpoint (RFC 9868) implements Datagram
Packetization Layer Path MTU Discovery (DPLPMTUD, RFC 8899) to discover and
periodically validate the Maximum Packet Size (MPS) supported by a unicast
network path without relying on ICMP Packet Too Big (PTB) messages.

- **Explicit opt-in required:** DPLPMTUD processing MUST be disabled by default
  at both sender and receiver; a receiver MUST NOT respond to UDP `REQ` Options
  until DPLPMTUD is explicitly enabled by the application.
- **Deployment layers:** May be implemented inside the UDP transport service
  (exposing `MPS` / `Min_PMTU` primitives to upper layers) or in an upper-layer
  protocol using UDP Options. Applications SHOULD avoid running DPLPMTUD at both
  layers concurrently.
- **Multipath / Multicast:** Supports ECMP and multihoming with a separate state
  machine per path; NOT specified for multicast.
- **PLPMTU usage:** Discovered `PLPMTU` sets either the maximum unfragmented
  datagram size or the maximum UDP `FRAG` fragment size.

## 2. Packet Formats and Token Discipline (Sections 3.1-3.3)

DPLPMTUD uses three RFC 9868 must-support options:

| Option           | Role in DPLPMTUD                                                                  |
| ---------------- | --------------------------------------------------------------------------------- |
| `REQ` (`Kind=6`) | Sent by probing sender with a 4-byte token to solicit confirmation.               |
| `RES` (`Kind=7`) | Returned by receiver echoing the most recently received 4-byte `REQ` token.       |
| `EOL` (`Kind=0`) | Terminates options list; followed by zero-fill padding to reach exact probe size. |

### 2.1 Normative Transmission Rules

- **No fragmentation:** Probe packets MUST NOT be fragmented at either the UDP
  layer (no `FRAG` option) or the IP layer (IPv4 MUST set `DF=1`).
- **Interface bypass:** Sending probes larger than the current `PLPMTU` MUST NOT
  be blocked by cached network-layer PMTU limits.
- **Token uniqueness and randomization:** Each 4-byte `REQ` token MUST be unique
  per 5-tuple within the Maximum Segment Lifetime (MSL) and SHOULD be
  initialized to a randomized value (ideally unpredictable per probe) to defend
  against off-path and on-path token prediction.
- **Standalone `RES` rate limiting:** If a receiver generates a zero-payload
  datagram solely to return a `RES` option, it MUST rate-limit responses (e.g.,
  at most 1 per measured RTT or 1 per second per port pair) to prevent DoS
  amplification.

## 3. DPLPMTUD Sender Probing Procedures (Sections 4.1-4.5)

RFC 9869 defines three probe roles aligned with RFC 8899 states:

1. **Connectivity confirmation (`BASE_PLPMTU`, Section 4.1):** Sender MUST send
   a probe padded to `BASE_PLPMTU` carrying `REQ`. Receiving the matching `RES`
   confirms both path connectivity at `BASE_PLPMTU` and remote `RES` support.
   Without remote support, the sender falls back to `MIN_PLPMTU`.
2. **Search probes to raise `PLPMTU` (`SEARCHING`, Section 4.2):** Triggered
   e.g. on `PMTU_RAISE_TIMER` expiry. Remote `MDS` (RFC 9868 Section 11.5) MAY
   serve as a hint. Search probes SHOULD NOT carry application data (padding
   only, terminated with `EOL` + zeros) so failed probes do not require
   application retransmission; zero-payload transport probes are not delivered
   to the receiving application.
3. **Path validation (`SEARCH_COMPLETE`, Section 4.3):** Periodic probes of size
   `PLPMTU` with `REQ` to detect path black holes. Validation and connectivity
   probes MAY use either padding-only packets (Section 4.4) or carry application
   / upper-layer control data (Section 4.5, provided reliable delivery is not
   required).

## 4. Network Events and ICMP PTB Validation (Section 5)

- Path-change notifications, high loss rates, or repeated upper-layer timeouts
  can trigger path validation for black-hole recovery.
- **ICMP PTB handling (Section 5.2):** Support for ICMP PTB is OPTIONAL. Any
  implementation that processes ICMP PTB messages MUST validate the quoted
  packet headers (ports) AND SHOULD confirm that the quoted UDP `REQ` Option
  token matches a recently transmitted probe. Implementations unable to perform
  this validation MUST ignore ICMP PTB messages.

## 5. Security and IANA Considerations (Sections 7-8)

- **IANA:** No IANA actions (reuses RFC 9868 `REQ`, `RES`, `EOL`, and `MDS`).
- **Encrypted upper layers:** Protocols that encrypt transport traffic (such as
  QUIC or DTLS-based protocols) ought to run DPLPMTUD above UDP Options rather
  than enabling UDP Options DPLPMTUD, keeping probes encrypted and under
  application traffic control.
- **Unpredictable tokens:** Using unpredictable per-probe tokens prevents
  off-path and transient on-path attackers from forging `RES` acknowledgements
  or spoofed ICMP PTB messages.

## 6. Implementation Checklist

- [ ] Default DPLPMTUD state machine and `REQ`/`RES` auto-response to disabled;
      require explicit socket/API activation.
- [ ] Pad probes using `REQ` + `EOL` + zero-fill with IPv4 `DF=1` and no UDP
      `FRAG`.
- [ ] Generate unpredictable 4-byte `REQ` tokens unique per 5-tuple over MSL.
- [ ] Rate-limit standalone zero-payload `RES` packets (e.g., `<= 1/RTT` or
      `<= 1/sec` per port pair).
- [ ] Validate quoted UDP ports and `REQ` token before acting on any ICMP PTB
      message, or ignore ICMP PTB entirely.
