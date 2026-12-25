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

`app.toml` (`id = "harbor-auction"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/harbor-auction`) declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/harbor-auction-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and includes 23 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Word/button controls (`left/right/bid/hint/auto/next`) mirror A/D/X/B; `hint` (after reveal only) selects the suggested bid and `next` starts a fresh auction keeping seats and level.

Second pass (lane UB): `reset` keeps the humans/difficulty setup;
`advance`/`run` plays every CPU seat in a row until a human bids; the
view carries a goal/leader/rounds-left line with DANGER warnings for a
big pot or the final cargo.
