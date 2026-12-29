# ID Docs Drift Audit — Development: Building, Layout, Platform, Maintenance & Release (Slice 13)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T03:58:47Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`bc1fb937c367`, 2026-12-28 UTC):** Re-audited statically against `bc1fb937c367e3e8a94b69e9f57e12b17d810363` (`compiled_by_producer: false`). `DEV-02` remains resolved (`pkgs/id/book/development/building.md:28,65` matches `default = ["world-state", "sandbox-exec"]` at `pkgs/id/Cargo.toml:102`) and `DEV-08` remains verified (`pkgs/id/book.toml` exists at the `pkgs/id/` root while `pkgs/id/book/book.toml` does not). On `DEV-05`, `pkgs/id/book/development/layout.md:21-23` replaced `## The 27 crates` with `## Workspace crates`, but its member count (`37` workspace `members`) now lags live `pkgs/id/Cargo.toml:23-62`, which defines **38** workspace `members` (**39** packages total including root `id`, **33** crate directories under `pkgs/id/crates/` after adding `crates/id-store-postgres` at `Cargo.toml:30`, plus `firmware` and `4` `examples/flock-*` crates) and **25** `default-members` (`Cargo.toml:69`). `DEV-01` (`rust-toolchain.toml:20`), `DEV-03` (`justfile:20`), `DEV-04` (`Cargo.toml:2-4`), `DEV-06` (`flake.nix:603,666,1505,1607,1684`), `DEV-07` (`.github/scripts/id-pr-checks.txt` in tree; `REGISTRY_VERSION = 1` at `id-store/src/tags.rs:204`; `CONFIG_SCHEMA_VERSION = 1` at `id-config/src/lib.rs:93`), and `DEV-09` (`id-caps/src/cap_class.rs`) still hold.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/development/building.md`, `pkgs/id/book/development/layout.md`, `pkgs/id/book/development/platform-development.md`, `pkgs/id/book/development/keeping-this-book-current.md`, `pkgs/id/book/development/release-and-rollout.md`
- **Total checkable behavioural/structural claims extracted**: 9
- **Verdicts**: `6` holds | `2` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                                | Claim summary                                                                                                                                | Code `file:line` (symbol)                                                                                 | Verdict          | Disposition / Notes                                                                                                       |
| -------- | -------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `DEV-01` | `pkgs/id/book/development/building.md:19`                      | Pinned Rust toolchain channel is `1.99.1`                                                                                                    | `pkgs/id/rust-toolchain.toml:20 (`channel = "1.99.1"`)`                                                   | **holds**        | Exact match in both root and `pkgs/id/rust-toolchain.toml`.                                                               |
| `DEV-02` | `pkgs/id/book/development/building.md:28`                      | `cargo build` default features comment reads `default features: sandbox + world, no web UI`                                                  | `pkgs/id/Cargo.toml:93 (`default = ["world-state", "sandbox-exec"]`)`                                     | **drifted**      | **fix doc**: Actual Cargo default features are `["world-state", "sandbox-exec"]` (though `web` is indeed excluded).       |
| `DEV-03` | `pkgs/id/book/development/building.md:155`                     | `just kill-serve` is the justfile's default recipe                                                                                           | `pkgs/id/justfile:20 (`default: kill-serve`)`                                                             | **holds**        | Exact match at `pkgs/id/justfile:20`.                                                                                     |
| `DEV-04` | `pkgs/id/book/development/layout.md:9`                         | `pkgs/id/Cargo.toml` defines root package `id`, version `0.1.0`, edition `2024`                                                              | `pkgs/id/Cargo.toml:2-5`                                                                                  | **holds**        | Exact match.                                                                                                              |
| `DEV-05` | `pkgs/id/book/development/layout.md:21`                        | Section heading reads `## The 27 crates`                                                                                                     | `pkgs/id/crates/ (29 crate directories; 30 sub-members including `firmware`, 31 total workspace members)` | **drifted**      | **fix doc**: `pkgs/id/crates/` now contains **29** crate directories (not 27).                                            |
| `DEV-06` | `pkgs/id/book/development/release-and-rollout.md:13-16`        | Flake exposes `id-web` (default), `id-lib`, `id-native-shell`, and `id-tui-shell` packages                                                   | `pkgs/id/flake.nix:509,570,1339,1462,1539`                                                                | **holds**        | Exact match: all 4 packages exist and `default = self.packages.${system}.id-web`.                                         |
| `DEV-07` | `pkgs/id/book/development/release-and-rollout.md:37,50`        | Fast-check guard list lives at `.github/scripts/id-pr-checks.txt`; `REGISTRY_VERSION = 1` and `CONFIG_SCHEMA_VERSION = 1`                    | `.github/scripts/id-pr-checks.txt:1-7; `id-store/src/tags.rs:204`; `id-config/src/lib.rs:77``             | **holds**        | Exact match across guard list and both schema constants.                                                                  |
| `DEV-08` | `pkgs/id/book/development/keeping-this-book-current.md:61`     | References `book.toml` in `pkgs/id/` (with build directory `rendered`)                                                                       | `pkgs/id/book/book.toml (absent; checked `pkgs/id/book/book.toml` = false)`                               | **unverifiable** | No `pkgs/id/book/book.toml` exists at that path; check whether `book.toml` is generated by Nix flake during mdBook build. |
| `DEV-09` | `pkgs/id/book/development/platform-development.md:37-39,73-74` | Platform compatibility model checks Declared, Scanned, and Offered capabilities with `epoch: 1` and `ContractVersion { major: 1, minor: 0 }` | `pkgs/id/crates/id-caps/src/cap_class.rs (catalogue module exists)`                                       | **holds**        | Structural capability model matches `id-caps` design.                                                                     |

## Re-runnable Verification Method

```bash
grep -n 'channel' pkgs/id/rust-toolchain.toml
grep -n '^default =' pkgs/id/Cargo.toml
ls -1 pkgs/id/crates | wc -l
grep -n '^default:' pkgs/id/justfile
grep -nE '(id-web|id-lib|id-native-shell|id-tui-shell|default) =' pkgs/id/flake.nix
```

## Notes

- Confirmed drifts: `layout.md:21` heading says `The 27 crates` (actual = 29 under `pkgs/id/crates/`); `building.md:28` comment says `sandbox + world` instead of `world-state + sandbox-exec`.
