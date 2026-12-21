# Savings Goal

Plan equal weekly deposits to reach a target. For a $500 goal with $125 already saved and eight weeks left, save $46.88 per week for four weeks and then $46.87 per week for four weeks. Extra cents go into the earliest deposits.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#savings-goal) or enter `plan 500 125 8` on the line-based host. The `example` and `reset` commands work across hosts.

Enter a positive target of up to $999999.99, existing savings between $0 and $999999.99, and 1 to 5200 whole weeks. This calculation assumes no interest or fees. It makes no transfers or network requests.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `plan 500.00 125.00 8`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.
