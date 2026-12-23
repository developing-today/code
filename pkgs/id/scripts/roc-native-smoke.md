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

Run `bash pkgs/id/scripts/roc-native-smoke.sh --list` to list all 18 exact
selectors without building, or `--help` / `-h` for usage (exit `0`). Replace
selectors with `--all` for all supported checks; the runner never builds all by
default. Pass only changed examples in normal development. Every argument is
checked before the first build (duplicate selectors are deduplicated in
argument order; missing/unknown arguments or a mismatched/dirty `--changed`
checkout exit `64`). Each selected example runs `bash ./build.sh && python3 -B
./smoke.py "./$binary"` inside `pkgs/id/examples/<example>` and prints `PASS`
or `FAIL`. A failed example does not suppress the others, and any failure exits
`1`. The all-passed marker is `ID_ROC_NATIVE_SMOKE_OK`.

Pass `--list-changed BASE HEAD` for a read-only selection preview, or
`--changed BASE HEAD` to run it on the exact checked-out `HEAD`. Both Git
commits must be available. Changed-mode execution also refuses staged or
unstaged tracked edits, so a checkout cannot report evidence for one commit
while using edits from another. The selection preview still works with local
edits because it compares only the supplied commits. App or package changes
select matching examples; shared native tooling changes (`pkgs/id/examples/roc-stdio/*`,
`pkgs/id/examples/roc-toolchain.sh`, `pkgs/id/nix/roc*`, `pkgs/id/flake.nix`,
`pkgs/id/flake.lock`, `pkgs/id-explorer/starter-tools.nix`,
`pkgs/id-explorer/flake.nix`, `pkgs/id-explorer/flake.lock`, or
`pkgs/id/scripts/roc-native-smoke.sh`) select every supported example; and
`*.md`, `*.rst`, and `*/.gitignore` changes select none. No selected examples
is a successful no-op, reported as `ID_ROC_NATIVE_SMOKE_NO_CHANGES`.

Supported selectors and mapped package triggers (`packages_for`):
`archivists-conspiracy-stdio` (`id-archivists-conspiracy`),
`axiom-blocks-stdio` (`id-axiom-rules`), `bastion-turn-stdio` (`id-bastion-turn`),
`brass-lantern-stdio` (`id-brass-lantern`, `id-ui-widgets`),
`cage-sudoku-stdio` (`id-cage-sudoku`), `chomper-maze-stdio` (`id-chomper-maze`),
`clockwork-courier-stdio` (`id-skill-cooldown`),
`daily-lexicon-stdio` (`id-daily-lexicon`),
`dragon-inn-stdio` (`id-dragon-inn`, `id-ui-widgets`),
`ember-engine-stdio` (`id-ember-engine`), `festival-flags-stdio` (`id-mastermind`),
`lexicon-ledger-stdio` (`id-lexicon-ledger`), `mml-midi-file` (`id-audio-mml`),
`orb-merge-stdio` (`id-orb-merge`), `prism-match-stdio` (`id-prism-match`),
`star-sector-stdio` (`id-star-sector`, `id-ui-widgets`),
`tetromino-stdio` (`id-tetromino`), and `tower-shift-stdio` (`id-tower-shift`).
Changes under `pkgs/id/packages/id-ui-widgets/` select `brass-lantern-stdio`,
`dragon-inn-stdio`, and `star-sector-stdio` together.

Cage Sudoku covers both playable sizes.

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
Changes under `id-star-sector` or `star-sector-stdio` select that example independently
(and shared `id-ui-widgets` changes also select it alongside `brass-lantern-stdio` and `dragon-inn-stdio`).

Dragon Inn covers daily restoration, DI1 saves, and the unlocked cellar commissions.
Changes under `id-dragon-inn` or `dragon-inn-stdio` select that example independently
(and shared `id-ui-widgets` changes also select it alongside `brass-lantern-stdio` and `star-sector-stdio`).

Clockwork Courier covers three terminal routes, local undo, replay checkpoints,
and per-route records. Changes to id-skill-cooldown select Clockwork Courier.
Festival Flags covers three standalone flag puzzles. Changes to id-mastermind
select Festival Flags; examples can also be selected by their own paths.

Tower Shift tests all three disk sizes and legal move previews. Changes
under id-tower-shift or tower-shift-stdio select it independently.

Bastion Turn plays through Canal, Relay and Tidegate and checks flooding,
blocked moves, legal order previews, checkpoints and a timeout. Changes under `id-bastion-turn` or
`bastion-turn-stdio` select this native example independently.
