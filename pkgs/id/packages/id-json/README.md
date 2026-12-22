# id-json

Pure, zero-dependency JSON checking and pretty printing (RFC 8259) for Roc apps that show JSON to people.

| Function | What it does |
| --- | --- |
| `JsonText.format : Str -> Try(List(Str), { at : U64, why : Str })` | The document with two-space indents, laid out like `JSON.stringify(value, null, 2)`, or the first error and its position in UTF-8 bytes from 1 |
| `JsonText.members : Str -> List({ key : Str, value : Str })` | The top-level members of an object, each value as its exact JSON text; empty when the text is not a valid object |
| `JsonText.plain : Str -> Str` | A JSON string token without its quotes and with its escapes decoded |
| `JsonText.is_valid : Str -> Bool` | `Bool.True` when the text is a valid RFC 8259 JSON document |
| `JsonText.compact : Str -> Try(Str, { at : U64, why : Str })` | The document in compact single-line form with insignificant whitespace removed and exact token spellings preserved, or the first error and its 1-based UTF-8 byte position |
| `JsonText.member : Str, Str -> Try(Str, [NotFound])` | The exact JSON value text of the first top-level member matching decoded key `name` in a valid object, or `Err(NotFound)` |

It checks and reformats tokens without building a value tree, so numbers and strings keep their exact spelling and nothing is rounded. Run the expects with `roc test packages/id-json/package.roc`.

The consumer witness (`roc test packages/id-json/tests/package.roc`) checks
that decoded strings and object keys combine UTF-16 escape pairs, while
formatting still preserves the original escape spelling. Lone surrogates
decode to U+FFFD.
