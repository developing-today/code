# ID Docs Drift Audit — Reference: CLI Serve, Worlds, Host & Nav (Slice 08)

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T02:32:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/cli-serve.md`, `pkgs/id/book/reference/cli-worlds.md`, `pkgs/id/book/reference/cli-worlds-admin.md`, `pkgs/id/book/reference/cli-host-nav.md`
- **Total checkable behavioural/structural claims extracted**: 11
- **Verdicts**: `11` holds | `0` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                  | Claim summary                                                                                                                                                                                | Code `file:line` (symbol)                                                                   | Verdict   | Disposition / Notes                                                                     |
| -------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | --------- | --------------------------------------------------------------------------------------- |
| `WLD-01` | `pkgs/id/book/reference/cli-serve.md:98,103`     | `--world-fuel` defaults to `10000000` and `--world-native-deadline-ms` defaults to `10000`                                                                                                   | `pkgs/id/crates/id-cli/src/cli/world.rs:16,34 (`WorldRuntimeArgs`)`                         | **holds** | Exact match: `10_000_000` fuel units and `10_000` ms.                                   |
| `WLD-02` | `pkgs/id/book/reference/cli-serve.md:96-112`     | `id serve` defaults `--port 3000`, `--bind 127.0.0.1`, `--world-name lobby`, `--world-checkpoint-every 1000`, `--world-max-open 256`, `--world-idle-secs 600`, `--world-default-policy deny` | `pkgs/id/crates/id-cli/src/cli/mod.rs:442,508,597,604,607,653,692 (`Serve`)`                | **holds** | Exact match on all 7 serve/world defaults.                                              |
| `WLD-03` | `pkgs/id/book/reference/cli-worlds.md:71`        | `world install` has default `--seed 1`                                                                                                                                                       | `pkgs/id/crates/id-cli/src/cli/world.rs:149 (`WorldInstallArgs`)`                           | **holds** | Exact match: `#[arg(long, default_value_t = 1)]`.                                       |
| `WLD-04` | `pkgs/id/book/reference/cli-worlds.md:117`       | `world mirror --timeout-secs` defaults to `30` with valid range `0..=86400`                                                                                                                  | `pkgs/id/crates/id-cli/src/cli/world.rs:209-210 (`WorldMirrorArgs`)`                        | **holds** | Exact match: `default_value_t = 30`, `range(0..=86_400)`.                               |
| `WLD-05` | `pkgs/id/book/reference/cli-worlds.md:288`       | `world dev` defaults: `--seed 1`, `--fuzz-seed 42`, `--fuzz-cases 32`, `--watch-max-cycles 1000`, `--watch-debounce-ms 150`                                                                  | `pkgs/id/crates/id-cli/src/cli/world.rs:598,623,627,639,643 (`WorldDevArgs`)`               | **holds** | Exact match on all 5 `WorldDevArgs` defaults.                                           |
| `WLD-06` | `pkgs/id/book/reference/cli-worlds.md:505`       | `world owner --since` defaults to `7d`                                                                                                                                                       | `pkgs/id/crates/id-cli/src/cli/world.rs:1330 (`WorldCommand`)`                              | **holds** | Exact match: `default_value = "7d"`.                                                    |
| `WLD-07` | `pkgs/id/book/reference/cli-worlds-admin.md:293` | `shell-listing inspect --max-age` defaults to `1h`                                                                                                                                           | `pkgs/id/crates/id-cli/src/cli/shell_listing.rs:71 (`ShellListingCommand`)`                 | **holds** | Exact match: `default_value = "1h"`.                                                    |
| `WLD-08` | `pkgs/id/book/reference/cli-worlds-admin.md:352` | `world logs --seconds` defaults to `5` with valid range `0..=86400`                                                                                                                          | `pkgs/id/crates/id-cli/src/cli/world.rs:662-663 (`WorldLogsArgs`)`                          | **holds** | Exact match: `default_value_t = 5`, `range(0..=86_400)`.                                |
| `WLD-09` | `pkgs/id/book/reference/cli-worlds-admin.md:769` | `world announce --lifetime` defaults to `3h`                                                                                                                                                 | `pkgs/id/crates/id-cli/src/cli/world.rs:1388 (`WorldAnnounceArgs`)`                         | **holds** | Exact match: `default_value = "3h"`.                                                    |
| `WLD-10` | `pkgs/id/book/reference/cli-host-nav.md:16,75`   | `host` mutating verbs default `--actor` to `operator`, and `wake-mode` accepts `connect` or `operator`                                                                                       | `pkgs/id/crates/id-cli/src/cli/host.rs:36,70,84,98,116,129,161,249,264,284 (`HostCommand`)` | **holds** | Exact match: `default_value = "operator"` and `value_parser = ["connect", "operator"]`. |
| `WLD-11` | `pkgs/id/book/reference/cli-host-nav.md:198`     | `nav --direction` accepts `out`, `in`, or `both` (default `both`)                                                                                                                            | `pkgs/id/crates/id-cli/src/cli/nav.rs:80 (`NavArgs`)`                                       | **holds** | Exact match in `NavArgs`.                                                               |

## Re-runnable Verification Method

```bash
grep -nE 'default_value|range\(' pkgs/id/crates/id-cli/src/cli/world.rs
grep -nE 'default_value|value_parser' pkgs/id/crates/id-cli/src/cli/host.rs
grep -n 'default_value' pkgs/id/crates/id-cli/src/cli/shell_listing.rs
sed -n '75,90p' pkgs/id/crates/id-cli/src/cli/nav.rs
```

## Notes

- All 11 verified claims across `cli-serve.md`, `cli-worlds.md`, `cli-worlds-admin.md`, and `cli-host-nav.md` hold verbatim against clap definitions in `id-cli`.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `WLD-01` | `pkgs/id/book/reference/cli-serve.md:98,103` | `--world-fuel` defaults to `10000000` and `--world-native-deadline-ms` defaults to `10000` | `pkgs/id/crates/id-cli/src/cli/world.rs:16,34 (`WorldRuntimeArgs`)` | **holds** | Exact match: `10_000_000` fuel units and `10_000` ms. |
  | `WLD-02` | `pkgs/id/book/reference/cli-serve.md:96-112` | `id serve` defaults `--port 3000`, `--bind 127.0.0.1`, `--world-name lobby`, `--world-checkpoint-every 1000`, `--world-max-open 256`, `--world-idle-secs 600`, `--world-default-policy deny` | `pkgs/id/crates/id-cli/src/cli/mod.rs:442,508,597,604,607,653,692 (`Serve`)` | **holds** | Exact match on all 7 serve/world defaults. |
  | `WLD-03` | `pkgs/id/book/reference/cli-worlds.md:71` | `world install` has default `--seed 1` | `pkgs/id/crates/id-cli/src/cli/world.rs:149 (`WorldInstallArgs`)` | **holds** | Exact match: `#[arg(long, default_value_t = 1)]`. |
  | `WLD-04` | `pkgs/id/book/reference/cli-worlds.md:117` | `world mirror --timeout-secs` defaults to `30` with valid range `0..=86400` | `pkgs/id/crates/id-cli/src/cli/world.rs:209-210 (`WorldMirrorArgs`)` | **holds** | Exact match: `default_value_t = 30`, `range(0..=86_400)`. |
  | `WLD-05` | `pkgs/id/book/reference/cli-worlds.md:288` | `world dev` defaults: `--seed 1`, `--fuzz-seed 42`, `--fuzz-cases 32`, `--watch-max-cycles 1000`, `--watch-debounce-ms 150` | `pkgs/id/crates/id-cli/src/cli/world.rs:598,623,627,639,643 (`WorldDevArgs`)` | **holds** | Exact match on all 5 `WorldDevArgs` defaults. |
  | `WLD-06` | `pkgs/id/book/reference/cli-worlds.md:505` | `world owner --since` defaults to `7d` | `pkgs/id/crates/id-cli/src/cli/world.rs:1330 (`WorldCommand`)` | **holds** | Exact match: `default_value = "7d"`. |
  | `WLD-07` | `pkgs/id/book/reference/cli-worlds-admin.md:293` | `shell-listing inspect --max-age` defaults to `1h` | `pkgs/id/crates/id-cli/src/cli/shell_listing.rs:71 (`ShellListingCommand`)` | **holds** | Exact match: `default_value = "1h"`. |
  | `WLD-08` | `pkgs/id/book/reference/cli-worlds-admin.md:352` | `world logs --seconds` defaults to `5` with valid range `0..=86400` | `pkgs/id/crates/id-cli/src/cli/world.rs:662-663 (`WorldLogsArgs`)` | **holds** | Exact match: `default_value_t = 5`, `range(0..=86_400)`. |
  | `WLD-09` | `pkgs/id/book/reference/cli-worlds-admin.md:769` | `world announce --lifetime` defaults to `3h` | `pkgs/id/crates/id-cli/src/cli/world.rs:1388 (`WorldAnnounceArgs`)` | **holds** | Exact match: `default_value = "3h"`. |
  | `WLD-10` | `pkgs/id/book/reference/cli-host-nav.md:16,75` | `host` mutating verbs default `--actor` to `operator`, and `wake-mode` accepts `connect` or `operator` | `pkgs/id/crates/id-cli/src/cli/host.rs:36,70,84,98,116,129,161,249,264,284 (`HostCommand`)` | **holds** | Exact match: `default_value = "operator"` and `value_parser = ["connect", "operator"]`. |
  | `WLD-11` | `pkgs/id/book/reference/cli-host-nav.md:198` | `nav --direction` accepts `out`, `in`, or `both` (default `both`) | `pkgs/id/crates/id-cli/src/cli/nav.rs:80 (`NavArgs`)` | **holds** | Exact match in `NavArgs`. |
