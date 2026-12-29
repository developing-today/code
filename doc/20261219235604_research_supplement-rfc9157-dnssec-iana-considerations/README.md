# Research Supplement: RFC 9157 -- Revised IANA Considerations for DNSSEC (E553-E555)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track E (`E553-E555`)
- **Primary Source**: [RFC 9157: Revised IANA Considerations for DNSSEC](https://www.rfc-editor.org/info/rfc9157/) (December 2021, Proposed Standard; Paul E. Hoffman; updates RFC 6014)

## Overview

RFC 9157 updates RFC 6014 to harmonize IANA registration policies across DNSSEC cryptographic registries. While RFC 6014 had lowered the registration bar for DNSSEC signing algorithm identifiers from "Standards Action" to "RFC Required" (RFC 8126), the companion registries for Delegation Signer (`DS`, RFC 3658 / RFC 4034) digest/hash algorithms and `NSEC3` (RFC 5155) hash algorithms, parameters, and flags had remained locked at "Standards Action". RFC 9157 aligns all of them under a consistent "RFC Required" policy.

## Registry Alignment Scope

1. **DS Hash Algorithms**:
   - Brings `DS` digest algorithm registration requirements in line with DNSSEC cryptographic algorithm assignments so new hash algorithms fully specified in any RFC (including Informational or Experimental RFCs, such as regional or post-quantum cryptographic profiles) can obtain IANA codepoints without requiring a full IETF Standards Track action.
2. **NSEC3 Hash Algorithms, Parameters, and Flags**:
   - Applies the same "RFC Required" policy to `NSEC3` hash algorithms, `NSEC3` parameters, and `NSEC3` flags defined in RFC 5155, eliminating asymmetric governance bottlenecks when deploying new cryptographic suites across both signing (`DNSKEY`/`RRSIG`) and delegation/denial-of-existence (`DS`/`NSEC3`) records.

## Relevance to `developing-today/code`

- **Symmetric Algorithm-Suite Governance (`pkgs/id` Cryptographic Registries)**: Keeping signature, hash, and proof-parameter registries under uniform registration policies prevents partial-suite deadlocks where a signing algorithm can be allocated but its companion digest or proof tag cannot.
- **Specification-First Extensibility**: Requiring a published specification ("RFC Required") rather than unreviewed ad-hoc allocation balances agility with interoperability and collision avoidance.

## References

- RFC 9157, "Revised IANA Considerations for DNSSEC": https://www.rfc-editor.org/info/rfc9157/
