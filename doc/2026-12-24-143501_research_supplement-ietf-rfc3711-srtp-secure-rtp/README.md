# Research Supplement: IETF RFC 3711 Secure Real-time Transport Protocol (SRTP)

- Batch: `21513-b647` (`code-producer-seat`)
- Track / Cells: Track B (`B856-B858`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://www.rfc-editor.org/info/rfc3711/

## Overview

IETF RFC 3711 (Standards Track, March 2004, M. Baugher, D. McGrew, M. Naslund,
E. Carrara, and K. Norrman) defines the Secure Real-time Transport Protocol
(SRTP) and Secure RTCP (SRTCP) as a security profile extending RTP/AVP
(RFC 3551). It provides confidentiality, message authentication, and replay
protection for RTP and RTCP traffic in both wired and wireless networks.

## Core Specification Points

1. **Packet Additions**: Adds only two optional/recommended trailing fields to
   RTP packets while preserving 8-bit alignment: an OPTIONAL configurable-length
   Master Key Identifier (`MKI`) signaled by key management and a RECOMMENDED
   authentication tag.
2. **Cryptographic Contexts and Key Hierarchy**: Separates long-lived master
   keys and salting keys (mitigating pre-computation and time-memory tradeoff
   attacks) from derived session encryption and authentication keys. Packets
   that cannot be matched to a valid cryptographic context MUST be discarded.
3. **Rollover Counter (ROC) and Packet Index**: Combines the 16-bit RTP
   sequence number with a 32-bit implicit Rollover Counter (`ROC`) to form a
   48-bit packet index used for cipher IV construction, authentication
   coverage, and replay-list updates (`s_l` highest sequence tracking).
4. **Mandatory SRTCP Authentication**: Whereas SRTP encryption and
   authentication are profile-configurable, SRTCP message authentication is
   MANDATORY so membership state, feedback reports, and sequence counters
   cannot be forged.
5. **Replay Protection Coupling**: Secure replay protection requires integrity
   protection to be active; replay state is only updated after authentication
   succeeds.

## Implementation Notes for Transport Security Specs

- Never update the receiver's `ROC`, `s_l`, or replay window prior to
  verifying the packet authentication tag.
- Treat SRTCP authentication as non-optional even when null encryption is
  negotiated for diagnostic streams.
