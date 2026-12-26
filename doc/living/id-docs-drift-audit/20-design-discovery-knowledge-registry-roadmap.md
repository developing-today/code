# ID Docs Drift Audit — Slice 20: Design (Discovery, Knowledge, Registry, Roadmaps)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T04:22:43Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/discovery-curation.md`, `pkgs/id/book/design/knowledge-layer.md`, `pkgs/id/book/design/registry-endpoint.md`, `pkgs/id/book/design/high-level-roadmap.md`, `pkgs/id/book/design/roadmap-and-issue-map.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                   | Claim summary                                                                                                                                     | Code `file:line` (symbol)                                                                      | Verdict          | Disposition / Notes                                                                                                                                          |
| -------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `DDR-01` | `pkgs/id/book/design/discovery-curation.md:145`   | Curated-default vs fresh-self-host settings differ only in default registry subscriptions (`fresh_self_host` follows none), not protocol branches | `pkgs/id/crates/id-cli/src/cli/mod.rs:554-559 (`--registry-list`, `--registry-key`)`           | **holds**        | Consistent: `registry_lists` defaults to empty `Vec<PathBuf>` unless operator passes `--registry-list`.                                                      |
| `DDR-02` | `pkgs/id/book/design/knowledge-layer.md:75`       | `id-import-notion` ships as a default workspace member; the other five note importers remain design-only                                          | `pkgs/id/Cargo.toml:61-85 (`default-members`contains`crates/id-import-notion`)`                | **holds**        | Exact match: `crates/id-import-notion` is in `workspace.default-members`.                                                                                    |
| `DDR-03` | `pkgs/id/book/design/registry-endpoint.md:29-33`  | `id registry` CLI and `/api/registry` HTTP routes (`worlds`, `worlds/{world}`, `lists`, `counters`) ship behind `id serve --web --registry-list`  | `pkgs/id/crates/id-cli/src/cli/registry.rs:1; `pkgs/id/crates/id-web/src/registry.rs:169-172`` | **holds**        | Exact match on all four `/api/registry/*` routes and the `id registry` CLI module.                                                                           |
| `DDR-04` | `pkgs/id/book/design/high-level-roadmap.md:78`    | The Bevy native reference shell speaks `pkgs/id/contract/shell-contract.v1.json` (historical census dated 2026-11-30)                             | `pkgs/id/contract/shell-contract.v1.json:1; `pkgs/id/crates/id-native-shell/Cargo.toml:2``     | **holds**        | Contract and native shell crate both exist; open/closed issue census is explicitly dated `2026-11-30T10:26Z`.                                                |
| `DDR-05` | `pkgs/id/book/design/roadmap-and-issue-map.md:31` | Catalogues historical design records and issue clusters (including `id walk` skeleton for #9106)                                                  | `pkgs/id/crates/id-cli/src/cli/mod.rs:760 (`Command`)`                                         | **unverifiable** | Historical index of design documents and GitHub issue numbers; issue-state reconciliation requires live GitHub tracker audit rather than static code checks. |

## Re-runnable Verification Method

```bash
grep -n '/api/registry/' pkgs/id/crates/id-web/src/registry.rs
grep -n 'id-import-notion' pkgs/id/Cargo.toml
grep -n 'registry_lists' pkgs/id/crates/id-cli/src/cli/mod.rs
```

## Notes

- Completes `pkgs/id/book/design/` (20/20 chapters audited).
- `high-level-roadmap.md` and `roadmap-and-issue-map.md` are explicitly dated historical census/index records; shipped code pointers verified cleanly.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `DDR-01` | `pkgs/id/book/design/discovery-curation.md:145` | Curated-default vs fresh-self-host settings differ only in default registry subscriptions (`fresh_self_host` follows none), not protocol branches | `pkgs/id/crates/id-cli/src/cli/mod.rs:554-559 (`--registry-list`, `--registry-key`)` | **holds** | Consistent: `registry_lists` defaults to empty `Vec<PathBuf>` unless operator passes `--registry-list`. |
  | `DDR-02` | `pkgs/id/book/design/knowledge-layer.md:75` | `id-import-notion` ships as a default workspace member; the other five note importers remain design-only | `pkgs/id/Cargo.toml:61-85 (`default-members`contains`crates/id-import-notion`)` | **holds** | Exact match: `crates/id-import-notion` is in `workspace.default-members`. |
  | `DDR-03` | `pkgs/id/book/design/registry-endpoint.md:29-33` | `id registry` CLI and `/api/registry` HTTP routes (`worlds`, `worlds/{world}`, `lists`, `counters`) ship behind `id serve --web --registry-list` | `pkgs/id/crates/id-cli/src/cli/registry.rs:1; `pkgs/id/crates/id-web/src/registry.rs:169-172`` | **holds** | Exact match on all four `/api/registry/*` routes and the `id registry` CLI module. |
| `DDR-04` | `pkgs/id/book/design/high-level-roadmap.md:78` | The Bevy native reference shell speaks `pkgs/id/contract/shell-contract.v1.json` (historical census dated 2026-11-30) | `pkgs/id/contract/shell-contract.v1.json:1; `pkgs/id/crates/id-native-shell/Cargo.toml:2`` | **holds** | Contract and native shell crate both exist; open/closed issue census is explicitly dated `2026-11-30T10:26Z`. |
  | `DDR-05` | `pkgs/id/book/design/roadmap-and-issue-map.md:31` | Catalogues historical design records and issue clusters (including `id walk` skeleton for #9106) | `pkgs/id/crates/id-cli/src/cli/mod.rs:760 (`Command`)` | **unverifiable** | Historical index of design documents and GitHub issue numbers; issue-state reconciliation requires live GitHub tracker audit rather than static code checks. |
