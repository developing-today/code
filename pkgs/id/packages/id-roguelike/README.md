# id-roguelike

Zero-dependency pure Roc package for roguelike run history, ghost markers,
meta-progression, ascension/heat modifiers, and deterministic seeded floor
generation. Compatible with `nightly-2026-10-04-130536d`.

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
    (`Cleared`, `Failed`, `Abandoned`) with canonical lowercase labels via `outcome_label`.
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
  - Meta-currency profile (`empty_profile`, `earn_currency`, `spend_currency`),
    unlock checks (`purchase_unlock`, `is_unlocked`, `unlock_list`), and
    canonical lowercase labels (`kind_label`: `"class"`, `"relic"`, `"perk"`) for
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
    rooms per floor with
    `derive_floor_seed`, `generate_floor`) producing 4–7 rooms per floor with
    guaranteed `Boss` rooms on every 5th floor and canonical lowercase
    encounter labels via `encounter_label` (`Combat`, `Elite`, `Treasure`,
    `Shrine`, `Shop`, `Boss`).
  - Canonical JSON encoders (`encode_profile_json`, `encode_heat_json`,
    `encode_floor_json`).

## Testing

```sh
roc test tests/package.roc
```
  - Ascension/heat levels `0..=20` (`max_ascension_level`, `heat_modifiers`,
    `advance_ascension`,
