# PostgreSQL Client Utility: `dropuser` CLI Options, Connection Flags, and Environment Variables

- **Batch**: `21513-b319` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H421`-`H423`)
- **Primary Source**: https://www.postgresql.org/docs/current/app-dropuser.html
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and SQL Equivalence

`dropuser` is a PostgreSQL client command-line utility that removes an existing PostgreSQL user (role) account from a cluster:

```sh
dropuser [connection-option...] [option...] [username]
```

Internally, `dropuser` is a thin wrapper around the SQL `DROP ROLE` statement. There is no behavioral difference between removing a role via `dropuser` and executing `DROP ROLE` directly through `psql` or another SQL client. Only superusers or roles with the `CREATEROLE` privilege (subject to role-administration rules) can remove roles.

## 2. Operational Options

| Option                | Behavior                                                                                                                     |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `username`            | Name of the PostgreSQL role to remove. If omitted on the command line, `dropuser` prompts interactively for it.              |
| `-e`, `--echo`        | Echoes the generated SQL commands (`DROP ROLE ...`) sent to the server to standard output.                                   |
| `-i`, `--interactive` | Prompts for confirmation before executing the role deletion, and prompts for `username` if not supplied on the command line. |
| `--if-exists`         | Emits `DROP ROLE IF EXISTS`, producing a notice rather than an error if the target role does not exist.                      |
| `-V`, `--version`     | Prints the `dropuser` version and exits.                                                                                     |
| `-?`, `--help`        | Displays command-line usage help and exits.                                                                                  |

## 3. Connection Options

- `-h host`, `--host=host`: Hostname of the server, or a Unix-domain socket directory path when starting with `/`.
- `-p port`, `--port=port`: TCP port or local Unix-domain socket file extension on which the server listens.
- `-U username`, `--username=username`: Role name used to connect to the server (distinct from the positional `username` argument being dropped).
- `-w`, `--no-password`: Never issue an authentication prompt. If the server requires interactive authentication and no `.pgpass` or alternative mechanism is available, the connection fails immediately. Intended for batch jobs and automated scripts.
- `-W`, `--password`: Force an authentication prompt before connecting, avoiding the wasted round-trip of an initial unauthenticated attempt when authentication is known to be required.

## 4. Environment Variables

`dropuser` honors standard `libpq` environment variables including `PGHOST`, `PGPORT`, and `PGUSER` for default connection parameters, as well as `PG_COLOR` (`always`, `auto`, `never`) to control colorized diagnostic output.

## 5. Verification Checklist (Static Audit)

- Confirm `dropuser` is documented as a wrapper around SQL `DROP ROLE`.
- Confirm `-i`/`--interactive`, `-e`/`--echo`, `--if-exists`, `-V`/`--version`, and `-?`/`--help` semantics.
- Confirm `-U`/`--username` specifies the connecting role rather than the target role to drop, and `-w`/`-W` control prompting behavior.
