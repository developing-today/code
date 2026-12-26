# Research Supplement: RFC 9636 -- The Time Zone Information Format (TZif)

- **Batch**: `21513-b662` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A877-A879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9636, _The Time Zone Information Format (TZif)_ (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9636/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9636 replaces and obsoletes RFC 8536, defining the Standards Track Time Zone Information Format (TZif) for representing and exchanging civil timekeeping rules independently of any transport protocol or service, along with two IANA media types.

Key technical requirements and interoperability guidance in RFC 9636:

- **Civil timekeeping transitions**: Models time zone history and future rules as transitions where one or more of the following change simultaneously: UT offset, daylight saving time (DST) status, or time zone abbreviation.
- **Bounds checking on counted arrays**: TZif binary payloads consist of counted arrays of data elements; RFC 9636 explicitly warns that readers MUST validate all counts while parsing to prevent out-of-bounds reads past the end of the TZif object.
- **Security and integrity posture**: TZif itself provides no confidentiality or integrity protection because time zone rules are normally public; systems consuming untrusted TZif bundles over a network must rely on external integrity/authenticity controls.
- **Writer/reader interoperability guidance**: Explicitly documents compatibility guidance so TZif writers avoid pitfalls in older or buggy readers, readers handle forward-evolving TZif outputs safely, and future specification authors understand format-evolution hazards.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` cross-platform scheduling, offline Wasm bundles, and deterministic calendar/time formatting:

1. **Defensive binary parsing**: Any Wasm or Rust decoder reading bundled TZif blobs should enforce strict length and count bounds checking before indexing transition or abbreviation tables, directly matching RFC 9636's safety guidance.
2. **Signed distribution for offline bundles**: Because TZif carries no built-in integrity protection, shipping time zone updates inside signed `pkgs/id` bundles or verified manifests prevents silent civil-time tampering.
3. **Deterministic civil-time projection**: Keeping UTC timestamps canonical in sync logs while projecting local display times through versioned TZif snapshots avoids cross-node drift across DST and UT-offset rule changes.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9636/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track bounds-checked TZif parsing invariants for offline calendar/time utilities under `#21513`.
