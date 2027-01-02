# cargo-nextest 0.9.154–0.9.155 (Dec 2026): AI Agent Pager Suppression, Archive Symlinks & `CARGO_TARGET_TMPDIR`, USDT Probes, and Test/Binary JSON Schemas

- **Date:** 2027-01-01
- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b231-v1`)
- **Tracking:** Refs #20785
- **Scope:** Refresh of `cargo-nextest` from `0.9.152` through `0.9.154` (Dec 14, 2026; `0.9.153` skipped due to a release issue) and `0.9.155` (Dec 30, 2026), focusing on CI archive sharding, coding-agent CLI ergonomics, Cargo config precedence parity, USDT observability, and machine-readable JSON schemas.

## 1. Release Timeline & Verified Changes

`cargo-nextest` shipped two substantive late-December 2026 releases (`0.9.154` on December 14 and `0.9.155` on December 30, with `0.9.153` unpublished due to a release issue) ([cargo-nextest changelog](https://nexte.st/changelog/)).

### 0.9.155 (2026-12-30) — Coding-Agent Pager Ergonomics, `CARGO_TARGET_TMPDIR`, & Cargo Config Parity

- **`NEXTEST_PAGER` & `AI_AGENT` pager suppression (`#3798`)** — Introduces `NEXTEST_PAGER` to override `ui.pager` and `ui.paginate` (set to `cat` or `""` to disable paging), while `--no-pager` overrides both ([cargo-nextest env vars](https://nexte.st/docs/configuration/env-vars/), [user config reference](https://nexte.st/docs/user-config/reference/)). When `AI_AGENT` is set to a non-empty value, nextest automatically disables paging so autonomous coding agents running inside a TTY do not hang on `cargo nextest --help` or `list` ([cargo-nextest changelog](https://nexte.st/changelog/)). Pager warnings are also now surfaced with `--help` (`#3796`).
- **Archive extraction creates `CARGO_TARGET_TMPDIR` (`#3792`)** — Extracting a nextest archive now creates the directory Cargo exposes as `CARGO_TARGET_TMPDIR` (contents are still excluded from archives by default) ([archiving docs](https://nexte.st/docs/ci-features/archiving/)). Important caveat: `CARGO_TARGET_TMPDIR` is baked at build time and has no runtime `NEXTEST_` override yet, so tests writing to it still require identical target directory paths across builder and shard runner machines ([cargo-nextest changelog](https://nexte.st/changelog/)).
- **Cargo `--config` & target-runner precedence fixes (`#3785`, `#3786`, `#3787`)** — Matches Cargo when multiple `--config` arguments set the same key (last wins rather than first), ensures exact target-triple runners always beat `target.'cfg(..)'` regardless of source precedence, and fixes a panic when `--config` overrides an env var declared with `relative = true` (resolving against the current directory) ([cargo-nextest changelog](https://nexte.st/changelog/)).

### 0.9.154 (2026-12-14) — Machine-Readable JSON Schemas, Archive Symlinks, Live Status, & USDT Probes

- **JSON Schemas for `test-list` and `binary-list` (`#3756`, `#3760`)** — Adds `cargo nextest self schema test-list` and `cargo nextest self schema binary-list` to emit version-matched JSON Schemas for `cargo nextest list --message-format json` and `--list-type binaries-only --message-format json` ([machine-readable list docs](https://nexte.st/docs/machine-readable/list/), [listing docs](https://nexte.st/docs/listing/)). Complements existing `repo-config` and `user-config` schemas ([configuration reference](https://nexte.st/docs/configuration/reference/)).
- **`archive.include` symlink semantics & macOS `.dSYM` fix (`#3736`)** — Directory symlinks explicitly listed in `archive.include` are now dereferenced and archived instead of skipped; dangling symlinks honor `on-missing` (including `on-missing = "error"`); directory symlinks nested inside an included directory are skipped with a warning rather than archived as empty directories. On macOS with `split-debuginfo = "packed"`, the old behavior created empty `.dSYM` directories that broke subsequent Cargo builds after extraction into a target directory ([cargo-nextest changelog](https://nexte.st/changelog/)).
- **Live status (`t` / `Ctrl-T`) & cancellation fixes (`#3735`)** — Fixes an off-by-one bug where a single unresponsive test was never reported on live status query, and removes stale `DELAY` progress rows and running counts when a run is cancelled mid-retry ([cargo-nextest changelog](https://nexte.st/changelog/)).
- **USDT probe payload fix (`#3746`)** — `run-start` and `run-done` USDT probes now pass `arg1` as a plain UUID string rather than accidentally wrapping it as `{"ok":"<run ID>"}` ([cargo-nextest changelog](https://nexte.st/changelog/)).

## 2. Architecture, Trade-Offs & Failure Modes

- **Build-time path coupling in sharded CI:** Creating `CARGO_TARGET_TMPDIR` at extraction time (`#3792`) eliminates missing-directory failures on ephemeral runners, but does not make `CARGO_TARGET_TMPDIR` relocatable. In Nix sandboxes or heterogeneous GitHub Actions / Cloudflare R2 build-then-shard pipelines where builder and runner paths diverge, tests should still prefer runtime temp directories (`tempfile` / `std::env::temp_dir()`) or enforce a canonical workspace/target mount path.
- **Cross-compilation runner resolution (`#3787`):** Fixing exact-triple precedence over `target.'cfg(..)'` prevents subtle CI mismatches when combining workspace `.cargo/config.toml` Android/Wasm/Linux runners with user-level or `--config` overrides.
- **USDT trace consumers (`#3746`):** Any DTrace/bpftrace/Perfetto bridge scripts that previously worked around `{"ok":"<run ID>"}` on `run-start` / `run-done` must be updated to parse the plain UUID string when bumping past `0.9.154`.
- **Archive symlink hygiene (`#3736`):** Because nested directory symlinks inside `archive.include` are now skipped with a warning, Nix-symlinked fixture directories nested inside an archived folder must either be listed directly in `archive.include` or dereferenced prior to archiving.

## 3. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `super`, `launchpad`, Nix/R2 CI)

1. **Automated agent & scheduled CI runs:** Setting `AI_AGENT=1` (or `NEXTEST_PAGER=""`) in agent shells and Nix devShells guarantees `cargo nextest` never blocks on a pager during automated triage.
2. **Sharded test-archive validation:** Pinning `cargo-nextest >= 0.9.155` unlocks both the macOS `split-debuginfo = "packed"` `.dSYM` fix (`#3736`) and automatic `CARGO_TARGET_TMPDIR` creation (`#3792`) for sharded `id` and `fleet` test archives.
3. **Typed CI shard planners:** Consuming `cargo nextest self schema test-list` and `binary-list` lets custom shard schedulers or Launchpad/CI scripts validate JSON payloads against the pinned nextest version without drift.
4. **Cross-target Android/Wasm runner configs:** `#3786` and `#3787` remove config-precedence divergence between `cargo test` and `cargo nextest` when passing `--config` overrides for `wasm32-*` or Android runners.

## 4. Related Research Catalog Notes

- [cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md](cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
- [cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md](cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md)
- [cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md](cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)
- [cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter.md](cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter.md)
- [rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md](rust-1101-dec-2026-release-audit-stabilizations-abi-cargo-and-migration-for-id-fleet-and-roc-2026.md)
