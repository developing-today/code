# Research Supplement: PostgreSQL -- `pg_stat_gssapi` Statistics View

- **Batch**: `21513-b474` (`code-producer-seat`, Track H, cells `H628-H630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Chapter 27.2: The Cumulative Statistics System (`pg_stat_gssapi`)_ (`https://www.postgresql.org/docs/current/monitoring-stats.html`)
- **Supporting Reference**: pgPedia, `pg_stat_gssapi` (`https://pgpedia.info/p/pg_stat_gssapi.html`)

## 1. Purpose and Granularity

`pg_stat_gssapi` is a built-in PostgreSQL dynamic statistics view (introduced in PostgreSQL 12) that exposes **one row per active client connection** (regular client backends and streaming replication connections), reporting whether GSSAPI/Kerberos authentication, GSSAPI transport encryption, and credential delegation are active on each session.

Starting in PostgreSQL 13, `pg_stat_gssapi` excludes internal auxiliary processes that do not receive network connections. Like `pg_stat_ssl`, it is keyed by backend `pid` for joining against `pg_stat_activity`.

## 2. View Schema and Columns

| Column                  | Type      | Meaning                                                                                                                                            |
| :---------------------- | :-------- | :------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pid`                   | `integer` | Process ID of the backend or WAL sender process.                                                                                                   |
| `gss_authenticated`     | `boolean` | `true` if GSSAPI authentication was used for this connection; `false` otherwise.                                                                   |
| `principal`             | `text`    | Kerberos/GSSAPI principal name used to authenticate the connection, or `NULL` if GSSAPI authentication was not used.                               |
| `encrypted`             | `boolean` | `true` if GSSAPI transport encryption is enabled on this connection; `false` otherwise.                                                            |
| `credentials_delegated` | `boolean` | Added in PostgreSQL 16: `true` if GSSAPI credentials were delegated to this connection (e.g., for `postgres_fdw` pass-through); `false` otherwise. |

## 3. Security Auditing Patterns

1. **Combined transport-encryption audit**: A PostgreSQL TCP connection may be encrypted via either TLS (`pg_stat_ssl.ssl = true`) **or** GSSAPI (`pg_stat_gssapi.encrypted = true`). Joining `pg_stat_activity` with both `pg_stat_ssl` and `pg_stat_gssapi` on `pid` prevents false-positive unencrypted-connection alerts in Kerberized environments.
2. **Principal-to-role mapping verification**: Comparing `pg_stat_gssapi.principal` with `pg_stat_activity.usename` validates `pg_ident.conf` realm mapping rules in production.
3. **Delegation governance (PostgreSQL 16+)**: Monitoring `credentials_delegated = true` tracks which sessions hold delegated Kerberos tickets, enforcing least-privilege credential forwarding.

## 4. Relevance to Database Observability Specs

For PostgreSQL security-posture and catalog-schema specs (`developing-today/code`):

- Gate `credentials_delegated` queries on PostgreSQL major version `>= 16` for backward compatibility with PG 12--15.
- Treat `principal` as nullable (`Option<String>`) whenever `gss_authenticated = false`.
