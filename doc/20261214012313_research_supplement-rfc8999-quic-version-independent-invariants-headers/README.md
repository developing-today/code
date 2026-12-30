# Research Supplement: RFC 8999 -- Version-Independent Properties of QUIC (Wire Invariants)

- **Batch**: `21513-b135` (`code-producer-seat`)
- **Track / Cells**: Track B (`B178`-`B180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the minimal, permanent wire-format invariants guaranteed across all versions of QUIC from [RFC 8999: Version-Independent Properties of QUIC](https://www.rfc-editor.org/info/rfc8999/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Long vs. Short Header Invariants

- **Header Form Bit (`0x80`)**: RFC 8999 deliberately minimizes what remains fixed across future QUIC versions to prevent middlebox ossification. Every QUIC packet begins with a **Header Form** most-significant bit:
  - **Long Header (`Header Form = 1`)**: Used during connection establishment and version negotiation. Following the first byte (7 version-specific bits), it carries a 32-bit **Version** field (`0x00000000` identifies Version Negotiation packets), **Destination Connection ID Length** + **Destination Connection ID**, and **Source Connection ID Length** + **Source Connection ID**, followed by version-specific payload.
  - **Short Header (`Header Form = 0`)**: Used after handshake/key establishment. It contains **only** the first byte (Header Form = 0 + 7 version-specific bits) immediately followed by the **Destination Connection ID** and version-specific data. Crucially, the Short Header omits Version, Source Connection ID, and **Destination Connection ID Length** -- only the receiving endpoint (or cooperating load balancer) knows the expected DCID length.

### 2.2 Opaque Connection IDs & Address Independence

- **Decoupling Connections from 4-Tuples**: A QUIC Connection ID is an opaque, arbitrary-length field chosen independently by each endpoint so that lower-layer addressing changes (NAT rebinding, Wi-Fi-to-cellular migration) do not misroute packets to the wrong QUIC instance. Packets belonging to the same QUIC connection may rotate through different Connection ID values over time, and intermediaries MUST NOT assume fixed offsets or interpret version-specific bits outside RFC 8999's invariants.

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                               | Guardrail                                                                                                                                                                         |
| -------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| L4 load-balancer drops after QUIC version upgrade or migration | Parsing QUIC v1-specific fields (e.g., Fixed Bit, packet types, packet numbers) in stateless middleboxes | Restrict L4 proxies/load balancers strictly to RFC 8999 invariants (Header Form bit, Version in Long Headers, and coordinated fixed-length server DCIDs for Short Header routing) |
| Misrouted Short Header packets across backend replicas         | Failing to coordinate server-chosen DCID length/encoding between QUIC servers and L4 load balancers      | Embed a consistent server-ID encoding within a known-length server DCID (as Short Headers carry no length field)                                                                  |
| Breaking future QUIC version negotiation                       | Dropping Long Header packets with unknown 32-bit Version fields or `Version == 0`                        | Pass unknown Long Header versions through to endpoints so RFC 8999 Version Negotiation completes cleanly                                                                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8999: Version-Independent Properties of QUIC -- RFC Editor](https://www.rfc-editor.org/info/rfc8999/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Misrouted Short Header packets across backend replicas | Failing to coordinate server-chosen DCID length/encoding between QUIC servers and L4 load balancers | Embed a consistent server-ID encoding within a known-length server DCID (as Short Headers carry no length field) |
  | Breaking future QUIC version negotiation | Dropping Long Header packets with unknown 32-bit Version fields or `Version == 0` | Pass unknown Long Header versions through to endpoints so RFC 8999 Version Negotiation completes cleanly |
