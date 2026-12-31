# Harbor Auction

Four players start with matching hands of ranks 1 through 13. Ten, jack,
queen and king appear as T, J, Q and K. A shuffled prize deck reveals a
new cargo value each round. Bid a rank face down and spend it permanently.
The highest bidder wins the entire pot. Tied high bids carry the pot
forward and tied cargo on the final round goes unclaimed. Highest prize
total wins, with joint leaders drawing.

- **U** sets 1–4 local humans before the first bid. CPUs fill empty seats.
  **V** cycles difficulty. Easy picks a remaining rank at random, normal
  bids near the prize, and hard considers the pot and rivals' public
  remaining ranks. No CPU can inspect other bids in the current round.
- Pass the device, then **X** reveals the hand in shared play.
  Select with **A/D** and seal your bid with **X**. Only after P4 bids
  does the table show all four ranks and the result.
- **B** automates a human bid. **C** advances a CPU manually when needed.
  **reset** returns to the opening deal.

The deterministic seed and replay contain private choices. The hand
cover is for trusted pass-and-play, not cryptographic secrecy.

## Platforms and build

`app.toml` (`id = "harbor-auction"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/harbor-auction`) declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/harbor-auction-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 39 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button controls (`left/right/bid/hint/auto/next`) mirror A/D/X/B; `hint` (after reveal only) selects the suggested bid and `next` starts a fresh auction keeping seats, one level harder (max Hard).

Second pass (lane UB): `reset` keeps the humans/difficulty setup;
`advance`/`run` plays every CPU seat in a row until a human bids; the
view carries a goal/leader/rounds-left line with DANGER warnings for a
big pot or the final cargo.

Arcade pass (lane XI): the view ends with a verbatim `Buttons: [...]`
row advertising only the controls live in the current state (setup
buttons before round 1, `Reveal` under the pass-and-play cover,
`Advance` on CPU seats, `Next`/`Reset`/`Help` at the finish), and every
label works exactly as typed — typed commands are case-insensitive and
ignore spaces, so buttons, the text box and the terminal agree. A bare
rank (`7`, `T`, `K`) selects that card and `bid 13` seals it at once;
`help`/`?` explains the goal and controls. Invalid or context-wrong
input (unknown command, setup after the first bid, `next` mid-auction,
a spent rank, bidding under the cover) now answers with a notice
instead of silence, and the cover gates `Auto` too, so nobody can spend
a hidden hand. Rounds are labelled Opening/Mid-auction/Endgame, the
goal line warns about carry pots and endgame swings and calls a
clinched leader, and the finish banners YOU WIN / GAME OVER with a
grade (solo), P# WINS, or DRAW. The snapshot format is unchanged;
transient notices (help, refusals, selections) are not stored, so a
restore shows the canonical notice for the replayed position while
every game field round-trips exactly.

Arcade pass (lane ZB): refusals are labelled `ERROR:` and change no
game state beyond the notice itself; the finish grade runs the full
S–F scale (38+ S, under 14 F) and multiplayer wins/draws are graded
too, not just solo finishes. `Next` is no longer flat — it keeps the
seats but steps the level up toward Hard, while `Reset` still
replays the same deal at the same setup. New expects play solo
auctions to a win and a loss using only the advertised button labels
(`Auto`/`Advance`). Snapshot format and CPU policy are unchanged, so
legacy snapshots restore exactly as before.

## Host ABI & Platform Contracts

`harbor-auction` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/harbor-auction"`, `wasm_bundle = "web/harbor-auction-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution and text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/harbor-auction`.
- **`roc-stdio`** (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via `id-midway-kit`): Bridges the shared `Game.program` contract to the [`roc-stdio` host](../../examples/roc-stdio/README.md) for line-mode stdio inspection and CLI play.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:409-410`)**: `wants = |_m| "{}"` emits an empty capability request object on every state, conforming to the [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Manifest Drift Audit

- **Audit Anchor:** `e31e9bc99ced` (`origin/main`)
- **Manifest (`app.toml`):** `id = "harbor-auction"`, `name = "Harbor Auction"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres` = [`card`, `strategy`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/harbor-auction"`), `[platforms]` (all 8 standard targets, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/harbor-auction-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `game/Game.roc` (678 lines) exports `program` (`L16-26`), defines `wants = |_m| "{}"` (`L409-410`), and contains 39 inline `expect` assertions (`L463-670`). Entrypoints `program/main.roc:L10` (`Game.program`), `web/main.roc:L10` (`Game.program`), and `stdio/main.roc:L12` (`Inspect.stdio(Game.program)`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
