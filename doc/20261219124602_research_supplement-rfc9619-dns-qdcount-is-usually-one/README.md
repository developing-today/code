# Research Supplement: RFC 9619 -- DNS QDCOUNT Is (Usually) One

- **Batch**: `21513-b395` (Track E, cells `E523-E525`)
- **Primary Sources**:
  - R. Bellis and J. Abley, "DNS Queries with QDCOUNT > 1" / "QDCOUNT is (usually) One," RFC 9619, Proposed Standard, July 2024 (<https://www.rfc-editor.org/info/rfc9619/>)
  - P. Mockapetris, "Domain Names - Implementation and Specification," RFC 1035 (<https://www.rfc-editor.org/info/rfc1035/>)

## 1. Normative Update to RFC 1035

Although RFC 1035 originally defined `QDCOUNT` as an unsigned 16-bit integer permitting multiple entries in the Question section, RFC 9619 formally updates RFC 1035 by constraining `QDCOUNT` in DNS messages with `OPCODE = 0` (`QUERY`) to either `0` or `1` (a maximum of one question per message).

## 2. Protocol Semantics and Interoperability Rationale

- **Ambiguous Header Flags**: Core DNS response header fields -- most notably `AA` (Authoritative Answer) and `RCODE` (Response Code) -- apply to the entire DNS message rather than per question. When a single `QUERY` message carries `QDCOUNT > 1`, there are no defined per-question semantics for conflicting authority or error states (for example, one question returning `NOERROR` and another returning `NXDOMAIN`).
- **Implementation Consistency & Security Hygiene**: Because real-world authoritative servers, recursive resolvers, and middleboxes diverged on how to handle multi-question queries, codifying `QDCOUNT <= 1` for `OPCODE = 0` eliminates interoperability ambiguity and reduces parser and amplification edge cases.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC Editor URLs resolve.
