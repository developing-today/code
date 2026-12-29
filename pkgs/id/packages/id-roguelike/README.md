# id-roguelike

Pure Roc package for roguelike run history, ghost markers,
meta-progression, ascension/heat modifiers, and deterministic seeded floor
generation. No host imports are required; `package.roc` depends only on the
sibling `id-foundation` package (`foundation: "../id-foundation/package.roc"`).
Compatible with `nightly-2026-10-04-130536d`.

Use `roguelike: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## Exports

- `RunHistory`
  - Types: `Outcome : [Cleared, Failed, Abandoned]`, `Position : { floor : U64, x : I64, y : I64 }`, `AttemptInput`, `Attempt`, `Ledger`, `Stats`, `GhostMarker`.
  - Persistent attempt ledger (`empty`, `record`, `append`) tracking sequential
    attempt number, player id, seed, depth reached, score, duration ticks,
    death cause, death position `(floor, x, y)`, loadout tag list, and outcome
    (`Cleared`, `Failed`, `Abandoned`) with canonical lowercase labels via
    `outcome_label` (`"cleared"`, `"failed"`, `"abandoned"`).
  - Aggregate stats (`compute_stats`, `stats_for_player`): total runs, wins,
    losses, abandoned, `win_rate_bps`, `current_streak`, `best_streak`,
    `deepest_floor`, `best_score`, `total_ticks`, and deterministic
    `top_nemesis` cause/count (ties broken lexicographically).
  - Floor ghost markers (`ghosts_on_floor`, `ghosts_on_floor_for_seed`) for
    failed runs.
  - Canonical JSON (`encode_attempt_json`, `encode_stats_json`,
    `encode_ghost_json`, `encode_ledger_json`) and single-line ID-graph
    document record export (`encode_attempt_graph_line`,
    `encode_ghost_graph_line`, `encode_ledger_graph_lines`).
- `Progression`
  - Types: `UnlockKind : [Class, Relic, Perk]`, `UnlockDef`, `Profile`, `HeatModifiers`, `EncounterKind : [Combat, Elite, Treasure, Shrine, Shop, Boss]`, `Room`, `FloorPlan`.
  - Meta-currency profile (`empty_profile`, `earn_currency`, `spend_currency`)
    and unlock checks (`purchase_unlock`, `is_unlocked`, `unlock_list`) for
    classes, relics, and perks, rejecting empty ids, duplicates, and
    insufficient balance, plus canonical lowercase labels via `kind_label`
    (`Class`, `Relic`, `Perk`).
  - Ascension/heat levels `0..=20` (`max_ascension_level`, `heat_modifiers`, `advance_ascension`,
    `apply_score_multiplier`, `compute_meta_reward`) with monotonic enemy,
    hazard, shop, healing, and score multiplier curves in basis points.
  - Built-in xorshift64 seeded encounter/floor generator (`next_word`,
    `derive_floor_seed`, `generate_floor`, `encounter_label`) producing 4–7
    rooms per floor with guaranteed `Boss` rooms on every 5th floor and
    canonical lowercase encounter labels via `encounter_label` (`Combat`,
    `Elite`, `Treasure`, `Shrine`, `Shop`, `Boss`).
  - Canonical JSON encoders (`encode_profile_json`, `encode_heat_json`,
    `encode_floor_json`).

## Testing

```sh
roc test tests/package.roc
```

## Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: `package [RunHistory, Progression] { foundation: "../id-foundation/package.roc" }` (`RunHistory.roc` and `Progression.roc` import `foundation.Sat` and `foundation.JsonString`).
- **Test entry list (`tests/package.roc`)**: `package [Consumer] { roguelike: "../package.roc" }`.
- **Static `expect` inventory (22 total)**: `Progression.roc` (`0`), `RunHistory.roc` (`0`), and `tests/Consumer.roc` (`22`).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
