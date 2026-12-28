# PostgreSQL `vacuumdb`: Parallel Jobs, Staged Analyze, Ring-Buffer Limits, and Lock Safety

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track H (`H400`-`H402`)
- **Primary Source**:
  - PostgreSQL Documentation, _`vacuumdb` -- garbage-collect and analyze a PostgreSQL database_: https://www.postgresql.org/docs/current/app-vacuumdb.html

## 1. Overview & Relation Selection

`vacuumdb` is PostgreSQL's client wrapper around SQL `VACUUM` and `ANALYZE`, targeting a single database (`-d dbname` / `PGDATABASE`) or all databases (`-a` / `--all`, using `--maintenance-db` defaulting to `postgres` then `template1`).

- **Default scope**: Without `-t` / `--table`, `vacuumdb` cleans all regular tables and materialized views in the connected database. When `--analyze-only` (`-Z`) or `--analyze-in-stages` is specified, it analyzes regular tables, **partitioned tables**, and materialized views (excluding foreign tables).
- **Schema & table filters**: `-n` / `--schema` and `-N` / `--exclude-schema` (repeatable) restrict work by schema; `-t table[(col,...)]` targets specific tables (column lists are permitted only with `--analyze` or `--analyze-only`).

## 2. Post-Upgrade Statistics (`--analyze-in-stages` & `--missing-stats-only`)

- **`--analyze-in-stages`**: Runs `ANALYZE` only (no `VACUUM`) across multiple stages with progressively higher statistics targets so freshly upgraded (`pg_upgrade`) or restored clusters obtain usable optimizer statistics quickly before computing full-resolution histograms.
  - **Caveat on live databases**: Running `--analyze-in-stages` against a database that already has good statistics can _transiently worsen_ query plans during the early low-target stages.
- **`--missing-stats-only`**: Used only with `--analyze-only` or `--analyze-in-stages` to restrict analysis to relations lacking statistics. Requires `SELECT` privileges on `pg_statistic` and `pg_statistic_ext_data` (superuser-restricted by default).

## 3. Parallelism, Ring-Buffer Tuning, and Lock/Visibility Controls

- **`-j njobs` / `--jobs=njobs`**: Executes `VACUUM` or `ANALYZE` across `njobs` concurrent database connections. Reduces wall-clock completion time at the cost of higher server CPU and I/O load.
- **`--buffer-usage-limit size`**: Configures the Buffer Access Strategy ring-buffer size (number of shared buffers reused by `VACUUM`/`ANALYZE`), preventing large maintenance runs from evicting hot working sets or conversely accelerating maintenance when memory headroom exists.
- **`--skip-locked`**: Skips any relation that cannot be immediately locked without waiting, preventing maintenance runs from blocking behind long-running DDL or table locks.
- **`--disable-page-skipping`**: Forces `VACUUM` to scan all pages instead of skipping all-visible/all-frozen pages recorded in the visibility map (used during corruption checks or visibility-map recovery).
- **`--dry-run`**: Prints the SQL commands `vacuumdb` would execute without running them.

## 4. Verification Checklist for Maintenance & Upgrade Runbooks

- Pair `pg_upgrade` with `vacuumdb --all --analyze-in-stages -j <n>` (optionally `--missing-stats-only` when running as superuser), and avoid `--analyze-in-stages` on databases that already have warm statistics.
- Use `--skip-locked` in routine cron/maintenance jobs to prevent lock-queue pileups during peak traffic.
- Bound shared-buffer churn with `--buffer-usage-limit` when running multi-job `-j` vacuum passes on production primaries.
  - PostgreSQL Documentation, _`vacuumdb` -- garbage-collect and analyze a PostgreSQL database_: https://www.postgresql.org/docs/current/app-vacuumdb.html
  - **Caveat on live databases**: Running `--analyze-in-stages` against a database that already has good statistics can _transiently worsen_ query plans during the early low-target stages.
