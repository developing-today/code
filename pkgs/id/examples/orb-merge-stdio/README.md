# Orb Merge terminal play

Drop orbs into the bin at a horizontal position between 0 and 800. Matching
touching tiers fuse into a larger orb. Aim for tier A and avoid topping out.

- `drop 200` places the next orb at column `200` (canonical decimal `0`–`800`,
  no leading zeros; runs stop at `256` turns or top-out).
- `next` prints `NEXT <t1> <t2> <t3>` (or `NEXT unavailable` after top-out)
  without taking a turn.
- `orbs` prints `ORBS <id>:t<tier>@<x>,<y> ...` (or `ORBS empty`) under the ASCII bin.
- `seed 2` starts a reproducible run (canonical unsigned 64-bit decimal),
  `restart` uses the same seed, and `help`, `look` (or a blank line), and
  `quit` (`BYE orb-merge`) are also supported.

The bin is a discrete vertical-drop puzzle, not a real-time rigid-body
simulator. Builds and replay checks run through Fleet. In the pinned Roc
shell, the focused command is `cd ../id/examples/orb-merge-stdio &&
bash build.sh && python3 -B smoke.py ./orb-merge`.

`save` prints `SAVE OM1:<seed>:<moves>:<blocked-col|->` (`-` when empty,
up to `256` comma-separated drop columns). `load <token>` (`restore`
enforces a `1100`-byte UTF-8 cap and replies `RESTORED` or
`ERROR invalid checkpoint`) replays only the seed and accepted drop
columns; it never trusts an external score or layout. The optional final
blocked drop is revalidated. `undo` first clears a top-out
(`UNDID top-out.`) or otherwise rewinds one accepted drop
(`UNDID last drop.`, or `Nothing to undo.`), including after a successful
load. Bad tokens leave the current state and undo history intact.

Use `scout <column>` (`SCOUT: <outcome>[; points +<gain>]`) to test the
next drop without committing it. It reports whether the orb would land,
merge and earn points, or top out. Scouting does not consume the next
orb, change the score or board, or write to `OM1` checkpoints.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py) (prints `ID_ORB_MERGE_NATIVE_OK`,
`ID_ORB_NATIVE_CHECKPOINT_OK`, and `ID_ORB_SCOUT_OK`).

## Output Frame and Replies

Implemented in [`main.roc`](main.roc):

- `init : U64 -> Model` passes the host `U64` seed directly to `Game.new(seed)`
  with initial reply `Drop numbered orbs into the bin. Match tiers to make larger orbs. Type help.`.
- `view : Model -> Str` emits `ORB MERGE <playing|top_out|turn_limit> turns=<n> score=<n> best=<n>`,
  followed by a 15-row by 20-column ASCII bin (`|...|` with `.` empty, `1`–`9`,
  or `A` for tier 10) and the current reply line.
- Drop and error replies: drops reply `DROPPED`, `MERGED tier=<tier>`, or
  `TOP OUT: the bin cannot accept this drop.`; errors reply
  `ERROR column must be an integer from 0 to 800` (prefixed `SCOUT: ` for
  `scout`), `ERROR invalid seed`, `ERROR run ended; use restart`,
  `ERROR turn limit; use restart`, `ERROR invalid run state`,
  `ERROR cannot rewind replay`, and `Unknown command. Type help.`.

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  with strict `ID_DISPLAY` validation (`auto` | `alternate` | `primary` | `text`)
  and escape-free stdout framing (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + `memory`, `web_abi_version() -> 1`): `roc-stdio` omits
  `layout`, `records`, `wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `snapshot`,
  and `restore`.
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running
  `bash build.sh` and `python3 -B smoke.py ./orb-merge`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + manual `workflow_dispatch`)
- Roc game CI check workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + manual `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
