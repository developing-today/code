# Track D (D907-D909): Updating the NTP Registries (RFC 9748)

- Batch: `21513-b686` (`primary-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9748: Updating the NTP Registries](https://www.rfc-editor.org/info/rfc9748/) (R. Salz, IETF NTP WG, February 2025, Proposed Standard; updates RFC 5905, RFC 5906, RFC 7821, RFC 7822, RFC 8573)

## 1. D907: IANA Registration Policy Tightening

RFC 9748 audits the IANA Network Time Protocol (NTP) Parameters registries (`iana.org/assignments/ntp-parameters`) and Network Time Security (NTS) registries (`iana.org/assignments/nts`, RFC 8915 -- left unchanged).

- **Policy Migration**: Changes registration policy from First Come First Served to **Specification Required** (RFC 8126 Section 4.6) for:
  - NTP Reference Identifier Codes
  - NTP Kiss-o'-Death Codes
  - NTP Extension Field Types
- **Expert Review Quorum**: Requires **3 Designated Experts** with **2 approvals** to register new code points under Specification Required.
- **Private/Experimental Preservation**: 4-byte ASCII codes beginning with `0x58` (`"X"`) remain reserved for Private or Experimental Use; extension field range `0xF000-0xFFFF` is reserved for Private or Experimental Use.

## 2. D908: 4-Byte ASCII Reference ID and Kiss-o'-Death Constraints

To eliminate ambiguous binary/control-character identifiers and improve interoperability across NTP implementations and packet analyzers:

- **Character Set**: Newly registered 4-byte Reference Identifier Codes and Kiss-o'-Death (KoD) Codes MUST consist only of uppercase ASCII letters (`A`-`Z`) or ASCII digits (`0`-`9`).
- **Padding Rule**: Codes shorter than 4 octets MUST be right-padded with all-bits-zero (`0x00`) octets to fill the 32-bit field.
- **Validation Requirement**: Parsers and registry validators MUST reject lowercase letters, punctuation, or non-ASCII bytes for newly registered codes while tolerating legacy RFC 5905 entries already deployed in production.

## 3. D909: NTP Extension Field Type Disambiguation and Historic Cleanup

RFC 9748 resolves long-standing Autokey nibble-swap documentation discrepancies in the **NTP Extension Field Types** registry:

- **Reserved for Historic Reasons**: Erroneous nibble-swapped Autokey values (`0x0002`, `0x0102`, `0x0302`-`0x0902`, `0x8002`-`0x8902`, `0xC002`-`0xC902`, e.g., `0x0302` vs `0x0203` for Cookie Message Request) are explicitly marked `Reserved for historic reasons` so future specifications never collide with legacy deployments.
- **Shared Value `0x0204`**: Explicitly documents that `0x0204` is shared between `Autokey Message Request` and `NTS Cookie`; implementations MUST disambiguate `0x0204` from message context (presence of NTS Unique Identifier / Authenticator extension fields vs. Autokey exchange).
- **Preserved Active Assignments**:
  - `0x0000`: Crypto-NAK
  - `0x0104`: Unique Identifier (NTS)
  - `0x0304`: NTS Cookie Placeholder
  - `0x0404`: NTS Authenticator and Encrypted Extension Fields
  - `0x2005`: UDP Checksum Complement

## 4. Conformance Checklist

1. Enforce uppercase ASCII alphanumeric + right-zero-padding validation on new Reference ID and KoD registrations.
2. Reject allocations in `Reserved for historic reasons` Autokey nibble-swap ranges when generating extension field tables.
3. Disambiguate extension field type `0x0204` by protocol context (NTS vs. Autokey) rather than assuming a single static decoder.
4. Keep `0xF000-0xFFFF` and `0x58` (`"X"`) prefixes isolated from IANA-allocated production namespaces.

## Fleet Schedule Registry Cross-Reference

- Registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (canonical inventory of scheduled jobs and verification commands; re-verified at `base_sha` `e8e2584ded01b34c444bf7a4500ff4500fe2d964`, `2027-01-02T16:24:00Z`).
- Verification section: `## Verification` now spans `L66–L355` (original seeded slice `#1` at `L66-L297`, `sha256[:12]=0b9b2f0e7400`).
- Surface 4 parity check (`L792–L912`): `105/106` live top-level `on.schedule` workflows registered across `202` `.github/workflows/*.yml` files (Surface 4 heading still reads `98 entries`; [`tofu-cloudflare.yml`](../../../../.github/workflows/tofu-cloudflare.yml) `23 9 * * *` UTC is unregistered).
- Scope note: Strictly additive doc cross-reference linking the RFC 9748 registry audit surface to the central fleet schedule registry verification contract (`Refs #8805`, `Refs #20785`, `Refs #21513`).
