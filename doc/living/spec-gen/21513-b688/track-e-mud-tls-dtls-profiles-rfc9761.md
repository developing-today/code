# RFC 9761: Manufacturer Usage Description (MUD) for TLS and DTLS Profiles for IoT Devices (Track E, E910-E912)

- **Batch:** `21513-b688` (Track E: `E910`, `E911`, `E912`)
- **Primary Source:** RFC 9761, _Manufacturer Usage Description (MUD) for TLS and DTLS Profiles for Internet of Things (IoT) Devices_ (T. Reddy.K, D. Wing, B. Anderson, IETF OPSAWG, April 2025, Proposed Standard) - https://www.rfc-editor.org/info/rfc9761/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Architecture and YANG Data Models (E910)

RFC 9761 extends MUD (RFC 8520) and YANG Network ACLs (RFC 8519) so IoT device manufacturers can declare expected observable TLS and DTLS handshake parameters. Network security services (firewalls/middleboxes) enforce these profiles to detect unauthorized software, malware, or weak cryptography without requiring endpoint agents.

### 1.1 Three YANG Modules (`revision 2025-04-18`)

| Module             | Namespace                                      | Prefix                               | Role                                                                                                                                                                                                                                     |
| :----------------- | :--------------------------------------------- | :----------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ietf-acl-tls`     | `urn:ietf:params:xml:ns:yang:ietf-acl-tls`     | `acl-tls` (IANA reg: `ietf-acl-tls`) | Augments `/acl:acls/acl:acl/acl:aces/acl:ace/acl:matches` with `client-profiles/tls-dtls-profile* [name]` gated by `if-feature "match-on-tls-dtls"`.                                                                                     |
| `iana-tls-profile` | `urn:ietf:params:xml:ns:yang:iana-tls-profile` | `ianatp`                             | IANA-maintained module defining typedefs (`extension-type`, `supported-group`, `signature-algorithm`, `psk-key-exchange-mode`, `application-protocol`, `cert-compression-algorithm`, `cipher-algorithm`, `tls-version`, `dtls-version`). |
| `ietf-mud-tls`     | `urn:ietf:params:xml:ns:yang:ietf-mud-tls`     | `ietf-mud-tls`                       | Augments `/ietf-mud:mud` with `leaf is-tls-dtls-profile-supported` (`boolean`, default `false`). Registered as MUD extension `ietf-mud-tls`.                                                                                             |

### 1.2 Profile Parameter Set and Constraints (Section 5)

Each `tls-dtls-profile` entry (key `name`, `string` length `1..64`, no spaces or special characters) models:

- `supported-tls-version` (`tls12` = 1, `tls13` = 2) and `supported-dtls-version` (`dtls12` = 1, `dtls13` = 2)
- `cipher-suite` (`uint16` IANA decimal values, e.g., `4865` for `TLS_AES_128_GCM_SHA256`, `4866` for `TLS_AES_256_GCM_SHA384`)
- `extension-type` (`uint16`), `supported-group` (`uint16`), `signature-algorithm` (`uint16`), `application-protocol` (ALPN `string`)
- `accept-list-ta-cert` (`ct:trust-anchor-cert-cms` from RFC 9640, supporting private manufacturing CAs)
- TLS/DTLS 1.3-only leaves (`if-feature "tls13 or dtls13"`): `psk-key-exchange-mode` (`uint8`), `signature-algorithm-cert` (`uint16`), `cert-compression-algorithm` (`uint16`, RFC 8879), and `certificate-authorities` (DER-encoded X.501 DNs, RFC 8446 Section 4.2.4)

**Mandatory Exclusions:**

- Profiles MUST NOT include GREASE (RFC 8701) random values for any (D)TLS parameter.
- Data compression methods are excluded (RFC 9325 disables TLS compression; TLS 1.3 permits only `null`).
- Only `accept` or `drop` forwarding actions SHOULD be used with (D)TLS profiles (RFC 8520 Section 2).

## 2. Enforcement Semantics and (D)TLS 1.3 Handling (E911)

### 2.1 Anti-Ossification Processing Rules (Section 6)

| Observed vs. Profile Condition                               | Firewall Recognized? | Required Action                                                                                                                                  |
| :----------------------------------------------------------- | :------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| Parameter in session NOT in MUD profile                      | Yes                  | Identify unexpected/malicious (D)TLS usage; block or alert to quarantine/remediate.                                                              |
| Parameter in session NOT in MUD profile                      | No                   | Ignore unrecognized parameter; MUST NOT block (preserves RFC 8446 Section 9.3 middlebox invariants and GREASE interoperability).                 |
| Parameter IN MUD profile (newer profile)                     | No                   | Ignore unrecognized parameter during flow check AND trigger alert to firewall vendor and IoT owner/admin so firewall definitions can be updated. |
| Parameter IN MUD profile is attack-susceptible / weak crypto | Yes                  | MUST trigger alert to firewall vendor and IoT owner/admin.                                                                                       |

### 2.2 (D)TLS 1.3, ECH, and Encrypted DNS (Sections 4 & 8)

- **Passive (D)TLS 1.3 visibility:** Only `ClientHello` and `ServerHello` fields remain cleartext (supported versions, named groups, cipher suites, signature algorithms, extensions, chosen cipher); `Certificate` and `EncryptedExtensions` are encrypted. ClientHello randomization still fails profile matching passively.
- **Two-stage proxy inspection:** An enterprise-owned (D)TLS 1.3 proxy (strictly scoped to enterprise-managed IoT devices and adhering to RFC 8446 Section 9.3) filters cleartext handshake fields first, then inspects decrypted handshake messages.
- **Encrypted Client Hello (ECH):** A proxy not supporting ECH connects to the public name and signals the client to disable ECH per ECH Section 6.1.6.
- **Encrypted DNS:** Pre-configured third-party DNS resolvers break MUD domain-based enforcement; IoT devices SHOULD use network-designated DoH/DoT resolvers discovered via DNR (RFC 9463) or DDR (RFC 9462).
- **Software ACLs:** String and binary matching for (D)TLS profiles requires software-based ACL evaluation rather than fixed-width hardware TCAM.

## 3. Security, Privacy, and IANA Registries (E912)

### 3.1 Security and Privacy Controls (Sections 9 & 10)

- **YANG management:** `ietf-acl-tls`, `ietf-mud-tls`, and `iana-tls-profile` require secure transport (SSH/TLS/QUIC) with mutual authentication for NETCONF/RESTCONF. Writable nodes in `ietf-acl-tls` and `ietf-mud-tls` enforce NACM `default-deny-write` (RFC 8341).
- **MUD URL confidentiality:** The MUD URL MUST be encrypted and shared only with authorized network components (optionally stored in a TEE) to prevent on-path device fingerprinting.
- **Proxy minimization:** Full (D)TLS proxying is NOT RECOMMENDED whenever avoidable; enterprises can bypass interception for sensitive services or use object security (OSCORE RFC 8613 / COSE RFC 9052).
- **End-of-Life (EOL) devices:** When `is-supported` (RFC 8520 Section 3.6) becomes `false`, network security services rely on contextual reputation and anomaly detection until replacement.

### 3.2 IANA Registries Created (Section 11)

1. **ACL TLS Version Codes** (Expert Review): `1` = `tls12` (RFC 5246, `legacy_version` `0x0303`), `2` = `tls13` (RFC 8446, `legacy_version` `0x0303` + `supported_versions` `0x0304`).
2. **ACL DTLS Version Codes** (Expert Review): `1` = `dtls12` (RFC 6347, `legacy_version` `0xfefd`), `2` = `dtls13` (RFC 9147, `legacy_version` `0xfefd` + `supported_versions` `0x0304`).
3. **ACL (D)TLS Parameters** (Expert Review): 9 initial entries (`extension-type`, `supported-group`, `signature-algorithm`, `psk-key-exchange-mode`, `application-protocol`, `cert-compression-algorithm`, `cipher-algorithm`, `tls-version`, `dtls-version`). Modifying any of these three registries requires updating `iana-tls-profile` with a new leading `revision`.
4. **MUD Extensions Registry:** Adds `ietf-mud-tls`.

### 3.3 Verification Assertions

- Validator rejects any MUD (D)TLS profile containing GREASE values or invalid `name` strings (`len < 1` or `len > 64` or whitespace/special chars).
- Enforcement engine ignores unrecognized handshake parameters (no false-positive block) while alerting on unrecognized profile-declared parameters and weak cryptographic parameters.
- Version detection distinguishes TLS 1.3 (`0x0303` + `0x0304`) and DTLS 1.3 (`0xfefd` + `0x0304`) from 1.2.

## Fleet Schedule Registry Cross-Reference

- Registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (canonical inventory of scheduled jobs and verification commands; audited at `base_sha` `fa7052e9f50c04833019754ad60ee6a9b466543d` during run `20270102-1714z`).
- Seeded slice `#1`: `## Surface 4 — GitHub Actions schedules (98 entries)` (L792-L912, `sha256[:12]=a404d15ad084`) under seed `Gemini|2027-01-02T17:14:38Z`.
- Surface 4 parity check (L792-L912): `106/107` `on.schedule` workflows matched across `202` workflow files (including quoted `"on":` in `branch-cleanup.yml`; `missing=['tofu-cloudflare.yml']`, `extra=['github-backup-archive.yml', 'pm-console-edge-deploy.yml', 'workflow-lint.yml']`).
- Scope note: Strictly additive doc cross-reference linking the RFC 9761 MUD TLS/DTLS profiles note to the central fleet schedule registry (`Refs #8805`, `Refs #20785`, `Refs #21513`).
