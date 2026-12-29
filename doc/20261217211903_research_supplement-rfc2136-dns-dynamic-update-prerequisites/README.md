# RFC 2136: Dynamic Updates in the Domain Name System (DNS UPDATE)

- **Track / Cells**: Track E (`E418`-`E420`)
- **Batch**: `21513-b316` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.rfc-editor.org/info/rfc2136/>
- **Companion Reference**: <https://datatracker.ietf.org/doc/draft-ietf-dnsind-dynDNS/10/>

## 1. Message Format and Sections

RFC 2136 (P. Vixie, S. Thomson, Y. Rekhter, J. Bound, April 1997) defines `Opcode = 5` (`UPDATE`) for atomically adding or deleting Resource Records (RRs) and RRsets on a zone's primary authoritative server. The standard DNS header count fields are repurposed for four sections:

1. **Zone Section (`ZOCOUNT`, must be 1)**: Identifies the target zone (`ZNAME`, `ZTYPE = SOA`, `ZCLASS`).
2. **Prerequisite Section (`PRCOUNT`)**: Conditions that MUST all hold before any update is applied.
3. **Update Section (`UPCOUNT`)**: Ordered sequence of RR/RRset additions and deletions to apply atomically.
4. **Additional Data Section (`ADCOUNT`)**: RRs not part of the update itself (such as `TSIG` authentication records).

## 2. Five Prerequisite Forms and Error Codes

Every prerequisite uses `TTL = 0` and evaluates against the zone before any mutation occurs:

- **RRset exists (value-independent)**: `CLASS = ANY`, `RDLENGTH = 0`. Fails with `NXRRSET` (RCODE 8) if absent.
- **RRset exists (value-dependent)**: `CLASS = zone class`, full RRset RDATA supplied (order-independent set equality). Fails with `NXRRSET` (RCODE 8) if the exact RRset does not match.
- **RRset does not exist**: `CLASS = NONE`, `RDLENGTH = 0`. Fails with `YXRRSET` (RCODE 7) if any matching RR exists.
- **Name is in use**: `CLASS = ANY`, `TYPE = ANY`, `RDLENGTH = 0`. Requires at least one RR at `NAME` (NOT satisfied by empty nonterminals). Fails with `NXDOMAIN` (RCODE 3).
- **Name is not in use**: `CLASS = NONE`, `TYPE = ANY`, `RDLENGTH = 0`. Requires no RRs at `NAME` (IS satisfied by empty nonterminals). Fails with `YXDOMAIN` (RCODE 6).

## 3. Update Operations and Zone-Apex Protections

The Update section encodes four mutation primitives using `CLASS`, `TYPE`, and `TTL`:

1. **Add to an RRset**: `CLASS = zone class`, non-zero or valid `TTL`, full `RDATA`.
2. **Delete an RRset**: `CLASS = ANY`, `TTL = 0`, `RDLENGTH = 0`. Silently ignored if the RRset does not exist.
3. **Delete all RRsets from a name**: `CLASS = ANY`, `TYPE = ANY`, `TTL = 0`, `RDLENGTH = 0`. Silently ignored if absent.
4. **Delete a specific RR from an RRset**: `CLASS = NONE`, `TTL = 0`, exact `NAME`, `TYPE`, `RDLENGTH`, and `RDATA`. Silently ignored if absent.

**Zone-apex invariants**: Deleting all RRsets from the zone apex leaves the apex `SOA` and `NS` RRsets intact; deleting the apex `SOA` or last `NS` RRset is forbidden. Adding an `SOA` replaces the existing `SOA` (when serial advances per RFC 1982) or acts as a no-op if invalid.

## 4. Relevance to Spec-Gen and Authoritative DNS Testing

DNS dynamic-update conformance suites should verify:

- Full atomicity: if any prerequisite fails (`YXDOMAIN`, `NXDOMAIN`, `YXRRSET`, `NXRRSET`) or any update validation fails (`FORMERR`, `NOTAUTH`, `NOTZONE`, `REFUSED`), zero mutations persist.
- Exact `CLASS` (`ANY` vs. `NONE` vs. zone class), `TTL = 0`, and `RDLENGTH = 0` wire-format rules distinguishing prerequisites from updates.
- Empty-nonterminal asymmetry between "Name is in use" and "Name is not in use", plus apex `SOA`/`NS` preservation.
