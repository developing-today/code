# Native Roc smoke runner

These checks build and drive the actual terminal entry points. The MIDI example
also verifies the resulting file bytes and output refusal handling. No hosted
services or workflow configuration are changed by the runner.

Use Fleet GitHub Actions against the exact branch or commit to build and test:

```sh
fleet queue dispatch --repo developing-today/code --ref <sha> \
  --command 'cd pkgs/id-explorer && nix-shell starter-tools.nix --run "bash ../id/scripts/roc-native-smoke.sh axiom-blocks-stdio prism-match-stdio"' \
  --dispatch --json
```

Run `bash pkgs/id/scripts/roc-native-smoke.sh --list` to list all 18 exact selectors
without building, or `--help` (`-h`) for usage (usage and precondition errors exit
`64`). Replace selectors with `--all` for all supported checks; the runner
never builds all by default. Pass only changed examples in normal development.
Every argument is checked before the first build, then each selected example
runs independently and prints PASS or FAIL. A failed example does not suppress
the others, but the final status is nonzero. The all-passed marker is
`ID_ROC_NATIVE_SMOKE_OK`.

Pass `--list-changed BASE HEAD` for a read-only selection preview, or
`--changed BASE HEAD` to run it on the exact checked-out `HEAD`. Both Git
commits must be available. Changed-mode execution also refuses staged or
unstaged tracked edits, so a checkout cannot report evidence for one commit
while using edits from another. The selection preview still works with local
edits because it compares only the supplied commits. App or package changes
select that example,
shared native tooling changes select every supported example, and documentation-only changes
select none. No selected examples is a successful no-op, reported as
`ID_ROC_NATIVE_SMOKE_NO_CHANGES`. Cage Sudoku covers both playable sizes.

The Orb Merge selector covers the native bin and its practice checkpoint.
Changes in id-orb-merge or orb-merge-stdio select only that example when no
shared dependencies change.

Daily Lexicon covers the native UTC launcher, play, checkpoints and feedback-only sharing.
Changes under id-daily-lexicon or daily-lexicon-stdio select that example independently.

Chomper Maze covers the tutorial, chase, and portable practice replay.
Changes under id-chomper-maze or chomper-maze-stdio select that example independently.

Ember Engine covers workshop construction, the first milestone, and exact EE1 resume.
Changes under id-ember-engine or ember-engine-stdio select that example independently.

Lexicon Ledger covers both journals, edition switching, and local LL1 checkpoints.
Changes under id-lexicon-ledger or lexicon-ledger-stdio select that example independently.

Star Sector covers the starter voyage, transaction refusals, and SS1 replay and undo.
Changes under `id-star-sector`, `id-ui-widgets`, or `star-sector-stdio` select it.

Dragon Inn covers daily restoration, DI1 saves, and the unlocked cellar commissions.
Changes under `id-dragon-inn`, `id-ui-widgets`, or `dragon-inn-stdio` select it.

Clockwork Courier covers three terminal routes, local undo, replay checkpoints,
and per-route records. Changes to id-skill-cooldown select Clockwork Courier.
Festival Flags covers three standalone flag puzzles. Changes to id-mastermind
select Festival Flags; examples can also be selected by their own paths.

Tower Shift tests all three disk sizes and legal move previews. Changes
under id-tower-shift or tower-shift-stdio select it independently.

Bastion Turn plays through Canal, Relay and Tidegate and checks flooding,
blocked moves, legal order previews, checkpoints and a timeout. Changes under `id-bastion-turn` or
`bastion-turn-stdio` select this native example independently.

Archivist's Conspiracy (`archivists-conspiracy-stdio`, package `id-archivists-conspiracy`),
Brass Lantern (`brass-lantern-stdio`, packages `id-brass-lantern` and `id-ui-widgets`),
and Tetromino (`tetromino-stdio`, package `id-tetromino`) are also supported selectors
in `roc-native-smoke.sh`.

## Plaza, Web Wasm, and Stdio ABI Cross-References

The `*-stdio` selectors exercise the pure `roc-stdio` terminal platform; all three pinned Roc platform ABIs in `pkgs/id` are documented and wired at:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
