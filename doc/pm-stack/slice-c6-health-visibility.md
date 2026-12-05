# Slice: #3989 C6 — health/watchdog visibility of backup age, active host, restore point

**Issue:** [#3989](https://github.com/developing-today/code/issues/3989) — impl(pm-stack): move stateful services off the laptop and prove host failover
**Criterion:** _"Backup age, active host, restore point, and failed/empty generations are visible in the existing health/watchdog path; no empty directory is reported as a successful backup."_
**Slice type:** evidence/observability slice, not a data migration. This slice pins the "done" state for this criterion to inspectable code and tests on `origin/main` (tip `17c0ed1f019` at slice time).

## Acceptance state (checked against `origin/main`, not the issue's checkboxes)

| Criterion                                                                                                               | State       | Evidence on `origin/main`                                                                                                                                                                                                                                                                                                                                                                   |
| ----------------------------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. Documented deployment target + ownership map; one canonical home and one active writer each                          | Partial     | `doc/pm-stack/current-state-ownership-map-2026-11-05.md` inventories homes/writers/hosts; the map itself records that native-store mapping into Supabase `muse-dev2` and backup-target/retention decisions under #1258 remain unresolved                                                                                                                                                    |
| 2. Runtime/data usable laptop-off                                                                                       | Unchecked   | No production cutover; see #1258 rulings and the map's "Relationship to #3989" section (map explicitly declines to claim this)                                                                                                                                                                                                                                                              |
| 3. Route move keeps Cloudflare Access hostname; old writer fenced                                                       | Unchecked   | Fencing approach documented in `doc/pm-stack/COLD-RESTORE-RUNBOOK.md`; the code fence changes referenced in the 2026-11-22 drill record are _drill/runbook_ fencing, not a production failover promotion                                                                                                                                                                                    |
| 4. Cold restore from off-machine verified backup per store + laptop-off drill                                           | Partial     | `doc/pm-stack/restore-drills/2026-11.md` records the 2026-11-22 isolated rehearsal and the 2026-11-23 off-machine simulation (RTO 145 s measured; Kaneo/aggregator RPO misses recorded as gaps); true new-host provisioning still unmeasured                                                                                                                                                |
| 5. Measured RTO/RPO recorded and met or explicitly revised                                                              | Partial     | The same drill record records measured RTO/RPO against #1258 targets and explicitly marks two RPO misses (`aggregator` 20 h 40 m vs 15 min; `kaneo` 20 h 47 m vs 1 h) with named follow-ups                                                                                                                                                                                                 |
| **6. Backup age, active host, restore point, failed/empty generations visible in health/watchdog; empty dir ≠ success** | **Checked** | Implementation: `pm-stack/aggregator/src/host-health.ts`, `pm-stack/aggregator/src/health.ts`, `pm-stack/aggregator/src/watchdog.ts` and friends; tests: `pm-stack/aggregator/test/host-health.test.ts`, `pm-stack/aggregator/test/build-health.test.ts`; suite registered as `pm-stack.aggregator` in `.github/test-suite-registry.json` (invocation `cd pm-stack/aggregator && bun test`) |
| 7. Dev/test path works; rollback without losing writes or two active writers                                            | Unchecked   | Not evaluated by this slice                                                                                                                                                                                                                                                                                                                                                                 |

## The slice's claim

C6's visibility contract is implemented and test-covered on `origin/main`: the health
path reads the active host name and `~/backups/dashboard/.last-run.json`, exposes host,
backup date/finish/result/failing step/archive SHA-256 and destination outcomes, and the
watchdog derives a failed generation by date and failing step — a missing, malformed,
empty, or unverified generation is an unavailable-restore-point item, never a successful
backup (documented in `doc/pm-stack/current-state-ownership-map-2026-11-05.md` §"Health
visibility slice (#3989 criterion 6)"). Splitting that statement out here is what makes
"after this PR, `<command>` shows `<result>`" concrete for the next lane: after C6's
siblings land, `pm-stack/aggregator/test/host-health.test.ts` is the observable gate for
the visibility contract.

## Explicitly not claimed

No cutover, no writer fencing, no restore, no RPO/RTO result, and no change to backup
job behavior. Backup-age _freshness_ of `muse-dev2` (and the checked-in Supabase dump that
names `muse-dev`, not `muse-dev2`) stays open per the map and #1258.

## Next slice (so the next worker starts at step 3, not step 1)

After this PR, the smallest unchecked criterion with fewest prerequisites is **C4/C5**
combined evidence: the drill record already exists but is laptop-executed and excludes
new-host provisioning. The next slice makes one measurable move toward the laptop-off
claim — the shape: "after this PR, `<one command>` shows `<one measured number>` for
off-machine restore source selection / freshness verification" — or, if #1258's
native-store mapping lands first, the owner-map re-record under C1 with two named
canonical homes and two named writers per store.

_Orchestrator note: this doc is the slice's evidence artifact only. It does not tick the
issue checkboxes in GitHub — that happens with the PR link on #3989 (see PR description)._
