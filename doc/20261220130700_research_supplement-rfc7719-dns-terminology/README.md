# Research Supplement: RFC 7719 -- DNS Terminology (Historical Baseline)

- **Batch**: `21513-b444` (`code-producer-seat`)
- **Cells**: `E589-E591` (Track E -- DNS & DNSSEC Protocol Specifications)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 7719: DNS Terminology](https://www.rfc-editor.org/info/rfc7719/) (P. Hoffman, A. Sullivan, K. Fujiwara; IETF Informational, December 2015; subsequently obsoleted by RFC 8499 and RFC 9499)

## 1. Scope and Historical Context

RFC 7719 was the first unified IETF glossary consolidating DNS terms defined across RFC 1034, RFC 1035, RFC 2181, RFC 2308, RFC 6891, and DNSSEC specifications into a single reference. While later obsoleted by RFC 8499 (and in turn RFC 9499), RFC 7719 remains widely cited in DNS codebases and RFCs published between 2015 and 2019, making its exact definitions essential when auditing legacy implementations and specifications.

## 2. Core Precision Definitions

- **RR and RRset**: An **RR** (resource record, RFC 1034) is bound to an **owner name**; an **RRset** (RFC 2181) is the set of resource records sharing the same owner name, class, and type, with distinct RDATA.
- **TTL Bounds**: An unsigned 31-bit maximum time-to-live ranging from `0` to `2147483647` ($2^{31} - 1$).
- **Delegation and Referrals**: **Delegation** occurs at a zone cut when a parent zone publishes an `NS` RRset for a child origin. **Referrals** carry authority-section zone-cut `NS` records (and optional glue) in a non-authoritative answer -- critically, referrals at zone cuts are _not_ authoritative data.
- **Stub Resolver**: A resolver (RFC 1123 Section 6.1.3.1) that cannot perform full recursive resolution itself and delegates resolution to an upstream recursive resolver.
- **Primary vs Secondary (Replacing Master/Slave)**: RFC 7719 documents the shift in operational DNS terminology away from legacy RFC 1996 "master"/"slave" phrasing toward **primary** and **secondary** servers (while preserving the formal SOA `MNAME` "primary master" reference from RFC 1996 / RFC 2136).
- **Wildcards**: Resource records whose owner name begins with the `*` label, noted as historically confusing in RFC 1034 and clarified in later DNS/DNSSEC RFCs.
- **DNSSEC Validation States**: A validating resolver classifies every DNSSEC-checked response into exactly one of four states: **secure**, **insecure**, **bogus**, or **indeterminate**.

## 3. Verification & Design Takeaways for Spec-Gen

- DNS parser and resolver schemas should represent RRsets strictly keyed by `(owner_name, class, type)` and clamp TTLs to `[0, 2^31 - 1]` (rejecting or clamping values with the high bit set).
- DNSSEC state machines should model all four validation outcomes (`secure`, `insecure`, `bogus`, `indeterminate`) explicitly rather than collapsing `indeterminate` into `insecure` or `bogus`.
