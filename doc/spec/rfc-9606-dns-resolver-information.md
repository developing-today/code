# RFC 9606: DNS Resolver Information

## Document Metadata

| Field                | Value                                              |
| -------------------- | -------------------------------------------------- |
| RFC Number           | RFC 9606                                           |
| Title                | DNS Resolver Information                           |
| Category             | Standards Track (Proposed Standard)                |
| Published            | June 2024                                          |
| Authors              | T. Reddy.K (Nokia), M. Boucadair (Orange)          |
| Working Group / Area | Adaptive DNS Discovery (ADD) / Internet Area (INT) |
| Stream               | IETF                                               |
| DOI                  | 10.17487/RFC9606                                   |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9606/           |

## 1. Overview and Scope

RFC 9606 defines the `RESINFO` DNS Resource Record (RR) type (`261`) so recursive DNS resolvers can publish structured metadata about their privacy, filtering, and operational capabilities. DNS clients that discover encrypted DNS resolvers (DoH RFC 8484, DoT RFC 7858, DoQ RFC 9250) via Discovery of Network-designated Resolvers (DNR, RFC 9463) or Discovery of Designated Resolvers (DDR, RFC 9462) can query `RESINFO` to inform resolver selection.

Resolver selection algorithms and user-facing policy presentation are explicitly out of scope; `RESINFO` data is intended for client software and IT diagnostics, not direct end-user consumption.

## 2. Querying and Retrieving `RESINFO` (Section 3)

- **QTYPE**: `RESINFO` (RR Type `261`).
- **QNAME**:
  - When discovered via DNR (RFC 9463), query the resolver's Authentication Domain Name (ADN).
  - When discovered via DDR (RFC 9462), query the Special-Use Domain Name `resolver.arpa`.
- **Mandatory header flags**:
  - The DNS client MUST set the Recursion Desired (`RD`) bit to `0` in the query.
  - The DNS client MUST discard the response if the Authoritative Answer (`AA`) bit is `0` (indicating the resolver is not authoritative for the response).
- **Cardinality and scope**: If a resolver understands `RESINFO`, the RRset MUST contain **exactly one** record. `RESINFO` is a local property of the resolver and is not subject to recursive resolution. Invalid records MUST be silently ignored.
- **Anycast / shared ADN consistency**: Resolver instances sharing an ADN or anycast address SHOULD expose consistent `RESINFO` records.

## 3. Wire Format and Key Rules (Section 4)

- `RESINFO` RDATA reuses DNS `TXT` record syntax (RFC 1035 Section 3.3.14) and DNS-SD key/value encoding rules (RFC 6763 Sections 6.1, 6.3, and 6.4).
- Unknown keys MUST be silently ignored by DNS clients.
- Key names MUST either be registered in the IANA `DNS Resolver Information Keys` registry or begin with the prefix `temp-` for local-only experimental use (IANA MUST NOT register `temp-*` names).

## 4. Initial Registered Keys (Section 5)

| Key        | Syntax                                                  | Meaning and Normative Rules                                                                                                                                                                                                                                                                                                                                     |
| ---------- | ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `qnamemin` | Boolean (no `=`)                                        | Optional. Presence indicates the resolver enables QNAME minimisation (RFC 9156) to reduce privacy-sensitive data sent to authoritative servers.                                                                                                                                                                                                                 |
| `exterr`   | Comma-separated codes/ranges (e.g., `15-17`, `4,15-17`) | Optional. Lists Extended DNS Error (EDE, RFC 8914) INFO-CODE decimal values the resolver can return (ranges use `-`; non-contiguous entries are comma-separated). If an unlisted EDE is received, clients may re-query `RESINFO` and discard inaccurate resolver info on persistent mismatch; resolvers updating capabilities may close TLS to prompt re-fetch. |
| `infourl`  | `https://...` URL                                       | Optional. Diagnostic URL for IT staff pointing to unstructured resolver information (e.g., DoH APIs, HTTP status codes, problem reporting). Server MUST support only `text/html`. Client MUST reject non-`https` schemes and ignore invalid URLs.                                                                                                               |

### Example Record (Section 6)

```text
resolver.example.net. 7200 IN RESINFO qnamemin exterr=15-17 infourl=https://resolver.example.com/guide
```

## 5. Security Considerations (Section 7)

- **Preventing response forgery**: DNS clients MUST protect `RESINFO` queries using either:
  1. An authenticated encrypted connection to the DNS resolver (the **only** applicable method when querying `resolver.arpa`), or
  2. Local DNSSEC validation (RFC 9499 Section 10) for ADN queries.
- **Self-asserted claims and reputation**: Because an encrypted resolver can still publish false `RESINFO` claims, clients SHOULD only act on unverified attributes if the resolver meets local reputation policy (user config, admin config, or built-in reputable resolver list; RFC 7070).

## 6. IANA Considerations (Section 8)

1. **DNS Resource Record (RR) TYPEs**: Assigned `RESINFO` = `261` ("Resolver Information as Key/Value Pairs", RFC 9606).
2. **New Registry -- `DNS Resolver Information Keys`** under `Domain Name System (DNS) Parameters`:
   - Policy: **Specification Required** (RFC 8126 Section 4.6) with a two-week designated-expert review period.
   - Initial entries: `qnamemin`, `exterr`, `infourl`.
   - `temp-` prefix permanently reserved for local use and disallowed in IANA registrations.

## 7. Implementation Checklist

- Send `RESINFO` (`QTYPE=261`) queries with `RD=0` over an authenticated encrypted transport (or validate with local DNSSEC for ADN queries) and drop any reply with `AA=0`.
- Enforce single-record RRset semantics, ignore unknown keys, and parse `qnamemin`, `exterr` (comma/hyphen lists), and `infourl` (`https` scheme only).
- Ensure anycast resolver pools publish identical `RESINFO` data across nodes.
