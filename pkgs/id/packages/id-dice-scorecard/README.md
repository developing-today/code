# Five-dice scorecard

This pure Roc package provides a seeded, non-monetary five-dice game.
`Scorecard` manages categories and totals. `Turns` handles typed rolls,
holds and scoring. `TurnsText` parses commands and renders a text view.
Hosts can use the typed API for touch controls without copying the rules.
Use `Scorecard.preview_totals` for open category previews that include the
resulting total and any newly earned upper-section bonus; it does not fill
a slot or rank future turns.

From `pkgs/id`, find the public checkpoint helper and run the external
package consumer using the pinned Roc compiler:

```sh
python3 -B scripts/roc-kit.py list --all --package id-dice-scorecard TurnsText.resume_bounded
roc test packages/id-dice-scorecard/tests/package.roc
```

## Reopen a game without redrawing dice

The [consumer manifest](tests/package.roc) aliases the package as `dice`.
Import `dice.TurnsText` in the same way. A host can replay a trusted
prefix, persist the returned state, then apply a bounded suffix:

```roc
prefix = TurnsText.replay(1, ["roll", "roll 2 4"]) ?? crash "valid prefix"
resumed = TurnsText.resume_bounded(prefix.state, ["score chance", "roll"], 2)
```

The [consumer test](tests/Consumer.roc) compares the result with the same four
commands played uninterrupted: the render and seeded position agree, and the
suffix receipts retain absolute ordinals 3 and 4. Text holds are one-based;
typed holds are zero-based. Both the caller limit and the hard 64-command
chunk limit apply. A refused suffix returns no replacement state, including
when earlier actions within that suffix were valid.

Keep storage and optional score sharing in the host. The checkpoint helper
expects state produced by the rules, not an arbitrary serialized world from a
remote player. To check a claimed score from an untrusted host, start from a
trusted seed and replay the allowed command history; this package does not
establish identity, host trust, or a leaderboard publication policy.

For a finished local game, `TurnsText.completed_score(seed, tape)` recomputes the totals using these rules and rejects unfinished games and invalid commands. It does not take a claimed score and cannot verify the player's identity, which rules release was used, or whether the run happened live.
