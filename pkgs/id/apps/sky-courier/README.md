# Sky Courier

Load a small airship, raise a companion and deliver cargo between the three stations of Drift Haven. A voyage ends when every contract is filled and you have enough credits in hand; a faster finish earns a higher score and grade (S–D for a win, E–F for a loss). Credits stay in the simulation.

| Action                    | 0     | 1      | 2     |
| ------------------------- | ----- | ------ | ----- |
| `buy` or `sell` one unit  | Food  | Ore    | Prism |
| `fly` to a station        | Fern  | Ember  | Halo  |
| `pet` to switch companion | First | Second | Third |

The line hosts take one command at a time. Commands are case-insensitive, extra spaces are ignored, cargo and stations can be named (`buy food`, `fly ember`), and `go`/`travel`, `companion`, `restart` and `continue` work as aliases. Unknown or invalid commands answer with an explanatory Notice and change nothing. The view declares a state-aware `Buttons: [...]` row listing exactly the commands that work verbatim right now.

Each port offers its own export at the lowest price, and the contract lines show what each buyer pays. Only cargo flown to its buyer counts toward deliveries. A sale uses imported cargo first. Local resale at the same price can undo an accidental purchase. Travel costs no credits, but the season is finite: each voyage has a flight budget (14 on the first voyage, tightening to 10 as contracts grow), with a DANGER warning when flights run low. Landing on the final flight still lets you sell what is aboard — that sale can complete the voyage — but no more flights or purchases are possible. Run out of flights with an empty hold before finishing and the voyage is lost, scoring 250 per contract unit delivered; `next` or `reset` retries it. If funds run low you can sell cargo, return to Fern and start trading food again — just don't burn flights on empty hops. An empty hold under 3 credits is topped up by the harbor instead of soft-locking.

The seed picks your starting companion. Your companion expands the hold every two flights, from four to seven slots (the pack-beast adds one more; the broker pays a bonus on imported cargo at its buyer). Switching companions is a setup choice only: once you trade or depart, the companion is locked for the voyage, so reset if you want a different one. Use `next` after a win for a fresh challenge with a different circuit, changing prices and a growing quota; the companion stays with you and growth starts over. Use `reset` (or `retry`) to restart the current voyage, preserving voyage and companion. `help` is free and explains the commands; `hint` names a concrete next move but is capped at three per voyage and costs 150 points each, deducted from banked and win points alike. The win score is 1,000 plus 10,000 divided by one plus the flight count, rounded down, minus hint debt. Contracts and credit goals plateau, and voyage 99,999 loops back to the first route.

`app.toml` declares `id = "sky-courier"`, `name = "Sky Courier"`, `version = "0.1.0"`, `primary_genre = "economy"`, `genres = ["economy", "adventure"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web] mode = "adapter"` (`route = "/sky-courier"`). The program is pure (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `game/Game.roc:33`, 33 inline `expect` tests in `game/Game.roc`) across all 8 platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), with `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/sky-courier-web.wasm"`, and keeps no account or online leaderboard. SC1 checkpoints are bounded local game state, with integer, inventory and reachable-state consistency checks; SC2 appends the hint count once a hint is spent, while hint-free states still snapshot as SC1 so old checkpoints restore byte-identically. They are editable and unsuitable as evidence of a public score.

## Verify on Fleet

Run the test suite, platform builds, and host parity checks from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/sky-courier/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sky-courier/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sky-courier/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sky-courier/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/sky-courier/test-hosts.mjs
```

## Host ABI & Platform Contracts

This app targets the `id` host ABI contracts and exposes three thin platform wrappers over `game/Game.roc`:

- **Platform ABI Specs**:
  - [`roc-world` ABI](../../examples/roc-world/ABI.md) — wasm32 host entry point in `program/main.roc` exporting `Game.program` (`[program] kind = "roc-world"`, `source = "program/"`, built to `program/sky-courier.wasm`).
  - [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) — browser WebAssembly entry point in `web/main.roc` exporting `Game.program`, built to `web/sky-courier-web.wasm` and served via web adapter route `/sky-courier`.
  - **`roc-stdio`** — native `x64musl` CLI inspection/REPL entry point in `stdio/main.roc` exporting `Game.stdio_program` (built to `stdio/sky-courier-stdio`).
- **Manifest & Surface Contract (`app.toml`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  - `default_surface = "semantic"`, `line_mode = true`
  - `purity = "pure"`, `permissions = []`
- **Host Effect Subscriptions (`wants`)**: `game/Game.roc:32-33` defines `wants = |_model| "{}"`, declaring no host subscriptions or outbound requests under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and matching `purity = "pure"` / `permissions = []` with zero runtime ABI drift.
