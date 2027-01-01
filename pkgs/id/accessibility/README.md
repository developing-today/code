# Accessibility: the cross-shell gate and the per-app declaration

For [IDEA-0511](https://github.com/developing-today/code/issues/18854),
from the ID research fan-out (#18437, Track I §4 in
`book/research/research-gaps.md`). Two gaps that chapter names:

- **No conformance gate.** The clients record
  (`book/research/research-clients.md`) specifies the acceptance
  fixtures; nothing ran them as a gate.
- **No accessibility statement per app.** The capability catalogue
  discloses what an app _may do_; nothing disclosed what an app
  _requires_ — input modality, timing pressure, colour dependence —
  before a participant joins.

## The gate

`fixtures.json` formalises the record's acceptance fixtures —
focus preserved by logical control identity across a view refresh,
a stale pointer sequence admitting zero actions, announcements
once per accepted operation and never for animation, a labelled
button with an icon carrying one accessible name and one action.
Expected end states are transcribed from the record's text: the
record is the oracle, and no renderer generates its own expected
rows.

`gate.py` executes the corpus against two shell models — a native
semantic-tree shell and a web DOM shell — so the fixtures now run
as a release gate shared by shells:

```sh
python3 pkgs/id/accessibility/gate.py
```

## The per-app declaration

Beside the capability declaration in an app's `app.toml`, an
`[accessibility]` section states what the app requires of its
participant:

| Field               | Meaning                                                                                |
| ------------------- | -------------------------------------------------------------------------------------- |
| `input_modalities`  | The input kinds the app needs (e.g. `["keypad"]`, `["pointer", "text"]`).              |
| `timing_pressure`   | `none`, `blocking-wait` (input waits; nothing expires), or `timed` (input can expire). |
| `colour_dependence` | `none` (no information carried by colour) or `required`.                               |
| `text_alternatives` | `full` (every state reachable as text), `partial`, or `none`.                          |

Six apps in `pkgs/id/apps/*/app.toml` currently carry an
`[accessibility]` declaration: `apps/canopy-courier`, `apps/chip8`,
`apps/copper-current`, `apps/echo-bats`, `apps/loom-loop`, and
`apps/sundial-sprint`. The first carrier, `apps/chip8`, is audited
by `gate.py` against the app's own sources: its keypad commands
(`KeyDown`/`KeyUp`), its Fx0A blocking key wait (retry at `pc - 2`;
no input expires), its 1-plane (`chip8`/`superchip`) and 2-plane
(`xochip`) display profiles (note: `gate.py` currently still greps
`Game.roc` for the legacy `"monochrome framebuffer"` comment string
and fails until updated to match the multi-profile VM), and its stdio
surface plus Screen JSON rendering (`apps/chip8/game/Game.roc` and
`apps/chip8/stdio/main.roc`). A declaration that drifts from the
app fails the gate.

## Gate CLI contract (`gate.py` & `fixtures.json`)

- **Arguments & exit codes**: `gate.py` accepts no CLI arguments (exiting `2` with `usage: gate.py  (takes no arguments)` on stderr if any argument is passed), exits `1` printing `FAIL ...` lines on any fixture or declaration failure, and exits `0` printing `GATE_OK <N> fixtures x 2 shells pass; chip8 accessibility declaration audited truthful` on success.
- **Fixture corpus & shells**: `fixtures.json` defines 4 named fixtures (`focus-preserved-across-insert`, `stale-pointer-admits-zero`, `announce-once-per-accepted-operation`, `labelled-button-one-name-one-action`) executed against `SHELLS = {"native": NativeShell, "web": WebShell}`.

## Host ABI & Capability Boundary

- **Standalone conformance gate:** [`gate.py`](gate.py) and [`fixtures.json`](fixtures.json) run as a Python 3 standard-library release gate outside the Wasm and native stdio guest runtimes. They export no [Plaza ABI v1](../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`), [`roc-web-wasm` ABI v1](../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`), or native `x64musl` 3-callback [`roc-stdio`](../examples/roc-stdio/README.md) entry points.
- **Separation from capability `wants`:** The `[accessibility]` table in `app.toml` declares participant requirements (`input_modalities`, `timing_pressure`, `colour_dependence`, `text_alternatives`) alongside—but independent of—host capability grants (`purity`, `permissions`, and guest `wants` governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol)).
- **ABI version & callback contract:** `roc-world` exports `plaza_abi_version() -> 1` plus paired profile getters (`plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`) verified across [`host.zig`](../examples/roc-world/host/src/host.zig) and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs), `roc-web-wasm` exports `web_abi_version() -> 1` verified in [`host.zig`](../examples/roc-web-wasm/host/src/host.zig), both expose 8 `roc_*` callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), and native [`platform.roc`](../examples/roc-stdio/platform.roc) exposes 3 (`roc_init`, `roc_update`, `roc_view`).

## Scheduled verification & fleet registry

- **Workspace CI workflow:** [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) runs on a daily `41 8 * * *` (`08:41 UTC`) schedule and `workflow_dispatch` (`5–60 min` per-job timeouts covering `pkgs/id` workspace verification).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
