# Research Supplement: PostgreSQL `ecpg` Embedded SQL in C Preprocessor (H496-H498)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b375` / `H496-H498` (Track H)
- **Primary Sources**:
  - PostgreSQL Documentation, _ecpg -- embedded SQL C preprocessor_: https://www.postgresql.org/docs/current/app-ecpg.html
  - PostgreSQL Documentation, _Chapter 34.4 Using Host Variables_: https://www.postgresql.org/docs/current/ecpg-variables.html
  - PostgreSQL Documentation, _Chapter 34.5 Dynamic SQL_ and _PREPARE_: https://www.postgresql.org/docs/current/ecpg-dynamic.html and https://www.postgresql.org/docs/current/ecpg-sql-prepare.html
  - PostgreSQL Documentation, _Chapter 34.8 Error Handling_ and _WHENEVER_: https://www.postgresql.org/docs/current/ecpg-errors.html and https://www.postgresql.org/docs/current/ecpg-sql-whenever.html

## 1. Preprocessor Invocation and Build Pipeline

`ecpg` translates C source files containing embedded `EXEC SQL` statements (default input extension `.pgc`, output `.c`; with `-h` for headers, default input `.pgh`, output `.h` with `-c` forced on) into standard C calling the `libecpg` runtime library. Compiled objects are linked with `-L<libdir> -lecpg` (paths discoverable via `pg_config`).

Key CLI options:

- `-c`: Automatically generate C code for `EXEC SQL TYPE`.
- `-C mode`: Enable compatibility mode (`INFORMIX`, `INFORMIX_SE`, or `ORACLE`).
- `-D symbol[=value]`: Define an ECPG preprocessor symbol (equivalent to `EXEC SQL DEFINE`).
- `-I directory` / `-i`: Add `EXEC SQL INCLUDE` search directories / parse system include files.
- `-r option`: Select runtime behavior -- `prepare` (auto-prepare and cache statements in `libecpg` with LRU eviction), `no_indicator` (legacy special-value NULL representation), or `questionmarks` (legacy `?` placeholder compatibility).
- `-t`: Enable autocommit of transactions (default mode requires explicit `EXEC SQL COMMIT`; can also be toggled via `EXEC SQL SET AUTOCOMMIT TO ON|OFF`).

## 2. Host Variables, Null Indicators, and Transactions

- **Declare Sections**: C variables exchanged with SQL statements are declared inside `EXEC SQL BEGIN DECLARE SECTION;` ... `EXEC SQL END DECLARE SECTION;` (or inline via `EXEC SQL int i = 4;`) and referenced in SQL with a leading colon (`:var`). Struct/union definitions used in SQL must also be visible inside declare sections.
- **Null Indicators**: Paired integer indicator variables (`INTO :val :val_ind`) report `0` for non-null values and negative values for SQL `NULL`.
- **Special PostgreSQL Types**: `ecpg` provides native helpers for `numeric`, `decimal`, `date`, `timestamp`, and `interval`.
- **Keyword Collisions**: Declaring a C `typedef` matching an SQL keyword (for example, `typedef int start;`) inside a declare section causes `ecpg` to parse `START` as a typedef rather than an SQL keyword; dynamic SQL avoids the collision.
- **Cursors and Transactions**: `EXEC SQL DECLARE` does not immediately hit the server; the backend cursor is opened when `EXEC SQL OPEN` runs. Multi-row results iterate via `FETCH NEXT` and close with `CLOSE`. Two-phase commit is supported via `PREPARE TRANSACTION` / `COMMIT PREPARED`.

## 3. Dynamic SQL and Error Handling

- **Dynamic SQL**: `EXEC SQL EXECUTE IMMEDIATE :stmt;` runs statements without result sets. `EXEC SQL PREPARE name FROM :stmt;` with `?` placeholders pairs with `EXEC SQL EXECUTE name USING ...` (or SQL descriptor areas via `ALLOCATE DESCRIPTOR` / `USING SQL DESCRIPTOR`) and `EXEC SQL DEALLOCATE PREPARE name;`. Note that literal strings inside `EXEC SQL PREPARE` follow SQL lexing rules, requiring octal `\042` rather than `\"` for embedded double quotes.
- **`WHENEVER` Callbacks**: `EXEC SQL WHENEVER { NOT FOUND | SQLERROR | SQLWARNING } action;` supports SQL-standard `CONTINUE` and `GOTO` plus PostgreSQL extensions (`SQLPRINT`, `STOP`, `DO BREAK`, `DO CONTINUE`, `CALL func()`, `DO func()`).
- **`sqlca` Inspection**: Mirrors C `errno` semantics for the most recent SQL statement (`sqlca.sqlcode == 0` and `sqlca.sqlstate == "00000"` on success; `sqlca.sqlerrd[2]` holds affected/returned row count; `sqlca.sqlwarn[0]`/`[1]` flag warnings and host-variable truncation). New applications should inspect `SQLSTATE` rather than deprecated `SQLCODE`.

## 4. Architecture and Verification Notes

- Always check `sqlca.sqlstate` or install explicit `EXEC SQL WHENEVER SQLERROR` handlers to prevent silent failure across multi-statement transactions.
- Pair every nullable `INTO :var` target with an indicator variable unless `-r no_indicator` is intentionally enabled.
- Deallocate dynamic prepared statements and descriptors on error paths as well as normal exit paths to avoid session memory growth.
  - PostgreSQL Documentation, _ecpg -- embedded SQL C preprocessor_: https://www.postgresql.org/docs/current/app-ecpg.html
  - PostgreSQL Documentation, _Chapter 34.4 Using Host Variables_: https://www.postgresql.org/docs/current/ecpg-variables.html
  - PostgreSQL Documentation, _Chapter 34.5 Dynamic SQL_ and _PREPARE_: https://www.postgresql.org/docs/current/ecpg-dynamic.html and https://www.postgresql.org/docs/current/ecpg-sql-prepare.html
  - PostgreSQL Documentation, _Chapter 34.8 Error Handling_ and _WHENEVER_: https://www.postgresql.org/docs/current/ecpg-errors.html and https://www.postgresql.org/docs/current/ecpg-sql-whenever.html
