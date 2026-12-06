# App development: start with a portable guest

Start with a guest that owns its state, describes its view, and does not assume which surface presents it. The host runs the guest; a shell presents the result and sends participant input. [Add a Roc guest app](add-a-guest.md) explains the ABI and build steps. [Platform development](platform-development.md) explains the other side: what an execution environment offers and how to check it before joining.

## Write down what a replay needs

The level is a set of input classes, not a ladder. Add a class when a rerun needs that input, and record outward effects separately. In a world manifest that supports this declaration, the optional `[level]` table records `classes` and `outward`. A declaration is not a capability grant or proof of reproducibility. The bundle install gate compares it against the used-capability scan and refuses declarations that omit a required class or outward effects, or whose derivation cannot be certified. See [Capabilities, ceilings and providers](../concepts/capabilities.md) and #18744.

| Input class         | What to account for                                                                                                                             |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `declared`          | Content-addressed inputs declared before the run; the capability scan does not infer this class.                                                |
| `journal`           | Ordered participant input and the recorded host events consumed by the guest.                                                                   |
| `graph_snapshot`    | A pinned graph snapshot, not current state; the existing classifier defines this class but does not yet derive it from a registered capability. |
| `external_captures` | Recorded answers from outside the world, with their capture constraints.                                                                        |
| `phase_records`     | Records from earlier phases needed to repeat a later phase.                                                                                     |

An empty derived capability level does not mean there is nothing to record for an interactive replay: the counter has no capability requests, but replaying a session still needs the ordered participant inputs.

Do not reissue a provider request just to replay a historical result. Supply the recorded event through the same update path. Also distinguish a deterministic model from a single-user model: two participants can send the same input against shared state, so a replay must preserve event order and participant identity where the guest uses it.

## First exercise: a plain-text counter

Use the existing `pkgs/id/examples/roc-text-counter/main.roc` example and the checked-in `pkgs/id/examples/roc-text-counter/text-counter.wasm`; do not fork it by shell. The guest starts at zero, matches only the input `inc`, publishes a structured count, and returns `count=N` from both `view` and `layout`. `wants` returns an empty object. As a deliberately small first exercise, it has no ambient filesystem or network dependency and uses neither a structured screen nor viewport-specific layout.

1. Follow [Join a world and run a guest app](../tutorials/join-a-world.md) for the host and join flow; select the plain-text counter artifact instead of changing its source.
2. Join the same world from two supported interactive shells, such as terminal and browser. Check that both can read the count. From the terminal, send `/input 696e63` (`inc` as UTF-8 hex); plain text at this prompt is chat, not guest input. Send it once and check that the displayed count and published record increase exactly once without restarting the world.
3. From the terminal, send `/input 6e6f6f70` (`noop` as UTF-8 hex). That sends an input event the guest does not recognize, so the count should not change. If the other shell exposes guest input, repeat the check through that control; compare the record, not screenshots or transport frames.
4. Where HTTP or Gemini is available, check the text projection separately using the configured adapter. A readable projection is not evidence that the adapter can send gameplay input; do not report an active input path unless it was exercised. This walkthrough does not establish four-surface conformance.

For replay evidence, preserve the same initial seed and ordered input fixture. The guest records and visible count are the comparison points; one rendering may add a frame or decoration without changing either. See [World commands: administering and verifying](../reference/cli-worlds-admin.md) for the offline replay and verification commands.

## What the automated witnesses cover

These tests pin specific behaviors of the starter. A passing test is evidence for its stated boundary, not certification of every surface.

| Boundary                 | Automated witness                                                                                                                                                                                                                                                                                                                                                      | Limit                                                                                                                                                   |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Guest runtime            | [`shipped_text_counter_keeps_view_and_records_in_sync_after_restore`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-worlds/tests/starter_text_counter.rs) checks input, an ignored near-match, and matching view and records after restore.                                                                                                     | No transport or renderer.                                                                                                                               |
| Browser WebSocket server | [`browser_websocket_can_upload_and_run_a_text_only_roc_module`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/src/world_ws.rs) uploads the artifact, joins, and observes the plain view move from zero to one.                                                                                                                              | WebSocket protocol, not DOM or browser rendering.                                                                                                       |
| Signed Firefox browser   | [`plain-counter.spec.ts`](https://github.com/developing-today/code/blob/main/pkgs/id/e2e/signed-world-text/plain-counter.spec.ts) follows release verification and consent, then compares plain DOM and records after actual `inc` and an ignored near-match. Select the isolated fixture with `ID_SIGNED_WORLD_E2E_PROGRAM=text-counter` in `signed-world.config.ts`. | The existing nightly Nix check runs it in its own signed loopback process, separate from screen specs. No live deployment, TUI, Gemini, or VM coverage. |
| Native TUI pane          | [`concurrent_live_multi_pane_wasm_renders_screen_text_and_plain_simultaneously`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-tui-shell/tests/world_mux.rs) shows the plain starter alongside a structured guest in a test terminal buffer.                                                                                                    | In-process pane presentation, not an interactive remote terminal.                                                                                       |
| Held HTTP carrier        | [`shipped_text_counter_accepts_input_on_held_http_session`](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-web/tests/starter_http_counter.rs) observes zero and one over one SSE stream after separate join and input requests, then verifies leave.                                                                                             | In-process HTTP router, not a TLS deployment.                                                                                                           |

No entry above establishes Gemini behavior or the complete four-surface exercise. Keep a separate observation for the adapter you use, and identify whether it merely renders a view or accepts guest input. See the [starter catalogue](../research/research-apps.md#first-witnesses-the-repository-already-ships) for the structured screen and bounded-grid recipes.

## Gemini guest contract witness

The standalone [`roc-gemini` demo](../../examples/roc-gemini/demo.roc) is a small interactive guest using the same eight-function program contract as [`roc-world`](../../examples/roc-world/platform.roc): `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore`. Its view contains a semantic page and an `inc` action; the guest's built-in expectations check that `inc` advances the count and that the view is semantic. The source-driven docs test compares both platform contracts and the demo's program record, then checks those two behaviors. The standalone platform serves semantic output as Gemtext and exposes Gemini input prompts, as documented by the [`roc-gemini` example](../../examples/roc-gemini/README.md).

Run the guest's behavior checks with:

```sh
roc test pkgs/id/examples/roc-gemini/demo.roc
```

This is a Gemini guest contract witness; it does not establish the unchanged four-surface counter walkthrough, a live TLS request, or complete four-surface conformance. Those checks remain part of the App Development demo.

## Add a specialization without breaking the baseline

Keep the counter's core flow independent of specialised storage. Treat an optional dedicated per-app folder as a new, separately declared requirement of the extension, never an ambient host path. Run the [platform pre-flight](platform-development.md) against the new offer and keep a refusal or a portable path visible when the provider is absent. This chapter does not implement folder writing or claim that any given adapter offers it.

## What changes as the app matures?

After three months, make the launch and replay receipts a routine contributor check. After one year, keep fixtures for both the baseline and any extension, including refusal when the extension is unavailable. After two years, make upgrades explicitly describe what happens to saved state and input fixtures. After five years, make the guest portable to new shells and self-hosted peers without assuming the original provider or a central server still exists.
