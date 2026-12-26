# Research Supplement: IETF RFC 9593 - Announcing Supported Authentication Methods in IKEv2

- **Batch / Track**: `21513-b654` / Track C (`C865-C867`)
- **Primary Source**: IETF RFC 9593, _Announcing Supported Authentication Methods in the Internet Key Exchange Protocol Version 2 (IKEv2)_ (Proposed Standard, V. Smyslov, July 2024)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9593/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

The Internet Key Exchange Protocol Version 2 (IKEv2, RFC 7296) performs authenticated key exchange for IPsec, but unlike IKEv1 (RFC 2409) it does not negotiate which authentication method peers will use to authenticate each other. Each peer independently chooses a single authentication method based on its locally configured credentials. When a peer holds multiple credential types (or a single credential capable of producing different authentication token formats, such as classical vs. emerging post-quantum or hybrid composite signatures), selecting a method unsupported by the remote peer causes Security Association (SA) establishment failure. RFC 9593 defines an IKEv2 extension allowing peers to announce their supported authentication methods prior to authentication.

## 2. Normative Specification Summary

### 2.1 Motivation and Interoperability Failure Modes

- IKEv2 requires each peer to authenticate using **exactly one** authentication method per `IKE_AUTH` exchange.
- Without capability signaling, two failure modes arise:
  1. **Multi-credential ambiguity**: Peer A has multiple credential types configured, only a subset of which Peer B supports; Peer A guesses an unsupported method and SA setup fails.
  2. **Multi-format token ambiguity**: A single credential can produce multiple signature or authentication token formats (including post-quantum and hybrid composite signature schemes), and the peer with broader support selects a format the other side cannot verify.

### 2.2 Announcement Mechanism and Deployment Properties

- RFC 9593 extends IKEv2 so each peer can announce the set of authentication methods (and signature/token formats) it is prepared to accept from its partner.
- Announcements are advisory capability disclosures that narrow the partner's selection to mutually supported methods without adding extra round-trips to baseline SA establishment.
- The mechanism improves interoperability during cryptographic migrations (such as transitioning from classical signatures to post-quantum or hybrid composite algorithms) where peers temporarily carry overlapping credentials.

## 3. Architectural Relevance to `developing-today/code`

1. **Zero-Guesswork Credential Selection**: Advertising supported authentication methods before signature generation eliminates avoidable handshake failures in multi-credential peer-to-peer and mesh setups.
2. **Post-Quantum Migration Readiness**: Explicit authentication capability signaling provides a clean upgrade path when rolling out hybrid or post-quantum signature suites alongside legacy Ed25519/ECDSA keys.
3. **Asymmetric Peer Support**: Allowing each side to independently announce what it accepts preserves IKEv2's asymmetric authentication model (where initiator and responder need not use the same credential family).

## 4. Verification Checklist for Downstream Implementers

- Verify that peers filter candidate local credentials against the remote peer's announced authentication method list before generating the `AUTH` payload.
- Confirm graceful fallback behavior when talking to legacy RFC 7296 peers that omit the RFC 9593 announcement.
- Test multi-credential and hybrid-signature configurations to verify that mutually supported methods are selected deterministically without SA failure.
