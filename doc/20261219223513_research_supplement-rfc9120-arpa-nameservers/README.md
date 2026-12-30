# Research Supplement: RFC 9120 -- Nameservers for the `.arpa` Infrastructure Domain (E550-E552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track E (`E550-E552`)
- **Primary Source**: [RFC 9120: Nameservers for the Address and Routing Parameter Area ("arpa") Domain](https://www.rfc-editor.org/info/rfc9120/) (October 2021, Informational, IAB; K. Davies, J. Arkko)

## Overview

RFC 9120 defines the operational transition that decouples the `.arpa` infrastructure top-level domain (RFC 3172 -- hosting reverse IP mappings, E.164 URI mappings, and similar standards-defined infrastructure zones) from its historical co-hosting alongside the DNS root zone. Decoupling eliminates the operational requirement to synchronize nameserver edits between the root zone and the `.arpa` zone while preserving independent management of delegated sub-zones such as `ip6.arpa` (RFC 5855).

## Two-Phase Decoupling Architecture

1. **Phase 1 -- Dedicated Nameserver Hostnames (`ns.arpa`)**:
   - Introduces a dedicated `ns.arpa` namespace (`a.ns.arpa`, `b.ns.arpa`, `c.ns.arpa`, ...) for `.arpa` authoritative nameservers instead of sharing `root-servers.net` hostnames.
   - Initially maps the new `*.ns.arpa` hostnames to the same underlying IP addresses already serving `.arpa`, requiring in-bailiwick glue records in the root zone (consistent with existing DNS practice and requiring no structural changes to root zone operations).
   - Removes the logical coupling that previously forced coordinated edits whenever root-zone nameserver records changed.
2. **Phase 2 -- Separation of Underlying Infrastructure**:
   - Once logical hostnames are decoupled, the physical name-service infrastructure serving `.arpa` can evolve independently of the root nameserver instances under normal RFC 3172 stewardship.
3. **Security Continuity**:
   - Separating hostnames and infrastructure does not relax zone security requirements: DNSSEC signing and resilient distribution of the `.arpa` zone remain mandatory throughout and after migration.

## Relevance to `developing-today/code`

- **Namespace-First Infrastructure Decoupling**: Decoupling logical service identities (`*.ns.arpa`) from physical endpoints before migrating backing hosts is a clean, zero-downtime pattern for evolving discovery and bootstrap infrastructure in `pkgs/id`.
- **In-Bailiwick Glue Invariants**: Ensuring bootstrap records carry explicit glue avoids circular resolution dependencies when an infrastructure namespace hosts its own authority records.

## References

- RFC 9120, "Nameservers for the Address and Routing Parameter Area ('arpa') Domain": https://www.rfc-editor.org/info/rfc9120/
