# Research Supplement: HTTP Conditional Requests & Evaluation Precedence (`RFC 9110` Section 13.2.2)

- **Batch**: `21513-b100` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C130`-`C132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP conditional request semantics, strong vs weak ETag matching, and strict server evaluation precedence from [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (June 2022, Section 13.1 & Section 13.2.2) alongside practical conformance notes in [Conditional Requests -- ETag, If-None-Match, and 304](https://medium.com/@annxsa/conditional-requests-in-php-etag-if-none-match-and-the-304-youre-not-sending-78480a934b5c).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Strict Evaluation Precedence (Section 13.2.2)

When a server receives multiple conditional headers on the same request, RFC 9110 Section 13.2.2 mandates a strict sequential order:

1. **`If-Match`**: Evaluate first (if present). Uses the **strong comparison** function (`W/"..."` never matches). On failure, return **`412 Precondition Failed`**.
2. **`If-Unmodified-Since`**: Evaluate **only when `If-Match` is absent**. On failure, return **`412 Precondition Failed`**.
3. **`If-None-Match`**: Evaluate next (if present). Uses the **weak comparison** function (Section 13.1.2 / 8.8.3.2, allowing `W/"..."` cache validation). On match: return **`304 Not Modified`** for `GET`/`HEAD`, or **`412 Precondition Failed`** for unsafe write methods (e.g., `PUT` with `If-None-Match: *` for create-if-absent).
4. **`If-Modified-Since`**: Evaluate **only for `GET`/`HEAD` AND only when `If-None-Match` is absent**. If a client sends both `If-None-Match` and `If-Modified-Since`, the server **must ignore `If-Modified-Since`**.

### 2.2 Lost-Update Prevention & Database Atomicity

- Requiring `If-Match` on unsafe write methods (`PUT`/`PATCH`/`DELETE`) prevents two concurrent editors from silently overwriting each other (HTTP optimistic concurrency control; servers may return `428 Precondition Required` per RFC 6585 when `If-Match` is omitted).
- **Syntax Rule**: An `If-Match` header containing `*` alongside any other entity-tag is syntactically invalid and must not be generated.
- **TOCTOU Caveat**: Checking `If-Match` in HTTP middleware before issuing an unguarded `UPDATE` leaves a race window between concurrent requests; pair HTTP `If-Match` checks with an atomic compare-and-swap predicate in the underlying database (`WHERE version = $expected`).

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                             | Guardrail                                                                                           |
| -------------------------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Stale client receives `304 Not Modified` after content changed | Server evaluates `If-Modified-Since` before or despite `If-None-Match` | Strictly ignore `If-Modified-Since` whenever `If-None-Match` is present (RFC 9110 Section 13.2.2)   |
| Weak ETag silently accepted on conditional write               | Using weak comparison for `If-Match` instead of strong comparison      | Enforce strong comparison for `If-Match` (reject `W/"..."`) and weak comparison for `If-None-Match` |
| Lost update despite `If-Match` header                          | Non-atomic check-then-write between HTTP layer and storage layer       | Push the expected ETag/version token into the database `UPDATE ... WHERE version = ...` clause      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9110: HTTP Semantics (Section 13) -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9110)
- [Conditional Requests: ETag, If-None-Match, and 304](https://medium.com/@annxsa/conditional-requests-in-php-etag-if-none-match-and-the-304-youre-not-sending-78480a934b5c)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Stale client receives `304 Not Modified` after content changed | Server evaluates `If-Modified-Since` before or despite `If-None-Match` | Strictly ignore `If-Modified-Since` whenever `If-None-Match` is present (RFC 9110 Section 13.2.2) |
  | Weak ETag silently accepted on conditional write | Using weak comparison for `If-Match` instead of strong comparison | Enforce strong comparison for `If-Match` (reject `W/"..."`) and weak comparison for `If-None-Match` |
  | Lost update despite `If-Match` header | Non-atomic check-then-write between HTTP layer and storage layer | Push the expected ETag/version token into the database `UPDATE ... WHERE version = ...` clause |
