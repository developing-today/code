# RFC 9290: Concise Problem Details for Constrained Application Protocol (CoAP) APIs

- **Track / Cells**: Track C (`C352`-`C354`)
- **Batch**: `21513-b266`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

RFC 9290 (_Concise Problem Details for Constrained Application Protocol (CoAP) APIs_, Standards Track, October 2022, T. Fossati and C. Bormann) defines a compact CBOR data format for carrying machine-readable and human-readable error details in CoAP responses. It is the constrained-environment counterpart to HTTP Problem Details (RFC 9457, formerly RFC 7807), designed to avoid verbose JSON text keys and minimize payload size on low-power, lossy networks.

## Data Model: Standard vs. Custom Problem Detail Entries

A Concise Problem Details document is a CBOR map using integer keys to separate standardized fields from application-specific extensions:

- **Standard Problem Detail Entries (Negative Integer Keys)**:
  - `-1` (`title`): Short, human-readable summary of the problem type.
  - `-2` (`detail`): Human-readable explanation specific to this occurrence of the problem.
  - `-3` (`instance`): URI reference identifying the specific occurrence of the problem.
  - `-4` (`response-code`): Numeric CoAP response code represented as an unsigned integer matching the 8-bit CoAP code encoding (for example, `132` corresponds to `4.04 Not Found`, computed as `(4 << 5) | 4`).
  - Additional standard keys cover base context metadata (`base-uri`, `base-lang`, `base-rtl`) so localized text and relative URI references can be resolved concisely across the map without repetition.
- **Custom Problem Detail Entries (Non-Negative Integer Keys)**:
  - Application-specific structured diagnostics live under registered non-negative integer keys (scoped to a specific problem domain), allowing constrained clients to parse structured error attributes without string-key overhead.
- **Forwarding and Extensibility**:
  - Intermediaries and clients that encounter unrecognized entries **SHOULD** retain them when forwarding or storing problem details, ensuring forward compatibility as new standard or custom entries are registered.

## Internationalization via CBOR Tag 38

RFC 9290 defines **CBOR Tag 38** (`#6.38([tag38-ltag, text, ?direction])`) for language-tagged text strings with optional base writing direction:

- Element 0 (`tag38-ltag`): BCP 47 language tag text string (e.g., `"en"`).
- Element 1 (`text`): The localized UTF-8 text string (e.g., `"Hello"`).
- Optional Element 2 (`direction`): Writing direction indicator when overriding default directionality (e.g., right-to-left scripts).
- Example diagnostic notation: `38(["en", "Hello"])`.

When `base-lang` and `base-rtl` are set at the map level, individual text fields such as `title` and `detail` can remain plain CBOR text strings while inheriting the base language and direction, falling back to Tag 38 only for per-field overrides.

## Security and Privacy Considerations

- **No Blind `instance` Dereferencing**: Clients must not automatically dereference `instance` URI references without validation; blind fetching can trigger Server-Side Request Forgery (SSRF) or act as a tracking beacon.
- **Minimal Information Disclosure**: Servers must avoid embedding personally identifiable information (PII), internal stack traces, or host topology details inside `detail` or custom entries, especially on unauthenticated error paths.
- **Bounded Parsing**: Constrained implementations should enforce strict CBOR nesting and byte-length bounds before decoding untrusted error payloads.

## Primary Sources

- [RFC 9290: Concise Problem Details for Constrained Application Protocol (CoAP) APIs](https://www.rfc-editor.org/info/rfc9290/)
- [IETF CoRE Working Group Draft: draft-ietf-core-problem-details](https://datatracker.ietf.org/doc/html/draft-ietf-core-problem-details-08)
  RFC 9290 (_Concise Problem Details for Constrained Application Protocol (CoAP) APIs_, Standards Track, October 2022, T. Fossati and C. Bormann) defines a compact CBOR data format for carrying machine-readable and human-readable error details in CoAP responses. It is the constrained-environment counterpart to HTTP Problem Details (RFC 9457, formerly RFC 7807), designed to avoid verbose JSON text keys and minimize payload size on low-power, lossy networks.
