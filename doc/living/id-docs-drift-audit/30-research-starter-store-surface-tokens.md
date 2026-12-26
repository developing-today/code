# ID Docs Drift Audit — Slice 30: Research Part 10 (Starter Catalogue, Store, Surface Coverage, Tokens)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T05:20:18Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/starter-catalogue.md`, `pkgs/id/book/research/store.md`, `pkgs/id/book/research/surface-coverage.md`, `pkgs/id/book/research/tokens.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `3` holds | `2` drifted | `0` unverifiable

## Claim Verification Matrix

| ID        | Doc `file:line`                                    | Claim summary                                                                                                                                                                                   | Code `file:line` (symbol)                                                                                                                          | Verdict     | Disposition / Notes                                                                               |
| --------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------- |
| `RS10-01` | `pkgs/id/book/research/starter-catalogue.md:13,20` | Starter catalogue describes apps under `pkgs/id/apps/` verified on disk                                                                                                                         | `pkgs/id/apps/ (66 packaged app directories present)`                                                                                              | **holds**   | Verified: `pkgs/id/apps/` directory exists and holds the starter apps.                            |
| `RS10-02` | `pkgs/id/book/research/store.md:13,24,28-29`       | Shared fixture `pkgs/id/tests/fixtures/port-v1.json` has 25 steps, and browser IndexedDB adapter/test live at `pkgs/id/browser/src/indexeddb_store.ts` and `test/indexeddb_conformance.test.ts` | `pkgs/id/tests/fixtures/port-v1.json (25 vectors); `pkgs/id/browser/src/indexeddb_store.ts`; `pkgs/id/browser/test/indexeddb_conformance.test.ts`` | **holds**   | Exact match on 25 fixture vectors and both TypeScript IndexedDB files.                            |
| `RS10-03` | `pkgs/id/book/research/surface-coverage.md:12`     | Cargo workspace has 17 packages (16 member manifests under `crates/` plus root `id`)                                                                                                            | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)`                                                                                                 | **drifted** | fix doc: workspace now has 31 packages (root `id` + 29 crates under `crates/` + `firmware`).      |
| `RS10-04` | `pkgs/id/book/research/surface-coverage.md:14`     | Shell frames total 78 (43 client and 35 server names) in `id-shell` v1 revision 15                                                                                                              | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`, 53 client + 44 server = 97 frames)`                                                  | **drifted** | fix doc: `shell-contract.v1.json` is now revision 25 with 97 total frames (53 client, 44 server). |
| `RS10-05` | `pkgs/id/book/research/tokens.md:18`               | Root package depends on `id-currency-registry`                                                                                                                                                  | `pkgs/id/crates/id-currency-registry/Cargo.toml:1; `pkgs/id/Cargo.toml:23-54``                                                                     | **holds**   | Exact match: `crates/id-currency-registry` is a workspace member and dependency.                  |

## Re-runnable Verification Method

```bash
python3 -c 'import json; d=json.load(open("pkgs/id/contract/shell-contract.v1.json")); print(d["revision"], len(d["client_frames"]), len(d["server_frames"]))'
test -f pkgs/id/browser/src/indexeddb_store.ts && test -f pkgs/id/browser/test/indexeddb_conformance.test.ts && echo OK
```

## Notes

- Completes `pkgs/id/book/research/` (48/48) and the full `pkgs/id/book/` drift audit (129/129 chapters across 30 slices).
- `research/surface-coverage.md:12,14` drifted on workspace package count (17 vs 31) and shell-contract revision/frame count (rev 15 / 78 frames vs rev 25 / 97 frames).
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS10-01` | `pkgs/id/book/research/starter-catalogue.md:13,20` | Starter catalogue describes apps under `pkgs/id/apps/` verified on disk | `pkgs/id/apps/ (66 packaged app directories present)` | **holds** | Verified: `pkgs/id/apps/` directory exists and holds the starter apps. |
  | `RS10-02` | `pkgs/id/book/research/store.md:13,24,28-29` | Shared fixture `pkgs/id/tests/fixtures/port-v1.json` has 25 steps, and browser IndexedDB adapter/test live at `pkgs/id/browser/src/indexeddb_store.ts` and `test/indexeddb_conformance.test.ts` | `pkgs/id/tests/fixtures/port-v1.json (25 vectors); `pkgs/id/browser/src/indexeddb_store.ts`; `pkgs/id/browser/test/indexeddb_conformance.test.ts`` | **holds** | Exact match on 25 fixture vectors and both TypeScript IndexedDB files. |
| `RS10-03` | `pkgs/id/book/research/surface-coverage.md:12` | Cargo workspace has 17 packages (16 member manifests under `crates/` plus root `id`) | `pkgs/id/Cargo.toml:23-54 (`[workspace] members`)` | **drifted** | fix doc: workspace now has 31 packages (root `id` + 29 crates under `crates/` + `firmware`). |
| `RS10-04` | `pkgs/id/book/research/surface-coverage.md:14` | Shell frames total 78 (43 client and 35 server names) in `id-shell` v1 revision 15 | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`, 53 client + 44 server = 97 frames)` | **drifted** | fix doc: `shell-contract.v1.json` is now revision 25 with 97 total frames (53 client, 44 server). |
| `RS10-05` | `pkgs/id/book/research/tokens.md:18` | Root package depends on `id-currency-registry` | `pkgs/id/crates/id-currency-registry/Cargo.toml:1; `pkgs/id/Cargo.toml:23-54`` | **holds** | Exact match: `crates/id-currency-registry` is a workspace member and dependency. |
