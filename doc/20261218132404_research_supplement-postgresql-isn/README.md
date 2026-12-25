# Research Supplement: PostgreSQL `isn` Contrib Module

- **Batch**: `21513-b348` (`code-producer-seat`)
- **Track / Cells**: Track H (`H460`-`H462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.21. isn -- data types for international standard numbers (ISBN, ISMN, ISSN, EAN13, UPC)_ -- https://www.postgresql.org/docs/current/isn.html

## 1. Compact Data Types and Unified EAN13 Storage Model (H460)

The PostgreSQL `isn` contrib extension provides eight specialized, fixed-size (64-bit integer) data types for international product and publication identifiers, all backed internally by an **EAN13-compatible representation** with automatic check-digit validation and canonical hyphenation:

- **`ean13`**: 13-digit European Article Number (universal superset).
- **`isbn13`** and **`isbn`**: 13-digit (prefix `978`/`979`) and legacy 10-digit International Standard Book Numbers.
- **`ismn13`** and **`ismn`**: 13-digit (prefix `979-0`) and legacy International Standard Music Numbers.
- **`issn13`** and **`issn`**: 13-digit (prefix `977`) and 8-digit International Standard Serial Numbers.
- **`upc`**: 12-digit Universal Product Code (represented internally as EAN13 with leading `0`).

Because all eight types share the underlying 8-byte storage format, they are significantly more compact than `text`/`varchar` columns and natively support both **B-tree** (`<`, `<=`, `=`, `>=`, `>`) and **hash** (`=`) index operator classes.

## 2. Check-Digit Validation, Wildcard Completion, and Weak Mode (H461)

### Strict Input Validation & `?` Auto-Check-Digit

By default (`isn_weak()` is `false`), `isn` validates the mathematical check digit of every input literal (Mod-10 weighted checksum for EAN13/UPC/ISBN13, Mod-11 with `X` for ISBN-10/ISSN-8) and rejects invalid numbers with an error.

- **Wildcard `?` Input**: Passing `?` in the check-digit position (e.g., `'0-393-04002-?'::isbn`) automatically computes and fills in the valid check digit on input.

### Weak Input Mode (`isn_weak(boolean)`)

Real-world catalogs frequently contain historical misprinted barcodes with invalid check digits. Calling `SELECT isn_weak(true);` switches the current session into **weak mode**:

- Invalid check digits are accepted and stored with an internal **invalid-flag bit** set, formatted on output with a trailing `!` (e.g., `0-11-000322-5!`).
- **`is_valid(type) -> boolean`**: Returns `false` for numbers stored with the invalid-flag bit set, enabling queries to audit corrupt legacy records without blocking ingestion.
- **`make_valid(type) -> type`**: Clears the invalid-flag bit (marking the stored value valid without altering digits).

## 3. Type Casts, Canonical Formatting, and Spec-Gen Invariants (H462)

- **Lossless Upcasts to `ean13`**: `isbn`, `isbn13`, `ismn`, `ismn13`, `issn`, `issn13`, and `upc` all cast cleanly to `ean13` (for example, `'0-393-04002-X'::isbn::ean13` -> `978-0-393-04002-2`). Downcasting from `ean13` to a narrower type (e.g., `isbn13`) succeeds only if the EAN13 prefix belongs to that numbering space (`978`/`979` for ISBN13, `977` for ISSN13, `0` for UPC).
- **Hyphenation Tables**: `isn` formats ISBN/ISMN/ISSN outputs with authoritative hyphenation according to registration group and publisher prefix ranges; hyphens are optional and ignored on input.
- **SQL & Type-System Test Targets**:
  1. Verify strict mode rejects an invalid ISBN-10 or EAN-13 check digit with a data-exception error.
  2. Verify wildcard `'0-393-04002-?'::isbn` computes the exact check digit `X`.
  3. Verify `isn_weak(true)` accepts an invalid check digit, outputs a trailing `!`, returns `is_valid(...) = false`, and transitions to `is_valid(...) = true` after `make_valid(...)`.
  4. Verify `ean13` -> `isbn13` cast succeeds for `978-...` and fails for non-ISBN prefixes such as `977-...`.
- **Primary Source**: PostgreSQL Documentation, *F.21. isn -- data types for international standard numbers (ISBN, ISMN, ISSN, EAN13, UPC)* -- https://www.postgresql.org/docs/current/isn.html
