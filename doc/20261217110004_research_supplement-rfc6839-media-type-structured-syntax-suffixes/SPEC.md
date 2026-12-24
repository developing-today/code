# HTTP Content-Type Dispatch: Structured Suffix Fallback (RFC 6839)

Follow-up to issue #27240, beside the RFC 6839 research supplement
in this directory. Normative dispatch rules for HTTP handlers in
this repo that route on Content-Type. It changes no behaviour by
itself; handlers are reviewed against it.

## 1. Matching order

- M1. Exact subtype match first. `application/problem+json` is
  dispatched to the problem-details handler if one exists, never
  to a generic JSON handler that would drop the problem semantics.
- M2. Structured suffix fallback second, and only for generic
  syntax processing: parsing, inspection, pretty-printing,
  transcoding. A `+json` suffix licenses "this is JSON syntax",
  nothing more. It does not license the schema, defaults, or
  trust level of any specific `+json` subtype.
- M3. Suffix fallback never bypasses subtype validation. If a
  handler accepts `application/vnd.example.record+json`, it
  validates the record schema regardless of how the payload was
  routed to it; a payload that arrived via generic `+json`
  fallback and fails schema validation is rejected, not processed
  as untyped JSON by a handler that expected a record.
- M4. Unknown subtype with a known suffix, where no handler claims
  the subtype: generic processing is allowed only in explicitly
  generic contexts (debugging views, content inspection, storage
  with later typed retrieval). In a typed API, an unclaimed
  subtype is 415 Unsupported Media Type even if its suffix is
  familiar; silently treating `application/vnd.other+json` as the
  API's own JSON type is how versioning and auth assumptions leak.
- M5. Unknown suffix, or no suffix: the payload is opaque bytes.
  No sniffing the body to guess a syntax the sender did not
  declare; content sniffing overrides the sender's stated type
  and has a long history of turning uploads into active content.

## 2. Parsing the header itself

- M6. Media type and subtype are case-insensitive and compared
  lowercased; parameters are parsed, not string-matched, so
  `application/json; charset=utf-8` and `application/json` route
  identically while a `charset` the handler cannot honour is an
  explicit rejection, not silent mojibake.
- M7. The suffix is the part after the final `+` in the subtype.
  A subtype with multiple `+` signs has exactly one suffix (the
  last); earlier `+` segments are part of the subtype name and
  confer no processing rights.
- M8. Malformed Content-Type (missing slash, empty subtype,
  control characters, duplicated header with differing values) is
  rejected as a bad request. Never fall back to a default type:
  a guessed type is an attacker-chosen type.

## 3. Decompression and nesting bounds

Suffix payloads inherit the generic syntax's hazards. These bounds
apply uniformly, whether the payload arrived by exact match or by
suffix fallback; a bound that only applies on one path is a bypass.

- M9. `+zip` and any compression content-encoding: bound total
  decompressed size, per-entry size, entry count, and compression
  ratio before extraction, and stream with a hard stop rather
  than extracting then measuring. Zip entries with absolute paths
  or `..` components are rejected, never sanitized into place.
- M10. Nested containers (zip inside zip, JSON string containing
  encoded JSON/zip) count against one shared depth and size
  budget for the whole request, not a fresh budget per layer.
- M11. `+json` and other text syntaxes: bound body size before
  parse, bound nesting depth during parse (deeply nested arrays
  are a stack-exhaustion vector in recursive parsers), and bound
  total node/string count where the parser materializes a tree.
- M12. `+xml`-family payloads: DTDs and external entities are
  disabled at the parser, not filtered after expansion. Entity
  expansion limits are part of the same budget as M10.
- M13. Bounds failures are 413 (size) or 400 (structure) with no
  partial processing: a handler never acts on the prefix of a
  payload that exceeded a bound partway through.

## 4. Response side

- M14. Handlers emit the specific subtype they produced
  (`application/problem+json`, not `application/json`) so the
  receiver's M1 exact match can work. Downgrading the emitted
  type to the generic syntax discards information the receiver
  is entitled to.
- M15. Emitted Content-Type is set by the handler from a fixed
  set, never reflected from request headers or user input;
  reflection plus sniffing (M5) is stored-content-type confusion.

## 5. Audit note (2026-12-24)

The repo emits `application/problem+json` from the RFC 9457 mapper
(`scripts/rfc9457_problem.py`) and consumes JSON across many
workers; no central Content-Type dispatcher exists to patch, so
this spec is the review standard for handlers as they are touched,
not a claim that every handler already conforms. The two rules
most worth checking on contact are M4 (typed APIs accepting
unclaimed `+json` subtypes as their own) and M9/M10 (uniform
decompression budgets), since both fail silently until abused.

Refs #27240
Refs #21513
Refs #18437
Refs #20785
