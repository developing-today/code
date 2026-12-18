# ID Docs-vs-Code Drift Audit — Library Crates, Facade, Guests, and Worlds/Caps

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T00:53:36Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/library/crates.md`, `pkgs/id/book/library/data-crates.md`, `pkgs/id/book/library/facade.md`, `pkgs/id/book/library/guests-and-shells.md`, `pkgs/id/book/library/worlds-and-caps.md`
- **Total checkable behavioural/structural claims extracted**: 28
- **Verdicts**: `6` holds | `22` drifted | `0` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `LIB-01` | `pkgs/id/book/library/crates.md:5` | Workspace has 31 members (root `id` + 29 under `crates/` + `id-firmware`) and 24 default members | `pkgs/id/Cargo.toml (`[workspace].members` = 30 sub-members + root = 31; `default-members` = 24)` | **holds** | Exact match: 30 listed sub-members + root package `.` = 31 total; 24 default members. |
| `LIB-02` | `pkgs/id/book/library/crates.md:5` | The 30 sub-members declare 461 `pub mod` items in total across their `src/lib.rs` files | `pkgs/id/crates/*/src/lib.rs + pkgs/id/firmware/src/lib.rs (total = 475 `pub mod`)` | **drifted** | **fix doc**: Actual total is **475** (+14 across `id-core`, `id-caps`, `id-store`, `id-sync`, `id-render`). |
| `LIB-03` | `pkgs/id/book/library/crates.md:7` | Refers to "The three shells" as separate consumers | `pkgs/id/contract/shell-suite.v1.json (`shells`: 6 entries) & workspace crates (`id-native-shell`, `id-hw-shell`, `id-tui-shell`)` | **holds** | Holds narrowly for the 3 dedicated shell workspace crates (`id-native-shell`, `id-hw-shell`, `id-tui-shell`), though lines 18/26/114 contradict this by saying 'Both shells'. |
| `LIB-04` | `pkgs/id/book/library/crates.md:18` | "Both shells" production-depend on the facade only (`default-features = false, features = ["world"]`), omitting `id-tui-shell` | `pkgs/id/crates/id-tui-shell/Cargo.toml (`[dependencies].id`), `id-native-shell/Cargo.toml`, `id-hw-shell/Cargo.toml`` | **drifted** | **fix doc**: All **three** shell crates (`id-native-shell`, `id-hw-shell`, `id-tui-shell`) production-depend on `id` with `default-features = false, features = ["world"]`. |
| `LIB-05` | `pkgs/id/book/library/crates.md:24` | Section heading reads "The twenty-nine members" | `pkgs/id/Cargo.toml (`[workspace].members` = 30 sub-members + root = 31)` | **drifted** | **fix doc**: Heading says 29 while line 5 and `Cargo.toml` have **31** workspace members (30 sub-members + root). |
| `LIB-06` | `pkgs/id/book/library/crates.md:26` | Root `id` owns 40 `pub mod` items in `pkgs/id/src/lib.rs` | `pkgs/id/src/lib.rs (`pub mod` count = 40)` | **holds** | Exact match: 40 `pub mod` declarations in `pkgs/id/src/lib.rs`. |
| `LIB-07` | `pkgs/id/book/library/crates.md:26` | Root `id` features have `default = ["sandbox", "world"]` and list 6 optional features | `pkgs/id/Cargo.toml (`[features]`: `default = ["world-state", "sandbox-exec"]`, plus `currency-registry-postgres`)` | **drifted** | **fix doc**: `default` is `["world-state", "sandbox-exec"]` (`world`/`sandbox` are compatibility aliases) and `currency-registry-postgres` is omitted. |
| `LIB-08` | `pkgs/id/book/library/crates.md:28` | `id-core` has 81 public modules | `pkgs/id/crates/id-core/src/lib.rs (`pub mod` count = 84)` | **drifted** | **fix doc**: Actual count is **84** (added `lease`, `lease_delegation`, `lease_signed`, `swarm_fetch`; also contradicts `data-crates.md:7` which says 80). |
| `LIB-09` | `pkgs/id/book/library/crates.md:30` | `id-caps` has 46 public modules | `pkgs/id/crates/id-caps/src/lib.rs (`pub mod` count = 53)` | **drifted** | **fix doc**: Actual count is **53** (+7: `admission_lock`, `cap_state`, `http_request`, `storage_needs`, `transport_suitability`, `world_powers`, `ws_connect`). |
| `LIB-10` | `pkgs/id/book/library/crates.md:32` | `id-store` has 73 public modules | `pkgs/id/crates/id-store/src/lib.rs (`pub mod` count = 74)` | **drifted** | **fix doc**: Actual count is **74** (+1: `dedup_scope`; same drift in `data-crates.md:21`). |
| `LIB-11` | `pkgs/id/book/library/crates.md:38` | `id-sync` has 36 public modules | `pkgs/id/crates/id-sync/src/lib.rs (`pub mod` count = 38)` | **drifted** | **fix doc**: Actual count is **38** (+2 vs `crates.md`, +3 vs `data-crates.md:72`: `canonical_envelope`, `listing`, `wire_frame`). |
| `LIB-12` | `pkgs/id/book/library/crates.md:42` | `id-worlds` has 67 public modules and 152 `.rs` files (`id-core` has 485 `.rs` files) | `pkgs/id/crates/id-worlds/src/lib.rs (`pub mod` = 67; `.rs` files = 176); `id-core` `.rs` files = 493` | **drifted** | **fix doc**: `pub mod` count (67) holds, but `.rs` file counts drifted (`id-worlds`: 176 vs 152; `id-core`: 493 vs 485). |
| `LIB-13` | `pkgs/id/book/library/crates.md:48` | `id-config` has 11 public modules, `CONFIG_SCHEMA_VERSION = 1`, 5 `FIXED_GATE_IDS`, and 36 `ConfigError` variants | `pkgs/id/crates/id-config/src/lib.rs:77,99,645 (`pub mod` = 11, `ConfigError` = 36 variants)` | **holds** | Exact match across all four counts/constants. |
| `LIB-14` | `pkgs/id/book/library/crates.md:50` | `id-currency-registry` has 6 public modules (`allocator`, `factory`, `grants`, `postgres`, `registry`, `store`) | `pkgs/id/crates/id-currency-registry/src/lib.rs:32-38 (`pub mod` = 6)` | **holds** | Exact match (note: `concepts/currency.md:13` contradicts this by saying 5). |
| `LIB-15` | `pkgs/id/book/library/crates.md:52` | `id-render` has 11 public modules | `pkgs/id/crates/id-render/src/lib.rs (`pub mod` = 12; includes `semantic_v2`)` | **drifted** | **fix doc**: Actual count is **12** (+1: `semantic_v2`). |
| `LIB-16` | `pkgs/id/book/library/crates.md:90` | `pkgs/id/src/main.rs:10-13` imports `cmd_serve` and `main.rs:202` calls `id::cli::normalize_args(...)` | `pkgs/id/src/main.rs:13 (`cmd_serve_with_protocol`), `main.rs:195` (`Cli::command()`), `main.rs:202` (`provenance.describe()`)` | **drifted** | **fix doc**: `main.rs:13` imports `cmd_serve_with_protocol` (not `cmd_serve`), and line numbers 195/202 shifted (same drift in `facade.md:118-127`). |
| `LIB-17` | `pkgs/id/book/library/crates.md:92` | `use id::` occurs 1608 times under `pkgs/id/tests/` | `pkgs/id/tests/**/*.rs (`use id::` occurrences = 1769)` | **drifted** | **fix doc**: Actual occurrence count is **1,769** (same drift in `facade.md:140`). |
| `LIB-18` | `pkgs/id/book/library/data-crates.md:7` | `id-core` has 80 public modules | `pkgs/id/crates/id-core/src/lib.rs (`pub mod` = 84)` | **drifted** | **fix doc**: Actual count is **84** (contradicts both live code and `crates.md:28`'s 81). |
| `LIB-19` | `pkgs/id/book/library/data-crates.md:72` | `id-sync` has 35 public modules | `pkgs/id/crates/id-sync/src/lib.rs (`pub mod` = 38)` | **drifted** | **fix doc**: Actual count is **38** (missing `canonical_envelope`, `listing`, `wire_frame`). |
| `LIB-20` | `pkgs/id/book/library/facade.md:5` | Root package `id` is version `0.1.0`, edition `2024`, `rust-version = "1.96"`, description `"Peer-to-peer platform and Rust facade built with Iroh"` | `pkgs/id/Cargo.toml (`[package]`)` | **holds** | Exact match. |
| `LIB-21` | `pkgs/id/book/library/facade.md:100` | Root `Cargo.toml` `dht` feature comment still states `src/dht.rs` decides per server (disagreement LIB-15) | `pkgs/id/Cargo.toml:112 (`# Mainline DHT address lookup (P7.3, decision 15)... implementation is in id-sync and the command wiring is in id-cli.`)` | **drifted** | **fix doc**: LIB-15 was already resolved in `pkgs/id/Cargo.toml:112`; remove stale disagreement note. |
| `LIB-22` | `pkgs/id/book/library/facade.md:114` | Only two production consumers (`id-native-shell`, `id-hw-shell`) depend on the facade from outside the split family | `pkgs/id/crates/id-tui-shell/Cargo.toml & pkgs/id/firmware/Cargo.toml (`[dependencies].id`)` | **drifted** | **fix doc**: Four outside production consumers depend on `id`: `id-native-shell`, `id-hw-shell`, `id-tui-shell`, and `id-firmware` (same drift in `guests-and-shells.md:114`). |
| `LIB-23` | `pkgs/id/book/library/facade.md:131` | `pkgs/id/src/boards.rs:1597-1600` calls `crate::sandbox::Sandbox::compile(...)` | `pkgs/id/src/boards.rs:1607 (`let sandbox = crate::sandbox::Sandbox::compile(`)` | **drifted** | **fix doc**: Call site moved by +10 lines to `pkgs/id/src/boards.rs:1607-1610` (same drift in `worlds-and-caps.md:38`). |
| `LIB-24` | `pkgs/id/book/library/guests-and-shells.md:9` | `platform.roc` exposes 6 pure-Roc modules (`[Screen, Key, RocJson, RocGrid, RocCap, RocText]`) | `pkgs/id/examples/roc-world/platform.roc:14 (`exposes [Screen, Key, RocJson, RocGrid, RocCap, RocText, Term, Ui, Line]`)` | **drifted** | **fix doc**: `platform.roc:14` exposes **9** modules (+3: `Term`, `Ui`, `Line`; same drift in `worlds-and-caps.md:72` and `concepts/worlds.md:24`). |
| `LIB-25` | `pkgs/id/book/library/guests-and-shells.md:40,42` | `pkgs/id/apps/` holds 42 packaged apps and `pkgs/id/examples/` holds 10 further guests | `pkgs/id/apps/ (66 app directories); pkgs/id/examples/ (31 entries)` | **drifted** | **fix doc**: `pkgs/id/apps/` now holds **66** packaged app directories (+24) and `pkgs/id/examples/` has **31** entries. |
| `LIB-26` | `pkgs/id/book/library/guests-and-shells.md:122` | `id-native-shell` has 8 public modules (`audio`, `directory`, `events`, `form`, `providers`, `render`, `scene`, `widget`) | `pkgs/id/crates/id-native-shell/src/lib.rs:39-49 (`pub mod` = 10; includes `commands`, `tag_suggestions`)` | **drifted** | **fix doc**: Actual count is **10** (matches `crates.md:58`; missing `commands` and `tag_suggestions`). |
| `LIB-27` | `pkgs/id/book/library/worlds-and-caps.md:13,17` | `id-worlds` declares 64 `pub mod` items; `id-worlds/src/lib.rs` still lists directory as own contents and re-exports at lines 93-96 (LIB-8) | `pkgs/id/crates/id-worlds/src/lib.rs:71-74,172-175 (`pub mod` = 67; doc header updated; re-exports at lines 172-175)` | **drifted** | **fix doc**: `id-worlds` has **67** `pub mod` items (+3: `release_manifest`, `world_function_tick`, `world_intent`), LIB-8 header is already fixed at lines 71-74, and re-exports moved to lines 172-175. |
| `LIB-28` | `pkgs/id/book/library/worlds-and-caps.md:68` | `CLIENT_PROVIDER_NAMESPACE = "client."` is at `crates/id-caps/src/world_caps.rs:312` | `pkgs/id/crates/id-caps/src/world_caps.rs:314 (`pub const CLIENT_PROVIDER_NAMESPACE: &str = "client.";`)` | **drifted** | **fix doc**: Constant value holds, but line number shifted to `:314` (same drift in `concepts/capabilities.md:36`). |

## Re-runnable Verification Method

```bash
# Verify workspace member counts and per-crate pub mod counts at HEAD
python3 -c 'import glob, re; print(sum(len(re.findall(r"^\s*pub\s+mod\s+\w+", open(p).read(), re.M)) for p in glob.glob("pkgs/id/crates/*/src/lib.rs") + ["pkgs/id/firmware/src/lib.rs"]))'
# Verify pkgs/id/apps/ directory count and platform.roc exposes line
ls -1d pkgs/id/apps/*/ | wc -l
sed -n '14p' pkgs/id/examples/roc-world/platform.roc
# Verify facade test imports and boards.rs call site
grep -rn 'use id::' pkgs/id/tests/ | wc -l
grep -n 'Sandbox::compile' pkgs/id/src/boards.rs
```

## Notes

- All 22 drifts in this slice are documentation lag (`fix doc`) caused by recent crate/module growth and resolved legacy disagreements (LIB-8, LIB-15).
- No source code or book files were modified in this audit series; follow-up doc-sync issues are queued in `SUGGESTED_ISSUES-20792-b1.md`.
