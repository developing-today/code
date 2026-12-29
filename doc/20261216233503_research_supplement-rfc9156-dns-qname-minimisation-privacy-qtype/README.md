# RFC 9156: DNS Query Name Minimisation to Improve Privacy

- **Track / Matrix Cells**: Track E (`E361`-`E363`)
- **Batch**: `21513-b273` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 9156: DNS Query Name Minimisation to Improve Privacy](https://www.rfc-editor.org/info/rfc9156/)
  - [RFC Editor DNS Subject Index](https://www.rfc-editor.org/subjects/dns/)

## 1. Privacy Mechanism and Protocol Compatibility

RFC 9156 (Proposed Standard, November 2021, obsoleting RFC 7816) standardizes DNS Query Name (QNAME) minimisation. Traditional iterative resolvers send the full original QNAME and QTYPE to every authoritative server along the delegation chain (including root and TLD servers), exposing sensitive subdomain labels unnecessarily. QNAME minimisation is purely a resolver-side operational change compatible with RFC 1034 / RFC 1035: at each step, the resolver strips the QNAME to just **one label more** than the longest matching domain name for which the queried server is known to be authoritative.

## 2. QTYPE Selection Change from RFC 7816

| Aspect                | RFC 7816 (Obsoleted)                                                       | RFC 9156 (Current)                                                                                                                      |
| --------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Minimised Query QTYPE | Recommended `NS` to obscure original QTYPE.                                | Relaxes `NS` requirement; permits any data QTYPE whose authority lies below the zone cut, recommending `A` or `AAAA`.                   |
| Excluded QTYPEs       | N/A                                                                        | Must not use `DS`, `NSEC`, `NSEC3`, `OPT`, `TSIG`, `TKEY`, `ANY`, `MAILA`, `MAILB`, `AXFR`, or `IXFR`.                                  |
| Interoperability      | Some broken authoritative servers and middleboxes mishandled `NS` queries. | `A` / `AAAA` queries blend into normal traffic and avoid middlebox failures while reducing extra delegation checks on non-apex records. |

## 3. Performance Trade-Offs and Query-Storm Dampening

- **Lookup Overhead**: Measurements cited in RFC 9156 (`devries-qnamemin`) indicate QNAME minimisation can increase DNS lookup counts by up to 26% and failed lookups by up to 5% on cold caches, though warm production resolver caches substantially amortize the overhead.
- **Deep-Label Amplification Defense**: Malicious queries with a large number of labels can trigger query storms against upstream authoritative servers if walked one label at a time; RFC 9156 Section 2.3 requires resolvers to bound minimised iteration depth (e.g., capping iterations or advancing multiple labels at once after a threshold) to dampen amplification.
- **Ecosystem Integration**: Newer DNS specifications such as RFC 9567 (DNS Error Reporting) explicitly recommend combining error reporting with RFC 9156 QNAME minimisation to reduce metadata leakage.
  | Aspect | RFC 7816 (Obsoleted) | RFC 9156 (Current) |
  |---|---|---|
  | Minimised Query QTYPE | Recommended `NS` to obscure original QTYPE. | Relaxes `NS` requirement; permits any data QTYPE whose authority lies below the zone cut, recommending `A` or `AAAA`. |
  | Excluded QTYPEs | N/A | Must not use `DS`, `NSEC`, `NSEC3`, `OPT`, `TSIG`, `TKEY`, `ANY`, `MAILA`, `MAILB`, `AXFR`, or `IXFR`. |
  | Interoperability | Some broken authoritative servers and middleboxes mishandled `NS` queries. | `A` / `AAAA` queries blend into normal traffic and avoid middlebox failures while reducing extra delegation checks on non-apex records. |
