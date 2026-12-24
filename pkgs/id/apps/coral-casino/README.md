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

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/coral-casino-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
