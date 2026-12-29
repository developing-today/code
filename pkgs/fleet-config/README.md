# fleet-config (Cloudflare D1)

Schema-as-code home for the `fleet-config` D1 database — the tiny
config/registry store for the eight tables moved off Supabase under
#5695: the seven `sources` registries (ainventory, automation,
engineering, finance, home, research, ideas) plus `public_muse_notes`.

- Database: `fleet-config`, UUID `71995a94-7184-4d69-a730-ff7604df02f1`
  (created 2026-11-07; ids are not credentials).
- Design record: `doc/2026-11-24T05-52-04Z_design_tiny-config-d1-cutover/`
  in developing-today/code — the pilot load (54/54 rows) is complete;
  the remaining programme work is the consumer cutover, not data movement.
- `migrations/0001_fleet_config_schema.sql` is the deployed DDL captured
  verbatim from the live database (reconciliation on #17049,
  2026-11-30). Do not apply it against the live database as a change;
  it is the schema of record and a from-scratch provisioning source.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences (`94/94` workflows verified across `187` workflow files).
- [Fleet Check Orchestrator Workflow](../../.github/workflows/fleet-check-orchestrator.yml) — repository CI workflow orchestrating Fleet checks.
- [Patch Series Exchange Contract](../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
