# ID Docs-vs-Code Drift Audit — Concepts: Worlds, Currency, and Shells

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T00:53:36Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/concepts/worlds.md`, `pkgs/id/book/concepts/currency.md`, `pkgs/id/book/concepts/shells.md`
- **Total checkable behavioural/structural claims extracted**: 19
- **Verdicts**: `11` holds | `8` drifted | `0` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `WCS-01` | `pkgs/id/book/concepts/worlds.md:7` | Default world name is `lobby`; `--world-max-open` = `256`, `--world-max-sessions` = `1024`, `--world-idle-secs` = `600` (or `900` under `--world-host`, where `0` is refused) | `pkgs/id/crates/id-cli/src/cli/mod.rs:597-628 & `commands/serve.rs:2717-2721` (`resolve_world_idle_secs`)` | **holds** | Exact match across all 5 defaults and `--world-host` zero refusal. |
| `WCS-02` | `pkgs/id/book/concepts/worlds.md:9` | "Fourteen Roc guest apps ship as examples or packages" | `pkgs/id/apps/ (66 packaged apps) & pkgs/id/examples/ (31 entries)` | **drifted** | **fix doc**: Severely stale pre-multiplatform count (14 vs **66** packaged apps in `pkgs/id/apps/` alone). |
| `WCS-03` | `pkgs/id/book/concepts/worlds.md:24` | `examples/roc-world/platform.roc` exposes 6 pure-Roc modules (`Screen`, `Key`, `RocJson`, `RocGrid`, `RocCap`, `RocText`) | `pkgs/id/examples/roc-world/platform.roc:14 (`exposes [Screen, Key, RocJson, RocGrid, RocCap, RocText, Term, Ui, Line]`)` | **drifted** | **fix doc**: Exposes **9** modules (+3: `Term`, `Ui`, `Line`). |
| `WCS-04` | `pkgs/id/book/concepts/worlds.md:36` | `WorldRuntimeArgs` defaults: `--world-fuel` = `10000000`, `--world-memory-mib` = `16`, `--world-message-kib` = `1024`, `--world-total-memory-mib` = `64`, `--world-native-memory-mib` = `256`, `--world-native-cpu-secs` = `10`, `--world-native-deadline-ms` = `10000` | `pkgs/id/crates/id-cli/src/cli/world.rs:16-38 (`WorldRuntimeArgs`)` | **holds** | Exact match for all 7 runtime limit defaults. |
| `WCS-05` | `pkgs/id/book/concepts/worlds.md:56` | `shell-contract.v1.json` is contract `id-shell`, version `1`, **revision 22**, max frame 1 MiB, 4 transports, 4 phases, 6 classes, **46** client / **37** server frame kinds | `pkgs/id/contract/shell-contract.v1.json (`revision: 25`, `client_frames: 53`, `server_frames: 44`, `max_frame_bytes: 1048576`)` | **drifted** | **fix doc**: Contract advanced to **revision 25** with **53** client frames and **44** server frames (contract name, version 1, 1 MiB, 4 transports, 4 phases, 6 classes hold). |
| `WCS-06` | `pkgs/id/book/concepts/worlds.md:68` | `--world-checkpoint-every` defaults to `1000` and `--world-boot-window-secs` defaults to `600` | `pkgs/id/crates/id-cli/src/cli/mod.rs:604,653 (`world_checkpoint_every`, `world_boot_window_secs`)` | **holds** | Exact match. |
| `WCS-07` | `pkgs/id/book/concepts/currency.md:9,11` | `id-currency-registry` sets `CURRENCY_RANGE_START = 0x0010_0000`, reserves `0x00000001..=0x000FFFFF` for tenancy/system, and exposes `MIGRATION_0001_UP` / `MIGRATION_0001_DOWN` | `pkgs/id/crates/id-currency-registry/src/lib.rs:61,72,78 & `allocator.rs:15-16`` | **holds** | Exact match. |
| `WCS-08` | `pkgs/id/book/concepts/currency.md:13` | `id-currency-registry` has **five** public modules (`allocator`, `factory`, `grants`, `registry`, `store`) | `pkgs/id/crates/id-currency-registry/src/lib.rs:32-38 (`pub mod` = 6; includes `postgres` at line 36)` | **drifted** | **fix doc**: Actual count is **6** (`postgres` is declared `pub mod postgres;` at line 36; matches `crates.md:50`). |
| `WCS-09` | `pkgs/id/book/concepts/currency.md:35-41` | `BudgetPolicy::default` defaults: `app_inbound` 32 MiB/s + 20 GiB/hr, `per_peer` 8 MiB/min + 100 MiB/hr, `per_ip` 250 MiB/hr | `pkgs/id/crates/id-core/src/abuse.rs:388-413 (`impl Default for BudgetPolicy`)` | **holds** | Exact match for all 5 documented limits (note: `app_outbound` and `per_world` defaults also exist in `BudgetPolicy::default`). |
| `WCS-10` | `pkgs/id/book/concepts/currency.md:51` | `id-sync::registry` caps `Tombstone.reason` at 200 chars and registry policy statement at 2000 chars | `pkgs/id/crates/id-sync/src/registry.rs:48,50,66 (`MAX_POLICY_CHARS = 2_000`, `MAX_REASON_CHARS = 200`, `Tombstone`)` | **holds** | Exact match. |
| `WCS-11` | `pkgs/id/book/concepts/currency.md:52` | `id-caps::declaration` signing domains are `id.provider-manifest.v1`, `id.provider-withdrawal.v1`, and `id.host-attested-provider:` | `pkgs/id/crates/id-caps/src/declaration.rs:40,42,45 (`MANIFEST_DOMAIN`, `WITHDRAWAL_DOMAIN`, `HOST_ATTESTED_DOMAIN`)` | **holds** | Exact match. |
| `WCS-12` | `pkgs/id/book/concepts/shells.md:1,3,5,57,59` | Line 3 says "ID has six shells" (matching `shell-suite.v1.json`) while title/lines 1, 5, 57, 59 say "five shells" / "five sizes" | `pkgs/id/contract/shell-suite.v1.json (`shells`: `terminal`, `browser`, `native`, `hardware`, `tui`, `android` = 6)` | **drifted** | **fix doc**: Internal contradiction in `shells.md`: `shell-suite.v1.json` defines **6** shells (`android` is omitted from the title and 'five sizes' prose). |
| `WCS-13` | `pkgs/id/book/concepts/shells.md:3` | `shell-contract.v1.json` is revision 22; golden transcripts `terminal.jsonl` (5), `native.jsonl` (7), `tui.jsonl` (11), `tui-reconnect.jsonl` (5) | `pkgs/id/contract/shell-contract.v1.json (`revision: 25`); `contract/sessions/*.jsonl` (5, 7, 11, 5 lines)` | **drifted** | **fix doc**: Transcript line counts hold (5, 7, 11, 5), but contract revision drifted from 22 to **25**. |
| `WCS-14` | `pkgs/id/book/concepts/shells.md:13` | World session protocol client frame vocabulary has 45 kinds and server's has 36 | `pkgs/id/contract/shell-contract.v1.json (`client_frames: 53`, `server_frames: 44`)` | **drifted** | **fix doc**: Frame counts drifted to **53** client / **44** server (also contradicts `worlds.md:56`'s 46/37). |
| `WCS-15` | `pkgs/id/book/concepts/shells.md:17` | Web shell defaults to bind `127.0.0.1` and port `3000` | `pkgs/id/crates/id-cli/src/cli/mod.rs:442,508 (`default_value = "3000"`, `default_value = "127.0.0.1"`)` | **holds** | Exact match. |
| `WCS-16` | `pkgs/id/book/concepts/shells.md:25,29` | `id-native-shell` is one of only two outside production consumers of `id` and lists 9 modules (including private `session`, omitting `commands` and `tag_suggestions`) | `pkgs/id/crates/id-native-shell/src/lib.rs:39-49 (`pub mod` = 10); `id-tui-shell/Cargo.toml` & `firmware/Cargo.toml`` | **drifted** | **fix doc**: Missing `pub mod commands` and `pub mod tag_suggestions`; and `id-tui-shell` + `id-firmware` also production-depend on `id`. |
| `WCS-17` | `pkgs/id/book/concepts/shells.md:31` | `id-native-shell` reads `ID_SHELL_FILE_READ_ROOT` in `crates/id-native-shell/src/main.rs` | `pkgs/id/crates/id-native-shell/src/main.rs:632 (`std::env::var("ID_SHELL_FILE_READ_ROOT")`)` | **holds** | Exact match. |
| `WCS-18` | `pkgs/id/book/concepts/shells.md:35,43` | `id-hw-shell` is a single `src/lib.rs` of 996 lines, `CONTRACT_NAME = "shell"`, `CONTRACT_VERSION = 1`, and refuses free-text forms with `HwError::FreeTextExcluded` | `pkgs/id/crates/id-hw-shell/src/lib.rs:60,62,163,627 (996 lines)` | **holds** | Exact match (also note minor cross-crate naming asymmetry: `id-hw-shell` and `id-native-shell` use `CONTRACT_NAME = "shell"` while `id-tui-shell` and `shell-contract.v1.json` use `"id-shell"`). |
| `WCS-19` | `pkgs/id/book/concepts/shells.md:53` | `id-tui-shell` embeds `capability-statement.json` verbatim as `CAPABILITY_STATEMENT_JSON` | `pkgs/id/crates/id-tui-shell/src/lib.rs:41,45,54 (`CONTRACT_NAME = "id-shell"`, `CONTRACT_VERSION = 1`, `CAPABILITY_STATEMENT_JSON`)` | **holds** | Exact match. |

## Re-runnable Verification Method

```bash
# Verify shell-contract revision and frame counts
python3 -c 'import json; c=json.load(open("pkgs/id/contract/shell-contract.v1.json")); print(c["revision"], len(c["client_frames"]), len(c["server_frames"]))'
# Verify shell-suite shells and golden transcript line counts
python3 -c 'import json; s=json.load(open("pkgs/id/contract/shell-suite.v1.json")); print(list(s["shells"].keys()))'
wc -l pkgs/id/contract/sessions/*.jsonl
# Verify currency registry modules, BudgetPolicy defaults, and WorldRuntimeArgs
grep -cE '^\s*pub\s+mod\s+' pkgs/id/crates/id-currency-registry/src/lib.rs
sed -n '388,413p' pkgs/id/crates/id-core/src/abuse.rs
sed -n '13,39p' pkgs/id/crates/id-cli/src/cli/world.rs
```

## Notes

- Runtime defaults (`WorldRuntimeArgs`, `BudgetPolicy::default`, `id-hw-shell`, `id-tui-shell`, `id-currency-registry` ranges) all hold verbatim.
- Confirmed drifts: `shell-contract.v1.json` moved from rev 22 (46/37 and 45/36 frames) to rev 25 (53/44 frames); `shells.md` contradicts itself on 5 vs 6 shells; `worlds.md` still cites 14 Roc apps and 6 `platform.roc` modules; `currency.md` cites 5 instead of 6 `id-currency-registry` modules.
