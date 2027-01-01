# Override ledger and conservative production hold

U4 (#18342), design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` §3.2.
One validated JSON file per Home Manager override records what changed,
host/user/path, reason, issue, timestamp and verification probe. Writers
serialize into unique same-directory temporary files, fsync the complete file,
then atomically hard-link to the deterministic target without replacement.
Competing duplicates get an already-exists error; readers never see partial
JSON. The directory is fsynced before success. If that durability step fails,
the complete record may already be visible, but the command reports durability
unconfirmed and never removes or replaces the published entry.

## Live location and enrollment

The **live amd/user ledger is `/home/user/.local/state/fleet/overrides`**,
not this checkout directory. The recorder defaults to that absolute path,
independent of cwd, HOME or environment. The root switch wrapper pins that
same path, `config.networking.hostName` (not the flake attribute `amd`),
and user `user`. Host/user matching is exact and case-sensitive: use the
configured hostname, not a hostname alias. Historical examples used
`amd-6`; that is not necessarily the deployed hostname.

Deployment does **not** create an empty ledger. Missing, non-directory,
unreadable or malformed ledgers hold forward activation. Before initial
use, as `user`, audit existing live overrides and **every historical
checkout's `nixos/overrides/*.json`**. Copy applicable records to the live
location without overwriting duplicates, reconcile host/user identities,
and validate. Only after that audit, if there truly are no records, create
the empty directory deliberately (`mkdir -p /home/user/.local/state/fleet/overrides`).
Do not initialize an empty directory to evade a hold. This migration is an
operator step; this change neither migrates records nor activates the host.

## Applying a tracked override

As `user`, from a reviewed checkout, use:

```sh
python3 -I scripts/override_ledger.py apply --ledger-dir /home/user/.local/state/fleet/overrides --record entry.json -- switch --flake .#user
python3 -I scripts/override_ledger.py validate --ledger-dir /home/user/.local/state/fleet/overrides
```

The wrapper strictly parses its options before side effects, accepts only
`switch` after `--`, requires an **open** record and records before Home
Manager runs. Failed/partial applies retain their open records. The probe
is recorded, not executed by this wrapper. `record`, `validate` and `list`
remain available for administration. An explicit alternate `--ledger-dir`
is for fixtures/offline use: **it is not covered by the production guard**.
Direct Home Manager calls, older checkout-relative recorder versions and
unrecorded edits are likewise not protected. Do not mix recorder locations.

## Production forward-activation guard

`agent-rebuild-switch` runs the reviewed immutable store copy of
`override_ledger.py guard` using store-pinned Python `-I`, via `runuser -u user`.
The guard refuses root execution; no writable checkout code or ledger probe
runs as root (and this guard never executes probes at all). Its report goes
to the existing run log/journal. It validates **all** records before scope
filtering; malformed foreign records also hold. Any matching open record
(including omitted status) holds with its changed name and issue reference.
Closed records and valid records for other hosts/users do not hold.
An existing empty ledger allows the normal gates to continue.

The check runs before fetching/building and again immediately before the
forward switch, catching records written during the build. Holds fail the
run without activation; rollback paths remain available. There is no
production manifest producer yet, so the guard does **not** infer absorption,
reapply fixes, run probes or auto-close entries. The standalone post-switch
verifier closes an entry only when a passing result carries explicit
`rectification: "absorbed"`; a re-applied fix or missing provenance remains
open and advances its cycle count. Resolve/verify a fix and its ledger status
deliberately; do not close records merely to force a switch.

## Cooperative apply/activation lock

New recorder and root-wrapper versions serialize on the **same existing inode**
`/run/fleet-overrides/activation.lock`. Nix tmpfiles provisions a root:root
0755 directory and root:users 0660 regular file, without cleanup/replacement
rules. Users can open/lock the file but cannot replace it. Never delete,
rotate or recreate an in-use lock. The lock file is not a ledger and does
not initialize or migrate live override records. Deployment/enrollment is
not performed by this change.

The root wrapper validates the trusted directory, file and opened descriptor,
opens read-only, and holds nonblocking exclusive flock across the entire gated
rebuild, final ledger check, switch, health checks and any rollback. Apply
opens the existing inode with no-follow/nonblocking flags and validates
ownership, mode, type and link count; it holds exclusive flock from record
validation through recording and foreground Home Manager completion or
exception. Foreground Home Manager also inherits the locked descriptor so
killing its recorder cannot unlock early; descendants retaining descriptors
can conservatively prolong contention. Neither client creates a missing lock
or falls back elsewhere.
Missing, malformed, inaccessible or busy locks fail closed with a reason;
retry later after a competing operation finishes. CLI parsing completes
before lock side effects. Membership of `users` is required for apply.

This closes the final-check/apply race **only for cooperating new clients**.
Older recorders, direct Home Manager calls, administrative record edits and
unrecorded changes do not take this lock. Explicit alternate ledger directories
still use the production lock but are not examined by the production guard.
Do not call the root rebuild wrapper from inside Home Manager apply: the
nested acquisition fails promptly rather than deadlocking. The lock covers
foreground command lifetimes, not detached work launched by Home Manager.
This is serialization, not protection against a group member deliberately
holding the lock indefinitely. Complete manifest integration, proven
absorption/reapply, post-switch probe closure, and three-cycle escalation
remain U4 work with U2 (#18338).

## Fleet Schedule & CI References

Automated NixOS flake sync and input update schedules are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [daily-flake-sync.yml](../../.github/workflows/daily-flake-sync.yml) — scheduled daily at `0 5 * * *` (UTC).
- [flake-inputs-update.yml](../../.github/workflows/flake-inputs-update.yml) — scheduled daily at `23 7 * * *` (UTC).
