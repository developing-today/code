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
