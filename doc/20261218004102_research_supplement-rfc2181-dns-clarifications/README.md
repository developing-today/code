# Research Supplement: RFC 2181 -- Clarifications to the DNS Specification

- **Track / Cells**: Track E (`E427`-`E429`)
- **Batch**: `21513-b323`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 2181 -- Clarifications to the DNS Specification (R. Elz & R. Bush, July 1997)](https://www.rfc-editor.org/info/rfc2181/)

## 1. Purpose and Scope

RFC 2181 resolves ambiguities and implementation inconsistencies in the foundational DNS specifications (RFC 1034 and RFC 1035). Its clarifications govern how authoritative servers and caching resolvers construct, cache, and truncate Resource Record Sets (RRsets) and validate domain names referenced by RDATA fields.

## 2. RRset Atomicity and TTL Uniformity (Section 5)

An RRset is the set of all Resource Records sharing the same owner name (label), class, and type. RFC 2181 establishes strict invariants over RRsets:

- **Section 5.1 (Complete RRset Delivery)**: A response to a query for a given label, class, and type must include **all** RRs belonging to that RRset. If the complete RRset does not fit in the DNS message, the server must mark the message as truncated (`TC=1`) rather than silently omitting part of the RRset.
- **Section 5.2 (Uniform TTLs)**: All RRs in an RRset **MUST** share the exact same TTL. In no case may a server transmit an RRset containing unequal TTLs. If a server receives or loads an RRset with differing TTLs, it must normalize them (typically to the lowest TTL) before serving or treat the set as invalid.
- **Section 5.4 (No RRset Merging)**: A server or resolver must **never merge** RRs from a new response with previously cached RRs to synthesize a combined RRset. An incoming RRset replaces or is discarded relative to a cached RRset as an atomic unit according to data trustworthiness ranking.
- **Section 5.5 (Single Inclusion per Reply)**: An RRset should appear only once in a DNS reply rather than being duplicated across the Answer, Authority, and Additional sections. Where repetition is unavoidable under legacy rules, the TTLs must match.

## 3. Truncation (`TC` Bit) Semantics (Section 9)

RFC 2181 sharpens when the header Truncation (`TC`) bit must and must not be set:

- **`TC` MUST be set** when a required RRset in the Answer or Authority section cannot fit in its entirety within the message size limit.
- **`TC` MUST NOT be set** solely because optional records in the Additional section were omitted due to size constraints. Setting `TC` for omitted Additional data forces unnecessary TCP retries by resolvers.

## 4. Canonical Name Requirements for Targets (Sections 10.2 & 10.3)

- **Section 10.3 (`MX` and `NS` Targets)**: The domain name supplied as the value of an `NS` record or the exchange field of an `MX` record **MUST** be a canonical name -- it must not point to an alias (`CNAME`). Pointing `NS` or `MX` to a `CNAME` causes extra indirection, inconsistent resolver behavior, and delivery or delegation failures.
- **Section 10.2 (`PTR` Records)**: The domain name in a `PTR` record RDATA must likewise be a canonical name (not a `CNAME`). RFC 2181 also clarifies that a `PTR` RRset is **not** restricted to a single RR; multiple `PTR` records may exist for the same reverse-lookup owner name.

## 5. Engineering Takeaways for DNS Resolvers and Validators

1. **Atomic Cache Replacement**: Cache tables should key entries by `(owner, class, type)` and store a single shared TTL per RRset, preventing partial-set merges by construction.
2. **TC Bit Precision**: Response serializers should track section-level truncation separately so Additional-section overflow drops records cleanly without toggling `TC=1`.
3. **Zone Lint Rules**: Authoritative zone validators should flag unequal TTLs within any RRset and reject `NS`, `MX`, or `PTR` targets that resolve to `CNAME` records.
