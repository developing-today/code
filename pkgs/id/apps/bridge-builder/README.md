# Bridge Builder

Brace a deck across a gap, then send the truck over. The gap is a lattice of joints three rows high. The cliffs on both sides and a seeded rock spire on the top row are anchors (`#`), and the deck along the bottom row is already laid.

WASD moves the cursor (`@`) between joints. H, U, R and L add a member from the cursor to the joint to the right, above, up and to the right, or up and to the left; pressing the key again turns a beam into a cable, and a third press removes it. A beam (`===`, `|`, `/`, `\`) costs 3 and holds 24. A cable (`---`, `:`) costs 2 and holds 16, but it can only hang a joint from a higher one. A deck segment holds 14. You cannot join two anchors or change the deck.

X sends the truck. From then on the load settles every beat, one beat every 250 ms (in the terminal, enter `tick` for one beat). Every member weighs 2, shared by its two ends, and the truck adds its weight where it stands. Each joint is held up by the members that lead one step closer to an anchor and passes its load down them in equal shares, the farthest joints first. A member carrying more than it holds breaks (`x`), and the load settles again, up to three rounds a beat, so one failure can bring down the next. A member over three quarters of its limit shows `!`. The truck (`T`) drives one segment every other beat; if its segment is gone or its joint is no longer held up, it falls.

V before play picks the level: Easy is 6 segments with a budget of 30 and a 10-weight truck, Normal 8 segments with 45 and a 12-weight truck, and Hard 10 segments with 60 and a 14-weight truck.

A crossing scores 1000 plus 10 for every unit of budget left; otherwise each segment the truck drove is worth 50. Saves hold the seed, the level and every accepted input, beats included, at most 900, and restore replays them.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/bridge-builder/app.toml` (`id = "bridge-builder"`, `version = "0.1.0"`, `route = "/bridge-builder"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bridge-builder-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` calls `RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)` for a 250 ms beat while the truck is running and `in_progress`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (16 `expect` checks via `roc test pkgs/id/apps/bridge-builder/game/main.roc`)

Buttons/words (`[send]`, `[member-up]`, arrows) canonicalise to the tape keys; `undo` removes the last build input; unsupported deck joints warn before sending; `next` after a result deals a new gap, reset keeps the level.
