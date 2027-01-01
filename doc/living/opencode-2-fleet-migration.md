# OpenCode 2 fleet migration

Living document · Status: shipped; follow-through closed (2026-12-04) · Register entry F3.1 · Tracking epic: developing-today/code#8805

## Purpose

- Move the fleet exclusively to OpenCode 2.
- Directive (2026-10-24): "my fleet should be exclusively using opencode2.
  please immediately fix anywhere that isn't"
- Scope in the directive: every fleet surface — sandbox server, laptop
  standalone, repo configs, plugins — from OpenCode v1 to v2.

## What landed (features, and how each works)

- Migration core shipped:
  - The fleet demonstrably runs OpenCode 2.x everywhere in the November
    records (register triage wording).
  - That is the basis for the (b) DONE-WITHOUT-ISSUE classification of
    the migration core.
- Launch (same night, 2026-10-24):
  - Three coordinators launched:
    - sandbox server → 2.1.4 (launch version; the sandbox server was
      later retired as the fleet consolidated onto the laptop server)
    - laptop standalone → 2.1.4 (launch version)
    - repo workstreams
- Current pinned build chain (code `main`, checked 2026-12-04): the root
  `flake.lock` pins `developing-today-forks/opencode` at
  `062e66928a4e4be8b01a9129000d9e4b6ba01e26`, whose `package.json`
  reports **2.4.1**. The OpenChamber flake input follows this same root
  OpenCode input, so the configured embedded build uses that fork pin.
  OpenChamber's own `opencodeCli.version` metadata at its locked source
  revision still says 2.3.2; it is metadata, not the root flake's build
  input. This records the configured pin, not a live host process check.
- Latest recorded runtime topology: the sandbox OpenCode server was
  retired; the shared server runs on the laptop (see F3.2). No current
  runtime version was verified for either host in this record update.
- Recon facts recorded (2026-10-24 day-file):
  - Three breaking changes identified: plugin API, /api/* contracts,
    and `tui.json` → `cli.json`.

## Rough architecture

- Not recorded as a design artifact in the register entry.
- Surfaces in scope, per the directive and later consolidation:
  - shared OpenCode server on the laptop; code's flake pin is 2.4.1
    (runtime version not live-checked here)
  - retired sandbox server; its launch version was 2.1.4
  - repo configs
  - plugins (ports completed under #2290)
- OpenChamber's embedded v1 was a launch-time exception. Its current
  configured build follows the code flake's OpenCode 2.4.1 input.

## Status

- Design status in register: decided (directive).
- Implementation status: complete for the migration core and its recorded
  follow-through. The OpenCode fork migration tracker #374 remains the
  origin tracker for broader cross-repo migration state.
- Tracking: developing-today-forks/opencode#2295 (closed 2026-12-04 after
  its follow-up developing-today-forks/opencode#2290 and
  developing-today-forks/openchamber#384 were verified closed).
- The current runtime pin is recorded above; the actual laptop process
  version still needs a live host check if runtime-level proof is needed.

## Next steps — immediate / near-term / long-term

- No migration follow-up remains open on #2295. The broader origin tracker
  is developing-today-forks/opencode#374.
- Near-term: not recorded beyond that follow-up.
- Long-term: not recorded.

## Repo config under V2: accepted-but-ignored V1 fields (keep/drop)

Recorded 2026-12-02 for developing-today/code#730 workstream 1. Checked
against the pinned `@opencode/cli` 2.1.4: the config schema and the V1
field carry-over list embedded in its linux-x64 binary, plus the upstream
V1 migration guide. Not a live load test. Rule: V1 behavior stays intact,
so nothing is removed from `.opencode/opencode.jsonc` while V1 still runs.

| Field group                                        | Where                                                                                                                                                      | Under 2.1.4                                                      | Decision             | V2 behavior change and follow-on                                                                                                                                    |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Agent `temperature` and `request.body.temperature` | `classifier` 0, `classifier-complex` 0, `reasoner` 0, `coder` 0.2                                                                                          | No effect; sampling belongs on a model variant                   | Keep                 | These agents run at the route pools' default sampling. Follow-on #18542: add temperature variants to the `opencode-route` models and set each agent's V2 `variant`. |
| Agent `maxTokens`                                  | `classifier` 256, `classifier-complex` 512                                                                                                                 | In neither schema; agent options have no effect                  | Keep                 | Output caps are lost under V2. Same follow-on: carry them on the variant.                                                                                           |
| Agent `threshold`                                  | `compaction` 0.5                                                                                                                                           | In neither schema                                                | Keep                 | No V2 effect. V2 compaction is `compaction` plus `experimental.background_compaction`.                                                                              |
| `tui.jsonc` theme                                  | `.opencode/tui.jsonc`                                                                                                                                      | Ignored once `cli.json` exists                                   | Keep                 | V1 TUI still reads it.                                                                                                                                              |
| Project `cli.json`                                 | `.opencode/cli.json`                                                                                                                                       | V2 client config is global, so the project file is not read      | Keep as the template | Theme, diffs and session settings do not apply from the repo. Follow-on #18542: install it as the global `cli.json` on fleet hosts.                                 |
| Route fields                                       | top-level `model_designations`; provider `instanceOf`, `wallScope`, `tokenMetering`; `experimental.provider_routes`, `model_routes`, `model_route_windows` | Ignored by OpenCode in both versions                             | Keep                 | None: read by `bin/opencode-route-proxy.mjs` and `bin/check-opencode-route-rules.mjs`.                                                                              |
| `messaging.embedding: "off"`                       | top level                                                                                                                                                  | In neither the V2 schema nor the carry-over list                 | Keep                 | V1 keeps its local embedding server off. Whether V2 starts one is for the live V2 load test.                                                                        |
| `small_model`, `autoupdate`, `disabled_providers`  | top level                                                                                                                                                  | Normalized: `title` agent model, `update: "auto"`, deny policies | Keep                 | None.                                                                                                                                                               |
| `warming`, `websearch.provider`                    | top level                                                                                                                                                  | Native V2 fields, carried over                                   | Keep                 | None.                                                                                                                                                               |
| Agent `mode`                                       | 5 agents                                                                                                                                                   | Not on the guide's ignored list                                  | Keep                 | Confirm in the live V2 load test.                                                                                                                                   |

None of the guide's other ignored fields appear in the repo config:
`logLevel`, `server`, top-level `subagent_depth`, `compaction.tail_turns`
or `prune`, agent `name`, `top_p` or `options`, MCP entries without
`type`, the four ignored `experimental` flags, provider `id`,
`whitelist` or `blacklist`, the ignored provider-model fields, `lsp`, and
`tools`. The `.opencode/agents/*.md` frontmatter uses `permissions` only.

## Completed follow-through

- The mcpx bridge, mcpx-session and subtask2 v1 plugin ports, plus the
  fork rebase, were tracked by developing-today-forks/opencode#2290.
  That issue closed as completed on 2026-11-30.
- The embedded OpenCode update and its stale version assertion were
  tracked by developing-today-forks/openchamber#384, closed after PR #2682
  merged on 2026-11-27.

## Future ideas not yet specced

- Not recorded in the register entry.

## Links

- Register entry: F3.1 in `~/workspace/design-audit-60d/REGISTER.md`
- Closed follow-through: developing-today-forks/opencode#2290 and
  developing-today-forks/openchamber#384
- Broader origin tracker: developing-today-forks/opencode#374
- Related register entries: F3 (OpenCode platform, parent),
  F3.2 (one shared OpenCode serve), F2 (mcpx platform program)
- Tracking epic: developing-today/code#8805
- Design artifact: none found; recon facts in the 2026-10-24 day-file
- Canonical schedule inventory: [doc/fleet-schedule-registry.md](../fleet-schedule-registry.md)
- Patch-series exchange contract: [doc/living/patch-series-exchange.md](./patch-series-exchange.md)
