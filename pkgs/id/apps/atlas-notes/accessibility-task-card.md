# Atlas Notes assistive-device task card

Use this card for [#22577](https://github.com/developing-today/code/issues/22577).
This is a repeatable procedure, not a device test receipt. Use the same
[app manifest](app.toml) and synthetic notebook in every run. Keep the service
on loopback or on an already authorized private device connection. If the
test device cannot reach it safely, mark that run blocked; do not publish the
demo or put real account data into it.

## Set up the same evidence case

1. At the exact commit to be tested, follow [Run the app](README.md#run-the-app)
   with the ID access helper installed and fresh disposable demo state. Keep
   the helper mode, app revision, browser version and fixture fixed across
   runs. Use the existing
   [browser and terminal receipt](https://github.com/developing-today/code/pull/21883)
   to compare source/revision and grant outcomes, not device accessibility.
2. As Reader A, publish the sample notes and grant Reader B only `note-a@r2`.
   Open a second controller window as Reader A for the later revoke step.
   Run the task itself as Reader B. Do not log session tokens or opaque
   receipts.
3. Before each fresh run, restore that initial grant and obtain a new search
   result. Do not reuse a selection from a previous run.

## Run the task without a pointer

| Step | Tester action                                                                                                                                                   | Expected result to verify                                                                                                                   |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Reach the search field and submit `orchard`.                                                                                                                    | The intended control is identifiable by name, role and focus, and one activation submits one search.                                        |
| 2    | Navigate results and inspect the match and its provenance.                                                                                                      | Reader B sees `note-a@r2`. Unshared `note-b@r1` does not appear visually, in the accessibility tree, in announcements, or on braille cells. |
| 3    | Open the permitted result once.                                                                                                                                 | Exactly one activation opens `note-a@r2`; compare the source and revision with the baseline. Record where focus moves.                      |
| 4    | Run the search again and keep that result selected. In the controller window revoke the grant, then return to Reader B and attempt to open the saved selection. | Open is refused. The old excerpt or content is not retained as an accessible result after refusal. Record focus and the refusal message.    |
| 5    | Search again as Reader B.                                                                                                                                       | Neither revision appears. All controls used for recovery are reachable without precision pointing.                                          |

## Record separate runs

- **Browser baseline:** record actual accessible name, role, focused control,
  and activation order at each step. Compare source/revision to the reference
  receipt. A script or accessibility tree inspection is software evidence only.
- **Single-switch scanning:** use Android Switch Access or Apple Switch Control
  in single-switch mode on a physical device. Record OS, browser, switch
  model, scan mode and speed. Mark whether each target is reachable and
  identifiable and one switch activation selects exactly once.
- **Refreshable braille:** use a desktop screen reader with a connected
  physical braille display. Record OS, browser, screen-reader and display
  versions, braille table and connection. Record the displayed text/cells,
  role, focus, action and whether stale content clears after refusal.
- If testing a simulated display or ESP32 HID fixture, label it as such and
  record firmware, bindings and reconnect behavior where applicable. Do not
  use it as a stand-in for either physical run.

Attach a separate receipt per environment: exact Git commit, normal entry
point, run kind, setup versions, each step's observation and expected result,
and pass/fail/blocked. Record missing hardware as blocked, not passed. Link a
synthetic-safe trace or recording and the Fleet run for the software baseline
if available. Keep general renderer fixes in
[#22028](https://github.com/developing-today/code/issues/22028) and general
conformance in [#21467](https://github.com/developing-today/code/issues/21467).

## Manifest, Host ABI & Capability Contract

Verified against [`app.toml`](app.toml):

- **Identity & runtime:** `id = "atlas-notes"` (`Atlas Notes`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), `[program]` `kind = "local-service"` (`source = "serve.py"`), `[interfaces.web]` `mode = "direct"` (`route = "/atlas-notes"`, `assets = ["web/index.html", "web/ui.js"]`), and `34` CLI commands under `[interfaces.cli]`.
- **Host ABI & `wants` boundary:** `[platforms]` explicitly sets `supported = []` so the world-pane mux does not treat this local Python service as a legacy `roc-world` Wasm guest. Unlike Roc Wasm/stdio guests targeting [Plaza ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`), [`roc-web-wasm` ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`), or [`roc-stdio`](../../examples/roc-stdio/README.md), `atlas-notes` exports no Wasm ABI symbols and performs no guest `wants` negotiation ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`)
