# Research Supplement: PostgreSQL `hstore` -- Key/Value Storage & GiST/GIN Indexing

- **Batch**: `21513-b171` (`code-producer-seat`)
- **Track / Cells**: Track H (`H223`-`H225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: Appendix F.17 `hstore` -- `hstore` Key/Value Datatype](https://www.postgresql.org/docs/current/hstore.html), detailing its flat string-only key/value data model, trusted extension privileges, GiST and GIN index operator support, and tunable `gist_hstore_ops` signature lengths.

## 2. Data Model & Trusted Extension Status (`H223`)

- **Flat text-only key/value pairs**: `hstore` stores unordered sets of key/value pairs inside a single PostgreSQL value where **keys and values are simply text strings** (values may be `NULL`, whereas keys are non-null text strings; nested structures and typed numeric/boolean values are not supported natively).
- **Trusted extension**: `hstore` is marked `"trusted"`, meaning non-superusers with `CREATE` privilege on the current database can install it via `CREATE EXTENSION hstore;`.

## 3. GiST & GIN Index Support (`H224`)

- **Indexed operators**: `hstore` provides both **GiST** and **GIN** index support for containment and key-existence operators:
  - `@>` (left `hstore` contains right `hstore` key/value subset)
  - `?` (does `hstore` contain key)
  - `?&` (does `hstore` contain all specified keys)
  - `?|` (does `hstore` contain any of the specified keys)
- **Tunable GiST signature length**: GiST indexes accept the `siglen` parameter via `gist_hstore_ops(siglen=<bytes>)` (for example, `CREATE INDEX hidx ON testhstore USING GIST (h gist_hstore_ops(siglen=32));`). Longer signatures reduce false-positive heap rechecks at the cost of a larger index footprint; GIN indexes generally deliver faster exact lookups for read-heavy workloads while GiST favors faster updates and smaller write amplification.

## 4. `hstore` vs `jsonb` Selection Criteria (`H225`)

- **When `hstore` fits**: Flat string-to-string attribute bags (tags, HTTP headers, environment metadata) where compact storage, simple merge/delete operators, and `gist_hstore_ops` tuning are sufficient.
- **When `jsonb` is preferable**: Any schema requiring nested objects, arrays, native numbers/booleans, JSONPath queries, or direct JSON API serialization without string casting.

## 5. Actionable Engineering Takeaways

1. **Choose GIN for read-heavy `@>` / `?` queries and GiST (`siglen`) for update-heavy tag tables**: Match the index access method to read/write ratios and key cardinality.
2. **Do not encode nested structures inside `hstore` values**: Migrate to `jsonb` as soon as hierarchical nesting or non-string scalar types are needed.
3. **Avoid duplicate keys in input literals**: `hstore` keeps a single entry per key; normalize key casing and whitespace at ingestion time.

## 6. References

- [PostgreSQL Documentation: F.17. `hstore` -- `hstore` Key/Value Datatype](https://www.postgresql.org/docs/current/hstore.html)
