# RFC 9257: Guidance for External Pre-Shared Key (PSK) Usage in TLS 1.3

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b214` / Track B (`B283`-`B285`)
- **Primary Reference**: R. Housley, J. Hoyland, M. Sethi, C. A. Wood, _Guidance for External Pre-Shared Key (PSK) Usage in TLS_, IETF RFC 9257, July 2022 (`https://www.rfc-editor.org/info/rfc9257/`).

## 1. Scope and Terminology

RFC 9257 specifies operational and cryptographic security guidance for **external Pre-Shared Keys (PSKs)** provisioned out-of-band into TLS 1.3 (RFC 8446), DTLS 1.3 (RFC 9147), and Compact TLS 1.3 (cTLS). Key definitions:

- **Logical Node**: A computing presence interacting via TLS under common administrative control (which may span multiple physical instances, such as a server farm).
- **Endpoint**: A client or server participating in a specific TLS connection.

## 2. Core Provisioning and Isolation Requirements

1. **Key Uniqueness Across Node Pairs**: External PSKs MUST be provisioned uniquely per communicating pair of logical nodes rather than sharing a single symmetric key across multiple clients or servers. Sharing a single key across nodes allows compromise of one node to impersonate or intercept connections between unrelated nodes (or recover a main key and re-run a PSK importer).
2. **Disjoint External vs Resumption PSK Identities**: Because TLS stacks generate resumption PSK identities internally, RFC 9257 RECOMMENDS assigning identifiers so that resumption PSKs and external PSKs are cleanly distinguishable, eliminating identity collisions and cross-mode confusion.
3. **Ephemeral Key Exchange (`psk_dhe_ke`)**: Pairing external PSKs with ephemeral Diffie-Hellman key exchange preserves forward secrecy against future compromise of the long-lived external PSK; PSK-only modes (`psk_ke`) sacrifice forward secrecy.

## 3. Linkability and Privacy Boundaries

- **Intrinsic Receiver Linkability**: Beyond network-level observability of cleartext PSK identities in ClientHello, external PSKs are intrinsically linkable by PSK receivers -- a server can always correlate successive connections authenticating with the same external PSK. Preventing receiver-side linkability is explicitly out of scope for static external PSKs.

## 4. Spec-Gen and Verification Implications

- Protocol specifications relying on TLS 1.3 external PSKs should enforce per-logical-node-pair key scoping, require namespace separation between external and resumption PSK identities, pair external PSKs with `psk_dhe_ke` unless hardware constraints explicitly justify `psk_ke`, and combine with RFC 9258 (External PSK Importer) when binding a single base key across multiple hash/protocol contexts.
- **Primary Reference**: R. Housley, J. Hoyland, M. Sethi, C. A. Wood, _Guidance for External Pre-Shared Key (PSK) Usage in TLS_, IETF RFC 9257, July 2022 (`https://www.rfc-editor.org/info/rfc9257/`).
