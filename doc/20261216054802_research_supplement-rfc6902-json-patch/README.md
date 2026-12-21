# Research Supplement: RFC 6902 JavaScript Object Notation (JSON) Patch (C313-C315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track C (`C313`-`C315`)
- **Batch / Seat**: `21513-b237` (`offset-producer-seat`)
- **Primary Sources**:
  - RFC 6902: JavaScript Object Notation (JSON) Patch: https://www.rfc-editor.org/info/rfc6902/
  - JSON Patch Operations and Best Practices Reference: https://jsonlint.com/json-patch

## 1. Document Structure and Media Type

RFC 6902 defines a JSON document structure (`application/json-patch+json`) representing an ordered sequence of operations to apply to a target JSON document, commonly used with HTTP `PATCH`. Each element of the top-level JSON array is an operation object containing an `"op"` member, a JSON Pointer (RFC 6901) `"path"` member, and operation-specific members (`"value"` or `"from"`).

Operations are evaluated **sequentially**: each operation transforms the document produced by the preceding operation. Target locations use JSON Pointer syntax where `~` is escaped as `~0` and `/` is escaped as `~1`.

## 2. The Six Standard Operations

1. **`add`** (`path`, `value`): Creates or replaces an object member, inserts an element into an array at the specified index (shifting later elements right), or appends to an array using the `-` token. Parent containers must already exist.
2. **`remove`** (`path`): Deletes an existing object member or array element (shifting higher-index array elements left). The target location MUST exist.
3. **`replace`** (`path`, `value`): Replaces an existing value at `path`; functionally equivalent to `remove` followed by `add` at the same location. The target location MUST exist.
4. **`move`** (`from`, `path`): Removes the value at `from` and adds it at `path`. The `from` location MUST exist and MUST NOT be a proper prefix of `path` (a value cannot be moved into its own descendant).
5. **`copy`** (`from`, `path`): Copies the value at `from` to `path` as a logically independent value. The `from` location MUST exist.
6. **`test`** (`path`, `value`): Asserts deep equality between the value at `path` and `value` (providing optimistic concurrency preconditions inside the patch itself).

## 3. Atomic Error Handling vs. Merge Patch (RFC 7396)

- **All-or-nothing evaluation**: If any operation fails (including a `test` mismatch or missing `remove`/`replace` target), evaluation of the entire patch document MUST terminate in error, and the target resource MUST NOT be left in a partially modified state.
- **Comparison with RFC 7396 JSON Merge Patch**: Unlike RFC 7396 (`application/merge-patch+json`), where `null` means delete and arrays can only be replaced wholesale, RFC 6902 supports explicit `null` values, indexed array insertion/removal, and conditional `test` guards at the cost of greater verbosity.

## 4. Spec-Gen Design Implications

1. **Path-level authorization and limits**: API specs accepting `application/json-patch+json` should define maximum operation counts, pointer depth limits, and allowlisted mutable paths (blocking prototype-pollution keys and read-only fields).
2. **Post-patch schema validation**: Always validate the fully patched candidate document against the resource schema before committing the transaction.
3. **Optimistic locking**: Combine `test` operations or HTTP `If-Match` ETags when concurrent writers can mutate array indices between read and patch submission.
