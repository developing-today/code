# ID Docs Drift Audit — Slice 20: Design (Discovery, Knowledge, Registry, Roadmaps)

- **Snapshot commit**: `bf04838c05d9d2403a3ef2c133e297e4e6daa739`
- **Generated (UTC)**: `2026-12-28T18:00:22Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`bf04838c05`, 2026-12-28 UTC):** Re-audited statically against `bf04838c05d9d2403a3ef2c133e297e4e6daa739` (`compiled_by_producer: false`). `DDR-02` has been reconciled in the matrix below: `pkgs/id/Cargo.toml:43-45,89-91` ships **three** importer crates in both `workspace.members` and `workspace.default-members` (`crates/id-import-notion`, `crates/id-import-local`, `crates/id-import-atproto`), matching `pkgs/id/book/design/knowledge-layer.md:125`. `DDR-01`, `DDR-03`, and `DDR-04` hold with refreshed live line offsets; `DDR-05` remains unverifiable.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/discovery-curation.md`, `pkgs/id/book/design/knowledge-layer.md`, `pkgs/id/book/design/registry-endpoint.md`, `pkgs/id/book/design/high-level-roadmap.md`, `pkgs/id/book/design/roadmap-and-issue-map.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                     | Code `file:line` (symbol)                                                                                                       | Verdict          | Disposition / Notes                                                                                                                                          |
| -------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `DDR-01` | `pkgs/id/book/design/discovery-curation.md:148,167` | Curated-default vs fresh-self-host settings differ only in default registry subscriptions (`fresh_self_host` follows none), not protocol branches | `pkgs/id/crates/id-cli/src/cli/mod.rs:573-577` (`registry_lists`, `registry_keys`)                                              | **holds**        | Consistent: `registry_lists` defaults to empty `Vec<PathBuf>` unless operator passes `--registry-list`.                                                      |
| `DDR-02` | `pkgs/id/book/design/knowledge-layer.md:125`        | Three importer crates (`id-import-notion`, `id-import-local`, `id-import-atproto`) ship under `pkgs/id/crates/` as default workspace members      | `pkgs/id/Cargo.toml:43-45,89-91` (`workspace.members` & `workspace.default-members`: `crates/id-import-{notion,local,atproto}`) | **holds**        | Exact match: all three importer crates are present in both `workspace.members` and `workspace.default-members`.                                              |
| `DDR-03` | `pkgs/id/book/design/registry-endpoint.md:29-34`    | `id registry` CLI and `/api/registry` HTTP routes (`worlds`, `worlds/{world}`, `lists`, `counters`) ship behind `id serve --web --registry-list`  | `pkgs/id/crates/id-cli/src/cli/registry.rs:1`; `pkgs/id/crates/id-web/src/registry.rs:169-172`                                  | **holds**        | Exact match on all four `/api/registry/*` routes and the `id registry` CLI module.                                                                           |
| `DDR-04` | `pkgs/id/book/design/high-level-roadmap.md:78`      | The Bevy native reference shell speaks `pkgs/id/contract/shell-contract.v1.json` (historical census dated 2026-11-30)                             | `pkgs/id/contract/shell-contract.v1.json:1`; `pkgs/id/crates/id-native-shell/Cargo.toml:2`                                      | **holds**        | Contract and native shell crate both exist; open/closed issue census is explicitly dated `2026-11-30T10:26Z`.                                                |
| `DDR-05` | `pkgs/id/book/design/roadmap-and-issue-map.md:31`   | Catalogues historical design records and issue clusters (including `id walk` skeleton for #9106)                                                  | `pkgs/id/crates/id-cli/src/cli/mod.rs:828` (`pub enum Command`)                                                                 | **unverifiable** | Historical index of design documents and GitHub issue numbers; issue-state reconciliation requires live GitHub tracker audit rather than static code checks. |

## Re-runnable Verification Method

```bash
grep -n '/api/registry/' pkgs/id/crates/id-web/src/registry.rs
grep -n 'id-import-' pkgs/id/Cargo.toml
grep -n 'registry_lists' pkgs/id/crates/id-cli/src/cli/mod.rs
```

## Notes

- Completes `pkgs/id/book/design/` (20/20 chapters audited).
- `knowledge-layer.md:125` and `pkgs/id/Cargo.toml:43-45,89-91` align on all three shipped importer crates (`id-import-notion`, `id-import-local`, `id-import-atproto`).
- `high-level-roadmap.md` and `roadmap-and-issue-map.md` are explicitly dated historical census/index records; shipped code pointers verified cleanly at `bf04838c05`.

## Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (verified at `740027eb6414`; Surface 4 currently lists 95 of 96 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`): scheduled at `41 8 * * *` (UTC) with `workflow_dispatch`.
