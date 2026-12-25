# Research Supplement: RFC 9108 YANG Types for DNS Classes and Resource Record Types

- **Track / Cells**: Track E (`E544-E546`)
- **Batch**: `21513-b411` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9108: YANG Types for DNS Classes and Resource Record Types (Proposed Standard, IETF dnsop, September 2021)](https://www.rfc-editor.org/info/rfc9108/)
  - [IETF 112 Activity Report](https://datatracker.ietf.org/meeting/112/proceedings/activity-report/)

## Overview

RFC 9108 (produced by the IETF `dnsop` working group) defines standard YANG data types representing Domain Name System (DNS) classes and Resource Record types (RRtypes) for use in network configuration and state modeling protocols such as NETCONF and RESTCONF.

## Modeling Scope

- **Standardized DNS Terminology in YANG**: Provides reusable, IANA-aligned YANG type definitions for DNS classes and RRtypes so configuration schemas do not invent ad-hoc string or numeric enumerations.
- **Registry Alignment**: Mirrors the authoritative IANA DNS Parameters registries (CLASS and RRTYPE allocations originating from RFC 1035 and subsequent extensions), enabling consistent validation across DNS server management models.

## Specification and Design Takeaways

1. **Single Source of Truth for Protocol Enums**: Anchoring YANG module types to IANA registries prevents schema drift as new DNS RRtypes are standardized.
2. **Interoperable Control-Plane Automation**: Shared DNS YANG types let operators validate zone, resolver, and policy configurations uniformly across heterogeneous authoritative and recursive DNS implementations.
