# PostgreSQL `fuzzystrmatch` (`contrib/fuzzystrmatch`): Phonetic and Edit-Distance Matching

- **Track / Cells**: Track H (`H265`, `H266`, `H267`)
- **Batch**: `21513-b202` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Phonetic Matching Families

`fuzzystrmatch` is a **trusted** PostgreSQL contrib extension (installable by non-superusers with `CREATE` privilege via `CREATE EXTENSION fuzzystrmatch;`) providing four string-similarity families:

1. **Soundex**:
   - `soundex(text) -> text` converts an English-oriented name to a 4-character phonetic code (historically derived from 1880--1910 US Census indexing; less effective for non-English names).
   - `difference(text, text) -> int` compares the Soundex codes of two strings and returns the count of matching character positions from `0` (no match) to `4` (exact Soundex match) -- note the name measures _similarity_, not distance.
2. **Metaphone**:
   - `metaphone(source text, max_output_length int) -> text` builds a configurable-length phonetic key using richer English pronunciation rules than Soundex.
3. **Double Metaphone**:
   - `dmetaphone(text) -> text` and `dmetaphone_alt(text) -> text` emit primary and alternate phonetic codes to accommodate multiple plausible pronunciations (especially non-English surnames).

## 2. Levenshtein Edit Distance

- **`levenshtein(source text, target text [, ins_cost int, del_cost int, sub_cost int]) -> int`**: Computes the minimum weighted edit distance (defaulting to unit cost `1` for insertion, deletion, and substitution).
- **`levenshtein_less_equal(source text, target text, [costs...,] max_d int) -> int`**: Short-circuits computation as soon as the edit distance exceeds `max_d`, returning an exact value when `<= max_d` and a value `> max_d` otherwise -- significantly faster for thresholded fuzzy lookups.
- **Length constraint**: Standard Levenshtein inputs are capped at 255 characters in `fuzzystrmatch` (raising an error on longer strings), so callers filtering arbitrary text columns should pre-filter length or pair with `pg_trgm` indexes.

## 3. Primary Sources

- PostgreSQL Documentation -- `F.16. fuzzystrmatch`: https://www.postgresql.org/docs/current/fuzzystrmatch.html
   - `difference(text, text) -> int` compares the Soundex codes of two strings and returns the count of matching character positions from `0` (no match) to `4` (exact Soundex match) -- note the name measures *similarity*, not distance.
