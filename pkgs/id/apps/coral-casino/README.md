# Coral Casino

Play six rounds of open-hand Twenty-One. Each of four seats starts with
24 fictional chips, risks two each hand and competes for the highest final
balance. Tied leaders draw. Chips have no monetary value.

- Set the human count with **U** and the bot difficulty with **V** before
  dealing. Pass the device in seat order. **X** deals the initial cards.
- On your turn **X** hits, **Z** stands and **D** doubles the stake in
  exchange for exactly one more card on your first decision.
- Aces are worth 1 or 11. A two-card 21 wins three chips, beats a drawn
  21 and pushes against another natural. Busts always lose. The common
  dealer stands on all 17s, including soft 17. Each round uses a fresh
  single deck. No splits, insurance or surrender.
- **B** automates one human decision and **C** advances a computer seat
  manually in hosts without automatic scheduling. Easy players stand at
  13, normal players at 17, and hard players use soft totals, doubling
  opportunities and the dealer's exposed card.
- Use **reset** to start over. Snapshots replay only legal commands.

The Roc guest is deterministic. Play with trusted friends on a shared
device, since a saved seed lets anyone reconstruct the cards.

## Platforms and build

Declared in `app.toml` (`id = "coral-casino"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/coral-casino"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/coral-casino-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{"v":1,"subscribe":[],"requests":[]}"`).
- **Build & test:** From `pkgs/id/apps/coral-casino/` inside `nix develop ./pkgs/id` (`program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`):

```sh
roc test game/main.roc  # 28 inline expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Buttons/words (`[deal] [hit] [stand] [double] [auto]`) canonicalise to the tape keys; soft totals, bust/21 and the leader show live; `next` after six hands starts a new match keeping humans/difficulty, reset keeps them too.
