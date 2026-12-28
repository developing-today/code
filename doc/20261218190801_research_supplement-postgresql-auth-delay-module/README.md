# Research Supplement: PostgreSQL `auth_delay` Contrib Module

- **Batch**: `21513-b360` (`code-producer-seat`)
- **Track / Cells**: Track H (`H475`-`H477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.4. auth_delay -- pause on authentication failure_ -- https://www.postgresql.org/docs/current/auth-delay.html

## 1. Hook Mechanism and Configuration (`auth_delay.milliseconds`) (H475)

The `auth_delay` contrib module installs a callback on PostgreSQL's `ClientAuthentication_hook` so that whenever a client authentication attempt fails (`status != STATUS_OK`), the backend sleeps for a configurable duration before returning the authentication error to the client:

- **Activation**: Loaded via `shared_preload_libraries = 'auth_delay'` in `postgresql.conf` (requires server restart; there is NO `CREATE EXTENSION auth_delay` SQL wrapper because it registers a backend hook rather than SQL objects).
- **GUC Parameter**:
  - `auth_delay.milliseconds` (`integer`, default `0`, context `PGC_SIGHUP` / reloadable via `pg_reload_conf()`, superuser-only).
  - Setting `auth_delay.milliseconds = 500` causes every failed authentication attempt to pause 500 ms before closing the connection with `FATAL: password authentication failed`.
- **Zero Impact on Valid Logins**: Successful authentications (`STATUS_OK`) bypass the sleep completely, incurring zero added connection latency for legitimate clients.

## 2. Threat Model and Connection-Slot Exhaustion Risk (H476)

PostgreSQL's documentation explicitly warns about the trade-off between brute-force mitigation and Denial-of-Service (DoS) amplification:

- **Mitigation Scope**: Slows down sequential online password-guessing attacks over a single connection stream.
- **Connection-Slot DoS Warning**: Because each sleeping failed-auth backend still occupies a PostgreSQL connection slot (`max_connections`) for `auth_delay.milliseconds`, an attacker opening many parallel connections with invalid credentials can **more easily exhaust `max_connections`** when `auth_delay.milliseconds` is set high (e.g., several seconds).
- **Defense-in-Depth Pairing**: Should be paired with network-level rate limiting (`pg_hba.conf` CIDR restrictions, PgBouncer, firewall/fail2ban) and strong SCRAM-SHA-256 or certificate/mTLS authentication rather than used as a sole brute-force defense.

## 3. Spec-Gen Invariants and Test Targets (H477)

- **Hook Chaining**: `auth_delay` saves and invokes any previously installed `ClientAuthentication_hook` before checking `status != STATUS_OK`, preserving composability with other authentication modules.
- **Database & Security Test Targets**:
  1. Verify a failed login with `auth_delay.milliseconds = 500` takes `>= 500ms` wall-clock time before returning `FATAL`.
  2. Verify a valid login on the same server completes immediately without waiting for `auth_delay.milliseconds`.
  3. Verify `auth_delay.milliseconds` can be adjusted via `ALTER SYSTEM SET` + `SELECT pg_reload_conf()` without restarting PostgreSQL (`PGC_SIGHUP`).
  4. Verify non-superuser roles cannot modify `auth_delay.milliseconds` (`ERROR: permission denied to set parameter`).
- **Primary Source**: PostgreSQL Documentation, _F.4. auth_delay -- pause on authentication failure_ -- https://www.postgresql.org/docs/current/auth-delay.html
