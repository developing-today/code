# Research Supplement: RFC 9457 Problem Details for HTTP APIs (E313-E315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track E (`E313`-`E315`)
- **Batch / Seat**: `21513-b237` (`offset-producer-seat`)
- **Primary Sources**:
  - RFC 9457: Problem Details for HTTP APIs (July 2023; obsoletes RFC 7807): https://www.rfc-editor.org/rfc/rfc9457
  - IETF Datatracker RFC 9457 History: https://datatracker.ietf.org/doc/rfc9457/history/

## 1. Purpose, Media Types, and Backward Compatibility

RFC 9457 (published July 2023, obsoleting RFC 7807) standardizes machine-readable HTTP error response payloads so clients do not need bespoke error parsers per API. The canonical data model is a JSON object serialized with `Content-Type: application/problem+json` (with an equivalent XML serialization using `application/problem+xml`). Responses remain backward-compatible with RFC 7807 consumers, and human-readable text can be proactively negotiated via `Accept-Language`.

## 2. Standard Members and Type-Mismatch Rules

All five standard members are optional in the wire schema; if a member's value type does not match its defined JSON type, consumers MUST ignore that member as if absent:

- **`type`** (URI reference): Primary machine-readable identifier for the problem category. Defaults to `"about:blank"` when omitted (meaning the HTTP status code carries the full semantics). Absolute URIs are recommended; relative URIs should include the full path.
- **`status`** (integer): Copy of the origin server's HTTP status code for this occurrence, preserving status context when responses are logged or forwarded.
- **`title`** (string): Short, human-readable summary of the problem type that SHOULD remain constant across occurrences of the same `type` (modulo localization).
- **`detail`** (string): Occurrence-specific human-readable explanation aimed at helping the client correct the problem rather than exposing internal debugging dumps. Consumers SHOULD NOT parse `detail` programmatically.
- **`instance`** (URI reference): Identifier for this specific occurrence (such as a request or error log URI).

## 3. Key Updates from RFC 7807

1. **IANA HTTP Problem Types Registry (Section 4.2)**: Establishes a shared registry of common problem type URIs so independent APIs can reuse interoperable error types instead of minting custom URIs for identical conditions.
2. **Guidance for multiple problems (Section 3)**: A single Problem Details response represents one overall problem type. When reporting multiple related sub-errors (such as form or payload validation failures), define an extension array (commonly `"errors"`) where each entry carries `"detail"` and a JSON Pointer `"pointer"` locating the offending field. When unrelated errors occur simultaneously, return the most relevant or urgent problem type.
3. **Non-dereferenceable type URIs (Section 3.1.1)**: Clarifies that `type` URIs serve as stable opaque identifiers and need not resolve over HTTP (for example, `tag:` URIs are permitted when hosting documentation URLs is impractical).
4. **Must-ignore extensibility**: Problem type definitions may add domain-specific extension members; clients MUST ignore unrecognized extensions.

## 4. Spec-Gen Design Implications

1. **Uniform API error contract**: OpenAPI and service specs should bind all `4xx`/`5xx` error responses (including unhandled `500` fallbacks) to `application/problem+json` with documented `type`, `title`, and HTTP `status` mappings.
2. **Structured extensions over prose parsing**: Any actionable recovery field (retry hints, offending field pointers, quota limits) must be modeled as a typed extension member rather than embedded in `detail`.
3. **Information-disclosure hygiene**: Error mappers must strip stack traces, internal class names, and resource-existence hints from `detail` before serialization.
