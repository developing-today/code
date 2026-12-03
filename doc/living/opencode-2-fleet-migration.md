# OpenCode 2 fleet migration

Living document · Status: shipped (2026-10-24) · Register entry F3.1 · Tracking epic: developing-today/code#8805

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
    - sandbox server → 2.1.4
    - laptop standalone → 2.1.4, with OpenChamber's embedded v1 as a
      named exception
    - repo workstreams
- Recon facts recorded (2026-10-24 day-file):
  - Three breaking changes identified: plugin API, /api/* contracts,
    and `tui.json` → `cli.json`.

## Rough architecture

- Not recorded as a design artifact in the register entry.
- Surfaces in scope, per the directive and launch record:
  - sandbox OpenCode server
  - laptop standalone OpenCode
  - repo configs
  - plugins (see open follow-ups — ports were left unstarted)
- Named exception at launch: OpenChamber's embedded v1.

## Status

- Design status in register: decided (directive).
- Implementation status in register: partial — core shipped, with one
  still-live follow-up (below).
- Tracking: NEVER-ISSUED — searched "opencode 2 migration fleet" and
  "v2 migration" in the opencode fork. The record says an origin tracking
  issue was part of coordinator 3's launch, but no such issue is findable.
- Triage: (b) DONE-WITHOUT-ISSUE for the migration core, with one
  (a) STILL-LIVE follow-up.

## Next steps — immediate / near-term / long-term

- Immediate: complete the still-live follow-up below (plugin ports +
  fork rebase) — tracked separately, see Links.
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

## Open follow-ups

- STILL-LIVE follow-up:
  - v1 plugin ports: mcpx bridge, mcpx-session, subtask2.
  - The fork rebase.
  - The register states these were "explicitly left unstarted in the
    record" and that no later slice records them done.
  - Tracked separately in: developing-today-forks/opencode#2290
    (named in the tasking for this document; the register entry itself
    places this follow-up in its filing manifest, §7).

## Future ideas not yet specced

- Not recorded in the register entry.

## Links

- Register entry: F3.1 in `~/workspace/design-audit-60d/REGISTER.md`
- Still-live follow-up: developing-today-forks/opencode#2290
- Related register entries: F3 (OpenCode platform, parent),
  F3.2 (one shared OpenCode serve), F2 (mcpx platform program)
- Tracking epic: developing-today/code#8805
- Design artifact: none found; recon facts in the 2026-10-24 day-file
