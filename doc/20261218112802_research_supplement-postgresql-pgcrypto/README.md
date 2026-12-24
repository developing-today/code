# Research Supplement: PostgreSQL `pgcrypto` -- Cryptographic Functions

- Track / Cells: Track H (H454-H456)
- Batch: 21513-b344 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [PostgreSQL Documentation: F.26. pgcrypto](https://www.postgresql.org/docs/current/pgcrypto.html)

## Module Role

`pgcrypto` is a standard PostgreSQL contrib extension providing general-purpose cryptographic hashing, password hashing, and PGP-based encryption functions directly inside SQL queries (`CREATE EXTENSION pgcrypto;`).

## Core Function Families

- **General Hashing (`digest`)**: Computes binary cryptographic digests (for example, `encode(digest('data', 'sha256'), 'hex')`), supporting standard hash algorithms for integrity checks and content addressing.
- **Password Hashing (`crypt` and `gen_salt`, Section F.26.2)**: Purpose-built password hashing primitives designed to generate salted hashes (`crypt(password, gen_salt(...))`) and verify submitted passwords against stored hashes (`pswhash = crypt(candidate, pswhash)`), avoiding fast unsalted digests for credential storage.
- **PGP Encryption (`pgp_sym_encrypt` / `pgp_sym_decrypt` and public-key counterparts)**: Provides OpenPGP-formatted symmetric and asymmetric encryption directly on column values or bytea/text payloads.

## Security and Operational Boundaries

- Passing plaintext keys or passwords in SQL statements can expose secrets in PostgreSQL query logs (`log_statement`), `pg_stat_activity`, or `pg_stat_statements`; parameterized queries and TLS transport are essential whenever server-side cryptographic functions are invoked.
- Prefer modern slow password-hashing algorithms and application-layer key management when database-layer encryption is not strictly required by the threat model.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `c177cd0555ccf858bf90f8b4698625de82cf602d`.
