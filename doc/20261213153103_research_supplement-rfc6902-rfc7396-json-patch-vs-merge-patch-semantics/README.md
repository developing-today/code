# Research Supplement: RFC 6902 JSON Patch vs. RFC 7396 JSON Merge Patch

- **Batch**: `21513-b115` (`code-producer-seat`)
- **Track / Cells**: Track C (`C151`-`C153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement compares the two IETF Standards Track HTTP `PATCH` payload formats for JSON documents -- [RFC 6902: JavaScript Object Notation (JSON) Patch](https://www.rfc-editor.org/info/rfc6902/) and [RFC 7396: JSON Merge Patch](https://www.rfc-editor.org/info/rfc7396/) -- detailing their media types, mutation semantics, and failure modes.

## 2. Primary Specification & Grounded Mechanics

### 2.1 RFC 6902 -- JSON Patch (`application/json-patch+json`)

- **Ordered Operation Sequence**: Encodes a JSON array of operation objects (`op`, `path` using JSON Pointer, and operation-specific fields such as `value` or `from`): `add`, `remove`, `replace`, `move`, `copy`, and `test`.
- **Atomic Evaluation & Optimistic Concurrency**: Operations execute sequentially and **atomically** -- if any operation fails (including a `test` assertion mismatching the target value), the entire patch MUST fail without partial state mutation.
- **Precision**: Supports targeted single-element array insertion/removal and cleanly distinguishes setting a field to `null` (`replace` with `value: null`) from deleting a key (`remove`).

### 2.2 RFC 7396 -- JSON Merge Patch (`application/merge-patch+json`)

- **Recursive Partial Document**: Encodes a partial JSON object mirroring the target resource structure; omitted keys remain untouched, present non-null keys overwrite/add values recursively across nested objects, and any key explicitly set to **`null` deletes** that member from the target.
- **Two Structural Limitations**:
  1. **No Explicit `null` Assignment**: Because `null` means delete, Merge Patch cannot set a JSON property's value to literal `null`.
  2. **Whole-Array Replacement**: Arrays are treated as atomic leaf values -- modifying, appending, or removing a single element requires sending the entire replacement array.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                       | Guardrail                                                                                                        |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- |
| Accidental key deletion when clearing a nullable field | Sending `{"field": null}` in an RFC 7396 Merge Patch deletes `"field"` instead of storing `null` | Use RFC 6902 JSON Patch (`replace` with `null` vs. `remove`) whenever `null` is a meaningful domain value        |
| Lost concurrent array updates in multi-client APIs     | RFC 7396 replaces arrays wholesale, overwriting concurrent additions by other clients            | Use RFC 6902 JSON Patch with targeted array operations plus a `test` op (or HTTP `If-Match` ETags)               |
| Partial state corruption on invalid multi-step patch   | Applying JSON Patch operations in-place without transactional rollback on failure                | Apply RFC 6902 patches to a cloned document or inside a transaction so any failed `op` aborts the entire `PATCH` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6902: JavaScript Object Notation (JSON) Patch -- RFC Editor](https://www.rfc-editor.org/info/rfc6902/)
- [RFC 7396: JSON Merge Patch -- RFC Editor](https://www.rfc-editor.org/info/rfc7396/)
