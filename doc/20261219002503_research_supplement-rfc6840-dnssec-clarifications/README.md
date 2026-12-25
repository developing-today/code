# Research Supplement: RFC 6840 DNSSEC Clarifications and Implementation Notes (E490-E492)

- **Batch**: `21513-b370` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Weiler & D. Blacka, _Clarifications and Implementation Notes for DNS Security (DNSSEC)_, RFC 6840 (Proposed Standard, February 2013; updates RFCs 4033, 4034, 4035, 5155), https://www.rfc-editor.org/info/rfc6840/

## 1. Core DNSSEC Specification Set

RFC 6840 consolidates deployment experience from the original DNSSEC-bis suite (RFCs 4033, 4034, 4035) and formally incorporates:

- **NSEC3** (RFC 5155) for hashed authenticated denial of existence.
- **SHA-2** digest and signature algorithms (RFC 4509 for DS SHA-256, RFC 5702 for RSA/SHA-256 and RSA/SHA-512) as part of core DNSSEC.

## 2. Normative Corrections to RFC 4034, RFC 4035, and RFC 5155

| Area                                             | Prior Ambiguity / Bug                                                                         | RFC 6840 Clarification                                                                                                                                                           |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Canonical RDATA Downcasing (RFC 4034 Sec. 6.2)   | Ambiguity over whether `NSEC` and `RRSIG` RDATA names are downcased before signing/verifying. | `RRSIG` Signer's Name MUST be downcased; `NSEC` Next Domain Name is NOT downcased.                                                                                               |
| RSA/MD5 Key Tag (RFC 4034 App. B)                | Text misstated which octets of the modulus form the key tag.                                  | For RSA/MD5 (algorithm 1), the key tag is the 3rd-to-last and 2nd-to-last octets of the modulus (the two bytes preceding the final octet).                                       |
| Response `DO` Bit (RFC 4035)                     | Validators might reject responses if the DNSSEC OK (`DO`) bit is cleared in transit.          | Validators MUST ignore the `DO` bit in DNS responses and validate based on the actual DNSSEC records present.                                                                    |
| Multi-Algorithm Validation                       | Strict validators could require every listed algorithm in `DS`/`DNSKEY` to validate.          | Validators SHOULD accept any single valid cryptographic path and MUST NOT insist that all algorithms in a `DS` or `DNSKEY` RRset succeed.                                        |
| Unknown `DS` Digest Algorithms                   | Unclear fallback when all `DS` records use unsupported digest types.                          | Treat unsupported `DS` digest algorithms identically to unsupported public-key algorithms: if no supported `DS` remains, treat the child zone as unsigned (insecure), not bogus. |
| `NSEC3` Empty Non-Terminal (RFC 5155 Sec. 3.2.1) | Grammar implied at least one window block in the Type Bit Maps field.                         | Clarifies `Type Bit Maps Field = ( Window Block #                                                                                                                                | Bitmap Length | Bitmap )*`, explicitly allowing an empty type bit map for Empty Non-Terminals (ENTs). |
| NODATA `CNAME` Bit Check                         | Incomplete NODATA checks could accept forged empty responses for CNAME owners.                | Validators MUST check that the `CNAME` bit is not set (alongside the queried type bit) when validating `NSEC`/`NSEC3` NODATA proofs.                                             |

## 3. Implementation Takeaways for DNSSEC Validators

1. **Preserve case in `NSEC` Next Domain Name** when computing RRset canonical wire format, while lowercasing `RRSIG` Signer's Name and owner names.
2. **Support graceful algorithm agility**: algorithm rollovers and future digest introductions rely on treating all-unknown `DS` sets as unsigned and succeeding on any single valid chain of trust.
3. **Accept zero-length Type Bit Maps in `NSEC3`** records so Empty Non-Terminals in hashed zones do not trigger wire-parser rejections.
4. **Always assert `!has_bit(CNAME)` on NODATA proofs** (unless the query type itself was `CNAME` or `DS`) to prevent downgrade/suppression of CNAME records.

- **Primary Source**: S. Weiler & D. Blacka, _Clarifications and Implementation Notes for DNS Security (DNSSEC)_, RFC 6840 (Proposed Standard, February 2013; updates RFCs 4033, 4034, 4035, 5155), https://www.rfc-editor.org/info/rfc6840/
  | Area | Prior Ambiguity / Bug | RFC 6840 Clarification |
  | --- | --- | --- |
  | Canonical RDATA Downcasing (RFC 4034 Sec. 6.2) | Ambiguity over whether `NSEC` and `RRSIG` RDATA names are downcased before signing/verifying. | `RRSIG` Signer's Name MUST be downcased; `NSEC` Next Domain Name is NOT downcased. |
  | RSA/MD5 Key Tag (RFC 4034 App. B) | Text misstated which octets of the modulus form the key tag. | For RSA/MD5 (algorithm 1), the key tag is the 3rd-to-last and 2nd-to-last octets of the modulus (the two bytes preceding the final octet). |
  | Response `DO` Bit (RFC 4035) | Validators might reject responses if the DNSSEC OK (`DO`) bit is cleared in transit. | Validators MUST ignore the `DO` bit in DNS responses and validate based on the actual DNSSEC records present. |
  | Multi-Algorithm Validation | Strict validators could require every listed algorithm in `DS`/`DNSKEY` to validate. | Validators SHOULD accept any single valid cryptographic path and MUST NOT insist that all algorithms in a `DS` or `DNSKEY` RRset succeed. |
  | Unknown `DS` Digest Algorithms | Unclear fallback when all `DS` records use unsupported digest types. | Treat unsupported `DS` digest algorithms identically to unsupported public-key algorithms: if no supported `DS` remains, treat the child zone as unsigned (insecure), not bogus. |
  | `NSEC3` Empty Non-Terminal (RFC 5155 Sec. 3.2.1) | Grammar implied at least one window block in the Type Bit Maps field. | Clarifies `Type Bit Maps Field = ( Window Block # | Bitmap Length | Bitmap )*`, explicitly allowing an empty type bit map for Empty Non-Terminals (ENTs). |
  | NODATA `CNAME` Bit Check | Incomplete NODATA checks could accept forged empty responses for CNAME owners. | Validators MUST check that the `CNAME` bit is not set (alongside the queried type bit) when validating `NSEC`/`NSEC3` NODATA proofs. |
