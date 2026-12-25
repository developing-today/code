# Research Supplement: RFC 9640 -- YANG Data Types and Groupings for Cryptography

- **Batch**: `21513-b663` (`code-producer-seat`)
- **Track / Cells**: Track E (`E877-E879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9640, _YANG Data Types and Groupings for Cryptography_ (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9640/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9640 (authored by K. Watsen, October 2024) defines a foundational YANG 1.1 (RFC 7950) module (`ietf-crypto-types`) supplying reusable identities, typedefs, and groupings for cryptographic configurations across the NETCONF/RESTCONF truststore, keystore, SSH, and TLS YANG suite (RFCs 9641-9645).

Core schema patterns defined in RFC 9640:

- **Three-way secret representation (`symmetric-key-grouping`, Section 2.1.4.3)**: Uses a YANG `choice` allowing secret key material to be modeled as `cleartext-symmetric-key`, `encrypted-symmetric-key` (via `encrypted-value-grouping`, Section 2.1.4.1), or `hidden-symmetric-key` (type `empty`, explicitly signaling that hardware-protected or permanently hidden key material cannot be read back over the management interface).
- **Remote credential modeling (`password-grouping`, Section 2.1.4.2)**: Supports cleartext or encrypted remote authentication passwords while explicitly recommending `ianach:crypt-hash` (RFC 7317) for local account password hashes.
- **Asymmetric key pairs and certificate chains (Sections 2.1.4.6-2.1.4.12)**: Composes `asymmetric-key-pair-grouping` with `end-entity-cert-grouping` and `generate-csr-grouping` (`asymmetric-key-pair-with-cert-grouping`), encoding certificate chains in `cert-data` as `signed-data-cms` with at most one non-self-signed non-CA leaf certificate.
- **Proactive expiration signaling (Section 2.1.4.7)**: Defines a `certificate-expiration` notification grouping so servers alert management clients before certificates lapse.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` key-management configuration schemas, hardware-backed keys, and secret redaction:

1. **Explicit `hidden` secret variant**: Modeling non-exportable keys (e.g., Android Keystore, TPM, or enclave-backed `pkgs/id` identities) with a dedicated empty `hidden` variant prevents config serializers from conflating unexportable keys with missing keys.
2. **Separation of encrypted vs. cleartext representations**: Making cleartext, encrypted-at-rest, and hidden representations mutually exclusive enum variants in Rust/JSON config types eliminates ambiguous secret handling.
3. **Expiration notifications**: Emitting structured pre-expiration events for identity/TLS certificates complements `pkgs/id` key-rotation workflows.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9640/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track tri-state secret-representation modeling (`cleartext` / `encrypted` / `hidden`) for `pkgs/id` key config schemas under `#21513`.
