# ID Docs Drift Audit — Slice 30: Research Part 10 (Starter Catalogue, Store, Surface Coverage, Tokens)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T05:20:18Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`590a9d300b`, 2026-12-31 UTC):** Re-audited statically against `590a9d300b7e0bda1cc2e72360ba8bed124df4a0` (`compiled_by_producer: false`). `pkgs/id/book/research/surface-coverage.md:22` now carries a `92c41d8f` status update noting live `shell-contract.v1.json` revision `30` (`103` frames: `56` client, `47` server, `4` transports) while preserving the Nov 23 table (`RS10-04`), **however** that status update itself cites `38` workspace packages (`32` crates under `crates/`) vs. live `pkgs/id/Cargo.toml:23-62` (**39** packages / **33** crates including `crates/id-store-postgres` at line `30`; `RS10-03`). `pkgs/id/apps/` remains at `382` `app.toml` manifests (`RS10-01`). Live tallies remain **3 holds | 2 drifted | 0 unverifiable**.

> **Status update (`684bdde9c1`, 2026-12-28 UTC):** Re-verified against `origin/main` (`684bdde9c1`). `pkgs/id/apps/` (`RS10-01`) remains at `382` packaged app directories; `port-v1.json` (25 vectors), the IndexedDB adapter/test (`RS10-02`), and `id-currency-registry` (`RS10-05`, `Cargo.toml:23-62`) still hold; and both `surface-coverage.md` drifts persist (`39` Cargo workspace packages in `RS10-03` and `shell-contract.v1.json` revision `30` / `103` frames in `RS10-04`). Cleaned up nested-backtick code spans across `RS10-02`–`RS10-05`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/starter-catalogue.md`, `pkgs/id/book/research/store.md`, `pkgs/id/book/research/surface-coverage.md`, `pkgs/id/book/research/tokens.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `2` drifted | `0` unverifiable

## Claim Verification Matrix

| ID        | Doc `file:line`                                    | Claim summary                                                                                                                                                                                   | Code `file:line` (symbol)                                                                                                                          | Verdict     | Disposition / Notes                                                                                                        |
| --------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------- |
| `RS10-01` | `pkgs/id/book/research/starter-catalogue.md:13,20` | Starter catalogue describes apps under `pkgs/id/apps/` verified on disk                                                                                                                         | `pkgs/id/apps/ (382 packaged app directories present)`                                                                                             | **holds**   | Verified: `pkgs/id/apps/` directory exists and holds the starter apps.                                                     |
| `RS10-02` | `pkgs/id/book/research/store.md:13,24,28-29`       | Shared fixture `pkgs/id/tests/fixtures/port-v1.json` has 25 steps, and browser IndexedDB adapter/test live at `pkgs/id/browser/src/indexeddb_store.ts` and `test/indexeddb_conformance.test.ts` | `pkgs/id/tests/fixtures/port-v1.json` (25 vectors), `pkgs/id/browser/src/indexeddb_store.ts`, `pkgs/id/browser/test/indexeddb_conformance.test.ts` | **holds**   | Exact match on 25 fixture vectors and both TypeScript IndexedDB files.                                                     |
| `RS10-03` | `pkgs/id/book/research/surface-coverage.md:12`     | Cargo workspace has 17 packages (16 member manifests under `crates/` plus root `id`)                                                                                                            | `pkgs/id/Cargo.toml:23-62` (`[workspace] members`)                                                                                                 | **drifted** | fix doc: workspace now has 39 packages (root `id` + 33 crates under `crates/` + `firmware` + 4 `examples/flock-*` crates). |
| `RS10-04` | `pkgs/id/book/research/surface-coverage.md:14`     | Shell frames total 78 (43 client and 35 server names) in `id-shell` v1 revision 15                                                                                                              | `pkgs/id/contract/shell-contract.v1.json:4` (`"revision": 30`, 56 client + 47 server = 103 frames)                                                 | **drifted** | fix doc: `shell-contract.v1.json` is now revision 30 with 103 total frames (56 client, 47 server).                         |
| `RS10-05` | `pkgs/id/book/research/tokens.md:18`               | Root package depends on `id-currency-registry`                                                                                                                                                  | `pkgs/id/crates/id-currency-registry/Cargo.toml:1`, `pkgs/id/Cargo.toml:23-62`                                                                     | **holds**   | Exact match: `crates/id-currency-registry` is a workspace member and dependency.                                           |

## Re-runnable Verification Method

```bash
python3 -c 'import json; d=json.load(open("pkgs/id/contract/shell-contract.v1.json")); print(d["revision"], len(d["client_frames"]), len(d["server_frames"]))'
test -f pkgs/id/browser/src/indexeddb_store.ts && test -f pkgs/id/browser/test/indexeddb_conformance.test.ts && echo OK
```

## Notes

- Completes `pkgs/id/book/research/` (48/48) and the full `pkgs/id/book/` drift audit (129/129 chapters across 30 slices).
- `research/surface-coverage.md:12,14` drifted on workspace package count (17 vs 39) and shell-contract revision/frame count (rev 15 / 78 frames vs rev 30 / 103 frames).

## Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules L732–L841 verified 95/96 matched across 190 `.github/workflows/*.yml` files at `2b300d9031e4` (`.github/workflows/id-mark-assets.yml` pending registry addition)).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *`, `workflow_dispatch`).
- **Related living specifications & audited chapter**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`surface-coverage.md`](../../../pkgs/id/book/research/surface-coverage.md), [`shell-contract.v1.json`](../../../pkgs/id/contract/shell-contract.v1.json).
