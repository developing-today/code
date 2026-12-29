# Research Supplement: PostgreSQL `pg_timezone_names` System View

- **Batch**: `21513-b445` (`offset-producer-seat`)
- **Cells**: `H589-H591` (Track H -- PostgreSQL System Catalogs & Views)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL Documentation: `pg_timezone_names`](https://www.postgresql.org/docs/current/view-pg-timezone-names.html)

## 1. Purpose and Dynamic Evaluation

`pg_timezone_names` lists the IANA/tzdata time zone names recognized by `SET TIME ZONE` (and `AT TIME ZONE`), together with their active abbreviation, UTC offset, and daylight-saving status. Unlike `pg_timezone_abbrevs` (which maps fixed abbreviations to static offsets), many entries in `pg_timezone_names` encode full daylight-saving transition rules; consequently, PostgreSQL computes each row's `abbrev`, `utc_offset`, and `is_dst` dynamically relative to the current value of **`CURRENT_TIMESTAMP`**.

## 2. Schema Columns

| Column       | Type       | Semantics                                                                    |
| ------------ | ---------- | ---------------------------------------------------------------------------- |
| `name`       | `text`     | Full time zone name recognized by `SET TIME ZONE`.                           |
| `abbrev`     | `text`     | Currently active time zone abbreviation at `CURRENT_TIMESTAMP`.              |
| `utc_offset` | `interval` | Offset from UTC (positive values denote east of Greenwich).                  |
| `is_dst`     | `bool`     | `true` if daylight saving time is currently observed at `CURRENT_TIMESTAMP`. |

## 3. Operational Considerations

- Because `pg_timezone_names` scans the installed time zone database directory and evaluates DST rules against `CURRENT_TIMESTAMP`, repeated queries in hot application paths should be avoided or cached with awareness of DST boundary transitions.
- The exact list of supported `name` values depends on the PostgreSQL build and operating-system or bundled tzdata version.

## 4. Verification & Design Takeaways for Spec-Gen

- Timezone validation helpers should validate user-supplied IANA names against `pg_timezone_names.name` rather than hardcoding static offset maps, and should never cache `utc_offset` or `is_dst` across DST transition dates.
