# Research Supplement: PostgreSQL -- `pg_stat_ssl` Statistics View

- **Batch**: `21513-b472` (`code-producer-seat`, Track H, cells `H625-H627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Chapter 27.2: The Cumulative Statistics System (`pg_stat_ssl`)_ (`https://www.postgresql.org/docs/current/monitoring-stats.html`)

## 1. Purpose and Granularity

`pg_stat_ssl` is a built-in PostgreSQL dynamic statistics view that exposes **one row per active client connection** (covering both regular client backends and streaming replication connections), reporting whether SSL/TLS is active on that session along with negotiated protocol, cipher, and client-certificate metadata.

Because `pg_stat_ssl` is keyed by backend process ID (`pid`), operators routinely join it with `pg_stat_activity` on `pg_stat_ssl.pid = pg_stat_activity.pid` to correlate TLS posture with database name, role (`usename`), application name, and client IP address (`client_addr`).

## 2. View Schema and Columns

`pg_stat_ssl` exposes the following columns per connection:

| Column          | Meaning                                                                                                                                       |
| :-------------- | :-------------------------------------------------------------------------------------------------------------------------------------------- |
| `pid`           | Process ID of the backend or WAL sender process (`integer`).                                                                                  |
| `ssl`           | `true` if SSL/TLS is used on this connection, `false` otherwise (`boolean`).                                                                  |
| `version`       | Version of SSL/TLS in use (e.g., `TLSv1.3`), or `NULL` if SSL is not used (`text`).                                                           |
| `cipher`        | Name of the negotiated SSL/TLS cipher suite, or `NULL` if SSL is not used (`text`).                                                           |
| `bits`          | Number of encryption key bits in the negotiated cipher, or `NULL` if SSL is not used (`integer`).                                             |
| `client_dn`     | Distinguished Name (DN) field from the client certificate, or `NULL` if no client certificate was supplied or SSL is not used (`text`).       |
| `client_serial` | Serial number of the client certificate, or `NULL` if no client certificate was supplied or SSL is not used (`numeric`).                      |
| `issuer_dn`     | Distinguished Name (DN) of the issuer of the client certificate, or `NULL` if no client certificate was supplied or SSL is not used (`text`). |

## 3. Operational and Security Auditing Patterns

1. **Unencrypted connection detection**: Querying `pg_stat_ssl` joined with `pg_stat_activity` where `ssl = false` and `client_addr IS NOT NULL` identifies TCP sessions bypassing TLS (distinguishing them from local Unix domain sockets where `client_addr IS NULL`).
2. **Protocol and cipher compliance**: Checking `version` and `cipher` verifies that all active remote clients have migrated to modern TLS (e.g., `TLSv1.3` or approved `TLSv1.2` suites) and flags deprecated protocols or weak ciphers.
3. **Mutual TLS (mTLS) verification**: Inspecting non-null `client_dn`, `client_serial`, and `issuer_dn` confirms client-certificate authentication (`cert` or `verify-full` in `pg_hba.conf`) and supports certificate-rotation tracking by serial number or issuing CA.

## 4. Relevance to Database Observability Specs

For PostgreSQL observability schemas and security posture checks (`developing-today/code`):

- Model `version`, `cipher`, `bits`, `client_dn`, `client_serial`, and `issuer_dn` as nullable (`Option<...>`) whenever `ssl = false` or client certificates are not presented.
- Pair `pg_stat_ssl` with `pg_stat_activity` on `pid` (and optionally `pg_stat_gssapi` for Kerberos/GSSAPI-encrypted sessions) before raising plaintext-transport alerts.
