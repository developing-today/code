# id-pg PostgREST contract fixture

`init.sql` is loaded into a disposable PostgreSQL database before PostgREST
starts. It creates two schemas: `api` (exposed) and `fixture_private`
(unexposed, holding helper functions `raise_fixture_error()` and `slow_value()`
so `fixture_reader` has no `EXECUTE` privilege on any `api` object and cannot
call them via `/rpc`). Expose only schema `api` with `PGRST_DB_SCHEMAS=api`,
use `authenticator` (`NOINHERIT LOGIN`) as the authenticator role and
`fixture_reader` (`NOLOGIN`, granted to `authenticator`) as the anonymous role,
and set `PGRST_JWT_SECRET` to a test-only secret of at least 32 bytes. The
authenticator's database password is `fixture_password`.

The runtime URL is supplied as `ID_PG_POSTGREST_URL`. Run the offline unit
inventory (`injectable_transport_maps_every_declared_pg_type`,
`injectable_transport_matches_the_shared_failure_inventory`) without a database
using `cargo test -p id-pg --test postgrest_unit`; the live contract cases
(`real_postgrest_maps_every_declared_pg_type`,
`real_postgrest_matches_the_shared_failure_inventory`) are ignored by default
and must be explicitly enabled with
`cargo test -p id-pg --test postgrest_contract -- --ignored`. The latter fails
if `ID_PG_POSTGREST_URL` is missing. Every live success and source-side failure
goes through real PostgREST/PostgreSQL. Only the impossible “HTTP 200 with HTML”
case (`Fault::NonJson`) uses the harness's one-shot local HTTP server, since
PostgREST does not produce that success response.

Contract enum and views in schema `api`:

- `fixture_state`: enum `('ready', 'done')` backing `contract_values.enum_v`.
- `contract_values`: one deterministic 25-column row covering every `PgType`,
  including JSON/JSONB opaque and declared shapes, `null_v`, and
  `int8_v = 9223372036854775000::bigint` (which JSON parsers must not round).
- `nan_value`: PostgreSQL's non-finite double precision (`'NaN'::double precision`)
  JSON representation.
- `sql_failure`: calls `fixture_private.raise_fixture_error()`, raising
  SQLSTATE `PT503` (`MESSAGE = 'contract fixture failure'`), which PostgREST
  maps to HTTP 503.
- `slow_value`: calls `fixture_private.slow_value()` (`pg_sleep(5)`), exceeding
  the 1-second curl deadline (`transport.timeout_seconds = 1`) set for
  `Fault::Deadline` in `postgrest_contract.rs`.

The script initializes a test fixture only; the user-facing HTTP credential
case supplies a deliberately invalid bearer JWT. Do not use these credentials
outside disposable CI containers.

## Scheduled verification & fleet registry

- **Contract workflow:** [`.github/workflows/id-pg-postgrest-contract.yml`](../../../../../../../.github/workflows/id-pg-postgrest-contract.yml) runs on a daily `19 6 * * *` (`06:19 UTC`) schedule and `workflow_dispatch` (`postgrest-contract` job, `25 min` timeout, running `nix develop ./pkgs/id --command bash pkgs/id/scripts/test-postgrest-contract.sh`).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../../../doc/fleet-schedule-registry.md).
