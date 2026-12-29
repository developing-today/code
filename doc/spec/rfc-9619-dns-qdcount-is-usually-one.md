# RFC 9619: In the DNS, QDCOUNT Is (Usually) One

## Document Metadata

| Field                | Value                                    |
| -------------------- | ---------------------------------------- |
| RFC Number           | RFC 9619                                 |
| Title                | In the DNS, QDCOUNT Is (Usually) One     |
| Category             | Standards Track (Proposed Standard)      |
| Published            | July 2024                                |
| Updates              | RFC 1035                                 |
| Authors              | R. Bellis (ISC), J. Abley (Cloudflare)   |
| Working Group / Area | DNSOP / Operations and Management (OPS)  |
| Stream               | IETF                                     |
| DOI                  | 10.17487/RFC9619                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9619/ |

## 1. Overview and Scope

RFC 1035 originally described the DNS header `QDCOUNT` field (the number of entries in the Question section) as "usually 1", leaving implementers without a strict interoperability rule for standard queries (`OPCODE = 0`, `QUERY`) carrying more than one question.

In practice, multi-question `OPCODE = 0` messages have no coherent response semantics because single-valued header flags and fields -- such as `AA` (Authoritative Answer) and `RCODE` (Response Code) -- apply to the entire DNS message rather than per question. RFC 9619 updates RFC 1035 to eliminate this ambiguity and codify strict `QDCOUNT` handling for `OPCODE = 0` messages.

## 2. Normative Updates to RFC 1035 (Section 4)

RFC 9619 establishes three normative requirements for DNS messages with `OPCODE = 0` (`QUERY`):

1. **Prohibition on `QDCOUNT > 1`**: A DNS message with `OPCODE = 0` MUST NOT have `QDCOUNT > 1` (the Question section MUST NOT contain more than one question entry).
2. **Mandatory `FORMERR` rejection**: A DNS server receiving a DNS message with `OPCODE = 0` and `QDCOUNT > 1` MUST treat the message as incorrectly formatted and return a response with `RCODE = 1` (`FORMERR`).
3. **Middlebox and firewall behavior**:
   - Middleboxes and DNS-inspecting firewalls SHOULD treat `OPCODE = 0` messages with `QDCOUNT > 1` as malformed (returning `FORMERR` or dropping according to policy).
   - Middleboxes and firewalls MUST NOT treat `OPCODE = 0` messages with `QDCOUNT = 0` as malformed (consistent with RFC 8906 Section 4), because legitimate protocol mechanisms rely on `OPCODE = 0` with an empty Question section.

## 3. Legitimate `QDCOUNT = 0` Cases for `OPCODE = 0` (Appendix A)

RFC 9619 documents valid `OPCODE = 0` uses where `QDCOUNT = 0` MUST remain permitted:

- **DNS Cookies (RFC 7873 Section 5.4)**: A client may send an `OPCODE = 0` query with `QDCOUNT = 0` and an EDNS `COOKIE` option to request a server cookie before issuing ordinary queries, and the server replies with `QDCOUNT = 0`.
- **Multi-message AXFR responses (RFC 5936 Section 2.2)**: During zone transfers (`QTYPE = 252`), the first response message echoes the question (`QDCOUNT = 1`), while subsequent response messages in the stream may omit the Question section (`QDCOUNT = 0`).

## 4. `QDCOUNT` Semantics Across Other OPCODEs (Appendix A Survey)

RFC 9619 scopes its normative updates strictly to `OPCODE = 0` (`QUERY`) and summarizes how other assigned OPCODEs handle section counts:

| OPCODE | Name       | Reference          | Question / Zone Section Count Rule                                          |
| ------ | ---------- | ------------------ | --------------------------------------------------------------------------- |
| `0`    | `QUERY`    | RFC 1035, RFC 9619 | `QDCOUNT` MUST NOT exceed `1` (`0` or `1` valid; `> 1` yields `FORMERR`)    |
| `1`    | `IQUERY`   | RFC 3425           | Obsoleted                                                                   |
| `2`    | `STATUS`   | RFC 1035           | Unspecified                                                                 |
| `3`    | Unassigned | --                 | Reserved                                                                    |
| `4`    | `NOTIFY`   | RFC 1996           | `QDCOUNT > 0` in grammar, singular question in prose                        |
| `5`    | `UPDATE`   | RFC 2136           | `ZOCOUNT = 1` (Question section repurposed as Zone section)                 |
| `6`    | `DSO`      | RFC 8490           | All four header counts (`QDCOUNT`, `ANCOUNT`, `NSCOUNT`, `ARCOUNT`) are `0` |

## 5. Security and Interoperability Considerations

- **Amplification and parser hardening**: Rejecting `OPCODE = 0` messages with `QDCOUNT > 1` immediately with `FORMERR` prevents ambiguous multi-question parser states, cache-poisoning edge cases, and inconsistent middlebox vs. server interpretations.
- **Preserving `QDCOUNT = 0` compatibility**: Overly aggressive firewalls that require `QDCOUNT == 1` break DNS Cookie priming (RFC 7873) and multi-message AXFR transfers (RFC 5936); filters MUST allow `QDCOUNT = 0` for `OPCODE = 0`.

## 6. IANA Considerations

RFC 9619 introduces no IANA actions or registry allocations.

## 7. Implementation Checklist

- In DNS message decoders for `OPCODE = 0`, reject `QDCOUNT > 1` prior to resolution and reply with `RCODE = 1` (`FORMERR`).
- Ensure `OPCODE = 0` with `QDCOUNT = 0` is accepted by DNS servers, proxies, and firewalls (supporting RFC 7873 DNS Cookies and RFC 5936 AXFR continuation messages).
- Do not apply `OPCODE = 0` `QDCOUNT` restrictions blindly to non-`QUERY` OPCODEs such as `UPDATE` (`5`) or `DSO` (`6`).
