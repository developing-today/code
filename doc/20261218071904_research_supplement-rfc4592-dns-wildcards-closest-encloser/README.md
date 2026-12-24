# RFC 4592 -- The Role of Wildcards in the Domain Name System

- **Track / Cells**: Track E (`E445`, `E446`, `E447`)
- **Batch**: `21513-b336` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc4592/
- **Author**: E. Lewis (Proposed Standard, July 2006)

## 1. Closest Encloser and Single Source of Synthesis

RFC 4592 clarifies the RFC 1034 Section 4.3.2/4.3.3 DNS wildcard algorithm to eliminate implementation divergence:

- **Closest encloser**: When label-by-label descent down the zone tree reaches a label that does not exist, the last matched node is the **closest encloser**.
- **At most one source of synthesis**: The server checks ONLY for an asterisk (`*`) child directly beneath the closest encloser. If that `*` node does not exist, synthesis fails immediately -- the server does NOT backtrack up the tree to search for another wildcard.
- **Empty non-terminals**: A wildcard domain name may itself be an empty non-terminal (owning no RRSets directly while having subdomains); matching it terminates with no data rather than triggering alternate synthesis.

## 2. When `*` Is Not Special (Section 2.3)

- **Query section**: An asterisk label in a DNS query name receives no wildcard expansion; it matches only a literal `*` label in the zone tree.
- **RDATA**: An asterisk label inside resource record data is treated as a literal asterisk character.

## 3. Problematic RR Types at Wildcards (Section 4)

RFC 4592 analyzes subtle edge cases for `SOA`, `NS`, `CNAME`, `DNAME`, `SRV`, `DS`, `NSEC`, `RRSIG`, and empty non-terminal wildcards:

- **Wildcard `NS`**: Conflicts between synthesis rules and zone authority boundaries, and complicates DNSSEC signature management.
- **Wildcard `DNAME`**: Conflicts with the restriction that no domain may exist beneath a `DNAME` owner name and should be avoided.
