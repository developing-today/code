# IETF RFC 8842: SDP Offer/Answer Considerations for DTLS and TLS (`tls-id`)

- **Track**: Track B (`B769-B771`)
- **Batch**: `21513-b580` (`offset-producer-seat`)
- **Primary Source**: C. Holmberg, _Session Description Protocol (SDP) Offer/Answer Considerations for Datagram Transport Layer Security (DTLS) and Transport Layer Security (TLS)_, IETF Proposed Standard RFC 8842, January 2021 (`https://www.rfc-editor.org/info/rfc8842/`).
- **Related Specifications**: RFC 4145 (`setup`), RFC 8122 (`fingerprint`), RFC 8843 (SDP BUNDLE, `https://www.rfc-editor.org/info/rfc8843/`), RFC 8859 (SDP attribute mux categories, `https://www.rfc-editor.org/info/rfc8859/`), RFC 8844 (Unknown Key-Share protection via `external_session_id` / `external_id_hash`).

## 1. Problem Statement and Core Mechanism

Prior to RFC 8842, SDP Offer/Answer exchanges negotiating DTLS or TLS transports relied solely on `a=setup` role changes and `a=fingerprint` certificate changes to signal whether endpoints should reuse an existing DTLS association / TLS connection or establish a new one. That heuristic broke down during third-party call control (3PCC), ICE restarts, and session modifications where endpoints needed an explicit, unambiguous session-renegotiation trigger without rotating certificates or flipping roles.

RFC 8842 defines the media-level SDP attribute `tls-id` (for example, `a=tls-id:abc3de65cddef001be82`). Key normative properties:

1. **Entropy and Format**: Each endpoint MUST generate its local `tls-id` value using a strong random function yielding at least 120 bits of randomness. The attribute has no default value and is charset-independent.
2. **Association Identity**: Together with the negotiated `setup` roles (RFC 4145) and certificate `fingerprint` values (RFC 8122), the pair of offerer and answerer `tls-id` values uniquely identifies a DTLS association or TLS connection.
3. **Scope**: `tls-id` is a media-level attribute and MUST NOT be defined per SSRC (`a=ssrc`, RFC 5576).

## 2. Re-Establishment vs. Reuse Rules

In subsequent Offer/Answer exchanges over an established transport, an endpoint MUST establish a new DTLS association or TLS connection if and only if any of the following conditions hold:

- **Role change**: The negotiated DTLS/TLS `setup` roles change (`active` / `passive`).
- **Fingerprint change**: One or more `a=fingerprint` attribute values are added, removed, or modified.
- **Explicit `tls-id` change**: Either peer changes its local `a=tls-id` attribute value relative to the previous completed Offer/Answer exchange.

Conversely, when a peer retains the exact same `tls-id` value alongside unchanged `fingerprint` values and `setup` roles, both endpoints reuse the existing DTLS association or TLS connection across SDP updates (such as codec renegotiation or media direction changes).

## 3. Interaction with SDP BUNDLE (RFC 8843) and Mux Categories (RFC 8859)

- **Mux Category**: RFC 8842 assigns `tls-id` the `IDENTICAL` multiplexing category per RFC 8859.
- **BUNDLE Placement**: When media descriptions are multiplexed in a BUNDLE group (RFC 8843), the `tls-id` attribute applies to the shared bundled transport and is carried only on the offerer-tagged or answerer-tagged BUNDLE `m=` line (never with conflicting values across bundled `m=` sections).

## 4. Security Boundaries and Specification Guidance

- **Signaling-to-TLS Binding**: RFC 8842 explicitly notes that `tls-id` is signaled solely inside SDP and therefore cannot by itself cryptographically bind the SDP Offer/Answer exchange to the underlying TLS/DTLS handshake against Unknown Key-Share (UKS) or signaling-layer substitution attacks. Cryptographic correlation between SDP signaling and TLS session setup is addressed separately by RFC 8844 (`external_session_id` / `external_id_hash`).
- **Spec-Gen Invariants**:
  - Reject any SDP media section containing multiple distinct `tls-id` values or per-SSRC `tls-id` attributes.
  - Validate minimum entropy (>= 120 bits) on locally generated `tls-id` tokens.
  - Trigger a fresh DTLS handshake whenever `tls-id`, `fingerprint`, or negotiated `setup` role transitions occur; preserve the active association otherwise.
