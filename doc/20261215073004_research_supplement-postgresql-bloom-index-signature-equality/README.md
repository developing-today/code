# PostgreSQL `bloom` Index Access Method (`contrib/bloom`)

- **Track / Cells**: Track H (`H256`, `H257`, `H258`)
- **Batch**: `21513-b195` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Space-Efficient Multi-Column Equality Indexing

PostgreSQL's `bloom` contrib module implements an index access method based on **Bloom filters**. Each index entry stores a fixed-size bit-vector signature computed by hashing all indexed column values of a tuple:

- **When it wins**: Tables with many columns queried by **arbitrary combinations of equality predicates** (`WHERE i2 = ... AND i5 = ...`), where a single composite B-tree cannot help queries that omit leading columns and maintaining separate B-tree indexes per column consumes multiples of the space.
- **Lossy signature + heap recheck**: Because Bloom filters can produce **false positives** (never false negatives), every candidate TID returned by a `bloom` index scan **must be rechecked against the heap tuple**.
- **Scan behavior**: Because a bloom index is a flat signature file rather than a search tree, scans read the signature pages sequentially, yielding roughly constant index-scan time independent of which indexed columns appear in the predicate.

## 2. Storage Parameters and Operator Class Interface

A `bloom` index accepts parameters in its `WITH` clause:

- **`length`**: Signature length per index entry in bits, rounded up to the nearest multiple of `16` (default: **`80` bits**; maximum: **`4096` bits**). Larger signatures reduce false-positive heap visits at the cost of a larger sequential signature scan.
- **`col1` -- `col32`**: Number of signature bits set per indexed column (default: **`2` bits**; maximum: **`4095` bits**). Parameters for unused column positions are ignored.
- **Operator class interface**: Requires only a single equality search operator (`OPERATOR 1 =`) and a single hash support function (`FUNCTION 1`, e.g., `hashtext(text)`).

## 3. Built-In Limitations

Per PostgreSQL documentation (Section F.6.4):

1. Only operator classes for **`int4`** and **`text`** are bundled with the module (other types require custom operator classes).
2. Only the **`=` (equality)** operator is supported for search (no inequality or range predicates).
3. Does **not** support `UNIQUE` indexes.
4. Does **not** support searching for `NULL` values.

## 4. Primary Sources

- PostgreSQL Documentation -- `F.6. bloom`: https://www.postgresql.org/docs/current/bloom.html
