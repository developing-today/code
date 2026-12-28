# Research Supplement: RFC 6901 -- JSON Pointer Escaping, Array Tokens & URI Fragments

- **Batch**: `21513-b122` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C160`-`C162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes JSON Pointer ABNF syntax, reference-token unescaping order, array indexing semantics, and URI fragment identifier representation from [RFC 6901: JavaScript Object Notation (JSON) Pointer](https://www.rfc-editor.org/info/rfc6901/) ([full text](https://www.rfc-editor.org/rfc/rfc6901.txt)).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Syntax & Mandatory Unescaping Order (`~1` Before `~0`)

- **Root vs. Empty Key**: An empty string `""` references the **entire root document**, whereas `"/"` references the object member whose key is the empty string `""`. Every non-empty JSON Pointer MUST begin with `'/'` (`%x2F`), separating zero or more reference tokens.
- **Character Escaping**: Within a reference token, `'~'` is encoded as `~0` and `'/'` is encoded as `~1` (any other `~` sequence is a syntax error).
- **Critical Evaluation Order**: When decoding a reference token, an implementation **MUST** replace `~1` with `'/'` **first**, and then replace `~0` with `'~'`. Reversing the order incorrectly turns `~01` (which represents literal `~1`) into `'/'`.
- **Array Indexing & `'-'`**: Array index tokens MUST be `"0"` or digits with no leading zeros (`%x31-39 *(%x30-39)`). The single-character token `"-"` references the nonexistent element after the last array element (used by RFC 6902 JSON Patch `add` to append, and an error if dereferenced for reading).

### 2.2 URI Fragment Representation & Security Notes

- **URI Fragment Encoding (Section 6)**: A JSON Pointer can be embedded in a URI fragment by prefixing `#` and UTF-8 percent-encoding characters disallowed in RFC 3986 fragments (e.g., `#/c%25d` for key `c%d`, `#/%20` for `" "`). Notably, RFC 6901 explicitly warns that **`application/json` does NOT register JSON Pointer as its fragment identifier syntax**; a media type must opt in explicitly.
- **Embedded `U+0000` (NUL)**: JSON Pointers are defined over Unicode characters (not bytes) and can legally contain `U+0000`, requiring care in C/FFI parsers that treat NUL as a string terminator.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                               | Guardrail                                                                                                   |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Silent key corruption on keys containing literal `~1` | Replacing `~0 -> ~` before `~1 -> /` during token decoding                               | Always decode `~1 -> /` strictly before `~0 -> ~` (and encode `~ -> ~0` before `/ -> ~1`)                   |
| Array index ambiguity or out-of-bounds panic          | Accepting leading zeros (`"01"`) or negative numbers as valid JSON Pointer array indices | Enforce strict RFC 6901 array-index grammar (`0` or `[1-9][0-9]*`) and treat `"-"` as nonexistent on lookup |
| Truncated pointers across C/FFI boundaries            | Passing JSON Pointer strings containing `U+0000` to NUL-terminated C string APIs         | Always track explicit byte lengths alongside pointer strings when crossing FFI boundaries                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6901: JavaScript Object Notation (JSON) Pointer -- RFC Editor](https://www.rfc-editor.org/info/rfc6901/)
- [RFC 6901 Full Specification Text -- RFC Editor](https://www.rfc-editor.org/rfc/rfc6901.txt)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent key corruption on keys containing literal `~1` | Replacing `~0 -> ~` before `~1 -> /` during token decoding | Always decode `~1 -> /` strictly before `~0 -> ~` (and encode `~ -> ~0` before `/ -> ~1`) |
  | Array index ambiguity or out-of-bounds panic | Accepting leading zeros (`"01"`) or negative numbers as valid JSON Pointer array indices | Enforce strict RFC 6901 array-index grammar (`0` or `[1-9][0-9]*`) and treat `"-"` as nonexistent on lookup |
  | Truncated pointers across C/FFI boundaries | Passing JSON Pointer strings containing `U+0000` to NUL-terminated C string APIs | Always track explicit byte lengths alongside pointer strings when crossing FFI boundaries |
