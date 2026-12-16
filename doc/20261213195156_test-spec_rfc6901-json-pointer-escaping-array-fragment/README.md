# RFC 6901 JSON Pointer — Escaping & Array Fragment Test Specification

Test specification for implementations of JSON Pointer (RFC 6901):
property-based parser/evaluator tests covering the reference-token
unescaping order (`~1` → `/` **before** `~0` → `~`), the `-` append-only
array token, and URI fragment percent-decoding before pointer evaluation.
Every rule below is stated as a testable vector: an implementation that
disagrees with a vector is non-conformant, and the vector says which
section of the RFC decides it.

Filed for developing-today/code#25161 (batch 21513-b122, Track C follow-up;
refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc6901-json-pointer-escaping-array-fragment-21513-b122-v1.

## 1. The three rules under test

1. **Unescaping order (RFC 6901 §3).** Evaluation of a reference token
   first transforms `~1` to `/`, then `~0` to `~`. The order is load
   bearing: the token `~01` must evaluate to the key `~1`, **not** to
   `/`. Reversing the order (or unescaping in a single left-to-right pass
   that re-scans replacements) turns `~01` into `/` and silently reads
   the wrong key.
2. **The `-` array token (RFC 6901 §4).** The token `-` refers to the
   (nonexistent) member **after** the last array element. It is valid
   only as an append target for operations that add values (e.g. JSON
   Patch `add`, RFC 6902). Reading through `-`, or using it with
   `remove`/`replace`/`test`, is an error — it must never be treated as
   an alias for the last element or for index 0.
3. **URI fragment form (RFC 6901 §6).** A pointer in a URI fragment is
   the pointer string **percent-encoded** as UTF-8. Decoding order is
   fixed: percent-decode the fragment first, yielding the pointer string;
   only then split on `/` and unescape `~` sequences per token. A literal
   `%2F` inside a fragment decodes to `/` and therefore **is** a token
   separator after decoding — implementations must not try to protect it;
   conversely a key containing a real `/` is addressed in fragment form
   as `~1` (percent-encoded as needed), never as a bare `/`.

## 2. Fixed conformance vectors

Document under test (RFC 6901 §5 example):

```json
{
  "foo": ["bar", "baz"],
  "": 0,
  "a/b": 1,
  "c%d": 2,
  "e^f": 3,
  "g|h": 4,
  "i\\j": 5,
  "k\"l": 6,
  " ": 7,
  "m~n": 8
}
```

| Pointer (string form) | Fragment form | Expected result    |
| --------------------- | ------------- | ------------------ |
| `` (empty)            | `#`           | the whole document |
| `/foo`                | `#/foo`       | `["bar", "baz"]`   |
| `/foo/0`              | `#/foo/0`     | `"bar"`            |
| `/`                   | `#/`          | `0`                |
| `/a~1b`               | `#/a~1b`      | `1`                |
| `/c%d`                | `#/c%25d`     | `2`                |
| `/e^f`                | `#/e%5Ef`     | `3`                |
| `/g\|h`               | `#/g%7Ch`     | `4`                |
| `/i\j`                | `#/i%5Cj`     | `5`                |
| `/k"l`                | `#/k%22l`     | `6`                |
| `/ `                  | `#/%20`       | `7`                |
| `/m~0n`               | `#/m~0n`      | `8`                |

Order-critical vectors (the point of this spec):

| Pointer                                      | Must resolve to            | Must NOT resolve to |
| -------------------------------------------- | -------------------------- | ------------------- |
| `/m~01n` against `{"m~1n": "A", "m/n": "B"}` | `"A"` (token `~01` → `~1`) | `"B"`               |
| `/a~01b` against `{"a~1b": 1, "a/b": 2}`     | `1`                        | `2`                 |
| `/~0~1` against `{"~/": 3}`                  | `3`                        | error               |

Malformed-pointer vectors — all must be errors, never silent coercions:

| Pointer                                   | Why it errors                                                                                                       |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `/a~2b`                                   | `~` not followed by `0` or `1` (§3: the string is invalid)                                                          |
| `/a~`                                     | trailing `~` with no digit                                                                                          |
| `foo`                                     | non-empty pointer not starting with `/`                                                                             |
| `/foo/-` (read)                           | `-` names no existing element (§4)                                                                                  |
| `/foo/01`                                 | array index with a leading zero is not a valid index token for arrays (§4 ABNF: `0` or digits without leading zero) |
| `/foo/3` against a 2-element array (read) | index out of bounds                                                                                                 |

Append-semantics vectors (write operations, RFC 6902 `add`):

| Operation              | Document                  | Result                                                 |
| ---------------------- | ------------------------- | ------------------------------------------------------ |
| add `/foo/-` = `"qux"` | `{"foo": ["bar", "baz"]}` | `{"foo": ["bar", "baz", "qux"]}`                       |
| add `/foo/1` = `"qux"` | same                      | `{"foo": ["bar", "qux", "baz"]}` (insert, not replace) |
| remove `/foo/-`        | any                       | error                                                  |
| replace `/foo/-`       | any                       | error                                                  |

## 3. Property-based tests (the deliverable this issue asks for)

Generators: random JSON documents (keys drawn from an alphabet biased
toward the hostile characters `/ ~ % # " \ ^ |`, space, empty string, and
multi-byte UTF-8), and random valid key paths into those documents.

- **P1 — Round-trip escaping.** For every key `k` in a generated document,
  `escape(k)` (replace `~` → `~0` first, then `/` → `~1`) embedded as a
  token in a pointer must evaluate back to exactly the value at `k`.
  Escaping in the opposite order is the dual bug to §1 rule 1 and this
  property catches both.
- **P2 — Unescape is a left inverse of escape, never of anything else.**
  For random strings `s` over the hostile alphabet,
  `unescape(escape(s)) == s`. Additionally, for random strings containing
  `~` not produced by `escape`, evaluation must either error (per the
  malformed table) or match a reference implementation — never diverge
  silently.
- **P3 — Fragment round-trip.** For every valid pointer `p`,
  `evaluate(percent_decode(fragment_encode(p))) == evaluate(p)`, with
  fragment encoding = UTF-8 percent-encoding of the pointer string.
  Include keys containing literal `%`, `#`, and non-ASCII characters.
- **P4 — Append monotonicity.** For a generated array `a` and value `v`,
  `add(a, "-", v)` yields `a ++ [v]` and leaves every pre-existing index
  reading unchanged; repeated appends preserve insertion order.
- **P5 — No cross-key bleed.** For documents containing both `a~1b`-style
  and `a/b`-style keys (the order-critical table, generated), evaluation
  of each key's pointer returns that key's value in 100% of cases. This
  is P1 specialized to the collision pair that the unescaping order
  exists to disambiguate.
- **P6 — Error totality.** Fuzz pointer strings (random bytes decoded as
  UTF-8 with replacement): evaluation must terminate with a value or a
  typed error, never panic, hang, or index out of bounds in the host
  language.

## 4. Implementation notes for the test author

- The reference oracle for P2/P6 divergence checks is a second,
  independent implementation (or the RFC vectors in §2) — never the code
  under test comparing against itself.
- Shrinking must preserve the hostile characters: configure the shrinker
  to try removing other characters before touching `~`, `/`, `%`.
- Every property failure found in the wild becomes a fixed vector in §2's
  tables before the fix lands, so the regression outlives the fuzzer seed.

## 5. Acceptance checklist for this issue

- [ ] §2 fixed vectors implemented as unit tests, all passing.
- [ ] P1–P6 implemented as property tests with the hostile alphabet.
- [ ] `-` covered for read (error), add (append), remove/replace (error).
- [ ] Fragment-form vectors include `%25`, `%5E`, `%7C`, `%5C`, `%22`,
      `%20` decodings from the RFC example table.
- [ ] Order-critical vectors (`~01` family) present and passing.
