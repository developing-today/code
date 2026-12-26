# Research Supplement: PostgreSQL `dict_xsyn` -- Extended Synonym Dictionary

- **Batch**: `21513-b369` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H487`-`H489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.13. dict_xsyn -- example synonym full-text search dictionary_ -- https://www.postgresql.org/docs/current/dict-xsyn.html

## 1. Template, Configuration Options, and Rules File Format (H487)

`dict_xsyn` is a built-in PostgreSQL contrib extension (`CREATE EXTENSION dict_xsyn;`) that installs the `xsyn_template` text search template and a default `xsyn` dictionary, expanding a single input token into a group of synonyms:

- **Five Configuration Options (`ALTER TEXT SEARCH DICTIONARY xsyn (...)`)**:
  1. `MATCHORIG` (boolean, default `true`): Whether the dictionary matches the primary word (first token on each rules line).
  2. `MATCHSYNONYMS` (boolean, default `false`): Whether the dictionary also matches any listed synonym as an input token.
  3. `KEEPORIG` (boolean, default `true`): Whether the original word is retained in the emitted lexeme list.
  4. `KEEPSYNONYMS` (boolean, default `true`): Whether the synonyms are included in the emitted lexeme list.
  5. `RULES` (string): Base filename (omitting `.rules`) located in `$SHAREDIR/tsearch_data/`.
- **Rules File Syntax**: Each line defines a whitespace-separated synonym group (`word syn1 syn2 syn3`), with `#` starting comments at any position on a line.

## 2. Pipeline Placement and Query vs. Document Expansion Trade-Offs (H488)

- **Chaining with Stemmers**: Placed ahead of stemming dictionaries (`ALTER TEXT SEARCH CONFIGURATION english ALTER MAPPING FOR word, asciiword WITH xsyn, english_stem;`). Unmatched words return `NULL` so PostgreSQL passes them downstream to `english_stem`.
- **Canonicalization vs. Multi-Lexeme Expansion**:
  - Setting `MATCHSYNONYMS = true, KEEPORIG = true, KEEPSYNONYMS = false` collapses every synonym onto the single canonical head word, avoiding index bloat while preserving bidirectional recall.
  - Setting `KEEPORIG = true, KEEPSYNONYMS = true` emits the entire group at the same token position, allowing phrase/proximity queries to match any variant at the cost of larger `tsvector` entries.

## 3. Spec-Gen Invariants and Test Targets (H489)

- **`dict_xsyn` Expansion Test Targets**:
  1. Verify default `MATCHORIG=true, MATCHSYNONYMS=false` expands the head word into `{word, syn1, syn2}` and returns `NULL` (passthrough) when given `syn1`.
  2. Verify `MATCHSYNONYMS=true, KEEPORIG=true, KEEPSYNONYMS=false` normalizes both `word` and `syn2` to `{word}` deterministically.
  3. Verify `#` inline and full-line comments in `.rules` files are ignored without corrupting adjacent synonym entries.
  4. Verify `ts_lexize` returns `NULL` (not `{}`) for non-matching tokens so downstream stemmers still run.
- **Primary Source**: PostgreSQL Documentation, _F.13. dict_xsyn -- example synonym full-text search dictionary_ -- https://www.postgresql.org/docs/current/dict-xsyn.html
