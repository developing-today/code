# PostgreSQL Server Control Utility: `pg_ctl` Lifecycle Modes, Shutdown Semantics, and Environment Variables

- **Batch**: `21513-b321` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H424`-`H426`)
- **Primary Source**: https://www.postgresql.org/docs/current/app-pg-ctl.html
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Core Subcommands

`pg_ctl` is PostgreSQL's server-control utility for initializing, starting, stopping, restarting, reloading, and promoting a PostgreSQL database cluster:

- `init` / `initdb`: Invokes `initdb` to create a new database cluster (passing `-o initdb-options` if needed).
- `start`: Launches `postgres` in the background with stdin attached to `/dev/null` (`nul` on Windows); use `-l filename` to append server output to a log file.
- `stop`: Shuts down the server running in `-D datadir` using the selected `-m` mode.
- `restart`: Stops and starts the server cleanly with optional `-m`, `-o`, and `-c` flags.
- `reload`: Sends `SIGHUP` to the `postgres` server process so it rereads configuration files (`postgresql.conf`, `pg_hba.conf`, etc.) without a full restart.
- `status`: Checks whether a server is running in the specified data directory.
- `promote`: Signals a standby server to end recovery and begin read-write primary operation.
- `logrotate` / `kill`: Rotates server logs or sends a named signal to a specific PID.

## 2. Shutdown Modes (`-m` / `--mode`)

| Mode        | Short         | Behavior                                                                                                                                                                      |
| ----------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `smart`     | `s`           | Disallows new connections and waits for all existing client sessions to disconnect cleanly (in hot standby, ends recovery and streaming replication after clients disconnect) |
| `fast`      | `f` (default) | Does not wait for clients; rolls back all active transactions, forcibly disconnects clients, and shuts down cleanly                                                           |
| `immediate` | `i`           | Aborts all server processes immediately without a clean shutdown, triggering crash recovery on the next startup                                                               |

## 3. Waiting, Timeouts, Core Files, and Environment Variables

- **`-w` / `--wait` (default for `start`, `stop`, `restart`, `promote`, `register`)**: Polls the server PID file until the operation completes or timeout expires.
- **`-W` / `--no-wait`**: Returns immediately after triggering the action without confirming completion.
- **`-t seconds`**: Overrides the wait timeout; defaults to `PGCTLTIMEOUT` or **60 seconds** if unset.
- **`-c`**: Lifts soft core-file resource limits where supported so server crashes can emit core dumps for debugging.
- **`-D datadir` / `--pgdata=datadir`**: Target cluster data directory; required by most modes unless the `PGDATA` environment variable is set.
- **`-o options` / `-p path` / `-s`**: Passes raw options to `postgres`/`initdb`, overrides the executable path, or suppresses informational messages (`--silent`).

## 4. Verification Checklist (Static Audit)

- Confirm `smart`, `fast` (default), and `immediate` (triggers crash recovery on next start) shutdown modes.
- Confirm `reload` sends `SIGHUP` for `postgresql.conf`/`pg_hba.conf` changes without restart.
- Confirm `-w`/`-W`, `-t` default of 60 seconds (`PGCTLTIMEOUT`), and `PGDATA` fallback for `-D`.
