# ID text tools

`AsciiWords.split(text, max_bytes)` returns lowercase ASCII words;
`AsciiWords.slug(text, max_bytes)` joins them with hyphens. Split on
non-ASCII-alphanumeric bytes and before case changes such as
`helloWorld` or `HTTPServer2Mode` (which becomes `http-server2-mode`).
Repeated separators never create empty words. All separators yield an
empty slug.

The input budget counts UTF-8 bytes, including ignored characters, and is
capped at 4,096 bytes. Non-ASCII letters are not transliterated or preserved;
use a different tokenizer for multilingual identifiers. This helper does
not ensure uniqueness, check reserved names, or escape URL path syntax for a
host. Existing app behavior is unchanged until migration.

`EditSpan.between(old, new)` identifies a single replacement by returning
a shared start byte and exclusive ends in each input. The unchanged
prefix and suffix meet UTF-8 scalar boundaries. For identical strings
all three offsets are at the end. This is useful for previews and
single-span edits, not a shortest edit script or grapheme-aware cursor
operation. Each input is limited to 4,096 UTF-8 bytes.

AsciiWords.convert(text, max_bytes, style) supports Kebab, Snake, Dot,
Camel, Pascal, Title and Constant. All styles share the same tokenizer
and byte budget. HTTPServer2Mode becomes httpServer2Mode in Camel and
HTTP_SERVER2_MODE in Constant. Empty input yields empty output. Digits
remain in their existing words without adding identifier prefixes.

`EditSpan.prefix_boundary(text, budget)` returns the exclusive UTF-8 byte
offset of the longest prefix that fits the budget without splitting a
Unicode scalar. It clips budgets above the input length, accepts zero,
and rejects inputs bigger than 4,096 bytes. Combining marks and joined
emoji can still span several scalars; this is not grapheme-aware.

`EditSpan.suffix_boundary(text, budget)` returns the inclusive byte
offset of the longest complete-scalar suffix, for previews that keep the
latest text. A zero budget returns the input length; a budget at least
as large as the input returns zero. The 4,096-byte input cap and
scalar-not-grapheme semantics match `prefix_boundary`.

`EditSpan.contained_window(text, lo, hi)` finds the largest whole-scalar
slice contained within the requested half-open UTF-8 byte range. For
`aé🙂z`, a request for `[2, 7)` returns `[3, 7)` (the emoji); a
request for `[2, 4)` returns `Empty`. Reversed and out-of-bounds ranges
return `InvalidRange`. Inputs over 4,096 bytes return `TooManyBytes`.
Use this when a preview must not read outside its requested range. This
does not combine graphemes or provide a host data-access boundary.

`EditSpan.replace_range(text, lo, hi, replacement)` applies an exact
half-open scalar-aligned UTF-8 replacement. An empty range inserts text;
an empty replacement deletes it. Inputs and output must each fit 4,096
bytes. Ranges splitting a scalar are refused rather than rounded. This
does not enforce grapheme boundaries or merge concurrent edits.

`EditSpan.slice_exact(text, start, stop)` reads a half-open byte slice
using the same 4,096-byte limit and scalar-boundary checks as
`replace_range`. An empty slice is allowed at a valid boundary. Unlike
`contained_window`, it refuses split scalars rather than rounding
endpoints inward.

### Record and reverse one edit

For a change from `xéz` to `x🙂z`, `between` reports start 1,
old end 3, and new end 5. The endpoints differ because the replaced
scalars occupy two and four UTF-8 bytes, respectively.

- Save `slice_exact(old, 1, 3)` as the undo text and
  `slice_exact(new, 1, 5)` as the redo text.
- Apply redo with `replace_range(old, 1, 3, redo_text)`. Apply undo
  to the new text with `replace_range(new, 1, 5, undo_text)`.
- Pair the stored ranges with the corresponding text revisions.
  If another edit intervenes, an offset can remain scalar-aligned
  but refer to different text. Reject a stale base or use an
  editor-specific rebase before applying the span.

These offsets are UTF-8 bytes, not JavaScript string indexes or
visual cursor positions.

`AsciiWords.slug_preview(text, input_budget, output_budget)` keeps the
longest prefix of whole words whose hyphenated form fits. For
`HTTPServer2Mode`, an output budget of 12 yields `http-server2` and
one omitted word. It stops at the first nonfitting word rather than
skipping ahead. A zero output budget still validates the whole input.
This is a preview, not a uniqueness or reserved-name check.

Use `EditSpan.utf16_to_byte` before passing browser selection offsets
to byte-based edit helpers. Use `byte_to_utf16` to return positions
to the browser. For `aé🙂z`, the byte boundaries 0, 1, 3, 7, 8 map to
UTF-16 positions 0, 1, 2, 4, 5. UTF-16 position 3 is inside a
surrogate pair and is rejected. The 4,096-byte input limit applies;
neither conversion tries to detect visual grapheme boundaries.

`EditSpan.utf16_range_to_bytes(text, lo, hi)` converts a half-open
browser selection in one forward scan. In `aé🙂z`, a UTF-16 selection
`[2, 4)` becomes byte range `[3, 7)`. For an insertion at a valid
cursor, equal endpoints return an empty byte range. Reverse selections,
out-of-range endpoints, and split surrogate pairs return errors instead
of rounding or clamping the request.

### Replace a browser selection and restore the cursor

Using the exact editor text revision `aé🙂z`, convert the UTF-16
selection `[2, 4)` to byte range `[3, 7)`, then replace that range
with `€`. This produces `aé€z`.

To put the cursor after the replacement, add its three UTF-8 bytes to
the original byte start (giving byte offset 6) and call
`byte_to_utf16` on the **new** string. It returns position 3. Do not
reuse the old UTF-16 stop: the replacement occupies one code unit
while the emoji occupied two. If the text revision changed between
selection and edit, reject it or use an editor-specific rebase.

### Exported API and nominal types

- **`AsciiWords`**:
  - Nominal types: `Style` (`Kebab`, `Snake`, `Dot`, `Camel`, `Pascal`, `Title`, `Constant`), `SlugPreview` (`{ slug, omitted_words }`).
  - Tokenization, formatting, & inspection: `split`, `slug`, `slug_preview`, `format_words`, `convert`, `join`, `word_count`.
  - Case & identifier predicates (bounded by `max_bytes`): `is_ascii_identifier`, `is_kebab_case`, `is_snake_case`, `is_constant_case`, `is_camel_case`, `is_pascal_case`, `is_dot_case`, `is_title_case`.
- **`EditSpan`**:
  - Nominal types: `Span` (`{ start, old_end, new_end }`), `Failure` (`TooManyBytes`), `ByteRange` (`{ start, stop }`), `Window` (`Empty`, `Bytes(ByteRange)`), `WindowFailure` (`TooManyBytes`, `InvalidRange`), `ReplaceFailure` (`TooManyBytes`, `InvalidRange`, `SplitScalar`).
  - Constants & span/boundary helpers: `max_bytes` (`4096`), `is_empty`, `old_len`, `new_len`, `deleted_bytes` (`Span -> U64`), `inserted_bytes` (`Span -> U64`), `net_byte_delta` (`Span -> I64`, `inserted_bytes - deleted_bytes`), `map_offset` (translate a byte offset in `old` into `new`), `is_boundary`, `prefix_boundary`, `suffix_boundary`, `contained_window`, `snap_window` (smallest enclosing whole-scalar byte range), `between`, `apply_span` (reconstruct `new` from `old` via a `between` span), `invert` (symmetric undo span from an applied span and its original slice; applying it to `new` with `old` as source restores `old`), `replace_range`, `slice_exact`.
  - UTF-16 bridge helpers: `byte_to_utf16`, `utf16_to_byte`, `utf16_range_to_bytes`, `byte_range_to_utf16`, `utf16_len`.

### Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: `package [AsciiWords, EditSpan] {}`.
- **Unexposed sibling module in directory**: `LineWrap.roc` defines pure column-budget line-wrapping helpers (`Step`, `fits_width`, `clamp_column`, `remaining_columns`, `line_count_for_len`, `can_append_word`, `next_column_after_word`, `pad_columns`), but is not currently listed in `package.roc` and cannot be imported via `text.LineWrap` until exported.
- **Test entry list (`tests/package.roc`)**: `package [Consumer] { text: "../package.roc" }`. Additional test module `tests/TextToolsBoundary1533z.roc` exists in `tests/` but is not yet listed in `tests/package.roc`.
