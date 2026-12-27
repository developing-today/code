# RFC 10029: DNS Multiple QTYPEs

- **Source:** [RFC 10029](https://www.rfc-editor.org/info/rfc10029/)
- **DOI:** `10.17487/RFC10029`
- **Status:** Proposed Standard (IETF Standards Track, DNSSD WG / INT Area)
- **Published:** July 2026
- **Author:** R. Bellis (Internet Systems Consortium)
- **Normative Basis:** STD 13 (RFC 1034 / RFC 1035), RFC 2181, RFC 6891 (EDNS0), RFC 6895 (DNS IANA Considerations), RFC 9619 (`QDCOUNT` = 1)
- **Applicability:** Stub-to-recursive and recursive-to-authoritative unicast DNS and DNS-SD (RFC 6763); does **not** apply to mDNS (RFC 6762).
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Motivation

DNS `QUERY` (`OpCode=0`) permits only a single question (`QDCOUNT=1`, RFC 9619), and `QTYPE=ANY` does not guarantee complete RRsets (RFC 8482). RFC 10029 defines two distinct EDNS0 options -- **`MQTYPE-Query` (20)** and **`MQTYPE-Response` (21)** -- allowing a client to request additional data RRTYPEs for the same `(QNAME, QCLASS)` in a single round trip (e.g., requesting `A` in the Question section plus `AAAA` and `HTTPS` in `MQTYPE-Query`). Using separate option codes for queries and responses protects against broken DNS middleboxes that blindly echo unknown EDNS options.

## 2. Wire Format (Section 3.1)

Standard EDNS0 option TLV (RFC 6891):

```text
0: OPTION-CODE    (2 octets: 20 = MQTYPE-Query, 21 = MQTYPE-Response)
2: OPTION-LENGTH  (2 octets: byte length of OPTION-DATA; must be even)
4: OPTION-DATA    (sequence of 2-octet network-order data RRTYPE values: QT1 .. QTn)
```

Each `QTx` **MUST** be a **data RRTYPE** (RFC 6895 Section 3.1; Meta-TYPEs and QTYPEs such as `ANY` or `AXFR` are forbidden).

## 3. Server Request Validation (`FORMERR` Rules, Section 3.3)

In addition to RFC 6891 Section 7 checks, a server **MUST** return `FORMERR` if an inbound DNS message contains:

1. An `MQTYPE-Query` option with an `OpCode` other than `QUERY` (`0`).
2. An `MQTYPE-Response` option in any inbound request.
3. More than one `MQTYPE-Query` option.
4. An `MQTYPE-Query` option when `QDCOUNT = 0`.
5. An `MQTYPE-Query` option when the primary Question `QTYPE` is a non-data RRTYPE (e.g., `ANY`, `AXFR`).
6. An `MQTYPE-Query` option with an empty `QT` list (`OPTION-LENGTH = 0`).
7. Any invalid `QTx` (e.g., a Meta RRTYPE or odd option length).
8. Any duplicate `QTx` value, or a `QTx` that duplicates the primary Question `QTYPE`.

## 4. Server Response Generation (Section 3.4)

1. **Always Acknowledge Support:** A conforming server receiving a valid `MQTYPE-Query` **MUST** include an `MQTYPE-Response` option in the reply -- even if the list is empty or the primary response is truncated (`TC=1`).
2. **Primary Query First:** Construct the response for the primary `(QNAME, QCLASS, QTYPE)` first, fixing `RCODE` and all header flags (`AA`, `AD`, etc.). If the primary response alone sets `TC=1`, **MUST NOT** process any `QTx` items.
3. **Strict RCODE & Flag Matching:** For each `QTx`, compute its standalone response (recursive servers **MAY** issue outbound queries to populate cache). If its `RCODE` or **any** header flag differs from the primary response (for example, `NOERROR` vs. `SERVFAIL`, or `AA=1` on `DS` vs. `AA=0` on `NS` at a parent zone cut), the server **MUST NOT** include that `QTx`'s RRs or list `QTx` in `MQTYPE-Response`.
4. **Section Merging & Deduplication:** Merge matching `QTx` RRs into their normal sections (Answer, Authority, Additional), deduplicating identical RRs within the same section (e.g., shared CNAME chains or NSEC/SOA negative answers). Identical RRs across _different_ sections remain valid (e.g., `SOA` in Answer and Authority).
5. **No Truncation from Additional QTYPEs:** Processing `MQTYPE-Query` **MUST NOT** itself trigger `TC=1`. If all RRs (complete RRsets, including DNSSEC RRSIG/NSEC/NSEC3 proofs) for a `QTx` fit, include them and add `QTx` to `MQTYPE-Response`. If they do not fit completely, omit that `QTx` from `MQTYPE-Response` (and **MAY** stop processing remaining `QTx` entries).

## 5. Client Response Processing (Section 3.5)

- **Fallback on Missing/Echoed Option or `FORMERR`:** If the reply omits `MQTYPE-Response`, erroneously echoes `MQTYPE-Query`, or returns `FORMERR`, treat the extension as unsupported, use the primary response (unless `FORMERR`), and issue standalone queries for all remaining required QTYPEs.
- **Malformed `MQTYPE-Response`:** If `MQTYPE-Response` appears more than once or contains a duplicate `QTx` (or duplicates the primary `QTYPE`), treat the entire answer as invalid (equivalent to `FORMERR`).
- **Complete Answer Semantics:** Every `QTx` listed in `MQTYPE-Response` is completely answered (either positive RRs in Answer or negative proof/SOA in Authority) under the shared header `RCODE` and flags. Clients **MUST NOT** rely on RR ordering, **MUST** rank authoritative answers equally with the primary answer (RFC 2181 Section 5.4.1), and **MUST** account for RRs and proofs originating from different DNS zones/signers.
- **Unanswered `QTx`:** Any requested `QTx` absent from `MQTYPE-Response` (due to cache miss, flag/RCODE mismatch, policy limit, or size limit) **MUST** be fetched via separate standalone queries if still needed.

## 6. Security and IANA Considerations (Sections 4-5)

- **Amplification & Recursive Work Limits:** `MQTYPE-Query` increases DNS DoS amplification potential and recursive server workload. Implementations **SHOULD** provide configurable limits on the number of `QTx` entries and response size (recommended default: **4 `QTx` values** in public DNS; higher limits acceptable in DNS-SD or private networks).
- **IANA (`DNS EDNS0 Option Codes (OPT)`):**
  - `20`: `MQTYPE-Query` (Status: Optional, Reference: RFC 10029)
  - `21`: `MQTYPE-Response` (Status: Optional, Reference: RFC 10029)
