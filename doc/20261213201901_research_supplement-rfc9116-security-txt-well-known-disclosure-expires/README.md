# Research Supplement: RFC 9116 -- `security.txt` Vulnerability Disclosure File Format

- **Batch**: `21513-b125` (`code-producer-seat`)
- **Track / Cells**: Track E (`E163`-`E165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes standardized vulnerability-disclosure metadata placement, mandatory fields, and authenticity controls from [RFC 9116: A File Format to Aid in Security Vulnerability Disclosure](https://www.rfc-editor.org/info/rfc9116/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Location, `Contact` & Mandatory `Expires`

- **Well-Known Placement (Section 3)**: For web-based services, organizations MUST place the file under `/.well-known/security.txt` (served over HTTPS) so researchers and automated tools can locate disclosure contacts deterministically without scraping marketing pages.
- **`Contact` Field**: Specifies one or more contact URIs (`mailto:`, `tel:`, or `https://` disclosure portal URLs) where security researchers can report vulnerabilities.
- **Mandatory `Expires` Field (Section 2.5.5)**: Organizations MUST include an `Expires` timestamp (RFC 3339 format, e.g., `Expires: 2021-12-31T18:37:07z`) indicating when the file's data should be considered stale, preventing researchers from sending sensitive vulnerability details to abandoned inboxes.

### 2.2 `Canonical`, `Encryption` & Integrity Controls

- **`Canonical` Field**: Lists the canonical URI(s) where the file resides (e.g., `https://example.com/.well-known/security.txt`). Whenever `Canonical` specifies a web URI, it MUST begin with `https://`.
- **`Encryption` Field (Section 2.5.4)**: Points researchers to an encryption key (via URI, such as an HTTPS link to a PGP public key or `openpgp4fpr:` fingerprint) for encrypted reports; **raw keys MUST NOT appear inline** in the `Encryption` field.
- **Cryptographic Signing**: Organizations can wrap the file in an OpenPGP cleartext signature (`-----BEGIN PGP SIGNATURE-----`) so researchers can verify that `security.txt` was not tampered with or served from a hijacked origin.

## 3. Architecture & Operational Guardrails

| Hazard                                                                | Root Cause                                                             | Guardrail                                                                                                             |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Stale or dead disclosure contacts                                     | Publishing `security.txt` once without a renewal cadence               | Automate CI/monitoring alerts before the mandatory `Expires` timestamp lapses (e.g., 30-day renewal warning)          |
| Spoofed `security.txt` redirecting vulnerability reports to attackers | Hosting unsigned files or omitting `Canonical` HTTPS URIs              | Sign `security.txt` with an organization OpenPGP key, enforce HTTPS-only `Canonical` URLs, and monitor hosted content |
| Bloated or unparseable `Encryption` field                             | Pasting raw ASCII-armored PGP public keys directly into `security.txt` | Reference the public key by HTTPS URI or fingerprint per RFC 9116 Section 2.5.4                                       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9116: A File Format to Aid in Security Vulnerability Disclosure -- RFC Editor](https://www.rfc-editor.org/info/rfc9116/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Stale or dead disclosure contacts | Publishing `security.txt` once without a renewal cadence | Automate CI/monitoring alerts before the mandatory `Expires` timestamp lapses (e.g., 30-day renewal warning) |
  | Spoofed `security.txt` redirecting vulnerability reports to attackers | Hosting unsigned files or omitting `Canonical` HTTPS URIs | Sign `security.txt` with an organization OpenPGP key, enforce HTTPS-only `Canonical` URLs, and monitor hosted content |
  | Bloated or unparseable `Encryption` field | Pasting raw ASCII-armored PGP public keys directly into `security.txt` | Reference the public key by HTTPS URI or fingerprint per RFC 9116 Section 2.5.4 |
