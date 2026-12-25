# Research Supplement: RFC 7396 -- JSON Merge Patch

- **Batch**: `21513-b235` | **Track**: `C` (`C310`-`C312`)
- **Primary Source**: [RFC 7396: JSON Merge Patch](https://www.rfc-editor.org/info/rfc7396/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. C310 -- Recursive Merge Algorithm and Media Type

RFC 7396 defines a compact, declarative partial-update format for JSON documents paired with HTTP `PATCH` via media type `application/merge-patch+json`.

- **Core `MergePatch(Target, Patch)` Rules**:
  1. If `Patch` is **not a JSON object** (primitive, array, or `null`), `Patch` replaces `Target` entirely (for example, a top-level `null` patch turns `Target` into `null`).
  2. If `Patch` **is a JSON object** and `Target` is not an object, `Target` is first replaced with an empty object `{}` before merging keys (so applying `{}` to `1` yields `{}`).
  3. For every `(Name, Value)` pair in `Patch`:
     - If `Value` is `null`, remove member `Name` from `Target` if present.
     - Otherwise, set `Target[Name] = MergePatch(Target[Name], Value)` recursively.
  4. Any member in `Target` omitted from `Patch` remains unchanged; an empty object `{}` patch is a no-op on an object target.

## 2. C311 -- Expressive Limits: `null` Semantics and Atomic Arrays

- **Cannot Set a Member to Explicit `null`**: Because `null` inside a patch object unambiguously signals member deletion, RFC 7396 cannot distinguish between "delete key `k`" and "set key `k` to JSON `null`". Applying `{"a": null}` to `{"a": 1}` produces `{}`.
- **Nested Empty-Object Creation**: A nested `null` deletes only the leaf member and does **not** prevent creation of enclosing parent objects: applying `{"a": {"b": null}}` to `{}` produces `{"a": {}}` (RFC 7396 Appendix A test case 15).
- **Whole-Array Replacement**: Arrays are treated as atomic values, never merged element-by-element or by index. Updating a single array element requires sending the entire replacement array -- or using RFC 6902 JSON Patch (`application/json-patch+json`) instead.

## 3. C312 -- Trade-Offs vs. JSON Patch and Spec-Gen Invariants

- **When to Choose RFC 7396 vs. RFC 6902**: JSON Merge Patch excels for declarative configuration overrides and partial object updates where keys never need explicit `null` values and array updates are rare; RFC 6902 JSON Patch is required whenever explicit `null` assignment, indexed array edits, atomic `test` preconditions, or `move`/`copy` operations are needed.
- **Spec-Gen Invariants**: Any API schema or serializer/deserializer implementing `application/merge-patch+json` MUST verify: (1) non-object `Patch` replaces `Target` wholesale, (2) `null` object member values strictly delete keys rather than storing `null`, (3) nested `{"a": {"b": null}}` creates `"a": {}` when `"a"` was absent, and (4) schemas that require nullable fields explicitly disallow RFC 7396 or document the deletion constraint.
