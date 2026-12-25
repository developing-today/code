# Lantern Lanes

A ten-frame bowling match for up to four people sharing one set of controls. Choose the number of local seats with U and the computer skill with V before anyone bowls. Computer players fill the remaining seats. Easy picks a line and hook, Normal aims at the pocket or a side, and Hard frequently finds strikes and sweeps the remaining pins.

## Read the lane

Use A and D to aim, W to cycle power from 1 to 3, S to choose straight, right or left spin, and X to roll. The + path starts at @ and includes drift. A ! at the edge warns of a gutter ball. Lower power curves further but clears a narrower path. B lets the computer bowl one ball for the current person. C advances a computer turn if the host does not do that automatically.

A strike needs full power and an inward hook. Aim the final + one space left of the headpin with right spin or one space right with left spin. Try A A W S X from a seed-zero start. A straight full-power hit on a side can set up an easy spare. Direct center hits can leave a split.

## Scorecard

All four bowlers complete each frame in order. X is a strike and adds the next two rolls. A slash marks a spare and adds the next roll. A dash means no pins fell. Totals update as bonuses arrive. In frame ten a strike earns two extra deliveries and a spare earns one. After a strike and a partial hit, the third ball faces only the pins still standing. A perfect game scores 300. Ties for the lead are draws.

A replay holds the seed, seat configuration, pending shot and up to 84 committed deliveries. Restoration recomputes the pinfalls, frame changes, bonus points and computer decisions. Reset starts over with the same seed and default settings.

## Platforms and manifest

Declared in `app.toml` (`id = "lantern-lanes"`, `version = "0.1.0"`, web route `/lantern-lanes`):

- **Supported platforms (8):** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/lantern-lanes-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and includes 7 inline `expect` tests)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lantern-lanes/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/stdio/build.sh
```

Buttons/arrows/words (`[left] [right] [power] [spin] [roll] [auto]`, `[humans] [skill]`, `[cpu]`) drive the same shot as the letter keys. The score line names the current leader. Reset keeps the seat/skill setup; after the match, `next` rematches on the following lane with the same setup.
