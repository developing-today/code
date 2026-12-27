# RFC 9853: Return Routability Check for DTLS 1.2 and 1.3

- **RFC**: [RFC 9853](https://www.rfc-editor.org/info/rfc9853/)
- **Status**: Proposed Standard
- **Published**: March 2026
- **Working Group / Area**: TLS / SEC
- **Authors**: H. Tschofenig (Ed.), A. Kraus, T. Fossati
- **Updates**: RFC 9146, RFC 9147
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track B, B940-B942)

## 1. Overview

RFC 9853 defines a Return Routability Check (RRC) mechanism for DTLS 1.2 and
DTLS 1.3 connections using Connection Identifiers (CIDs). RRC lets a peer verify
that a migrated or newly observed source IP/port address is genuinely reachable
by the authenticated peer before shifting traffic or lifting anti-amplification
limits, defending against address spoofing, reflection amplification, and
off-path packet forwarding attacks.

## 2. Negotiation (`rrc` Extension, Section 3)

- **TLS ExtensionType**: `61` (`rrc`)
  - **Messages**: `CH, SH` (ClientHello, ServerHello)
  - **DTLS-Only**: `Y`
  - **Recommended**: `N`
  - **Payload**: Empty `extension_data`
- **CID Coupling**: A client offering `rrc` MUST also offer the
  `connection_id` extension (RFC 9146). A server MUST NOT echo `rrc` in
  ServerHello if `connection_id` was omitted or not negotiated.

## 3. Record Layer and Message Types (Sections 4 and 10)

- **New TLS ContentType**: `return_routability_check(27)` (`DTLS_OK=Y`).
  Messages are encrypted and authenticated under the active DTLS security
  context.
- **IANA Registry**: `TLS RRC Message Types` (Registration Policy: Expert
  Review):

| Value   | Name             | DTLS-Only | Recommended |
| ------- | ---------------- | --------- | ----------- |
| 0       | `path_challenge` | Y         | Y           |
| 1       | `path_response`  | Y         | Y           |
| 2       | `path_drop`      | Y         | Y           |
| 3-253   | Unassigned       | -         | -           |
| 254-255 | Private Use      | -         | -           |

- **Cookie Format**: Every RRC message carries an 8-byte (`uint64`) `Cookie`
  generated with a cryptographically secure pseudorandom number generator
  (CSPRNG, 64 bits of entropy).
- **Forward Compatibility**: Receivers MUST gracefully ignore unknown
  `msg_type` values without terminating the DTLS association.

## 4. Path Validation Procedures (Section 5)

### 4.1 Anti-Amplification Limit

Until a newly observed peer address is validated, a sender MUST NOT transmit
more than **3x** the number of bytes received from that unvalidated address.

### 4.2 Basic RRC (Section 5.1)

1. Upon observing authenticated traffic from a new peer address, send a
   `path_challenge` containing a fresh 64-bit `Cookie` to the new address.
2. Start validation timer `T` (`3 * RTT` if RTT is known, otherwise `1s`).
3. Update the active peer address binding only upon receiving a matching
   `path_response` carrying the exact `Cookie` from the challenged address.

### 4.3 Enhanced RRC (Section 5.2)

Defeats off-path packet forwarding races where an attacker forwards legitimate
packets from a spoofed source address:

1. First probe the **old** peer address with `path_challenge` and timer `T`.
2. If a valid `path_response` arrives from the old path, retain the old
   address binding and discard the migration attempt.
3. If a `path_drop` arrives or timer `T` expires without a response on the old
   path, fall back to Basic RRC against the new address.

### 4.4 Pacing, PMTU, and Responder Rules

- **Backup Challenges**: Re-transmissions are paced at 1 per RTT, bounded by
  the 3x anti-amplification limit.
- **PMTU Probing**: Optional DTLS record padding may be applied to RRC
  messages to probe Path MTU on the migrated path.
- **Responder Behavior**: Upon receiving a `path_challenge`, a responder MUST
  reply immediately with exactly one `path_response` (or `path_drop`) sent to
  the exact source address of the received challenge.

## 5. Operational, Privacy, and Security Considerations (Sections 7-9)

- **DTLS 1.2 Plaintext ContentType Exposure**: In DTLS 1.2 without
  bidirectional CIDs, ContentType `27` appears in the plaintext record header
  and is visible to on-path middleboxes.
- **Cross-Path Linkability**: In DTLS 1.3, peers SHOULD request and switch to
  fresh CIDs (`RequestConnectionId` / `NewConnectionId`) when migrating paths
  to prevent cross-path correlation. In DTLS 1.2 multihomed deployments where
  linkability is a concern, deployments should avoid CIDs.
