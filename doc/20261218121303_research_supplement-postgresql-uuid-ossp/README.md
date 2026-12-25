# Research Supplement: PostgreSQL `uuid-ossp` Contrib Module

- **Batch**: `21513-b346` (`code-producer-seat`)
- **Track / Cells**: Track H (`H457`-`H459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.49. uuid-ossp -- a UUID generator_ -- https://www.postgresql.org/docs/current/uuid-ossp.html

## 1. Module Surface and RFC 4122 Generator Functions (H457)

The `uuid-ossp` contrib extension provides SQL functions returning PostgreSQL's native 128-bit `uuid` type using RFC 4122 algorithms. It is marked `trusted` in modern PostgreSQL (allowing non-superusers with `CREATE` privilege on the current database to run `CREATE EXTENSION "uuid-ossp";`).

Core generator functions:

- **`uuid_generate_v1() -> uuid`**: Generates a Version 1 UUID combining the host's MAC address, current 60-bit UTC timestamp (100-nanosecond intervals since October 15, 1582), and a random clock sequence. Reveals the generating machine's MAC address and creation time.
- **`uuid_generate_v1mc() -> uuid`**: Generates a Version 1 UUID using a **random multicast MAC address** (least-significant bit of the first octet set to `1`) instead of the host's real hardware MAC address, mitigating hardware fingerprinting while preserving time-based ordering.
- **`uuid_generate_v3(namespace uuid, name text) -> uuid`**: Deterministic Version 3 UUID computed via **MD5** hash of `namespace || name`. Identical inputs always yield the exact same UUID.
- **`uuid_generate_v4() -> uuid`**: Randomly generated Version 4 UUID (122 random bits, 4 version bits `0100`, 2 RFC 4122 variant bits `10`).
- **`uuid_generate_v5(namespace uuid, name text) -> uuid`**: Deterministic Version 5 UUID computed via **SHA-1** hash (truncated to 128 bits with version `0101` and variant `10`) of `namespace || name`. Preferred over v3 for name-based UUIDs.

## 2. Standard Namespace Constants and Built-In Comparison (H458)

`uuid-ossp` exports five zero-argument constant helper functions returning standard RFC 4122 UUIDs:

- **`uuid_nil()`**: `00000000-0000-0000-0000-000000000000`
- **`uuid_ns_dns()`**: `6ba7b810-9dad-11d1-80b4-00c04fd430c8` (for FQDN inputs)
- **`uuid_ns_url()`**: `6ba7b811-9dad-11d1-80b4-00c04fd430c8` (for URL inputs)
- **`uuid_ns_oid()`**: `6ba7b812-9dad-11d1-80b4-00c04fd430c8` (for ISO OID inputs)
- **`uuid_ns_x500()`**: `6ba7b814-9dad-11d1-80b4-00c04fd430c8` (for X.500 DN inputs)

### Comparison with Core `gen_random_uuid()`

PostgreSQL 13+ provides `gen_random_uuid()` in core (no extension required) for Version 4 random UUIDs. The PostgreSQL documentation explicitly recommends using built-in `gen_random_uuid()` when only random v4 UUIDs are needed, reserving `uuid-ossp` for workloads requiring deterministic name-based UUIDs (`v3`/`v5`) or timestamp/MAC-based UUIDs (`v1`/`v1mc`).

## 3. Volatility, Indexing, and Spec-Gen Invariants (H459)

- **Function Volatility**:
  - `uuid_generate_v1`, `uuid_generate_v1mc`, `uuid_generate_v4` are **`VOLATILE`** (must be re-evaluated per row and cannot be used in expression indexes or `GENERATED ALWAYS AS (...) STORED` columns).
  - `uuid_generate_v3`, `uuid_generate_v5`, and the `uuid_ns_*()` / `uuid_nil()` constants are **`IMMUTABLE`** and `STRICT` (null input yields null output; safe in generated columns and functional indexes).
- **B-Tree Locality Caveat**: Pure random `uuid_generate_v4()` keys scatter inserts across B-tree leaf pages, increasing page splits and WAL full-page writes on large tables compared to time-ordered identifiers.
- **SQL & Schema Test Targets**:
  1. Verify `uuid_generate_v5(uuid_ns_dns(), 'www.example.org')` is deterministic and sets version nibble `5` and RFC 4122 variant bits (`8`, `9`, `a`, or `b` in the 17th hex digit).
  2. Verify `uuid_generate_v3` and `uuid_generate_v5` return `NULL` when either `namespace` or `name` is `NULL` (`STRICT`).
  3. Verify `uuid_generate_v1mc()` sets the multicast bit (`(first_byte & 0x01) == 1`) in the 48-bit node field.
  4. Verify `uuid_nil()` equals `'00000000-0000-0000-0000-000000000000'::uuid`.
- **Primary Source**: PostgreSQL Documentation, *F.49. uuid-ossp -- a UUID generator* -- https://www.postgresql.org/docs/current/uuid-ossp.html
