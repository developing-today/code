# IETF RFC 8844: Unknown Key-Share Attacks on Uses of TLS with SDP

- **Track**: Track B (`B772-B774`)
- **Batch**: `21513-b582` (`offset-producer-seat`)
- **Primary Source**: M. Thomson, _Unknown Key-Share Attacks on Uses of TLS with the Session Description Protocol (SDP)_, IETF Proposed Standard RFC 8844, January 2021 (`https://www.rfc-editor.org/info/rfc8844/`).

## 1. Threat Model: Unknown Key-Share (UKS) in SDP-Signaled TLS/DTLS

In an Unknown Key-Share (UKS) attack, a malicious participant claims ownership of a cryptographic key (or certificate fingerprint signaled in SDP) that is actually controlled by another honest party. Because SDP signaling (`a=fingerprint`, `a=tls-id`) is decoupled from the underlying TLS/DTLS handshake, an attacker who relays or splices SDP offers/answers can cause an honest peer to associate a TLS/DTLS session with the wrong signaling identity or splice two distinct calls between the same endpoints unless the TLS handshake itself cryptographically binds to the signaling identity and session context.

## 2. TLS Extensions Defined by RFC 8844

RFC 8844 defines two TLS extensions (both recommended and marked `CH, EE` -- ClientHello and EncryptedExtensions -- in TLS 1.3):

1. **`external_id_hash` (TLS Extension Code Point `55`)**:
   - Carries a cryptographic hash binding the external signaling identity (derived from the SDP identity assertion) directly into the TLS/DTLS handshake transcript.
   - Prevents an attacker from impersonating an identity using another party's key pair.
2. **`external_session_id` (TLS Extension Code Point `56`)**:
   - Carries a session-specific identifier (such as the SDP `tls-id` from RFC 8842) inside the TLS/DTLS handshake.
   - Prevents an attacker from splicing or altering two concurrent or sequential calls between the same communicating parties.

## 3. Normative Co-Requirement and Spec-Gen Invariants

- **Joint Enforcement**: RFC 8844 mandates that to defeat both forms of UKS/splicing attacks, endpoints **MUST** use `external_session_id` (code point `56`) in addition to `external_id_hash` (code point `55`) rather than relying on `external_id_hash` or SDP `a=tls-id` alone.
- **Handshake Binding Check**: Fail the TLS/DTLS session if the `external_id_hash` or `external_session_id` received in ClientHello/EncryptedExtensions does not match the identity and session values negotiated in SDP.
- **Protocol Layering**: Never assume SDP-layer attributes (`a=tls-id`, `a=fingerprint`) authenticate the signaling-to-transport binding without cryptographic inclusion in the TLS handshake transcript.
