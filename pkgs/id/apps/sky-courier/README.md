# Sky Courier

Load a small airship, raise a companion and deliver cargo between the three stations of Drift Haven. A voyage ends when every contract is filled and you have enough credits in hand. A faster finish earns a higher personal score. Credits stay in the simulation.

| Action                    | 0     | 1      | 2     |
| ------------------------- | ----- | ------ | ----- |
| `buy` or `sell` one unit  | Food  | Ore    | Prism |
| `fly` to a station        | Fern  | Ember  | Halo  |
| `pet` to switch companion | First | Second | Third |

The line hosts take one command at a time. On your first voyage, try `buy 0` four times, then `fly 1` and `sell 0` four times. Your 24 credits become 48. Buy four ore on Ember, carry them to Halo and sell them there. Deliver three prisms from Halo to Fern to win with 97 credits and 3,500 points.

Each port offers its own export at the lowest price. Only cargo flown to its buyer counts toward deliveries. A sale uses imported cargo first. Local resale at the same price can undo an accidental purchase. Travel costs no credits, but the season is finite: each voyage has a flight budget (14 on the first voyage, tightening to 8 as contracts grow). Run out of flights before finishing and the voyage is lost, scoring 250 per contract delivered; `reset` retries it. If funds run low you can sell cargo, return to Fern and start trading food again - just don't burn flights on empty hops.

Your companion expands the hold every two flights, from four to seven slots. Switching companions preserves growth. Use `next` after a win for a fresh challenge with a different circuit, changing prices and a growing quota. The companion stays with you and growth starts over. Use `reset` (or `retry`) to restart the current voyage; after a loss `next` also retries it. `hint`/`help` names a concrete next move (with a DANGER warning when flights run low), cargo and stations can be named (`buy food`, `fly ember`), and the view shows banked points, the win payout, remaining contracts and a declared button row for the default-controls deck. An empty hold under 3 credits is topped up by the harbor instead of soft-locking. The score is 1,000 plus 10,000 divided by one plus the flight count, rounded down. Contracts and credit goals plateau, and voyage 99,999 loops back to the first route.

The program is pure (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`, 21 inline `expect` tests in `game/Game.roc`) across all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), at web route `/sky-courier` with `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/sky-courier-web.wasm"`, and keeps no account or online leaderboard. SC1 checkpoints are bounded local game state, with integer and inventory consistency checks. They are editable and unsuitable as evidence of a public score.

## Verify on Fleet

In the ID starter toolchain, run the following from `pkgs/id/apps/sky-courier`.

```sh
roc test game/main.roc
for target in web program stdio; do bash "$target/build.sh"; done
node test-hosts.mjs
```
