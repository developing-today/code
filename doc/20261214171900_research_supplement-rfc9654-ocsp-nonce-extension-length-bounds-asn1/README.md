# Research Supplement: RFC 9654 -- OCSP Nonce Extension Length Bounds & ASN.1 Encoding

- **Batch**: `21513-b167` (`code-producer-seat`)
- **Track / Cells**: Track B (`B220`-`B222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9654: Online Certificate Status Protocol (OCSP) Nonce Extension](https://www.rfc-editor.org/info/rfc9654/) (Standards Track, August 2024; obsoletes RFC 8954 and updates RFC 6960), detailing the expanded 1-to-128 octet Nonce length bounds, responder acceptance rules, DER double-`OCTET STRING` encoding, and updated OCSP ASN.1 modules.

## 2. Evolution from RFC 6960 & RFC 8954 (`B220`)

- **Replay protection**: The OCSP Nonce extension (`id-pkix-ocsp-nonce`, OID `1.3.6.1.5.5.7.48.1.2`) cryptographically binds an OCSP response to a specific OCSP request so a client can verify freshness and reject replayed responses.
- **Expanded upper bound (1..128 octets)**: RFC 6960 Section 4.4.1 left Nonce length unbounded; RFC 8954 capped it at `32` octets. To accommodate cryptographic algorithms generating nonces longer than 32 octets, RFC 9654 raises the maximum permitted length to `128` octets while retaining the `1`-octet minimum for backward compatibility with older RFC 6960 requesters:
  ```asn1
  id-pkix-ocsp OBJECT IDENTIFIER ::= { id-ad-ocsp }
  id-pkix-ocsp-nonce OBJECT IDENTIFIER ::= { id-pkix-ocsp 2 }
  Nonce ::= OCTET STRING(SIZE(1..128))
  ```

## 3. Requester Recommendations & Responder Acceptance Rules (`B221`)

- **32-octet recommendation**: RFC 9654 recommends that OCSP requesters and responders use a Nonce of at least `32` octets.
- **Mandatory responder window (Section 2.1)**: An OCSP responder that supports the Nonce extension MUST accept Nonce lengths of at least `16` octets and up to and including `32` octets.
- **Optional omission outside 16..32 octets**: A responder MAY choose to respond _without_ the Nonce extension for requests whose Nonce length is between `1` and `15` octets or between `33` and `128` octets.

## 4. DER Encapsulation Pitfalls & Updated ASN.1 Modules (`B222`)

- **Double `OCTET STRING` wrapping**: In X.509/OCSP extension encoding, `extnValue` is an `OCTET STRING` that _encapsulates_ the DER-encoded `Nonce` `OCTET STRING`. Consequently, a 32-octet nonce payload produces a 34-octet outer `extnValue` (`04 22 04 20 <32 bytes>`). Failing to unwrap the outer `OCTET STRING` before validating nonce length causes responders to misclassify valid 32-octet nonces as 34-octet violations.
- **Refreshed ASN.1 modules**: Appendix A replaces Section 5 of RFC 8954 with updated 1998-syntax (Appendix A.1) and 2008-syntax (Appendix A.2) OCSP ASN.1 modules, also resolving Errata ID 5891.

## 5. Actionable Engineering Takeaways

1. **Validate inner `Nonce` payload length, not outer `extnValue` length**: Unwrap the X.509 extension `OCTET STRING` before enforcing the 16-to-32 octet mandatory acceptance window.
2. **Test the full 16..32 octet boundary in CI**: Unit tests that only exercise 16-octet nonces miss off-by-two DER wrapper bugs on 32-octet nonces.
3. **Default new OCSP clients to 32-octet CSPRNG nonces**: Satisfies RFC 9654 recommendations while remaining within the mandatory acceptance range of both RFC 8954 and RFC 9654 responders.

## 6. References

- [RFC 9654: Online Certificate Status Protocol (OCSP) Nonce Extension (RFC Editor)](https://www.rfc-editor.org/info/rfc9654/)
- [Mozilla Bug 2093236: OCSP Responder 32-Octet Nonce Length Validation Analysis](https://bugzilla.mozilla.org/show_bug.cgi?id=2093236)
- **Optional omission outside 16..32 octets**: A responder MAY choose to respond _without_ the Nonce extension for requests whose Nonce length is between `1` and `15` octets or between `33` and `128` octets.
- **Double `OCTET STRING` wrapping**: In X.509/OCSP extension encoding, `extnValue` is an `OCTET STRING` that _encapsulates_ the DER-encoded `Nonce` `OCTET STRING`. Consequently, a 32-octet nonce payload produces a 34-octet outer `extnValue` (`04 22 04 20 <32 bytes>`). Failing to unwrap the outer `OCTET STRING` before validating nonce length causes responders to misclassify valid 32-octet nonces as 34-octet violations.
