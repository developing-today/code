# Research Supplement: IETF RFC 6604 -- `xNAME` RCODE and Status Bits Clarification

- **Track / Slice**: Track E (E643-E645)
- **Batch**: `21513-b485` (`offset-producer-seat`)
- **Base Commit**: `0b76babe884f7f9362155acf8bda78329afb481a`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Eastlake 3rd, _xNAME RCODE and Status Bits Clarification_, IETF RFC 6604, Standards Track, April 2012, DOI `10.17487/RFC6604` ([RFC Editor](https://www.rfc-editor.org/info/rfc6604/))

## 1. Scope and Updated Specifications

RFC 6604 updates **RFC 1035**, **RFC 2308**, and **RFC 2672** to resolve ambiguities in DNS header status bits (`AA`, `AD`) and the response code (`RCODE`) whenever an Answer section contains a chain of aliasing records (`CNAME` and/or `DNAME`, collectively referred to as **`xNAME`**).

Without a uniform rule across implementations, resolvers and authoritative servers could disagree on whether a chain that starts in an authoritative zone and ends in a non-existent or unvalidated target should carry `AA=1`, `AD=1`, `NOERROR`, or `NXDOMAIN`.

## 2. Normative Header Rules for `xNAME` Chains

| DNS Header Field                | Normative Semantics Under RFC 6604                                                                                                                                                                                                                                                                                  |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`AA` (Authoritative Answer)** | Set solely based on whether the responding server is authoritative for the **first** owner name in the Answer section, regardless of whether the server is authoritative for subsequent targets in the `xNAME` chain. Note that `AA` is **not** cryptographically protected by DNSSEC.                              |
| **`AD` (Authentic Data)**       | Set only when **all** zones traversed along the entire `xNAME` chain (including the zone producing a terminating `NXDOMAIN` or answer RRset) are DNSSEC-signed and successfully validated against configured trust anchors (when requested with `DO=1` / `AD=1`). A single unsigned or unvalidated hop clears `AD`. |
| **`RCODE` (Response Code)**     | Reflects the **termination** of the `xNAME` chain: `0` (`NOERROR`) if the chain terminates without error (even if the final target has a NODATA response for the queried RRtype), or the terminating error code (such as `NXDOMAIN` / `RCODE=3`) if the chain ends in an error.                                     |

## 3. Practical Implications for DNS Resolvers and Diagnostics

1. **Non-empty Answer with `NXDOMAIN`**: A valid DNS response can simultaneously carry one or more `CNAME`/`DNAME` records in the Answer section and an `RCODE` of `NXDOMAIN` when the alias target does not exist. Stub resolvers and parsers must not assume `NXDOMAIN` implies an empty Answer section.
2. **Do not conflate `AA` with chain-wide authority or security**: Because `AA` reflects only the first owner name and is unsigned, security-sensitive clients must rely on DNSSEC validation (`AD` from a trusted validating resolver or local validation) rather than `AA`.
3. **Debugging partial DNSSEC chains**: If a domain delegates via `CNAME` into an unsigned CDN or external provider zone, `AD` must remain clear on the final response even when the initial `CNAME` owner zone is signed.
