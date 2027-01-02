# When ID presentation goldens are enough

Decision for the snapshot-testing part of
[#27735](https://github.com/developing-today/code/issues/27735).
A golden is an expected artifact of a fixed input. A matching file
does not establish that an interactive client uses the artifact correctly.

| Question                                         | Evidence to keep                                                                                                                                                                                                                                                                                                                                                                                                                                           | What a match does not establish                                                       |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Did source grammar or source ordering change?    | [`parser_corpus_matches_checked_in_goldens`](../../../pkgs/id/crates/id-render/tests/parser_corpus.rs) checks stable validated document output for `basic.{id,golden}`, `conditional.{id,golden}`, and `raw-region.{id,golden}` under `pkgs/id/crates/id-render/tests/conformance/parser/`.                                                                                                                                                                | Browser parsing, visible layout or interaction.                                       |
| Did a renderer change its declared artifact?     | [`one_semantic_source_matches_each_target_golden`](../../../pkgs/id/crates/id-render/tests/target_corpus.rs) composes one `basic.id` source (`form_factor: "desktop"`, empty capabilities) for `web` (`lower_web`/`emit_json` → `basic.web.golden`), `mac` (`lower_native`/`emit_native_json` → `basic.mac.golden`), and `gui` (`lower_gui`/`emit_gui_json` → `basic.gui.golden`), comparing each emitted JSON artifact and report with its own reference. | Live screen-reader output, WinUI/GNOME behavior, pixels, or keyboard behavior.        |
| Did an action remain usable after a view update? | Exercise real focus and one actual activation in the relevant host. Assert which action runs and which focused element survives. For platform accessibility claims, use the selected OS adapter.                                                                                                                                                                                                                                                           | A source snapshot or screenshot alone cannot show what action was actually delivered. |

For a purposeful golden update, record the changed semantic assertion first,
then inspect the narrow diff. If only text or a wrapper changed, do not silently
replace the expected action identity, access label, or presentation fallback.
When differences depend on an arbitrary clock or rendering provider, fix the
test input or compare documented invariants rather than deleting meaningful
fields to make the diff smaller.

Example acceptance sequence: give two controls the same visible label but
different actions, focus the second, then redraw without changing either
action. The actual host test should retain the same focus and emit only
that action. Next redraw with the focused action removed: test a visible
fallback focus and ensure the removed action cannot execute. This is a
candidate acceptance sequence for existing accessibility work, not a feature
claim. See also [the cross-host accessibility evidence change](https://github.com/developing-today/code/pull/27759).

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../fleet-schedule-registry.md):

- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *`, daily at 08:41 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched `id` package verification and repository checks.
- [`nix-ci.yml`](../../../.github/workflows/nix-ci.yml) (`17 8 * * *`, daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched Nix flake builds and cross-package checks.
