# Research Supplement: PostgreSQL `contrib/sslinfo`

- **Batch**: `21513-b249` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H328`-`H330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

The PostgreSQL `contrib/sslinfo` extension exposes SQL functions that inspect the TLS session and X.509 client certificate presented on the current backend connection (`MyProcPort`). It requires PostgreSQL to be built with `--with-ssl=openssl` and complements the built-in `pg_stat_ssl` system view with per-session certificate field and extension extraction.

On non-SSL or local Unix-socket connections, `ssl_is_used()` returns `false` and most certificate-inspection functions return `NULL`.

## Provided SQL Functions

- **Session Transport State**:
  - `ssl_is_used() -> boolean`: Returns `true` if `MyProcPort->ssl_in_use` is active.
  - `ssl_version() -> text`: Negotiated protocol string (e.g., `TLSv1.3`).
  - `ssl_cipher() -> text`: Negotiated cipher suite name.
- **Client Certificate Identity**:
  - `ssl_client_cert_present() -> boolean`: Returns `true` when `MyProcPort->peer_cert_valid` confirms a verified client certificate (even if `pg_hba.conf` did not strictly require client-cert auth).
  - `ssl_client_serial() -> numeric`: Client certificate serial number.
  - `ssl_client_dn() -> text` and `ssl_client_dn_field(fieldname text) -> text`: Full subject Distinguished Name (e.g., `/CN=Somebody/O=Org`) or a single field extracted via `X509_NAME_field_to_text`, converted to the current database encoding.
  - `ssl_issuer_dn() -> text` and `ssl_issuer_field(fieldname text) -> text`: Same extraction for the issuing CA certificate.
- **X.509 Certificate Extensions**:
  - `ssl_extension_info() -> setof record`: Returns `(name, value, is_critical)` rows for every X.509 extension attached to the client certificate, enabling SQL-level inspection of SANs or custom OIDs in row-level security (RLS) policies and audit triggers.

## Engineering Takeaways

- **`sslinfo` vs. `pg_stat_ssl`**: `pg_stat_ssl` provides cluster-wide visibility into active SSL sessions (version, cipher, `client_dn`, `issuer_dn`), whereas `sslinfo` adds structured field extraction (`ssl_client_dn_field`), serial number retrieval, and full X.509 extension enumeration (`ssl_extension_info`) directly inside SQL expressions.

## Primary Sources

- [PostgreSQL Documentation -- `sslinfo`](https://www.postgresql.org/docs/current/sslinfo.html)
- [PostgreSQL Source -- `contrib/sslinfo/sslinfo.c`](https://doxygen.postgresql.org/sslinfo_8c_source.html)
