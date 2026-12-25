# Research Supplement: RFC 9642 -- A YANG Data Model for a Keystore

- **Batch**: `21513-b664` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G877-G879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9642, _A YANG Data Model for a Keystore_ (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9642/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9642 (authored by K. Watsen, October 2024) defines the `ietf-keystore` YANG 1.1 data model for managing symmetric keys, asymmetric key pairs, and associated certificates, building directly on `ietf-crypto-types` (RFC 9640) and feeding the TCP/SSH/TLS/HTTP client-server YANG stack (RFCs 9643-9645).

Core design patterns in RFC 9642:

- **Unified symmetric and asymmetric inventory (`keystore-grouping`, Section 2.1.3.7)**: Models a keystore instance as parallel `list`-inside-`container` structures for `asymmetric-key` (using `asymmetric-key-pair-with-certs-grouping` from RFC 9640 Section 2.1.4.12) and `symmetric-key` (using `symmetric-key-grouping` from RFC 9640 Section 2.1.4.3).
- **Inline vs. central-keystore choice**: Convenience groupings such as `inline-or-keystore-asymmetric-key-with-certs-grouping` let consuming modules either embed key definitions inline or reference central keystore entries via `ks:central-asymmetric-key-ref` / `symmetric-key-ref`.
- **Two-part certificate references**: References to certificates stored under an asymmetric key pair specify both the asymmetric key name and the certificate name, valid only when the keystore module is implemented.
- **Encrypted/hidden secret protection and expiry alerts**: Delegates secret encryption and `hidden` non-exportable semantics to RFC 9640 while emitting expiration notifications for certificates approaching expiry.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` local keyrings, Launchpad Android keystore integration, and multi-identity rotation:

1. **Key-name + cert-name two-part references**: Separating key handles from attached certificate/attestation handles lets `pkgs/id` rotate or renew certificates without changing the underlying key reference.
2. **Inline-or-reference indirection**: Allowing service configs to reference named keystore entries rather than duplicating key blobs keeps configuration files portable and easier to audit.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9642/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track named keystore reference indirection for `pkgs/id` identity and relay configs under `#21513`.
