# mcpx gateway vs server tool-surface parity — checked enumeration

Dated record for slice #19163 of epic #8993 (mcpx — one canonical MCP
gateway and server parity). Produced by lane 0652-K (bravo SUSTAIN,
2026-12-03) under the work-product landing rule: the enumeration, the
checked diff table, and the evidence live in this folder; the same
table is posted on #8993 and #19163.

## Enumeration source

- Tree: `developing-today/code` main at
  `94741cfc53ae45f3791e074cd15d81f405df68ef` (2026-12-03T13:05:22Z),
  read through the GitHub contents API (no checkout).
- Paths read: `pkgs/mcpx/internal/mcpserver/server.go` (the fixed
  surface), `pkgs/mcpx/internal/mcpserver/ops.go` and
  `recipe_tools.go` (the extras mechanism),
  `pkgs/mcpx/internal/api/ops.go`, `ops_consumer.go`, `ops_exec.go`,
  `ops_proto.go`, `ops_resolve.go`, `ops_secrets.go`,
  `ops_settings.go`, `ops_writes.go` (the `/v1` operations table),
  `pkgs/mcpx/internal/api/parity_test.go` (the standing parity test),
  `pkgs/mcpx/real-servers.nix` (the real-server test subset),
  `pkgs/mcpx/examples/` (shipped server configs), and epic #8993
  (the login-parity server set).

## The gateway surface (what an MCP client sees from mcpx itself)

Three layers, all declared in code:

1. **Fixed tools** — `Server.Tools()` in
   `pkgs/mcpx/internal/mcpserver/server.go`: 12 entries.
   `mcpx_namespaces`, `mcpx_catalog`, `mcpx_types`, `mcpx_search`,
   `mcpx_call`, `mcpx_exec`, `mcpx_log`, `mcpx_stats`,
   `mcpx_registry`, `mcpx_status`, `mcpx_batch`, and `batch_call`
   (a documented alias of `mcpx_batch`). The code comment is the
   design statement: the surface is "deliberately small" because
   re-exposing hundreds of downstream schemas "would rebuild the
   problem with extra steps. These ten reach all of them."
2. **Generated operation tools** — `OpTools` in
   `pkgs/mcpx/internal/mcpserver/ops.go` derives one MCP tool per
   `/v1` operation whose `Generated()` predicate holds
   (`!Streams && CoveredBy == "" && NoTool == ""`), named
   `mcpx_<op name>`. The operations table (`api.Ops()`) holds
   **98 operations**: 87 generate tools, 9 are covered by fixed
   tools, 1 is NoTool, 1 is streaming-only (see the diff table).
   The 87 generated tools are: mcpx_adapters_add,
   mcpx_adapters_remove, mcpx_apis_add, mcpx_apis_remove,
   mcpx_artifact_delete, mcpx_artifact_get, mcpx_artifact_put,
   mcpx_artifacts_list, mcpx_ask_abandon, mcpx_ask_answers,
   mcpx_ask_begin, mcpx_ask_poll, mcpx_authz_decisions,
   mcpx_authz_decisions_clear, mcpx_call_history,
   mcpx_call_history_begin, mcpx_catalog_history,
   mcpx_chat_completions, mcpx_client_module, mcpx_complete,
   mcpx_daemon_restart, mcpx_dashboard, mcpx_diagnose,
   mcpx_elicit_answer, mcpx_elicit_get, mcpx_elicit_list,
   mcpx_embeddings, mcpx_embeddings_export, mcpx_embeddings_import,
   mcpx_feedback, mcpx_generate, mcpx_globals, mcpx_health,
   mcpx_intent, mcpx_interactions_get, mcpx_interactions_list,
   mcpx_log_query, mcpx_log_record, mcpx_metrics_tokens,
   mcpx_metrics_tools, mcpx_openapi, mcpx_plugin_session_close,
   mcpx_plugin_session_get, mcpx_plugin_sessions_list,
   mcpx_plugin_sessions_open, mcpx_preflight, mcpx_prompt_get,
   mcpx_prompts, mcpx_protocol, mcpx_recipe_get, mcpx_recipe_remove,
   mcpx_recipe_run, mcpx_recipe_save, mcpx_recipes_list,
   mcpx_refresh, mcpx_registry_search, mcpx_reload, mcpx_resolve,
   mcpx_resource_read, mcpx_resource_templates, mcpx_resources,
   mcpx_restart, mcpx_secret_request_decline, mcpx_secret_request_get,
   mcpx_secret_requests_list, mcpx_secrets_list, mcpx_secrets_unset,
   mcpx_servers_add, mcpx_servers_get, mcpx_servers_list,
   mcpx_servers_remove, mcpx_session_kill, mcpx_session_release,
   mcpx_sessions_read, mcpx_settings_get, mcpx_settings_list,
   mcpx_settings_set, mcpx_settings_unset, mcpx_shutdown,
   mcpx_stats_query, mcpx_task_cancel, mcpx_task_get,
   mcpx_task_result, mcpx_tasks_list, mcpx_tool_invoke, mcpx_tools,
   mcpx_writes_clear.
3. **Dynamic extras** — `RecipeTools` in
   `pkgs/mcpx/internal/mcpserver/recipe_tools.go` contributes one
   tool per exposed recipe (named from the recipe's own declared
   tool name). This layer is data-driven, so it cannot be enumerated
   statically; it is enumerated live by `mcpx_namespaces` /
   `mcpx_catalog` at runtime.

Covered-by mapping (9 operations reach MCP through a fixed tool
instead of a generated one): `status` → `mcpx_status`;
`namespaces` → `mcpx_namespaces`; `search` → `mcpx_search`;
`types` → `mcpx_types`; `catalog` → `mcpx_catalog`; `call` and
`call_path` → `mcpx_call`; `batch` → `mcpx_batch`; `exec` →
`mcpx_exec`.

Standing enforcement: `pkgs/mcpx/internal/api/parity_test.go`
(`TestEveryDaemonRouteIsDeclared`) fails if a daemon `/v1` route is
added that the operations table — and therefore MCP — cannot reach.

## The downstream server surface (what the gateway fronts)

The gateway is server-agnostic: any MCP server added through
settings (`mcpx_servers_add`, `pkgs/mcpx/docs/configuration.md`)
is fronted. The concrete server sets named in the repo are:

- **Real-server test subset** (`pkgs/mcpx/real-servers.nix`):
  `mcp-server-time`, `mcp-server-memory`, `mcp-server-filesystem`,
  `mcp-server-git`, `mcp-server-fetch`,
  `mcp-server-sequential-thinking`.
- **Shipped example configs** (`pkgs/mcpx/examples/`): Dropbox,
  Google Drive, Outlook (OpenAPI-derived), Tailscale.
- **Login-parity set** (epic #8993's own goal): the GitHub,
  Atlassian, and Datadog MCP servers.

Downstream tools are never listed individually in the gateway's
`tools/list`; they are discovered through `mcpx_namespaces` /
`mcpx_catalog` / `mcpx_types` / `mcpx_search` and invoked through
`mcpx_call` / `mcpx_exec` / `mcpx_batch`. Downstream resources and
prompts are reachable through the generated `mcpx_resources`,
`mcpx_resource_templates`, `mcpx_resource_read`, `mcpx_prompts`,
and `mcpx_prompt_get` tools.

## Checked diff table

Checked at the tree above; every row was verified against the code
or config named in its evidence column.

| #   | Surface item                                     | Gateway side                                                                                   | Server side                                     | Verdict                                                                                                                                                                                                                                       |
| --- | ------------------------------------------------ | ---------------------------------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Fixed gateway tools (12)                         | Declared in `Server.Tools()`                                                                   | n/a                                             | Parity — canonical list above                                                                                                                                                                                                                 |
| 2   | `/v1` operations (98)                            | 87 generated tools + 9 covered-by fixed tools                                                  | 98 declared in `api.Ops()`                      | Parity, except rows 3–4                                                                                                                                                                                                                       |
| 3   | `secrets_set` (PUT `/v1/secrets/{name}`)         | No MCP tool (`NoTool`)                                                                         | CLI + `/v1` only                                | **Explicit wontfix** — by design: a secret value sent as a tool argument "would sit in the model's context" and transcript (rationale comment on `NoTool` in `internal/api/ops.go`). `secrets_list` / `secrets_unset` do have generated tools |
| 4   | `events` (GET `/v1/events`)                      | No generated tool (`Streams` excluded by `Generated()`)                                        | Streaming `/v1` route                           | **Explicit wontfix** as a tool — event history is queryable through the fixed `mcpx_log` / `mcpx_stats` tools; live delivery is the MCP notification path, not a tool call                                                                    |
| 5   | `batch_call`                                     | Second entry beside `mcpx_batch`                                                               | n/a                                             | **Explicit wontfix** — intentional documented alias ("Alias for mcpx_batch" in its own description)                                                                                                                                           |
| 6   | Downstream server tools (all configured servers) | Not individually in gateway `tools/list`; reached via `mcpx_call` / `mcpx_exec` / `mcpx_batch` | Each server's own tool list                     | **Explicit wontfix** — the gateway's stated design (`Server.Tools()` comment: deliberately small surface; the meta-tools reach all of them)                                                                                                   |
| 7   | `server-everything`                              | Not in the real-server test subset                                                             | Named in `real-servers.nix` as not yet packaged | Owner: **#1990** (recorded in the file itself: "not in nixpkgs (it needs its own packaging under pkgs/)")                                                                                                                                     |
| 8   | `playwright-mcp`                                 | Not in the real-server test subset                                                             | Named in `real-servers.nix`                     | Owner: **#1990** (recorded in the file itself: its browser legs "belong with the tier-2 container work")                                                                                                                                      |
| 9   | GitHub / Atlassian / Datadog MCP server logins   | Fronted when configured                                                                        | Login parity not yet demonstrated end-to-end    | Owner: **#8993** (the epic's own acceptance goal)                                                                                                                                                                                             |
| 10  | Recipe tools                                     | Dynamic extras, one per exposed recipe                                                         | Declared per recipe header                      | Parity by construction — runtime-enumerated via `mcpx_namespaces`; no static list exists to drift                                                                                                                                             |
| 11  | ExtrasOnly adapter surface                       | Adapters expose only their extras, no `mcpx_*` tools                                           | n/a                                             | **Explicit wontfix** — documented mode in `server.go` ("ExtrasOnly makes the extras the whole tool surface")                                                                                                                                  |

## Conclusion

At main `94741cfc`, gateway-vs-server parity holds by construction
for everything the operations table declares, and the standing
parity test guards the route→table leg. The only divergences are
the two deliberate exclusions (rows 3–4), two documented design
choices (rows 5–6, 11), two test-subset gaps already owned by
#1990 (rows 7–8), and the login-parity programme item owned by
#8993 itself (row 9). No new follow-up issue is required by this
enumeration; rows 7–9 already have owners.

Recorded by lane 0652-K, 2026-12-03. Enumeration scripts and raw
captures: the lane's scratch (`scratch-0652K-dec03/`, ops table
parsed entry-by-entry with brace-counted boundaries; a first-pass
regex parse that bled fields across entries was discarded).

- Re-check at landing: the record was landed on main
  `9e8de31394117138591f066476f90ba3adeb4014`; the compare
  `94741cfc...9e8de313` (12 commits) touches no `pkgs/mcpx` or
  `doc/` path, so the enumeration above is unchanged at the
  landing base.
