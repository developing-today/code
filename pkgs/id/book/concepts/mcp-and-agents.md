# Agents in worlds: the MCP bridge and policy

An agent in a world is a participant that is not a person at a keyboard: a model-driven client that joins a world with a capability, reads the screen, posts chat and invokes programs, under a ceiling set by the world's owner. ID's mechanism for that is described in the design series #6300 (v1 spike) through #6303 (hosted services). This chapter describes what has shipped, and it starts with the boundary of what has shipped, stated plainly:

`id mcp serve` (wired in `crates/id-cli/src/cli/mcp.rs` and `crates/id-cli/src/commands/mcp/` over the library-level attach registry `crates/id-caps/src/mcp_attach.rs` and transport-agnostic JSON-RPC face `crates/id-caps/src/mcp_gateway.rs`, #10405 D2/D3) exposes the separate general ID MCP gateway over newline-delimited stdio. It handles initialization, tool listing and built-in management tools. With `--stdio NAME=COMMAND` it starts local MCP servers and lists their tools as `<name>_<tool>`. With `--nav` it also exposes the read-only `id_nav` tool over the node's `--event-store` (optionally joined with a board view via `--board-store`, `--board`, `--hide`, and `--mute`). The host does not yet resolve graph publications, so any other attach request fails closed. There is still no HTTP transport or mcpx/home wiring. The agents-in-worlds bridge described here remains a library translator and policy point; the stdio gateway does not connect it to a world session. Neither the gateway nor the bridge reads `ID_WORLD_CAPABILITY`, `ID_WORLD_ADMIN_TOKEN` or `ID_WEB_TOKEN`.

What exists is a library-level translator plus a host policy point, in `id-caps`, exercised by two integration tests in the facade package: `pkgs/id/tests/mcp_bridge_e2e.rs` and `pkgs/id/tests/mcp_spike_e2e.rs`. An agent reaches a world today by a host program embedding these two components, not by connecting an MCP client to an ID server.

## The translator: id_caps::mcp_bridge

`id_caps::mcp_bridge` (in `crates/id-caps/src/mcp_bridge.rs`) is authority-free. It translates one MCP tool call into one of three things: an F13.1 world-session client frame (JSON), a locally rendered answer computed from server frames the bridge has already observed, or a session close. It holds no credentials. The only credential value it touches is the agent's own join capability, which it passes through into the `join` frame and does not store as authority of its own.

Tool definitions are pinned at session start. `BridgeSession::start` and `verify_definitions` take the SHA-256 over the canonical JSON of the definition set; if the definition set changes mid-session, the session terminates permanently. That is an anti-poisoning rule: a tool whose meaning changes under an agent is not the tool the agent was granted.

The bridge consumes three kinds of server frame — `view`, `semantic_diff` and `screen_subscription` — and ignores all others by design. Its answers for read tools come only from what it has observed.

## The v1 tool list: 7 tools

`v1_tool_definitions()` pins 7 tools, in this order:

| #   | Tool               | Maps to                  | Ceiling key      | Behaviour                                                                                                                                                                                                                                                                                                            |
| --- | ------------------ | ------------------------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `world.join`       | F13.1 `session.presence` | `presence`       | Sends `{type:"join", capability, after, agent_profile:true}`. `capability` is a required string; `after` is an optional `u64`; `expected_module_hash` and `expected_release_identity` are optional strings forwarded as given, which a world with an active program requires. A second join returns `AlreadyJoined`. |
| 2   | `world.leave`      | F13.1 `session.presence` | `presence`       | No frame exists for leaving: returns `ToolAction::Close`. Presence is connection-scoped, so closing is leaving.                                                                                                                                                                                                      |
| 3   | `screen.read`      | `screen.read`            | `screen.read`    | A local answer: the latest full `view` text plus pending semantic-diff changes, which it drains. No frame is sent.                                                                                                                                                                                                   |
| 4   | `screen.subscribe` | `screen.subscribe`       | `screen.read`    | Sends `{type:"screen_subscribe", …}`. Takes an optional `region` (`x`, `y`, `width`, `height`, each `u64`) and an optional `event_classes` list; at least one of the two is required.                                                                                                                                |
| 5   | `object.inspect`   | `object.inspect`         | `screen.read`    | A local answer from observed `object_changed` diffs, keyed by the JSON string of the required `entity_ref` (any JSON value). If nothing was observed: `"object not in the observed screen state"`.                                                                                                                   |
| 6   | `program.invoke`   | `input`                  | `program.invoke` | Sends exactly one `{type:"input", data_hex: hex(arguments), screen_revision?}` frame; no chaining. `program` and `object` are required non-empty strings, `arguments` is a required string, `screen_revision` is optional. The bridge validates the fields; the policy layer enforces the allowlist.                 |
| 7   | `chat.post`        | `chat.post`              | `chat.post`      | Sends `{type:"chat", text, screen_revision?}`. `text` is a required string; `screen_revision` is optional.                                                                                                                                                                                                           |

Five names are explicitly forbidden (`FORBIDDEN_TOOL_NAMES`): `capability.mint`, `credential.read`, `audit.mutate`, `world.export`, `host.exec`. Any name that is neither a v1 tool nor handled returns `BridgeError::UnknownTool`. Every tool except `world.join` requires a joined session and returns `NotJoined` otherwise.

`presence.set` is not on the v1 surface. It was the honesty case recorded as
survey disagreement WEB-13: a pinned definition the bridge refused on every
call because presence is the join itself and the world session protocol has no
presence frame. #22376 resolved that disagreement by removing it from the
definitions and dispatch instead of adding a protocol frame; a direct call to
`presence.set` is now an ordinary `UnknownTool`, before or after a join.

The world session the bridge targets carries contract revision 11 for the agent profile and semantic diffs (#6300 section 4.2): the subscribable event classes are `chat_posted`, `input_applied`, `object_changed`, `system_event` and `program_changed`, with `region_changed` and `notification` as non-subscribable change kinds. Revision 12 adds negotiated binary MessagePack screen patches, only on byte-capable transports.

## The policy point: PolicySession

`id_caps::mcp_policy` (in `crates/id-caps/src/mcp_policy.rs`) is the host-side policy point. `PolicySession` wraps a `BridgeSession` and runs three steps for every action, in this order:

1. Capability-ceiling check.
2. Quota charge, taken before execution.
3. Exactly one audit event per action — hash-chained and signed with the journal key — refusals included.

The grant the session runs under is `RoleGrant`, set by the owner at grant time and never widened by the session: `agent_key` (a 32-byte array), `agent_label`, `owner`, `world`, `capability_ref` (the delegation or grant record ID stamped on every audit event), `ceiling`, `role`, `quota_class`, and `rate_limits`.

The ceiling is `CapabilityCeiling`: four sets — `tools`, `worlds`, `object_classes`, `program_allowlist` — each a `BTreeSet<String>`. Anything unnamed is outside the ceiling. The per-tool ceiling keys in the table above are how a tool call is matched against the `tools` set.

Quota has three axes: `frames`, `tool_calls`, `program_invocations`. The charge per admitted action is fixed: 1 tool call always; plus 1 frame for `world.join`, `screen.subscribe`, `chat.post` and `program.invoke`; plus 1 program invocation for `program.invoke`. When quota is exhausted, the agent is parked, with a first-class world event: `QUOTA_PARK_EVENT = "agent parked, quota exhausted"`, a `ParkEvent` of kind `agent_parked` and reason `quota_exhausted`. Two further refusal rules apply: the stale-decision rule — a `screen_revision` argument must name the latest observed revision — and per-tool sliding-window rate limits, each a `RateLimit{tool, max_calls, window_secs}`.

Audit outcomes are the `AuditOutcome` variants: `Executed`, `RefusedCeiling{detail}`, `RefusedQuota{axis}`, `RefusedParked`, `RefusedStaleInput{token, current}`, `RefusedRateLimit{tool, limit, window_secs}`, and `RefusedBridge{detail}`. The agent is the audit subject, never its editor: the log and the spend are exposed to it read-only. One action is exempt from refusal: `world.leave` is never refused by ceiling or quota and is charged nothing — but it is audited. An agent can always leave, and the leaving is always on the record. The audit chain those events join is the subject of [Events and the signed audit chain](events.md).

## What is design, not shipped

Library-level contracts in `pkgs/id/crates/id-caps/src/` already ship beyond the v1 spike: v1 agent identity and attenuated delegation (`agent_delegation.rs`, #7915); v2 citizens (#6301) covering versioned role configuration (`role_config.rs`, #8299), multi-agent world sessions (`world_agents.rs`, #8300), per-(agent, world) quota ledgers (`agent_quota_ledger.rs`, #8301), and owner review (`owner_review.rs`, #8302); and v3 shared worlds (#6302) covering work surfaces (`work_surfaces.rs`, #10049), surface concurrency (`surface_host.rs`, #10050), agent-to-agent task delegation (`task_delegation.rs`, #10051), agent-majority worlds (`agent_majority.rs`, #10052), and shared-surface review/quota (`shared_review.rs`, #10053). What remains design or not yet wired end-to-end is a live MCP client-server world session surface, end-to-end host/shell/CLI runtime wiring for those v2/v3 `id-caps` library contracts, v4 hosted services (#6303), and the v4 listing and registry service (#10662). The survey maps 6 records to this theme. The general stdio gateway is a separate surface; it does not change the bridge's translator and policy role or implement any of those generations. The design chapter [Agents in worlds and the MCP bridge](../design/agents-mcp.md) carries the four generations of that programme.

## Living specifications and CI contract

- Capability declarations, agent ceilings, and guest-host boundaries follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), [Plaza ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), [Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and the native `x64musl` 3-callback [`roc-stdio`](../../examples/roc-stdio/platform.roc) platform (`roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md) and governed for producer handoff by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) (flat `r3` contract), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
