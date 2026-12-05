# Canonical reconciliation runtime

`project-reconcile.sh` is the canonical caller for #10972. The helper import
slice does **not** activate the scheduled caller or authorize a production probe.
A bare invocation defaults to apply: use explicit `--dry-run` for inspection.

## Bundled helpers

The script must be deployed with both sibling libraries, not copied alone:

- `project4-date-proposals.sh`: imported unchanged from hatch-personal commit
  `f7512ec5fa5b2b1f85423c33b3f867fbeed2afb1` (protected roadmap date application).
- `project4-area-proposals.sh`: imported unchanged from hatch-personal commit
  `e3c000d2ca21d5aee9028893ac41ec021d9ec777` (native-parent Area proposals).

These are sourced function libraries, not standalone operator commands. Date
application remains on the existing separate `fleet gh` path; this import does
not change policy or enable a new writer. Area and Horizon are report-only.

The hermetic fixture suite now loads the shipped libraries instead of creating
no-op replacements. Its oracle covers calendar offsets, protection of explicit
dates/Areas, invalid date rejection, hosted-lease zero writes, and sync retries:

```sh
bash pm-stack/pm-service/tools/project-reconcile.test.sh
```

## Activation prerequisites still outstanding

Before changing the Orchestration pass schedule:

1. Deploy the full checkout (the hosted CLI is resolved relative to this script),
   Bash, jq, GNU date, Fleet/gh, and Node with type-transformation support.
2. Provide and verify the authoritative board lease through
   `PROJECT_RECONCILE_WRITER_LEASE_FILE`. No sibling lease file is shipped;
   absence currently permits apply, so deployment must not silently drop the
   existing lease. A configured unreadable/malformed source fails to verifier.
3. Preserve or explicitly migrate `project-reconcile-state.json`, which is still
   read/written beside the script. The deployed tools directory must be writable
   for incremental state persistence; no state-path migration is implemented here.
4. Verify a documented sync-scoped service credential against the deployed sync
   route. Fixture success is not proof of deployed authorization.
5. Switch the actual scheduled invocation to this canonical checkout and update
   `doc/fleet-schedule-registry.md` in the same pass.
6. Execute only a documented, controlled Project #4 old/hosted-path parity probe,
   then post its state-change evidence on #10972. No broad Project writes are
   authorized by this document.
