# Research Supplement: RFC 9609 (BCP 209) -- Initializing a DNS Resolver with Priming Queries

- Batch: 21513-b657 (code-producer-seat)
- Track / Matrix Cells: Track F (F868-F870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9609 (BCP 209), "Initializing a DNS Resolver with Priming Queries" (P. Koch, M. Larson, P. Hoffman, February 2025; obsoletes RFC 8109) -- https://www.rfc-editor.org/info/rfc9609/

## 1. Executive Summary

RFC 9609 (BCP 209) obsoletes RFC 8109 and specifies the Best Current Practice for recursive DNS resolvers (`IN` class) to bootstrap their cache with a live root-zone `NS` RRset and associated root-server glue addresses via priming queries, adding clarified guidance on root server identifiers, post-priming strategies, private DNS, and machine-in-the-middle threats.

## 2. Priming Query & Response Validation Rules

1. **Priming Query Construction**:
   - Query parameters: `QNAME = "."`, `QTYPE = NS`, `QCLASS = IN`, sent over UDP or TCP to an address from the resolver's configured root hints.
   - `RD` (Recursion Desired) bit SHOULD be set to `0`.
   - Over UDP, source ports SHOULD be randomized (RFC 5452) and DNS Cookies (RFC 7873) can be used to hamper on-path attacks.
   - If a priming query receives no response, the resolver MUST retry against a different configured target address; once cached, resolvers SHOULD prefer cached addresses over static hint files to avoid stale-address delays.
2. **Expected Priming Response Properties (Section 4.1)**:
   - `RCODE` MUST be `NOERROR` and the `AA` (Authoritative Answer) bit MUST be set.
   - The `Answer` section MUST contain the root `NS` RRset, and the `Authority` section MUST be empty (since the `NS` RRset is already in `Answer`).
   - The `Additional` section carries `A` and/or `AAAA` RRsets for the root server identifiers named in the `NS` RRset.
   - Resolvers SHOULD treat priming responses as normal cached DNS responses and SHOULD NOT hardcode an expectation of 13 `NS` records, as some root servers have historically returned fewer.

## 3. Application to developing-today/code

- Directly informs bootstrap discovery in `developing-today/code` (e.g., Pkarr/DHT bootstrap nodes in `id-sync`): treat static bootstrap hints strictly as initial seeds, fail over across configured seeds on timeout, prefer freshly fetched signed/authoritative peer sets over static hints, and never hardcode a fixed seed count in validation logic.
