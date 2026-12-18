# ID Docs Drift Audit — Concepts: Architecture, Hosted Worker & MCP (Slice 06)

- **Snapshot commit**: `82cb70e4a53783e854c4e0f82f8f311ad1a081d9`
- **Generated (UTC)**: `2026-12-10T02:32:40Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/concepts/architecture.md`, `pkgs/id/book/concepts/hosted.md`, `pkgs/id/book/concepts/mcp-and-agents.md`
- **Total checkable behavioural/structural claims extracted**: 14
- **Verdicts**: `5` holds | `9` drifted | `0` unverifiable

## Claim Verification Matrix

| ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
| --- | --- | --- | --- | --- | --- |
| `ARCH-01` | `pkgs/id/book/concepts/architecture.md:7` | Workspace has 28 members (root + 27 crates under `crates/`) and 22 default members | `pkgs/id/Cargo.toml (`[workspace].members` = 30 sub-members + root = 31; `default-members` = 24)` | **drifted** | **fix doc**: Actual workspace has **31** members (root + 29 under `crates/` + `firmware`) and **24** default members. |
| `ARCH-02` | `pkgs/id/book/concepts/architecture.md:11,31` | Root facade `pkgs/id/src/` owns 37 modules of first-party code | `pkgs/id/src/lib.rs (`pub mod` count = 40; `pkgs/id/src/` has 45 entries)` | **drifted** | **fix doc**: `pkgs/id/src/lib.rs` declares **40** `pub mod` items (not 37). |
| `ARCH-03` | `pkgs/id/book/concepts/architecture.md:38` | `id-tui-shell` depends on "nothing in the workspace" | `pkgs/id/crates/id-tui-shell/Cargo.toml:30-33 (`id`, optional `id-caps`, `id-core`, `id-worlds`)` | **drifted** | **fix doc**: `id-tui-shell` production-depends on `id` (`default-features = false, features = ["world"]`) plus optional `id-caps`, `id-core`, `id-worlds`. |
| `ARCH-04` | `pkgs/id/book/concepts/architecture.md:49` | Facade Cargo default features are `default = ["sandbox", "world"]` | `pkgs/id/Cargo.toml:93 (`default = ["world-state", "sandbox-exec"]`)` | **drifted** | **fix doc**: Actual `default` is `["world-state", "sandbox-exec"]` (`world`/`sandbox` are compatibility aliases). |
| `ARCH-05` | `pkgs/id/book/concepts/architecture.md:53` | Two binaries ship (`id` and `id-native-shell`), and `id` parser defines 40 top-level commands and 158 leaf commands | `pkgs/id/crates/id-tui-shell/src/main.rs; pkgs/id/crates/id-cli/src/cli/mod.rs:760-1945 (`Command` = 44 variants)` | **drifted** | **fix doc**: `id-tui-shell` is a third workspace binary, and `Command` has **44** top-level variants (not 40). |
| `ARCH-06` | `pkgs/id/book/concepts/architecture.md:61` | `pkgs/id/contract/shell-contract.v1.json` is version 1, revision 22, ALPN `/id-world/1` | `pkgs/id/contract/shell-contract.v1.json:4 (`"revision": 25`)` | **drifted** | **fix doc**: Contract is at **revision 25** (not 22); ALPN `/id-world/1` holds. |
| `HOST-01` | `pkgs/id/book/concepts/hosted.md:5,29` | `pkgs/id/hosted-worker/wrangler.toml` is local-only (gated on #2285/#3403) and local workerd fails closed on jurisdiction | `pkgs/id/hosted-worker/wrangler.toml:1-4 (header comment)` | **holds** | Exact match: `wrangler.toml` explicitly marks config local-only and gated on `#2285` / `#3403`. |
| `HOST-02` | `pkgs/id/book/concepts/hosted.md:11` | Front door `pkgs/id/hosted-worker/src/worker.ts` is 401 lines | `pkgs/id/hosted-worker/src/worker.ts (468 lines)` | **drifted** | **fix doc**: Actual file length is **468 lines** (+67 lines, including WFP tenant worker dispatch). |
| `HOST-03` | `pkgs/id/book/concepts/hosted.md:15-25` | `wrangler.toml` declares `USERS`, `TENANT_OPS`, `PUBLIC_PLANE`, `BLOBS_US/EU/FEDRAMP`, and env vars | `pkgs/id/hosted-worker/wrangler.toml:9-84 (also declares `TENANT_WORKERS`, `TENANCY_DB`, cron `23 */6 * * *`)` | **drifted** | **fix doc**: Listed bindings hold, but the list omits `[[dispatch_namespaces]] TENANT_WORKERS` (`:35-37`), `[triggers] crons` (`:57-58`), and `[[d1_databases]] TENANCY_DB` (`:63-67`). |
| `HOST-04` | `pkgs/id/book/concepts/hosted.md:33` | `UserDO` schema version is 3 with SQLite tables `meta`, `kv`, `blobs`, plus `bridge_*` event tables | `pkgs/id/hosted-worker/src/user-do.ts:131,399-423 (`SCHEMA_VERSION = 3`; also creates `bridge_ws_sessions`)` | **drifted** | **fix doc**: `SCHEMA_VERSION = 3` holds, but `user-do.ts:423` also creates `bridge_ws_sessions`, omitted from the doc table list. |
| `MCP-01` | `pkgs/id/book/concepts/mcp-and-agents.md:19-30` | `v1_tool_definitions()` pins 8 tools in wire order (`world.join` .. `presence.set`) | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:60-71 (`v1_tool_definitions`)` | **holds** | Exact match: all 8 tool names, commands, ceilings, and order match verbatim. |
| `MCP-02` | `pkgs/id/book/concepts/mcp-and-agents.md:32` | `FORBIDDEN_TOOL_NAMES` lists 5 names: `capability.mint`, `credential.read`, `audit.mutate`, `world.export`, `host.exec` | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:19-25 (`FORBIDDEN_TOOL_NAMES`)` | **holds** | Exact match: all 5 forbidden names match verbatim. |
| `MCP-03` | `pkgs/id/book/concepts/mcp-and-agents.md:34` | `presence.set` is unconditionally refused by `tool_action` with `BridgeError::NoFrameMapping` | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:277-278 (`BridgeSession::tool_action`)` | **holds** | Exact match: returns `Err(BridgeError::NoFrameMapping { tool: "presence.set" })`. |
| `MCP-04` | `pkgs/id/book/concepts/mcp-and-agents.md:48,52` | `CapabilityCeiling` has 4 `BTreeSet<String>` fields (`tools`, `worlds`, `object_classes`, `program_allowlist`) and `AuditOutcome` records executed/refused variants | `pkgs/id/crates/id-caps/src/mcp_policy.rs:130-140,325-341 (`CapabilityCeiling`, `AuditOutcome`)` | **holds** | Exact match on all 4 ceiling fields and core `AuditOutcome` variants. |

## Re-runnable Verification Method

```bash
git rev-parse HEAD
grep -cE '^\s*pub\s+mod\s+' pkgs/id/src/lib.rs
grep -nE '^default\s*=' pkgs/id/Cargo.toml
grep -n '"revision"' pkgs/id/contract/shell-contract.v1.json
wc -l pkgs/id/hosted-worker/src/worker.ts
grep -nE 'SCHEMA_VERSION|CREATE TABLE' pkgs/id/hosted-worker/src/user-do.ts
sed -n '19,71p' pkgs/id/crates/id-caps/src/mcp_bridge.rs
```

## Notes

- Completes 100% of `pkgs/id/book/concepts/` (12/12 chapters across batches b1 + b2).
- Major drifts concentrated in `architecture.md` (workspace/default member counts, facade module count, `id-tui-shell` deps, Cargo default features, binary/command counts, shell-contract revision 22 vs 25) and `hosted.md` (`worker.ts` 401 vs 468 lines, omitted `TENANT_WORKERS`/`TENANCY_DB`/cron bindings, omitted `bridge_ws_sessions` table). `mcp-and-agents.md` holds verbatim.
