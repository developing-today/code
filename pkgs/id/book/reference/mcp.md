# The MCP bridge

Source: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-caps/src/mcp_bridge.rs, https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-caps/src/mcp_policy.rs

This chapter documents the MCP bridge **as it stands**. ID also has a separate general-purpose MCP gateway with a stdio host; the agents-in-worlds bridge below remains a translator and policy layer, not the gateway's backend.

## What does not exist

- `id mcp serve` provides newline-delimited JSON-RPC stdio for the general `id_caps::mcp_gateway` surface. It answers initialization, tool listing and built-in management tools, and forwards calls to local MCP servers named with `--stdio`.
- The stdio host has **no graph-backed publication resolver or endpoint transport yet**. Attach requests fail closed as unresolved, and published endpoint tools cannot be listed or called.
- There is **no HTTP MCP transport** and **no mcpx or home wiring** for ID. Searching `home/common/mcpx-settings.nix` finds no ID or world MCP server at all; its remote MCP entry is Atlas Search, with a gate token from `services.mcpx.environmentFile`. Neither `home/` nor `nixos/` contains an ID MCP entry.
- There is **no gate-token environment variable for the ID MCP bridge**. The bridge reads no environment variables. The nearest authentication environment names are the world and web ones in [Configuration and environment](configuration.md) — `ID_WORLD_CAPABILITY`, `ID_WORLD_ADMIN_TOKEN`, `ID_WEB_TOKEN` — and the bridge itself never reads any of them.

## General gateway command

Run `id mcp serve` as an MCP client's stdio child process. It reads one JSON-RPC message per input line, writes each response as one output line and exits cleanly at EOF. Its built-in `id_mcp_status`, `id_mcp_attach` and `id_mcp_detach` tools manage the runtime attach registry. Each `--stdio NAME=COMMAND` (repeatable) names a local MCP server that `id` starts with `sh -c` on first use and speaks to over its stdin and stdout. It attaches at start as `stdio:NAME`, and its tools are listed as `<name>_<tool>`. When one of these servers sends `notifications/tools/list_changed`, the gateway re-reads tool lists straight away and sends its own `notifications/tools/list_changed` to the client if the merged list changed. Changes that arrive within half a second of each other share one re-read. A runtime `id_mcp_attach` resolves only names configured this way, so it can never start a command of its own. Since this host does not yet resolve graph publications, any other attach target is reported as unresolved. With `--nav`, it also lists the read-only `id_nav` tool, the agent surface of the native graph navigation API: a call's arguments are one navigation request (`op`, `target`, and optionally `edge_kinds`, `direction`, `cursor`, `page_size`, `to`, `max_depth`), answered over this node's note graph in `--event-store` by the same executor as `id nav`. The result's text and `structuredContent` are the answer `id nav --json` prints; a refusal such as an unknown target or a cursor from another request is a result with `isError` set, not a JSON-RPC error. With `--board-store PATH --board HASH` (and optionally `--hide HASH` and `--mute KEY`, each repeatable), the composed view of that board joins the graph as it does for `id nav --board-store`, read from the store again for every call; if the store cannot be read, the call is a result with `isError` set. See [`id nav`](cli-host-nav.md#id-nav--native-graph-navigation). This command does not expose the agents-in-worlds tools described below.

On the wire, `id_caps::mcp_gateway` negotiates MCP `PROTOCOL_VERSIONS` `2025-06-18`, `2025-03-26`, and `2024-11-05` (defaulting to `2025-06-18`), accepts `notifications/initialized` notifications (marking the client ready with no response), dispatches `initialize`, `ping` (returning `{}`), `tools/list`, and `tools/call` (forwarding upstream JSON-RPC error objects verbatim), and returns standard JSON-RPC 2.0 error codes `-32700` (parse error), `-32600` (invalid request), `-32601` (method not found), and `-32602` (invalid `tools/call` parameters). Each `--stdio NAME=COMMAND` endpoint name must be unique, 1 to 64 characters of `[A-Za-z0-9_-]`, with a non-empty command; upstream stdio requests enforce a 30-second tool-list timeout (`LIST_TIMEOUT`), a 30-minute tool-call timeout (`CALL_TIMEOUT`), and a 1,000-page `tools/list` cap (`MAX_LIST_PAGES`), with `UPSTREAM_TICK_GAP` (500 ms) coalescing `notifications/tools/list_changed` re-reads.

### What a reader would need for a live MCP client

A client can connect to `id mcp serve` over stdio and discover the gateway's built-in management tools. Local stdio MCP servers are usable through `--stdio`; graph-published MCP endpoints are not usable until graph resolution is implemented. To use an agent with an ID world, the agent still needs to speak the world session protocol directly — the frames in [WebSocket protocols](websockets.md) — or be driven through the library translator below by a host that supplies its own world-session transport. This general gateway does not implement the agents-in-worlds server or policy design.

## What exists: the id-caps translator

`id_caps::mcp_bridge` is a library-level translator plus `id_caps::mcp_policy`, a host-side policy point. Together they are the "agent-in-worlds" spike surface. They are exercised by `pkgs/id/tests/mcp_bridge_e2e.rs` and `pkgs/id/tests/mcp_spike_e2e.rs`.

The bridge is **authority-free**:

- It translates one MCP tool call into one world-session client frame (JSON), into a locally-rendered answer built from observed server frames, or into a session close.
- It holds no credentials. The only value it touches that resembles a secret is the agent's own join capability, which it passes through into the `join` frame.
- It consumes three kinds of observed server frame — `view`, `semantic_diff` and `screen_subscription` — and ignores all others by design.

### Pinned tool definitions

Tool definitions are pinned at session start by SHA-256 over their canonical JSON (`BridgeSession::start` / `verify_definitions`; unserializable definitions return `BridgeError::InvalidDefinitions`). If the definition set changes, `verify_definitions` terminates the session permanently and returns `BridgeError::DefinitionChanged { expected, actual }`, and any subsequent `tool_action` call returns `BridgeError::Terminated`. This is an anti-poisoning rule: a tool list that changes mid-session is treated as hostile, not as an update.

## The 7 v1 tools

`v1_tool_definitions()` in `mcp_bridge.rs` defines 7 tools, in this pinned order.

| #   | Tool               | Maps to            | Ceiling key      | Parameters                                                                                                                                                                              | Behaviour                                                                                                                                                                                                                                                                                         |
| --- | ------------------ | ------------------ | ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `world.join`       | `session.presence` | `presence`       | `capability: string` (required), `after: u64` (optional), `expected_module_hash: string` and `expected_release_identity: string` (optional; required by a world with an active program) | Sends `{type:"join", capability, after, agent_profile:true}`, forwarding `expected_module_hash` and `expected_release_identity` (`JOIN_PREFLIGHT_KEYS`) verbatim when supplied (omitted when absent or null; non-string values return `InvalidArguments`). A second join returns `AlreadyJoined`. |
| 2   | `world.leave`      | `session.presence` | `presence`       | none                                                                                                                                                                                    | No frame exists for leaving: returns `ToolAction::Close`. Presence is connection-scoped, so leaving is closing.                                                                                                                                                                                   |
| 3   | `screen.read`      | `screen.read`      | `screen.read`    | none                                                                                                                                                                                    | Local answer: the latest full `view` text plus pending semantic-diff changes. Reading drains the pending changes. Sends no frame.                                                                                                                                                                 |
| 4   | `screen.subscribe` | `screen.subscribe` | `screen.read`    | `region` (optional: `{x, y, width, height}`, all `u64`), `event_classes` (optional string array). At least one of the two is required.                                                  | Sends `{type:"screen_subscribe", …}`.                                                                                                                                                                                                                                                             |
| 5   | `object.inspect`   | `object.inspect`   | `screen.read`    | `entity_ref` (required, any JSON value; keyed by its JSON string)                                                                                                                       | Local answer from observed `object_changed` diffs. When nothing is known: `"object not in the observed screen state"`. Sends no frame.                                                                                                                                                            |
| 6   | `program.invoke`   | `input`            | `program.invoke` | `program`: non-empty string, `object`: non-empty string, `arguments`: string, `screen_revision`: optional `u64`                                                                         | Sends exactly one `{type:"input", data_hex: hex(arguments), screen_revision?}` frame. No chaining: one call, one frame. `program` and `object` are validated here and allowlist-enforced by the policy layer.                                                                                     |
| 7   | `chat.post`        | `chat.post`        | `chat.post`      | `text: string` (required), `screen_revision`: optional `u64`                                                                                                                            | Sends `{type:"chat", text, screen_revision?}`.                                                                                                                                                                                                                                                    |

Session rule: every tool except `world.join` requires a joined session. Calling one before joining returns `BridgeError::NotJoined { tool }`. The complete 7-variant `BridgeError` enum in `mcp_bridge.rs` is `DefinitionChanged { expected, actual }`, `InvalidDefinitions`, `Terminated`, `UnknownTool { name }`, `InvalidArguments { tool, problem }`, `NotJoined { tool }`, and `AlreadyJoined`.

### Forbidden tool names

Five names are explicitly **not** tools (`FORBIDDEN_TOOL_NAMES` in `mcp_bridge.rs`):

```text
capability.mint
credential.read
audit.mutate
world.export
host.exec
```

`BridgeError` has no separate `ForbiddenTool` variant: `FORBIDDEN_TOOL_NAMES` is a published exclusion list checked by surface invariants and tests to confirm those five names are deliberately excluded from `v1_tool_definitions()`. At runtime, `BridgeSession::tool_action` returns `BridgeError::UnknownTool { name }` for any name outside the 7 v1 tools — including forbidden names and removed names such as `presence.set`.

### `presence.set` was removed (WEB-13, resolved)

The surface once pinned an eighth tool, `presence.set`. It could never succeed:
`tool_action` refused it unconditionally with `BridgeError::NoFrameMapping`
because presence _is_ the join and the world session protocol has no presence
frame to map the call onto. That was disagreement WEB-13. #22376 resolved it by
removing the tool from the definitions and dispatch rather than adding a frame.
The name now returns `BridgeError::UnknownTool`, like any name outside the
surface, before or after joining; a session pinned to the seven-tool set
terminates if presented the former eight-tool set.

## The policy layer: PolicySession

`id_caps::mcp_policy` provides `PolicySession`, which wraps a `BridgeSession` on the host side. Every action passes three steps, in order:

1. **Capability-ceiling check.** The action must be inside the session's ceiling.
2. **Quota charge, before execution.** The charge is taken first; an action that cannot pay does not run.
3. **Signed audit.** Exactly one hash-chained, journal-key-signed audit event per action — **refusals included**. A refused action produces an audit event and no frame.

Two further rules are enforced in the same layer:

- **Stale-decision rule.** A `screen_revision` supplied with `chat.post` or `program.invoke` must name the latest observed revision. An older revision is refused.
- **Rate limits.** Per-tool sliding-window rate limits.

### The grant: RoleGrant

The ceiling and quota come from a `RoleGrant`, set by the owner at grant time and never widened by the session:

| Field            | Meaning                                                                                |
| ---------------- | -------------------------------------------------------------------------------------- |
| `agent_key`      | `[u8; 32]`, the agent's key.                                                           |
| `agent_label`    | The agent's label.                                                                     |
| `owner`          | The granting owner.                                                                    |
| `world`          | The world the grant covers.                                                            |
| `capability_ref` | The delegation/grant record ID, stamped on every audit event.                          |
| `ceiling`        | A `CapabilityCeiling`.                                                                 |
| `role`           | The role name (`String`) the grant was made under; keys the per-role quota ledger.     |
| `quota_class`    | A `QuotaClass` defining the role's `Quota` budget and replenishment cadence (`#8301`). |
| `rate_limits`    | A list of `RateLimit{tool, max_calls, window_secs}`.                                   |

`CapabilityCeiling` has four sets — `tools`, `worlds`, `object_classes`, `program_allowlist` — all `BTreeSet<String>`. Anything unnamed in the relevant set is outside the ceiling.

### Quota axes and charges

`Quota` has three axes: `frames`, `tool_calls`, `program_invocations`.

| Action                          | tool_calls | frames | program_invocations |
| ------------------------------- | ---------- | ------ | ------------------- |
| Any admitted action             | 1          | —      | —                   |
| `world.join`                    | 1          | 1      | —                   |
| `screen.subscribe`              | 1          | 1      | —                   |
| `chat.post`                     | 1          | 1      | —                   |
| `program.invoke`                | 1          | 1      | 1                   |
| `screen.read`, `object.inspect` | 1          | 0      | 0                   |
| `world.leave`                   | 0          | 0      | 0                   |

`world.leave` is never refused by ceiling or quota and is charged nothing. It is still audited.

### Quota exhaustion parks the agent

When a quota axis is exhausted, the agent is _parked_: the policy layer emits the first-class world event

```text
QUOTA_PARK_EVENT = "agent parked, quota exhausted"
```

as a `ParkEvent{kind: "agent_parked", reason: "quota_exhausted", …}`. Parking is a world-visible state, not a silent refusal: other participants can observe that the agent stopped because its quota ran out.

### Audit outcomes and refusal shapes

`AuditOutcome` records what happened to each action:

| Outcome                                      | Meaning                                                                                                                                                                                |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Executed`                                   | The action ran.                                                                                                                                                                        |
| `RefusedCeiling{detail}`                     | Outside the capability ceiling; `detail` names what fell outside.                                                                                                                      |
| `RefusedQuota{axis}`                         | A quota axis could not pay; `axis` names which one.                                                                                                                                    |
| `RefusedParked`                              | The agent is already parked.                                                                                                                                                           |
| `RefusedStaleInput{token, current}`          | The supplied `screen_revision` (`token`) is not the latest observed revision (`current`).                                                                                              |
| `RefusedRateLimit{tool, limit, window_secs}` | The tool's sliding-window limit was hit (`limit` is the admitted-calls cap for the window).                                                                                            |
| `RefusedBridge{detail}`                      | The policy layer admitted the action and the bridge returned a `BridgeError` (`NotJoined`, `AlreadyJoined`, `UnknownTool`, `InvalidArguments`, `Terminated`, etc.); the charge stands. |

The agent is the audit subject, never its editor: the audit log and the spend figures are exposed to the agent read-only.

## Worked example

Toy data: an agent labelled `toy-agent`, granted a ceiling naming the tools `world.join`, `world.leave`, `screen.read`, `chat.post`, the world `lobby`, and a quota of 10 tool calls.

```text
world.join      {capability: "CAP"}        → frame {"type":"join","capability":"CAP","agent_profile":true}
                                             audit: Executed (charge: 1 tool call, 1 frame)
screen.read     {}                         → local answer: latest view text; no frame sent
                                             audit: Executed (charge: 1 tool call)
chat.post       {text: "hello", screen_revision: 3}
                                           → frame {"type":"chat","text":"hello","screen_revision":3}
                                             audit: Executed (charge: 1 tool call, 1 frame)
chat.post       {text: "again", screen_revision: 3}     (revision 4 has since been observed)
                                           → no frame
                                             audit: RefusedStaleInput{token: 3, current: 4}
capability.mint {…}                        → no frame; forbidden name (`RefusedCeiling` at policy layer / `BridgeError::UnknownTool` at bridge)
world.leave     {}                         → ToolAction::Close; no charge
                                             audit: Executed
```

After the tenth charged tool call, the next chargeable action is refused with `RefusedQuota` and the agent is parked with the `agent_parked` / `quota_exhausted` world event.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for declared capability wants, ceilings, and provider contracts enforced alongside `mcp_policy.rs`.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary underlying world sessions targeted by the MCP bridge (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
