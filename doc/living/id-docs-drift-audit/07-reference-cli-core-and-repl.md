# ID Docs Drift Audit — Reference: CLI Core, Files, Tags & REPL (Slice 07)

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T02:32:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/cli.md`, `pkgs/id/book/reference/cli-files.md`, `pkgs/id/book/reference/cli-tags.md`, `pkgs/id/book/reference/repl.md`
- **Total checkable behavioural/structural claims extracted**: 11
- **Verdicts**: `8` holds | `3` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                   | Claim summary                                                                                                                             | Code `file:line` (symbol)                                                                         | Verdict     | Disposition / Notes                                                                                                                                |
| -------- | ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CLI-01` | `pkgs/id/book/reference/cli.md:27`                | Six global flags are defined with clap `global = true` (`--debug`, `--log-level`, `--data-dir`, `--new`, `--groups-log`, `--event-store`) | `pkgs/id/crates/id-cli/src/cli/mod.rs:191-263 (`Cli`)`                                            | **holds**   | Exact match: all 6 fields on `Cli` carry `global = true`.                                                                                          |
| `CLI-02` | `pkgs/id/book/reference/cli.md:65`                | Default log level is `warn`                                                                                                               | `pkgs/id/src/main.rs:25,86 (`resolve_log_level`)`                                                 | **holds**   | Exact match: fallback returns `"warn".to_owned()`.                                                                                                 |
| `CLI-03` | `pkgs/id/book/reference/cli.md:82`                | Unrecognized `ID_LOG_FORMAT` / `ID_LOG_TZ` print exact warn-and-continue messages to stderr                                               | `pkgs/id/src/main.rs:104,107 (`eprintln!`)`                                                       | **holds**   | Exact match: both warning strings match verbatim.                                                                                                  |
| `CLI-04` | `pkgs/id/book/reference/cli.md:95`                | No `process::exit` call exists anywhere in the `id` binary or in `id-cli`                                                                 | `pkgs/id/crates/id-cli/src/**/*.rs (`process::exit` count = 0)`                                   | **holds**   | Exact match: zero `process::exit` or `ExitCode` calls in `id-cli`.                                                                                 |
| `CLI-05` | `pkgs/id/book/reference/cli.md:97,137`            | Names only `id-native-shell` as the separate shell binary with hand-coded exit codes                                                      | `pkgs/id/crates/id-tui-shell/src/main.rs:351 (`std::process::exit(2)`)`                           | **drifted** | **fix doc**: `id-tui-shell` is also a separate workspace binary with hand-coded `std::process::exit(2)`.                                           |
| `CLI-06` | `pkgs/id/book/reference/cli.md:114`               | Parser defines 43 top-level commands and 168 leaf commands                                                                                | `pkgs/id/crates/id-cli/src/cli/mod.rs:760-1945 (`Command` = 44 variants)`                         | **drifted** | **fix doc**: `Command` enum defines **44** top-level variants (not 43).                                                                            |
| `CLI-07` | `pkgs/id/book/reference/cli.md:130`               | Host mode family row lists 18 `host` subcommands                                                                                          | `pkgs/id/crates/id-cli/src/cli/host.rs:16 (`HostCommand` = 24 variants)`                          | **drifted** | **fix doc**: `HostCommand` has **24** variants; omits `propose-archive`, `disk-limit`, `jurisdiction`, `region`, `migrate-out`, `abort-migration`. |
| `CLI-08` | `pkgs/id/book/reference/cli-files.md:270,284,320` | `find`/`search` `--format` defaults to `tag` in clap and `union` in the REPL                                                              | `pkgs/id/crates/id-cli/src/cli/mod.rs:1334,1416; `repl/runner.rs:573,823,894``                    | **holds**   | Exact match: clap defaults to `"tag"`, REPL calls `parse_find_args(rest, "union")`.                                                                |
| `CLI-09` | `pkgs/id/book/reference/cli-files.md:402`         | `peek` defaults to 5 head lines and 5 tail lines (`-n`/`--lines` default `5`)                                                             | `pkgs/id/crates/id-cli/src/cli/mod.rs:1212 (`default_value = "5"`); `repl/runner.rs:578,2292``    | **holds**   | Exact match in both clap and REPL.                                                                                                                 |
| `CLI-10` | `pkgs/id/book/reference/cli-tags.md:18,102,135`   | Tag values are truncated at 256 bytes by default unless `--no-truncate` is passed                                                         | `pkgs/id/crates/id-cli/src/cli/tag.rs:86,123; `commands/tag.rs:43,107` (`TAG_DISPLAY_MAX_BYTES`)` | **holds**   | Exact match: truncates on char boundary at `TAG_DISPLAY_MAX_BYTES` (256).                                                                          |
| `CLI-11` | `pkgs/id/book/reference/repl.md:44,106,115`       | REPL implements 19 word-command groups + `!` shell escape, `--lines` default `5`, `--format` default `union`                              | `pkgs/id/crates/id-cli/src/repl/runner.rs:532-585,823 (`print_help`, `parse_find_args`)`          | **holds**   | Exact match across REPL help output, defaults, and format handling.                                                                                |

## Re-runnable Verification Method

```bash
sed -n '191,265p' pkgs/id/crates/id-cli/src/cli/mod.rs
grep -rn 'process::exit' pkgs/id/crates/id-cli/src/ || true
grep -n 'pub enum HostCommand' -A 30 pkgs/id/crates/id-cli/src/cli/host.rs
grep -n 'default_value.*tag\|default_value = "5"' pkgs/id/crates/id-cli/src/cli/mod.rs
grep -n 'TAG_DISPLAY_MAX_BYTES' pkgs/id/crates/id-cli/src/commands/tag.rs
```

## Notes

- Behavioral defaults across `cli-files.md`, `cli-tags.md`, and `repl.md` hold cleanly against `id-cli`.
- Drifts in `cli.md`: top-level `Command` count is 44 (vs 43 documented), `HostCommand` has 24 variants (vs 18 listed in the family table), and `id-tui-shell` is omitted alongside `id-native-shell`.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `CLI-01` | `pkgs/id/book/reference/cli.md:27` | Six global flags are defined with clap `global = true` (`--debug`, `--log-level`, `--data-dir`, `--new`, `--groups-log`, `--event-store`) | `pkgs/id/crates/id-cli/src/cli/mod.rs:191-263 (`Cli`)` | **holds** | Exact match: all 6 fields on `Cli` carry `global = true`. |
  | `CLI-02` | `pkgs/id/book/reference/cli.md:65` | Default log level is `warn` | `pkgs/id/src/main.rs:25,86 (`resolve_log_level`)` | **holds** | Exact match: fallback returns `"warn".to_owned()`. |
  | `CLI-03` | `pkgs/id/book/reference/cli.md:82` | Unrecognized `ID_LOG_FORMAT` / `ID_LOG_TZ` print exact warn-and-continue messages to stderr | `pkgs/id/src/main.rs:104,107 (`eprintln!`)` | **holds** | Exact match: both warning strings match verbatim. |
  | `CLI-04` | `pkgs/id/book/reference/cli.md:95` | No `process::exit` call exists anywhere in the `id` binary or in `id-cli` | `pkgs/id/crates/id-cli/src/**/*.rs (`process::exit` count = 0)` | **holds** | Exact match: zero `process::exit` or `ExitCode` calls in `id-cli`. |
  | `CLI-05` | `pkgs/id/book/reference/cli.md:97,137` | Names only `id-native-shell` as the separate shell binary with hand-coded exit codes | `pkgs/id/crates/id-tui-shell/src/main.rs:351 (`std::process::exit(2)`)` | **drifted** | **fix doc**: `id-tui-shell` is also a separate workspace binary with hand-coded `std::process::exit(2)`. |
  | `CLI-06` | `pkgs/id/book/reference/cli.md:114` | Parser defines 43 top-level commands and 168 leaf commands | `pkgs/id/crates/id-cli/src/cli/mod.rs:760-1945 (`Command` = 44 variants)` | **drifted** | **fix doc**: `Command` enum defines **44** top-level variants (not 43). |
  | `CLI-07` | `pkgs/id/book/reference/cli.md:130` | Host mode family row lists 18 `host` subcommands | `pkgs/id/crates/id-cli/src/cli/host.rs:16 (`HostCommand` = 24 variants)` | **drifted** | **fix doc**: `HostCommand` has **24** variants; omits `propose-archive`, `disk-limit`, `jurisdiction`, `region`, `migrate-out`, `abort-migration`. |
  | `CLI-08` | `pkgs/id/book/reference/cli-files.md:270,284,320` | `find`/`search` `--format` defaults to `tag` in clap and `union` in the REPL | `pkgs/id/crates/id-cli/src/cli/mod.rs:1334,1416; `repl/runner.rs:573,823,894`` | **holds** | Exact match: clap defaults to `"tag"`, REPL calls `parse_find_args(rest, "union")`. |
| `CLI-09` | `pkgs/id/book/reference/cli-files.md:402` | `peek` defaults to 5 head lines and 5 tail lines (`-n`/`--lines` default `5`) | `pkgs/id/crates/id-cli/src/cli/mod.rs:1212 (`default_value = "5"`); `repl/runner.rs:578,2292`` | **holds** | Exact match in both clap and REPL. |
  | `CLI-10` | `pkgs/id/book/reference/cli-tags.md:18,102,135` | Tag values are truncated at 256 bytes by default unless `--no-truncate` is passed | `pkgs/id/crates/id-cli/src/cli/tag.rs:86,123; `commands/tag.rs:43,107` (`TAG_DISPLAY_MAX_BYTES`)` | **holds** | Exact match: truncates on char boundary at `TAG_DISPLAY_MAX_BYTES` (256). |
  | `CLI-11` | `pkgs/id/book/reference/repl.md:44,106,115` | REPL implements 19 word-command groups + `!` shell escape, `--lines` default `5`, `--format` default `union` | `pkgs/id/crates/id-cli/src/repl/runner.rs:532-585,823 (`print_help`, `parse_find_args`)` | **holds** | Exact match across REPL help output, defaults, and format handling. |
