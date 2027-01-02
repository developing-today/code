# ID Docs Drift Audit — Slice 30: Research Part 10 (Starter Catalogue, Store, Surface Coverage, Tokens)

- **Snapshot commit**: `ea24b05fad95e692669a22507f349934cbcc8c7c` (prior snapshot `37942e92da6e59f5c97718506af173dcdd4568a2`)
- **Generated (UTC)**: `2027-01-02T16:42:00Z` (prior `2027-01-02T11:18:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`ea24b05fad95`, 2027-01-02T16:42:00Z):** Re-audited statically against `ea24b05fad95e692669a22507f349934cbcc8c7c` (`compiled_by_producer: false`). `pkgs/id/apps/` (`RS10-01`) holds **393** immediate-child `pkgs/id/apps/*/app.toml` manifests. `pkgs/id/book/research/surface-coverage.md:22` still carries the `92c41d8f` status update noting live `shell-contract.v1.json` revision `30` (`103` frames: `56` client, `47` server, `4` transports) while preserving the Nov 23 table (`RS10-04`), and still cites `38` workspace packages (`32` crates under `crates/`) vs. live `pkgs/id/Cargo.toml:23-62` (**39** packages / **38** `workspace.members` / **33** crates including `crates/id-store-postgres` at line `30` / **25** `default-members`; `RS10-03`). `RS10-02` (`port-v1.json` 25 vectors + IndexedDB files) and `RS10-05` (`id-currency-registry` at `Cargo.toml:36`) hold. Live tallies remain **3 holds | 2 drifted | 0 unverifiable**. Reconciled Surface 4 parity (`doc/fleet-schedule-registry.md`, `1071` lines, heading at `L792`): `105/106` top-level `on.schedule` workflows registered across `202` workflows (`.github/workflows/tofu-cloudflare.yml` unregistered), `.github/workflows/pm-scheduled.yml` triggers (`workflow_call` at `L24`, `workflow_dispatch` at `L41`), and `id-mark-assets.yml` registry line anchor (`L911`, previously `L874`).

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/starter-catalogue.md`, `pkgs/id/book/research/store.md`, `pkgs/id/book/research/surface-coverage.md`, `pkgs/id/book/research/tokens.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `2` drifted | `0` unverifiable

## Claim Verification Matrix

| ID        | Doc `file:line`                                    | Claim summary                                                                                                                                                                                   | Code `file:line` (symbol)                                                                                                                          | Verdict     | Disposition / Notes                                                                                                        |
| --------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------- |
| `RS10-01` | `pkgs/id/book/research/starter-catalogue.md:13,20` | Starter catalogue describes apps under `pkgs/id/apps/` verified on disk                                                                                                                         | `pkgs/id/apps/` (393 packaged app manifests present)                                                                                               | **holds**   | Verified: `pkgs/id/apps/` directory exists and holds 393 immediate-child `app.toml` manifests (up from 382).               |
| `RS10-02` | `pkgs/id/book/research/store.md:21,32,36-37`       | Shared fixture `pkgs/id/tests/fixtures/port-v1.json` has 25 steps, and browser IndexedDB adapter/test live at `pkgs/id/browser/src/indexeddb_store.ts` and `test/indexeddb_conformance.test.ts` | `pkgs/id/tests/fixtures/port-v1.json` (25 vectors), `pkgs/id/browser/src/indexeddb_store.ts`, `pkgs/id/browser/test/indexeddb_conformance.test.ts` | **holds**   | Exact match on 25 fixture vectors and both TypeScript IndexedDB files.                                                     |
| `RS10-03` | `pkgs/id/book/research/surface-coverage.md:12,22`  | Cargo workspace has 17 packages in table (16 under `crates/` + root `id`), and L22 status update cites 38 packages (`32` under `crates/`)                                                       | `pkgs/id/Cargo.toml:23-62` (`[workspace] members`)                                                                                                 | **drifted** | fix doc: workspace now has 39 packages (root `id` + 33 crates under `crates/` + `firmware` + 4 `examples/flock-*` crates). |
| `RS10-04` | `pkgs/id/book/research/surface-coverage.md:14`     | Shell frames total 78 (43 client and 35 server names) in `id-shell` v1 revision 15                                                                                                              | `pkgs/id/contract/shell-contract.v1.json:4` (`"revision": 30`, 56 client + 47 server = 103 frames)                                                 | **drifted** | fix doc: `shell-contract.v1.json` is now revision 30 with 103 total frames (56 client, 47 server).                         |
| `RS10-05` | `pkgs/id/book/research/tokens.md:20`               | Root package depends on `id-currency-registry`                                                                                                                                                  | `pkgs/id/crates/id-currency-registry/Cargo.toml:1`, `pkgs/id/Cargo.toml:36`                                                                        | **holds**   | Exact match: `crates/id-currency-registry` is a workspace member and dependency.                                           |

## Re-runnable Verification Method

```bash
python3 -c 'import json; d=json.load(open("pkgs/id/contract/shell-contract.v1.json")); print(d["revision"], len(d["client_frames"]), len(d["server_frames"]))'
test -f pkgs/id/browser/src/indexeddb_store.ts && test -f pkgs/id/browser/test/indexeddb_conformance.test.ts && echo OK
```

## Notes

- Completes `pkgs/id/book/research/` (48/48) and the full `pkgs/id/book/` drift audit (129/129 chapters across 30 slices).
- `research/surface-coverage.md:12,14,22` drifted on workspace package count (17 in table / 38 in L22 note vs 39 live) and shell-contract revision/frame count (rev 15 / 78 frames in table vs rev 30 / 103 frames live).

## Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Fields contract L54–L65 per `#4988`; Surface 4 GitHub Actions schedules at `L792`, `1071` lines, verified **105/106** top-level `on.schedule` workflows registered across `202` `.github/workflows/*.yml` files at `ea24b05fad95`, with `.github/workflows/tofu-cloudflare.yml` unregistered, including [`.github/workflows/id-mark-assets.yml`](../../../.github/workflows/id-mark-assets.yml) at `L911`, previously `L874`; [`.github/workflows/pm-scheduled.yml`](../../../.github/workflows/pm-scheduled.yml) declares `workflow_call` at L24 and `workflow_dispatch` at L41).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
- **Related living specifications & audited chapter**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`surface-coverage.md`](../../../pkgs/id/book/research/surface-coverage.md), [`shell-contract.v1.json`](../../../pkgs/id/contract/shell-contract.v1.json).
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).
