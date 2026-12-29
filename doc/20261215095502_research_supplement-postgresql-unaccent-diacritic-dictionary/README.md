# PostgreSQL `unaccent` (`contrib/unaccent`): Diacritic-Removing Text Search Dictionary

- **Track / Cells**: Track H (`H262`, `H263`, `H264`)
- **Batch**: `21513-b200` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Filtering Dictionary Semantics

`unaccent` is a **trusted** PostgreSQL contrib extension (installable by non-superusers with `CREATE` privilege via `CREATE EXTENSION unaccent;`) that strips diacritic marks from lexemes for accent-insensitive full-text search:

- **Filtering behavior**: Unlike standard dictionaries that stop processing once a lexeme is recognized, `unaccent` is a **filtering dictionary** -- it normalizes the lexeme and always passes its output forward to the next dictionary in the text-search configuration chain (for example, a stemmer).
- **Thesaurus limitation**: The current implementation cannot be used as a normalizing dictionary inside a PostgreSQL `thesaurus` dictionary.

## 2. Rules Files and Standalone Function Usage

- **`RULES` parameter**: Installing `unaccent` registers both the `unaccent` template and a default `unaccent` dictionary configured with `RULES='unaccent'`. Rules files live in `$SHAREDIR/tsearch_data/<name>.rules` (the `.rules` suffix is omitted in `RULES`).
- **Rule format & encoding handling**: Each line pairs a source character (accented character or ligature such as Latin AE) with its whitespace-separated ASCII replacement string. PostgreSQL automatically converts the rules file into the current database encoding on load and silently skips lines containing characters untranslatable in that encoding.
- **Customizing & testing**: Administrators can switch rules via `ALTER TEXT SEARCH DICTIONARY unaccent (RULES='my_rules');` and test dictionary output directly with `SELECT ts_lexize('unaccent', ...);`.
- **Standalone `unaccent()` function**: `unaccent([dictionary regdictionary,] string text) -> text` wraps the dictionary for general SQL string normalization outside `tsvector`/`tsquery` pipelines (defaulting to the `unaccent` dictionary in the same schema when `dictionary` is omitted).

## 3. Primary Sources

- PostgreSQL Documentation -- `F.50. unaccent`: https://www.postgresql.org/docs/current/unaccent.html
