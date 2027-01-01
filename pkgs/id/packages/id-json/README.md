# id-json

Pure, zero-dependency JSON checking and pretty printing (RFC 8259) for Roc apps that show JSON to people.

| Function                                                           | What it does                                                                                                                                                           |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `JsonText.format : Str -> Try(List(Str), { at : U64, why : Str })` | The document with two-space indents, laid out like `JSON.stringify(value, null, 2)`, or the first error and its position in UTF-8 bytes from 1                         |
| `JsonText.compact : Str -> Try(Str, { at : U64, why : Str })`      | The document in compact single-line form with insignificant whitespace removed and token spelling preserved, or the first error and its position in UTF-8 bytes from 1 |
| `JsonText.is_valid : Str -> Bool`                                  | `Bool.True` when the input is a valid RFC 8259 JSON document                                                                                                           |
| `JsonText.is_object : Str -> Bool`                                 | `Bool.True` when the input is a valid JSON document whose root value is an object                                                                                      |
| `JsonText.is_array : Str -> Bool`                                  | `Bool.True` when the input is a valid JSON document whose root value is an array                                                                                       |
| `JsonText.is_string : Str -> Bool`                                 | `Bool.True` when the input is a valid JSON document whose root value is a string                                                                                       |
| `JsonText.is_null : Str -> Bool`                                   | `Bool.True` when the input is a valid JSON document whose root value is `null`                                                                                         |
| `JsonText.is_bool : Str -> Bool`                                   | `Bool.True` when the input is a valid JSON document whose root value is `true` or `false`                                                                              |
| `JsonText.members : Str -> List({ key : Str, value : Str })`       | The top-level members of an object, each value as its exact JSON text; empty when the text is not a valid object                                                       |
| `JsonText.member : Str, Str -> Try(Str, [NotFound])`               | The exact JSON value text of the first top-level member matching decoded key `name` in a valid object, or `Err(NotFound)`                                              |
| `JsonText.has_member : Str, Str -> Bool`                           | `Bool.True` when the input is a valid JSON object containing top-level decoded key `name`                                                                              |
| `JsonText.member_plain : Str, Str -> Try(Str, [NotFound])`         | Look up the first top-level member matching decoded key `name` and decode JSON string escapes via `plain`; non-string values are returned verbatim                     |
| `JsonText.keys : Str -> List(Str)`                                 | Top-level decoded keys of a valid JSON object in source order, or `[]` when the input is not a valid object                                                            |
| `JsonText.member_count : Str -> Try(U64, [NotAnObject])`           | Count top-level members in a valid JSON object, or `Err(NotAnObject)`                                                                                                  |
| `JsonText.elements : Str -> List(Str)`                             | Top-level elements of a valid JSON array, each as its exact JSON text, or `[]` when the input is not a valid array                                                     |
| `JsonText.element : Str, U64 -> Try(Str, [NotFound])`              | Look up the `index`-th top-level element of a valid JSON array as its exact JSON value text, or `Err(NotFound)`                                                        |
| `JsonText.element_plain : Str, U64 -> Try(Str, [NotFound])`        | Look up the `index`-th top-level element of a valid JSON array and decode JSON string escapes via `plain`; non-string values are returned verbatim                     |
| `JsonText.element_count : Str -> Try(U64, [NotAnArray])`           | Count top-level elements in a valid JSON array, or `Err(NotAnArray)`                                                                                                   |
| `JsonText.get_path : Str, List(Str) -> Try(Str, [NotFound])`       | Walk nested JSON objects by a sequence of decoded keys, returning exact JSON value text at the leaf (or the validated root when `path` is empty)                       |
| `JsonText.get_path_plain : Str, List(Str) -> Try(Str, [NotFound])` | Walk nested JSON objects via `get_path` and decode JSON string escapes via `plain`; non-string values are returned verbatim                                            |
| `JsonText.has_path : Str, List(Str) -> Bool`                       | `Bool.True` when the input is valid JSON and every key in `path` resolves via `get_path`                                                                               |
| `JsonText.plain : Str -> Str`                                      | A JSON string token without its quotes and with its escapes decoded; non-string tokens are returned as written                                                         |
| `JsonText.quote : Str -> Str`                                      | Encode a Roc string as an RFC 8259 JSON string token with surrounding double quotes and control characters escaped                                                     |

It checks and reformats tokens without building a value tree, so numbers and strings keep their exact spelling and nothing is rounded. Run the expects with `roc test packages/id-json/package.roc`.

Run `roc test packages/id-json/tests/package.roc` for `Consumer` and
`JsonBoundary1629z`. The tests check that decoded strings and object keys
combine UTF-16 escape pairs while formatting preserves the original escape
spelling and lone surrogates decode to U+FFFD.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
