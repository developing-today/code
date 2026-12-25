# Research Supplement: PostgreSQL `passwordcheck` Contrib Module

- **Batch**: `21513-b355` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H469`-`H471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.26. passwordcheck -- check password strength_ -- https://www.postgresql.org/docs/current/passwordcheck.html

## 1. Hook Mechanism and Activation (`shared_preload_libraries`) (H469)

The `passwordcheck` contrib module installs a callback on PostgreSQL's `check_password_hook` so that every `CREATE USER`, `CREATE ROLE`, `ALTER USER`, or `ALTER ROLE ... PASSWORD '...'` command is validated against minimum password complexity rules before the password hash is stored in `pg_authid`:

- **Activation**: Loaded as a C shared library via `shared_preload_libraries = 'passwordcheck'` in `postgresql.conf` (requires server restart; there is NO `CREATE EXTENSION passwordcheck` SQL wrapper because it registers a backend hook rather than SQL objects).
- **Default Built-In Policy Checks (Without CrackLib)**:
  1. Minimum length of **8 characters**.
  2. Must contain **both letters and non-letters** (digits or punctuation/symbols).
  3. Must **not contain the username** (either verbatim or reversed).
- **Optional CrackLib Build Integration**: When compiled with `USE_CRACKLIB`, `passwordcheck` additionally queries `FascistCheck()` against the system dictionary to reject common dictionary words.

## 2. Pre-Encrypted Password Bypass Limitation (H470)

PostgreSQL's documentation highlights a critical architectural limitation of server-side `check_password_hook` enforcement:

- **Client-Side Pre-Hashing Bypass**: If a client (such as `psql`'s `\password` command or an application driver) pre-computes a `SCRAM-SHA-256` (or legacy `md5`) verifier on the client side and sends `ALTER ROLE u PASSWORD 'SCRAM-SHA-256$...'` to the server, the server never sees the plaintext password.
- Because `passwordcheck` cannot inspect plaintext inside a pre-hashed verifier, it **cannot enforce length or character-class checks** on pre-encrypted password strings (by default, `passwordcheck` silently allows pre-encrypted passwords unless customized to reject them).
- **Operational Implication**: Enforcing strict password complexity requires either sending passwords over TLS in plaintext to the server (`ALTER ROLE ... PASSWORD '...'`) or enforcing complexity in an external identity provider (LDAP/OIDC/Kerberos/GSSAPI) rather than relying solely on `passwordcheck`.

## 3. Spec-Gen Invariants and Test Targets (H471)

- **Scope**: Applies cluster-wide to all databases in the PostgreSQL instance once loaded in `shared_preload_libraries`.
- **Database & Security Test Targets**:
  1. Verify `ALTER ROLE alice PASSWORD 'short1'` (< 8 chars) is rejected with `ERROR: password is too short`.
  2. Verify `ALTER ROLE alice PASSWORD 'abcdefghij'` (letters only, no non-letter) is rejected with `ERROR: password must contain both letters and nonletters`.
  3. Verify `ALTER ROLE alice PASSWORD 'myalice123'` or `'ecila9999'` (contains username or reversed username) is rejected.
  4. Verify `ALTER ROLE alice PASSWORD 'Str0ng!Pass9'` succeeds cleanly, and document/test that pre-hashed `SCRAM-SHA-256$...` input bypasses plaintext complexity checks.
- **Primary Source**: PostgreSQL Documentation, *F.26. passwordcheck -- check password strength* -- https://www.postgresql.org/docs/current/passwordcheck.html
