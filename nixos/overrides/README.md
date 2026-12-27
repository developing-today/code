# Override ledger

One JSON file per Home Manager override, written by the apply action in
the same action that applies the override (#18342, design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` §3.2).

Each entry states what changed (unit / package / config), where (host,
user, path), why, the issue link, when, and a verification probe that
proves the fix is live. Use the apply wrapper to validate and write the
record before Home Manager can change the live generation:

```sh
python3 -I scripts/override_ledger.py apply --ledger-dir nixos/overrides --record entry.json -- switch --flake .#user
```

The wrapper accepts only `home-manager switch` after `--`, and parses
its own options before writing the ledger or starting a subprocess. The
record remains open if Home Manager fails or cannot start: an interrupted
switch may have applied part of the requested fix, so dropping the record
could leave that fix untracked. For ledger administration, entries can
also be created and validated fail-closed with `scripts/override_ledger.py`:

```sh
python3 -I scripts/override_ledger.py record --ledger-dir nixos/overrides --record entry.json
python3 -I scripts/override_ledger.py validate --ledger-dir nixos/overrides
```

A malformed or unverifiable entry is rejected at write time, and loading
the ledger fails on any malformed file — an entry is never silently
skipped. The pre-switch gate, reapply/rectify, post-switch probe closure
and three-cycle escalation land with/after the U2 rebuild engine
(#18338); they are not part of this directory yet.
