# Research Supplement: QUIC Version 2 & Middlebox Anti-Ossification (`RFC 9369`)

- **Batch**: `21513-b104` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B136`-`B138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes QUIC Version 2 wire-level anti-ossification changes and compatible version negotiation from [RFC 9369: QUIC Version 2](https://www.rfc-editor.org/info/rfc9369/) (May 2023) and [QUIC and HTTP/3 Explained (RFC 9000 / RFC 9369)](https://safeguard.sh/resources/blog/quic-and-http-3-explained-rfc-9000-and-rfc-9114).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Deliberate Wire Differences From QUIC v1

RFC 9369 defines a transport functionally identical to QUIC Version 1 (`RFC 9000`) whose explicit purpose is to prevent middleboxes from ossifying on QUIC v1 wire constants while keeping QUIC invariants (`RFC 8999`: header form bit, version field position, connection ID fields, Version Negotiation format) intact:

- **Version Number (`0x6b3343cf`)**: Chosen as the first four bytes of `sha256("QUICv2 version number")` rather than `0x00000002`, exercising arbitrary 32-bit version parsing in firewalls and load balancers.
- **Rotated Long Header Packet Types (Section 3.2)**: Every Long Header type code changes relative to QUIC v1:
  - `Retry`: `0b00`
  - `Initial`: `0b01`
  - `0-RTT`: `0b10`
  - `Handshake`: `0b11`
- **Cryptographic Separation (Section 3.3)**: Uses a distinct Initial salt, distinct HKDF labels (e.g., `"quicv2 key"` instead of `"quic key"`), and a distinct Retry integrity key so middleboxes that hardcode QUIC v1 Initial decryption cannot silently inspect or tamper with QUIC v2 handshakes.

### 2.2 Zero-RTT Compatible Version Negotiation

QUIC v2 exercises **Compatible Version Negotiation (`RFC 9368`)**, allowing a client that initiates with QUIC v1 and advertises v2 support to upgrade seamlessly to QUIC v2 **without incurring an extra round trip**, while keeping QUIC v1 fully supported and un-deprecated.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                                | Guardrail                                                                                                |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| L4 load balancer misroutes QUIC v2 Initial packets       | Middlebox hardcodes QUIC v1 Long Header type `0b00` as Initial (which is `Retry` in v2)   | Rely only on RFC 8999 version-independent invariants (Header Form bit, Version, DCID/SCID) in L4 proxies |
| Version downgrade or extra handshake RTT                 | Using incompatible Version Negotiation packets instead of RFC 9368 compatible negotiation | Enable RFC 9368 `version_information` transport parameter so v1 -> v2 upgrades complete in 0 extra RTTs  |
| Packet-capture tooling fails to decrypt QUIC v2 Initials | Decryption scripts hardcode QUIC v1 Initial salt and `"quic key"` HKDF labels             | Dispatch Initial key derivation on the packet's 32-bit Version field (`0x00000001` vs `0x6b3343cf`)      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9369: QUIC Version 2 -- RFC Editor](https://www.rfc-editor.org/info/rfc9369/)
- [QUIC and HTTP/3 Explained (RFC 9000 / RFC 9369) -- Safeguard.sh](https://safeguard.sh/resources/blog/quic-and-http-3-explained-rfc-9000-and-rfc-9114)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | L4 load balancer misroutes QUIC v2 Initial packets | Middlebox hardcodes QUIC v1 Long Header type `0b00` as Initial (which is `Retry` in v2) | Rely only on RFC 8999 version-independent invariants (Header Form bit, Version, DCID/SCID) in L4 proxies |
  | Version downgrade or extra handshake RTT | Using incompatible Version Negotiation packets instead of RFC 9368 compatible negotiation | Enable RFC 9368 `version_information` transport parameter so v1 -> v2 upgrades complete in 0 extra RTTs |
  | Packet-capture tooling fails to decrypt QUIC v2 Initials | Decryption scripts hardcode QUIC v1 Initial salt and `"quic key"` HKDF labels | Dispatch Initial key derivation on the packet's 32-bit Version field (`0x00000001` vs `0x6b3343cf`) |
