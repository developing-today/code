# RFC 9122: IANA Registry for Sieve Actions

- **Batch**: `21513-b550` (`offset-producer-seat`, Track C: `C730-C732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement documents the IANA "Sieve Actions" registry, registration template fields, and Expert Review governance rules established by:

- IETF RFC 9122, _IANA Registry for Sieve Actions_ (A. Melnikov and K. Murchison, June 2023, Proposed Standard): `https://www.rfc-editor.org/info/rfc9122/`.

## Motivation

- Because the Sieve Email Filtering Language ([RFC 5228]) has accumulated a large ecosystem of extensions, actions defined across separate specifications frequently interact in non-trivial ways (including implicit-keep cancellation and IMAP-event compatibility).
- RFC 9122 creates a centralized IANA "Sieve Actions" registry (referencing Section 2.9 of RFC 5228) so extension authors and server implementors can track action definitions and cross-extension interactions systematically.
- Registrations for both IETF RFC-defined actions and vendor-specific documented actions are permitted and encouraged.

## Registration Template (Section 2.1)

| Field                       | Requirement / Semantics                                                                                                                     |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `Name`                      | Canonical Sieve action name.                                                                                                                |
| `Description`               | Concise summary of action behavior.                                                                                                         |
| `References`                | One or more documents defining the action and significant updates (required for RFC-defined actions; optional for vendor-specific actions). |
| `Capabilities`              | Associated Sieve capability string(s) required to invoke the action.                                                                        |
| `Cancels Implicit Keep?`    | Boolean/flag indicating whether the action cancels RFC 5228 Section 2.10.2 implicit keep.                                                   |
| `Can Use With IMAP Events?` | Indicates compatibility with IMAP events in Sieve ([RFC 6785]).                                                                             |
| `Comments`                  | Optional clarifying notes.                                                                                                                  |

## Registration Procedure (Expert Review)

- The IANA registration policy is **Expert Review** ([RFC 8126]), applying both to new action registrations and to updates that add references or modify descriptions of existing entries.
- Designated experts verify that the action name matches its specification, the description is accurate, and the reference list is as complete as possible.
- Experts are explicitly prohibited from rejecting registrations due to personal dislike of the defining document and are instructed to err on the side of approval even when external documentation is incomplete.
