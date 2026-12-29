# RFC 9847: IANA Registry Updates for TLS and DTLS

- **Document**: [RFC 9847](https://www.rfc-editor.org/info/rfc9847/)
- **Status**: Proposed Standard (December 2025)
- **Stream / Area / WG**: IETF / Security Area (SEC) / Transport Layer Security (TLS)
- **Authors**: J. Salowey, S. Turner
- **Relationships**: Updates RFC 8447
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Summary of Changes

RFC 9847 updates the TLS and DTLS IANA registry rules established in RFC 8447 by:

1. Adding a third value **`D`** (_discouraged_) to the `Recommended` column across selected TLS/DTLS registries.
2. Adding a `Recommended` column to three TLS 1.2-era registries (`TLS HashAlgorithm`, `TLS SignatureAlgorithm`, and `TLS ClientCertificateType Identifiers`).
3. Adding a `Comment` column to all 20 active TLS registries that lacked a `Comment` or `Note` column (and renaming `Note` to `Comment` in `TLS Exporter Labels`).
4. Changing `TLS Exporter Labels` from `Specification Required` to `Expert Review`.
5. Updating expert review guidance for active IETF/IRTF work and clarifying registration request channels.

## 2. Semantics of the `Recommended` Column

Permitted values in the `Recommended` column:

- **`Y`**: IETF consensus that the item is RECOMMENDED (fit for its defined purpose; consult applicability statements for constraints).
- **`N`**: Not evaluated by the IETF or no consensus (does not necessarily imply a flaw; may reflect limited applicability). Any item not otherwise specified defaults to `N`. Blank for unassigned or reserved entries unless explicitly set.
- **`D`**: **Discouraged** (for example, weak cryptography or deployment interoperability hazards). When marked `D`, either the `Reference` or `Comment` column **MUST** include sufficient information explaining why. Implementers SHOULD consult the linked references to determine whether the item SHOULD NOT or MUST NOT be used.

### 2.1 Policy for Changing `Y` or `D`

Setting a value to `Y` or `D`, or transitioning a value from `Y` or `D`, requires **IETF Standards Action with Expert Review or IESG Approval** (RFC 8126).

## 3. Specific Registry Updates

### 3.1 TLS ExtensionType Values (Section 4)

Marked `D` (discouraged):

- `4`: `truncated_hmac`
- `40`: `Reserved`
- `46`: `Reserved`
- `53`: `connection_id (deprecated)`

### 3.2 TLS Cipher Suites (Section 5)

Categories marked `D` include NULL encryption (no confidentiality; MUST NOT be used where confidentiality is required), EXPORT (weak, deprecated in RFC 4346), `anon` (unauthenticated, deprecated in RFC 4346), RC4 (deprecated in RFC 7465), DES and IDEA (deprecated in RFC 5469), and MD5/SHA-1 (deprecated in RFC 9155). Specific entries updated to `D` in Table 2 (26 suites; `DTLS-OK` column unchanged):

- Kerberos DES/RC4/IDEA/EXPORT suites: `0x00,0x1E` (`TLS_KRB5_WITH_DES_CBC_SHA`), `0x00,0x20` (`TLS_KRB5_WITH_RC4_128_SHA`), `0x00,0x21` (`TLS_KRB5_WITH_IDEA_CBC_SHA`), `0x00,0x22` (`TLS_KRB5_WITH_DES_CBC_MD5`), `0x00,0x24` (`TLS_KRB5_WITH_RC4_128_MD5`), `0x00,0x25` (`TLS_KRB5_WITH_IDEA_CBC_MD5`), `0x00,0x26`..`0x00,0x2B` (`TLS_KRB5_EXPORT_WITH_{DES,RC2,RC4}_40_{SHA,MD5}`)
- PSK NULL/RC4 suites: `0x00,0x2C`, `0x00,0x8A`, `0x00,0xB0`, `0x00,0xB1`
- ECDHE ECDSA/RSA/PSK NULL/RC4 suites: `0xC0,0x06`, `0xC0,0x07`, `0xC0,0x10`, `0xC0,0x11`, `0xC0,0x33`, `0xC0,0x39`, `0xC0,0x3A`, `0xC0,0x3B`
- Integrity-only suites: `0xC0,0xB4` (`TLS_SHA256_SHA256`), `0xC0,0xB5` (`TLS_SHA384_SHA384`)

### 3.3 TLS Supported Groups (Section 6)

Marked `D` (15 legacy curves < 256-bit security level):

- Binary curves: `1` (`sect163k1`), `2` (`sect163r1`), `3` (`sect163r2`), `4` (`sect193r1`), `5` (`sect193r2`), `6` (`sect233k1`), `7` (`sect233r1`), `8` (`sect239k1`)
- Prime curves: `15` (`secp160k1`), `16` (`secp160r1`), `17` (`secp160r2`), `18` (`secp192k1`), `19` (`secp192r1`), `20` (`secp224k1`), `21` (`secp224r1`)

### 3.4 TLS Exporter Labels (Section 7)

- Registration procedure changed from `Specification Required` to **`Expert Review`** (with `Y`/`D` transitions requiring Standards Action with Expert Review or IESG Approval).
- `Note` column renamed to `Comment`.
- Expert verifies printable ASCII string beginning with `"EXPORTER"`; IANA MUST verify no label is a prefix of any other label.

### 3.5 Newly Added `Recommended` Columns (Sections 9-11)

- **TLS HashAlgorithm**: `0` (`none`: `Y`), `1` (`md5`: `D`), `2` (`sha1`: `D`), `3` (`sha224`: `D`), `4` (`sha256`: `Y`), `5` (`sha384`: `Y`), `6` (`sha512`: `Y`), `8` (`Intrinsic`: `Y`).
- **TLS SignatureAlgorithm**: `0` (`anonymous`: `N`), `1` (`rsa`: `Y`), `2` (`dsa`: `N`), `3` (`ecdsa`: `Y`), `7` (`ed25519`: `Y`), `8` (`ed448`: `Y`), `64` (`gostr34102012_256`: `N`), `65` (`gostr34102012_512`: `N`).
- **TLS ClientCertificateType Identifiers**: `1` (`rsa_sign`: `Y`), `64` (`ecdsa_sign`: `Y`), `5`/`6`/`20` (`rsa_ephemeral_dh_RESERVED`, `dss_ephemeral_dh_RESERVED`, `fortezza_dms_RESERVED`: `D`), remaining defined values (`2`, `3`, `4`, `65`, `66`, `67`, `68`): `N`.

### 3.6 Other Updated Registries and `Comment` Column Expansion

- `TLS Certificate Types` (Section 8), `TLS PskKeyExchangeMode` (Section 12), and `TLS SignatureScheme` (Section 13) retain existing `Y`/`N` values while adopting the updated `Recommended` policy and Section 3.1 note.
- Section 14 adds a `Comment` column to 20 active TLS registries (including `TLS ExtensionType Values`, `TLS ALPN Protocol IDs`, `TLS Cipher Suites`, `TLS ContentType`, `TLS SignatureScheme`, `TLS PskKeyExchangeMode`, `TLS KDF Identifiers`, and `TLS SSLKEYLOGFILE Labels`).

## 4. Expert Review, Registration Requests, and Security Considerations

- **IETF/IRTF Coordination (Section 15)**: Unless TLS WG Chairs indicate otherwise via email, designated experts should decline codepoint registrations for documents already adopted or proposed for adoption by IETF WGs or IRTF RGs so work coordinates with the TLS WG.
- **Submission Channels (Section 16)**: Requests MUST be sent to `iana@iana.org` or submitted via `https://www.iana.org/form/protocol-assignment`. `Specification Required` requests have a three-week review period, though experts may approve early allocation once satisfied the specification will be published.
- **Security Considerations (Section 17)**: Registry `Recommended` status can lag behind cryptanalytic advances; implementers must still verify current cryptographic strength. Designated expert review verifies public availability and does not constitute an endorsement.
