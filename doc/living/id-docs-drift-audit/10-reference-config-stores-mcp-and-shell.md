# ID Docs Drift Audit — Reference: Config, Data Stores, MCP & Native Shell (Slice 10)

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T02:32:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (2026-12-28, verified at `b24876d4d3`)**: Verified defaults and exit-code findings hold, with line shifts since the 2026-12-10 (`82cb70e4a5`) snapshot:
>
> - `CFG-02`: `default_deadline_ms` (`5_000`) and `default_per_peer_timeout_ms` (`2_000`) in `pkgs/id/crates/id-config/src/lib.rs` shifted from `:291-297` to `:307,311`.
> - `CFG-05`: `FORMAT` (`id.events.store.v9`) and `FORMAT_V8` (`id.events.store.v8`) in `pkgs/id/crates/id-events/src/event_store/mod.rs` shifted from `:277,287` to `:319,329`.
> - `CFG-11`: `std::process::exit(2)` in `pkgs/id/crates/id-tui-shell/src/main.rs` shifted from `:351` to `:426` (`CFG-01` `identity.rs:80,84` and `CFG-10` `id-native-shell/src/main.rs:781,790,813,840` still hold).
> - Removed a corrupted duplicate copy of the Claim Verification Matrix that had been appended under `## Notes`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/reference/configuration.md`, `pkgs/id/book/reference/data-stores.md`, `pkgs/id/book/reference/mcp.md`, `pkgs/id/book/reference/native-shell.md`
- **Total checkable behavioural/structural claims extracted**: 11
- **Verdicts**: `9` holds | `2` drifted | `0` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                  | Code `file:line` (symbol)                                                                                                  | Verdict     | Disposition / Notes                                                                                                                                                             |
| -------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CFG-01` | `pkgs/id/book/reference/configuration.md:25`        | `ID_WEB_MAX_IDENTITIES` defaults to `10000` (`none` = unbounded)                                                                                               | `pkgs/id/crates/id-web/src/identity.rs:80,84 (`DEFAULT_MAX_IDENTITIES`, `MAX_IDENTITIES_ENV`)`                             | **holds**   | Exact match: `DEFAULT_MAX_IDENTITIES = 10_000`, `MAX_IDENTITIES_ENV = "ID_WEB_MAX_IDENTITIES"`.                                                                                 |
| `CFG-02` | `pkgs/id/book/reference/configuration.md:209-210`   | `id-config` defaults `fanout.deadline_ms = 5000` and `fanout.per_peer_timeout_ms = 2000`                                                                       | `pkgs/id/crates/id-config/src/lib.rs:291-297 (`default_deadline_ms`, `default_per_peer_timeout_ms`)`                       | **holds**   | Exact match: `5_000` and `2_000`.                                                                                                                                               |
| `CFG-03` | `pkgs/id/book/reference/configuration.md:340`       | Embedded `crates/id-core/src/defaults.json` ships `{ "mode": "append", "topic": "id-peer-discovery-v1", "topic_secret": "id-public-discovery-v1" }`            | `pkgs/id/crates/id-core/src/defaults.json:1-5`                                                                             | **holds**   | Exact match: identical JSON keys and values.                                                                                                                                    |
| `CFG-04` | `pkgs/id/book/reference/data-stores.md:25,197`      | Tag registry file uses `REGISTRY_VERSION = 1` in `crates/id-store/src/tags.rs`                                                                                 | `pkgs/id/crates/id-store/src/tags.rs:204 (`REGISTRY_VERSION`)`                                                             | **holds**   | Exact match: `const REGISTRY_VERSION: u32 = 1;`.                                                                                                                                |
| `CFG-05` | `pkgs/id/book/reference/data-stores.md:52`          | `events.redb` format marker is `id.events.store.v9` and `id.events.store.v8` is also accepted                                                                  | `pkgs/id/crates/id-events/src/event_store/mod.rs:277,287 (`FORMAT`, `FORMAT_V8`)`                                          | **holds**   | Exact match on both format constants.                                                                                                                                           |
| `CFG-06` | `pkgs/id/book/reference/data-stores.md:56`          | `events.redb` has 17 tables (`### Tables: 17`)                                                                                                                 | `pkgs/id/crates/id-events/src/event_store/mod.rs:292-367 (19 `TableDefinition`/`MultimapTableDefinition` constants)`       | **drifted** | **fix doc**: Actual store defines **19** tables; the heading and table omit `compacted` (`:356`, even though `data-stores.md:291` references it) and `first_receipts` (`:367`). |
| `CFG-07` | `pkgs/id/book/reference/data-stores.md:108`         | `DirectoryEntry` has 17 kinds                                                                                                                                  | `pkgs/id/crates/id-directory/src/directory.rs:147 (`DirectoryEntry` = 17 variants)`                                        | **holds**   | Exact match: 17 variants (`AccountSignedUp`..`FriendRemovalNoted`).                                                                                                             |
| `CFG-08` | `pkgs/id/book/reference/data-stores.md:135,251,262` | Artifact profile is `id-artifact-serde-json/v1` (`LEGACY_PROFILE`), program bundle magic is `developing-today/id-program-bundle/v1\n`, invite magic is `IDINV` | `pkgs/id/crates/id-sync/src/artifact.rs:151; `id-worlds/src/program_bundle.rs:49`; `id-directory/src/invites/event.rs:42`` | **holds**   | Exact match across all three wire/format constants.                                                                                                                             |
| `CFG-09` | `pkgs/id/book/reference/mcp.md:39,56,68,100,130`    | MCP reference matches `v1_tool_definitions()` (8 tools), `FORBIDDEN_TOOL_NAMES` (5), `presence.set` refusal, `CapabilityCeiling` (4 sets), `AuditOutcome`      | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:19-25,60-71,277; `mcp_policy.rs:130-140,325-341``                                | **holds**   | Exact match across bridge and policy definitions.                                                                                                                               |
| `CFG-10` | `pkgs/id/book/reference/native-shell.md:14,55,75`   | `id-native-shell` usage string includes `--suggest-tags <one-file>`, rejects `--help`/`--version`, and exits `2` on argument/session errors                    | `pkgs/id/crates/id-native-shell/src/main.rs:95-97,117-133,781-840 (`USAGE`, `std::process::exit(2)`)`                      | **holds**   | Exact match on usage string, `--suggest-tags` branch, and exit status `2`.                                                                                                      |
| `CFG-11` | `pkgs/id/book/reference/native-shell.md:89`         | `id-native-shell` is "the only binary in the workspace with a hand-coded exit code"                                                                            | `pkgs/id/crates/id-tui-shell/src/main.rs:351 (`std::process::exit(2)`)`                                                    | **drifted** | **fix doc**: `id-tui-shell/src/main.rs:351` also calls `std::process::exit(2)` (which `concepts/shells.md:55` already documents).                                               |

## Re-runnable Verification Method

```bash
cat pkgs/id/crates/id-core/src/defaults.json
sed -n '290,302p' pkgs/id/crates/id-config/src/lib.rs
sed -n '78,86p' pkgs/id/crates/id-web/src/identity.rs
grep -nE 'FORMAT|TableDefinition::new' pkgs/id/crates/id-events/src/event_store/mod.rs
grep -n 'process::exit' pkgs/id/crates/id-native-shell/src/main.rs pkgs/id/crates/id-tui-shell/src/main.rs
```

## Notes

- `configuration.md` and `mcp.md` hold verbatim across all verified defaults and constants.
- Confirmed drifts: `data-stores.md:56` lists `Tables: 17` for `events.redb` instead of **19** (missing `compacted` and `first_receipts`); `native-shell.md:89` claims `id-native-shell` is the only workspace binary with a hand-coded exit code, overlooking `id-tui-shell/src/main.rs:351` (`std::process::exit(2)`).
