# One fleet surface for OpenCode, OpenChamber, ID and mcpx — consolidated decision record

- **Date:** 2026-12-16 (UTC)
- **Status:** Decision record. Consolidates the accepted cross-pass rules of the
  design mill; it does **not** close or drop the protected umbrella
  [#10389](https://github.com/developing-today/code/issues/10389), and it does
  not replace any pass record. Where this record and a pass record differ, the
  pass record governs its own area.
- **Issue:** [#10389](https://github.com/developing-today/code/issues/10389)
  (Drew's dictation of 2026-11-14; protected design — do not close or drop
  without Drew).
- **Deciders:** Drew (intent and the cross-cutting rules quoted in #10389), and
  the pass issues' own landed records for each pass's detail.
- **Verified when:** every cross-pass rule below cites either Drew's ruling on
  #10389 or a pass record in this repository, and every build-state claim cites
  code on `main` at `f10fa6a4f469568dd52acb59b1e18ef7a26364e7` or a merged
  document.

## 1. Context and problem

Automation and agent calls to OpenCode, OpenChamber, the `id` binary and the
`mcpx` binary each used to resolve their own endpoint, socket, credential and
presentation shape. That fragmentation is what the mill exists to remove: one
command surface (`fleet`) that knows where each service lives on the current
host, fills in credentials by reference, and keeps a raw escape hatch for
anything not yet typed.

The mill is a series of passes, not one build (#10389 body). Each pass has its
own issue, record and slices. Until now no single document said which rules are
already decided and which are still open, so a builder reading one pass could
not tell whether another pass had fixed an adjacent question. This record is
that map. It writes no code and authorizes no build slice.

## 2. Source links

- Originating issue: [#10389](https://github.com/developing-today/code/issues/10389)
  (Drew, dictated 2026-11-14).
- Pass 1, [#10390](https://github.com/developing-today/code/issues/10390) (closed
  2026-12-02): `doc/2026-11-24_design_id10390_fleet-subcommands-pass1.md`;
  foundation PR [#14083](https://github.com/developing-today/code/pull/14083).
- Pass 2, [#10391](https://github.com/developing-today/code/issues/10391)
  (closed 2026-11-25):
  `doc/2026-11-24T05-55-51Z_design_fleet-iroh-id-transport-10391/`.
- Pass 3, [#10392](https://github.com/developing-today/code/issues/10392)
  (closed 2026-11-30):
  `doc/2026-11-24T08-40-00Z_design_id-rest-session-presentation-10392/`.
- Pass 4, [#10393](https://github.com/developing-today/code/issues/10393) (open):
  `doc/2026-11-26T07-59-16Z_design_fleet_mcp_through_mcpx_remotes_10393/`;
  design PRs [#15455](https://github.com/developing-today/code/pull/15455),
  [#15451](https://github.com/developing-today/code/pull/15451).
- Supplements, [#10405](https://github.com/developing-today/code/issues/10405)
  (open):
  `doc/2026-11-26T07-55-28Z_design_fleet_mcp_middle_road_10405/`.
- Pass 5, [#10394](https://github.com/developing-today/code/issues/10394)
  (closed 2026-12-07; synthesis PR
  [#20613](https://github.com/developing-today/code/pull/20613)):
  `doc/2026-11-25T02-10-00Z_research_fleet-id-mcpx-embedding-10394/`.
- Pass 6, [#10395](https://github.com/developing-today/code/issues/10395)
  (open): gap reports in PRs
  [#20336](https://github.com/developing-today/code/pull/20336) and
  [#20401](https://github.com/developing-today/code/pull/20401).
- Pass 7, [#10396](https://github.com/developing-today/code/issues/10396)
  (closed 2026-11-26; research PR
  [#15437](https://github.com/developing-today/code/pull/15437)).
- Queue history: this record's umbrella has carried repeated census, triage and
  adjudication notes whose consolidated pass status it follows (latest
  2026-12-15 adjudication, lane 0904-A).

## 3. Decisions (the cross-pass rules)

### D1. Fleet is the single surface; the four tools stay the implementations

Every new call to OpenCode, OpenChamber, ID or mcpx is a `fleet` subcommand.
Fleet owns dispatch, endpoint resolution, credential handoff and raw mode; the
underlying tools keep their native request/response and authorization
behaviour. Fleet does not normalize four upstream APIs into a new API (#10390
§3–§4, "thin command families with target-native adapters").

Concentration is not authority: selecting a fleet subcommand never grants
authority the underlying tool would refuse (#10390 §2 non-goals).

### D2. Resolution order is fixed and always overridable

For every endpoint-capable call: explicit per-invocation `--endpoint` → the
tool's `[tool].endpoint` setting → `FLEET_<TOOL>_ENDPOINT` → the adapter's
documented standard-local target. Blank and whitespace values count as unset.
The winning value is passed through unchanged. Remote targets additionally
require explicit `--allow-remote` (#10390 §4; implemented as
`resolve_tool_endpoint`, `pkgs/fleet/crates/fleet-config/src/lib.rs:415`).

The standard target is adapter-owned, never guessed by the generic resolver:
OpenCode `http://127.0.0.1:13420`; OpenChamber and mcpx delegate to their own
CLI/config resolution; ID delegates to the `id` CLI and explicit node/world
addressing (#10390 §4).

### D3. Credentials are references, never values

Fleet config stores a secret name; the adapter resolves it through
`fleet-secrets` and hands it only to the target process or request. Missing
credentials fail before the operation, naming the source and not its value.
Per-service sources stay distinct: OpenCode Basic auth from
`OPENCODE_AUTH_FILE`; ID's guest capability and admin token stay separate and
non-escalating; mcpx keeps its own bearer/env resolution; OpenChamber receives
no guessed or reused credential (#10390 §4).

### D4. Raw mode is the guaranteed escape hatch

Every command family exposes a route that sends an exact path and body to the
resolved target (`--raw-path`/`--raw-body` behind the endpoint contract), with
raw bodies treated as sensitive and redacted from logs. Typed coverage grows
over time; raw mode means no surface is ever unreachable (#10390 §4).

### D5. Per-subprogram paths are configured, opaque and un-inferred

A tool has one base endpoint; named subprograms add `path`, `homepage` or a
`unique_id_path` taken from settings and used raw. A command-level `--path`
overrides the configured one. The resolver never infers a path from a display
name (#10390 §4).

### D6. ID is the identity and transport substrate

Remote-by-configuration ID access uses fleet's own iroh identity: a per-session
keypair minted and stamped through the `FLEET_CTX_*` contract, a fail-closed
identity check on never-fallback dials, and exactly the modes pass 2 fixed —
raw byte proxy, relay-aware proxy, and fleet-as-initiator — with postcard kept
unless conversion to MessagePack/CBOR is explicitly requested for
browser-capable peers (#10391 §4.1–§4.5). Fleet adapts to ID's wire format;
ID does not move for fleet (#10391 §2 non-goals).

The built surface is `fleet id` (`session-key`, `proxy-mode`, `proxy`,
`serve-ws`, `endpoint`, `raw`), present in this build.

### D7. ID's REST session and presentation model is the serving contract

ID serves every subcommand over `POST /v1/runs` with argv parity, streams events
over SSE, and supports resumable sessions with a bounded, replayable log.
Presentation is a payload kind, not a second protocol; apps declare required
capabilities before they start (#10392 §4). Implemented in `id-web`
(`POST /v1/runs`, `pkgs/id/crates/id-web/src/runs.rs:87`).

### D8. MCP exposure converges on mcpx; a standalone fleet MCP is the explicit exception

The convergence decision is: where mcpx is reachable, `fleet mcp serve`
registers fleet as an mcpx upstream and forwards the conventional MCP endpoint
to mcpx. Where it is not, the middle road applies:
`fleet mcp serve --standalone` serves fleet's own effective command set as
`fleet_<domain>_<verb>` over stdio, with optional `--attach-id`/`--attach-mcpx`
and dynamic `tools/list` refresh. There is no silent fallback in either
direction; the default mode refuses and names `--standalone` (#10393 D1;
#10405 D1–D2). **Status:** both standalone serving and default registration /
forwarding are implemented in `pkgs/fleet/crates/fleet/src/mcp.rs`.

### D9. Namespaces never merge; views never enforce

One upstream is one mcpx namespace; aggregating across upstreams is a code-mode
script, never a namespace merge. Caller-assigned names win, then the sanitized
server name, then `_1`, `_2`. A filtered or shadowed view is a convenience;
only the serving server can refuse a call (#10393 D9; #10405 the middle-road
non-negotiables).

### D10. Remotes and fan-out are one designed unit; SSH is the only dialed transport today

Named remotes carry alias, endpoint, auth-by-reference, expected identity and a
promotability flag; every local subcommand is addressable with
`fleet --on <selector>`; the four fan-out modes (`map`, `collect`,
`any`/`some`, `first`) use `fleet.result/v1` plus `remote`/`path`/`depth`
metadata, a jq-style `--select` in `full` only, and walk/promote rules keyed by
expected identity, not alias (#10393 D3–D5). S2–S4 are present in main source
(`pkgs/fleet/crates/fleet/src/remote.rs`): SSH endpoints dial; HTTP and iroh
endpoints are recorded but fail as unreachable until those transports land.
The local `fleet` binary used for this audit predates the current remote
capability, so source at the recorded main SHA—not that stale binary—sets this
status.

### D11. Keep maximizing GitHub; scope the exits

GitHub stays the primary forge, and the pass-7 research records the fallback
options (git data in iroh blobs, forge alternatives, per-repo Turso tenancy,
Durable Objects for merge queues/CI, Cloudflare Artifacts costs) so the fleet is
never trapped on one forge (#10396, research PR #15437). No alternative is
adopted by this record.

### D12. Embedding is a researched option, not a default

The measured defaults are: reach mcpx over its existing socket API; reach ID by
exec for occasional calls and a kept-alive child or socket for chatty ones; a
`full`-only `id-client` embed is the first embedding worth building when a real
caller exists. cgo mcpx is not recommended; a Rust port is feasible only as a
long programme with the Go test suite as its specification (#10394 §2–§5, §7).

## 4. What this record does not decide

- Pass 4's remaining gate is its S5 graph-backed ID MCP publication; S2–S4
  (`fleet remote`, fan-out, walking/promotion) and S6 (mcpx surface-coverage
  and no-merge namespace tests) are merged. The S5 remainder stays with #10393
  and its unsettled graph-publication contract with #10405.
- The #10405 remainder is the graph-backed MCP publication resolver/contract;
  the middle-road standalone server, attach/refresh, and ID attach core slices
  have landed. Transitive capability union remains the separately scoped
  remainder recorded by #10405.
- Pass 6's remaining work (current upstream merges for both forks and the
  remaining feature/removal inventory) stays with #10395, whose acceptance is
  "both forks build green with upstream merged" plus per-feature verdicts.
- Cycle safety on chained calls is a recorded shape only, not a V1 decision
  (#10393 D11).
- Exact CLI flag spellings beyond the pass-1 contract; per-pass records and
  code govern.

## 5. Live pass status (checked 2026-12-16)

| Pass                                                           | Issue  | State             | Remainder owned by                                                    |
| -------------------------------------------------------------- | ------ | ----------------- | --------------------------------------------------------------------- |
| 1 — pass-through, endpoint + credential resolution             | #10390 | CLOSED 2026-12-02 | none; S1 facade built, later typed slices tracked in pass issues      |
| 2 — iroh-native ID transport                                   | #10391 | CLOSED 2026-11-25 | none                                                                  |
| 3 — ID REST session + presentation                             | #10392 | CLOSED 2026-11-30 | none                                                                  |
| 4 — MCP everywhere, remotes, fan-out                           | #10393 | OPEN              | #10393 S5 (graph-backed ID MCP publication)                           |
| 5 — embedding research                                         | #10394 | CLOSED 2026-12-07 | none                                                                  |
| 6 — fork upkeep                                                | #10395 | OPEN              | #10395 upstream merges + remaining inventory                          |
| 7 — beyond GitHub                                              | #10396 | CLOSED 2026-11-26 | none                                                                  |
| Supplement — middle road, graph publication, capability purity | #10405 | OPEN              | #10405 graph-backed publication contract + transitive-union remainder |

The umbrella's own acceptance ("passes complete or explicitly dispositioned,
and the design recorded as a decision record") is **partly** satisfied: this
record supplies the design record and records the live state and remainder for
every pass. It does **not** mark the open passes disposed or complete. The
umbrella still cannot close: passes 4, 6 and the supplement have live ownership
and open work, and #10389 is protected.

## 6. Rationale and evidence

**Measured / sourced facts.**

- Pass 1 closed 2026-12-02; the resolver PR #14083 and the census thread's
  PRs #15829/#16416 are its record, and the resolver order it fixed is present
  in code (`pkgs/fleet/crates/fleet-config/src/lib.rs:415`).
- Pass 5's measurements at `id` exec p50 6,188 µs, `mcpx` exec p50 10,653 µs
  and mcpx kept-alive socket p50 190–197 µs, recorded in the 2026-12-07
  synthesis (PR #20613).
- `fleet mcp serve` default registration/forwarding and
  `fleet mcp serve --standalone` with attach and refresh exist in source
  (`pkgs/fleet/crates/fleet/src/mcp.rs:34–47,84–112`), matching #10393 D1 and
  #10405 D1–D2.
- `fleet remote` and `fleet --on` are in main source, including SSH dial,
  fan-out, walking and promotion (`pkgs/fleet/crates/fleet/src/remote.rs` and
  `pkgs/fleet/crates/fleet/src/main.rs`). HTTP and iroh remote dials are still
  unbuilt there. The installed fleet binary on this seat is older than that
  source and does not report the current capability.
- `POST /v1/runs` exists (`pkgs/id/crates/id-web/src/runs.rs:87`), matching
  #10392 §4.1.

**Inference.** The convergence design is decided and partly built. The risk of
building against it is not ambiguity any more but scope: a builder must read
the owning pass record for its slice, because this record deliberately stops
short of re-deciding pass internals.

## 7. Consequences

- **Behaviour changes:** none from this record; it is documentation.
- **Compatibility:** new work in pass 4 or 6 cites this record for the
  cross-pass rules and its own pass record for details.
- **New failure modes:** a builder reading only this record may assume a
  transport or graph-publication slice exists when it does not — the status
  table and D10's explicit transport boundary are the guard.
- **Monitoring:** the umbrella stays open until #10393, #10395 and #10405 close
  or are dispositioned; their own acceptance checks are the signal.

## 8. Verification

Documentation-only slice: no code, no build, no test was run. Every code claim
above was read on `main` at `f10fa6a4f469568dd52acb59b1e18ef7a26364e7`
(`git diff --check` passes on this branch). Issue states were read live with
`fleet gh` on 2026-12-16. No umbrellas, passes or supplement issues were
modified.
