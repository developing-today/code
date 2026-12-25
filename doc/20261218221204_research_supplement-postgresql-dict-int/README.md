# Research Supplement: PostgreSQL `dict_int` -- Integer Full-Text Search Dictionary

- **Batch**: `21513-b366` (`code-producer-seat`)
- **Track / Cells**: Track H (`H484`-`H486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.12. dict_int -- example full-text search dictionary for integers_ -- https://www.postgresql.org/docs/current/dict-int.html

## 1. Purpose and Text Search Dictionary Template (H484)

`dict_int` is a built-in PostgreSQL contrib extension (`CREATE EXTENSION dict_int;`) that installs the `intdict_template` text search template and a default `intdict` dictionary to control how signed and unsigned integer tokens are indexed in `tsvector` documents:

- **Index Bloat Mitigation**: Unbounded numeric identifiers (timestamps, UUID fragments, order IDs) dramatically expand the unique lexeme count in GIN/GiST full-text indexes and degrade search selectivity. `dict_int` caps or filters integer lexemes before index insertion.
- **Configuration Parameters (`ALTER TEXT SEARCH DICTIONARY`)**:
  1. `MAXLEN` (integer, default `6`): Maximum number of digits retained in an integer lexeme.
  2. `REJECTLONG` (boolean, default `false`): When `false`, integers longer than `MAXLEN` are truncated to the first `MAXLEN` digits; when `true`, overlength integers are discarded as stop words (empty lexeme array `{}`).
  3. `ABSVAL` (boolean, default `false`): When `true`, leading `+` or `-` signs are stripped before measuring length and emitting the lexeme.

## 2. Lexization Order of Operations and Pipeline Placement (H485)

- **Exact Evaluation Semantics**:
  - `ts_lexize('intdict', '12345678')` with defaults (`MAXLEN=6, REJECTLONG=false`) returns `{'123456'}`.
  - With `MAXLEN=4, REJECTLONG=true`, `ts_lexize('intdict', '12345')` returns `{}` (recognized and discarded as a stop word, preventing fallback to downstream dictionaries in the text search configuration).
  - With `ABSVAL=true`, `-1234` normalizes to `1234` prior to the `MAXLEN` check, so the sign character does not consume a digit slot.
- **Mapping in Text Search Configurations**: Operators bind `intdict` to parser token types `int` and `uint` via `ALTER TEXT SEARCH CONFIGURATION ... ALTER MAPPING FOR int, uint WITH intdict;`, ensuring queries and indexed documents share identical normalization.

## 3. Spec-Gen Invariants and Test Targets (H486)

- **`dict_int` Lexizer Test Targets**:
  1. Verify default `intdict` truncates `12345678` to `{123456}` and preserves integers of length `<= 6` verbatim.
  2. Verify `REJECTLONG = true` returns an empty stop-word array `{}` (not `NULL`) for inputs exceeding `MAXLEN`, stopping further dictionary fallback.
  3. Verify `ABSVAL = true` strips leading `+` and `-` before applying `MAXLEN`, so `-1234` passes `MAXLEN = 4` as `{1234}` whereas `ABSVAL = false` treats the sign as part of the token.
  4. Verify `to_tsvector` and `to_tsquery` using the same text search configuration produce matching lexemes for truncated integers and zero false matches for rejected overlength integers.
- **Primary Source**: PostgreSQL Documentation, *F.12. dict_int -- example full-text search dictionary for integers* -- https://www.postgresql.org/docs/current/dict-int.html
