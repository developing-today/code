# Research Supplement: RFC 8261 -- DTLS Encapsulation of SCTP Packets

- **Batch**: `21513-b543` (`code-producer-seat`)
- **Track / Cells**: Track B (`B721-B723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8261, _Datagram Transport Layer Security (DTLS) Encapsulation of SCTP Packets_ (M. Tuexen, R. Stewart, R. Jesup, S. Loreto, November 2017; updated by RFC 8899 and RFC 8996): <https://www.rfc-editor.org/info/rfc8261/>
  - IETF Datatracker History for RFC 8261: <https://datatracker.ietf.org/doc/rfc8261/history/>

## 1. Encapsulation Architecture and Single-Homing Constraint

RFC 8261 specifies how Stream Control Transmission Protocol (SCTP) packets are carried inside Datagram Transport Layer Security (DTLS) records (commonly over UDP, as in WebRTC data channels). When DTLS decapsulates an application-layer DTLS record, it hands the payload directly to the SCTP layer, which expects an SCTP common header followed by one or more SCTP chunks.

Because SCTP sits above DTLS rather than directly on IP, SCTP cannot inspect or manage the underlying IP addresses. Consequently:

- SCTP associations carried over DTLS can **only be single-homed**.
- `INIT` and `INIT ACK` chunks MUST NOT carry IP address parameters.
- Because DTLS provides a connection-oriented lower layer, out-of-the-blue (OOTB) protection mechanisms required over connectionless IPv4/IPv6/UDP transports are not needed to protect non-SCTP hosts.

## 2. DTLS Layer Requirements and Path MTU Discovery

RFC 8261 imposes strict constraints on the DTLS layer so SCTP's own segmentation, reassembly, and congestion control function correctly:

1. **No DTLS Compression**: Because SCTP performs segmentation and reassembly based on the Path MTU, the DTLS layer **MUST NOT** use any compression algorithm (variable compression ratios would break MTU accounting).
2. **Oversized Message Support**: DTLS **MUST** support sending messages larger than the current Path MTU (potentially resulting in IP-level fragmentation when needed).
3. **Path MTU Discovery (PMTUD)**: When performed at the DTLS layer, RFC 8261 specifies Packetization Layer PMTUD (RFC 4821) using DTLS Heartbeat probe packets (RFC 6520), subsequently updated by RFC 8899 (DPLPMTUD for Datagram Transports).
4. **ECN Propagation**: Explicit Congestion Notification (ECN) can only be used by SCTP if both the DTLS implementation and its lower transport layer expose ECN support.

## 3. Applicability of SCTP Extensions over DTLS

RFC 8261 Section 6 classifies how major SCTP extensions interact with DTLS encapsulation:

- **Padding Extension (RFC 4820)**: Usable for SCTP-layer PMTUD probing.
- **SCTP Authentication (RFC 4895)**: Permitted, but provides **no additional security benefit** because DTLS already authenticates and encrypts the entire SCTP packet.
- **Partial Reliability (PR-SCTP, RFC 3758 / RFC 7496)**: Fully supported over DTLS, including additional PR-SCTP policies.
- **Stream Reset (RFC 6525)**: Fully supported for resetting and dynamically adding SCTP streams during an association's lifetime.
- **Interleaving of Large User Messages (`I-DATA`, RFC 8260)**: Fully supported to avoid head-of-line blocking when large fragmented messages share a DTLS-encapsulated SCTP association.
