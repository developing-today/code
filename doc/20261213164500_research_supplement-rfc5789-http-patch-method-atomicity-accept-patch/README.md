# Research Supplement: RFC 5789 -- HTTP `PATCH` Method, Atomicity & `Accept-Patch`

- **Batch**: `21513-b118` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C154`-`C156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP partial-modification semantics, all-or-nothing atomicity, conditional concurrency control, and `Accept-Patch` capability discovery defined in [RFC 5789: PATCH Method for HTTP](https://www.rfc-editor.org/info/rfc5789/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Partial Modification, Atomicity & Non-Idempotency

- **`PATCH` vs. `PUT`**: Whereas `PUT` replaces the entire target resource representation with the enclosed payload, `PATCH` submits a **patch document** (identified by `Content-Type`, such as `application/json-patch+json` or `application/merge-patch+json`) describing a set of changes to apply to the resource.
- **Mandatory Atomicity (Section 2)**: The server **MUST** apply the entire set of changes atomically and never provide a partially modified representation (for example, to a concurrent `GET` request). If any operation in the patch document fails or cannot be applied, the entire `PATCH` request MUST fail with no partial mutations persisted.
- **Neither Safe nor Idempotent**: `PATCH` is neither safe nor inherently idempotent; applying the same delta twice (such as an append or increment) can corrupt state unless the patch format is idempotent or guarded by conditional preconditions (`If-Match` with a strong `ETag` returning `412 Precondition Failed` on concurrent modification).

### 2.2 Discovery (`Accept-Patch`) & Error / Resource Safeguards

- **Advertising Support in `OPTIONS` (Section 3.1)**: Servers advertise supported patch media types via the `Accept-Patch` response header (for example in `OPTIONS` responses or `415 Unsupported Media Type` error responses).
- **Error Handling & DoS Protection (Sections 2.2 & 5)**: Servers distinguish unsupported patch media types (`415`), malformed patch syntax (`400`), syntactically valid but unapplicable patches (`422 Unprocessable Content`), and conflicting resource state (`409 Conflict` / `412 Precondition Failed`). Per Section 5, servers **MUST** take adequate precautions so malicious patch documents cannot consume excessive CPU or disk I/O (e.g., bounding patch size, operation count, and decompression ratios).

## 3. Architecture & Operational Guardrails

| Hazard                                                  | Root Cause                                                                                        | Guardrail                                                                                                           |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Partially mutated resource visible on mid-patch failure | Applying patch operations directly to live storage without a transaction or copy-on-write staging | Apply the entire patch atomically in a transaction or staged buffer and commit only if every operation succeeds     |
| Lost updates or duplicate delta application on retry    | Retrying a non-idempotent `PATCH` over an unreliable network without concurrency checks           | Require `If-Match` strong `ETag` preconditions (returning `412 Precondition Failed`) or an explicit idempotency key |
| Patch-induced CPU/memory exhaustion                     | Accepting unbounded patch payloads or deeply nested diff operations without limits                | Enforce strict payload size caps, operation-count limits, and `Accept-Patch` media-type allowlists                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 5789: PATCH Method for HTTP -- RFC Editor](https://www.rfc-editor.org/info/rfc5789/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Partially mutated resource visible on mid-patch failure | Applying patch operations directly to live storage without a transaction or copy-on-write staging | Apply the entire patch atomically in a transaction or staged buffer and commit only if every operation succeeds |
  | Lost updates or duplicate delta application on retry | Retrying a non-idempotent `PATCH` over an unreliable network without concurrency checks | Require `If-Match` strong `ETag` preconditions (returning `412 Precondition Failed`) or an explicit idempotency key |
  | Patch-induced CPU/memory exhaustion | Accepting unbounded patch payloads or deeply nested diff operations without limits | Enforce strict payload size caps, operation-count limits, and `Accept-Patch` media-type allowlists |
