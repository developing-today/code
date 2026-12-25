# Euchre Table

Four players share a 24-card deck. P1 partners with P3, and P2 partners with P4. The first partnership to reach 10 points wins. One through four people can take the first seats on the same device. The computer fills every remaining seat.

## Controls

| Key      | Action                                                                                    |
| -------- | ----------------------------------------------------------------------------------------- |
| `u`      | Cycle the human count before the first bid or pass                                        |
| `v`      | Cycle Easy, Normal and Hard before the first bid or pass                                  |
| `x`      | Reveal your hand after a handoff, order up, name trump, discard or play the selected card |
| `a`, `d` | Move left or right through the allowed suits or cards                                     |
| `z`      | Pass during bidding, unless the dealer must call                                          |
| `f`      | Call the displayed suit and play alone                                                    |
| `c`      | Advance a computer seat by one action                                                     |
| `b`      | Let the computer choose one action for the current seat, even a human one                 |
| `reset`  | Return to the opening deal with one human and Normal opponents                            |

The public browser player advances computer seats automatically and disables the `b` practice shortcut for ranked play. The development player and line host support single-step practice.

Rank labels are 9, T (ten), J, Q, K and A. H and D are hearts and diamonds. C and S are clubs and spades. Brackets mark the selected card. In hotseat play the next person takes the device before pressing `x` to see their cards. The public table shows each play as a seat number and card, such as `1:9H`. The previous trick ends with the winning seat.

## Rules

1. P4 deals first. Each player gets five cards. The next card turns face up. Starting left of the dealer, everyone can order its suit as trump or pass. If ordered, the dealer takes the upcard and discards one card face down. The dealer may discard the upcard itself.
2. After four passes, choose any of the other three suits with `a` or `d`. The dealer must choose a suit if all others pass again. Calling alone sidelines the caller's partner for the entire hand. A sidelined dealer skips the pickup and discard.
3. The first active seat left of the dealer leads. Follow the led suit if possible. The jack of trump is the right bower. The jack of the other suit of that colour is the left bower and belongs to trump for **all** purposes. With hearts as trump, a player holding only the jack of diamonds and clubs must play that jack to a heart lead, and can play any card to a diamond lead.
4. The highest trump wins, or the highest card of the led suit if no trump appears. Trump ranks right bower, left bower, ace, king, queen, ten and nine. Other suits rank ace down to nine, omitting the left bower from its printed suit. The winner leads the next trick.
5. After five tricks the calling team scores one for taking three or four, two for taking all five, or four for a lone sweep. If they take fewer than three the defenders score two. The deal rotates clockwise.

## Opponents and scores

Easy selects the first legal card and bids by a fixed seat and upcard rule. Normal counts trump cards and plays high. Hard values bowers and outside aces, tries lone bids with strong hands, protects a winning partner and spends the cheapest winning card when following. All three use their own cards and the public table. In a practice host, use `b` repeatedly to watch a complete practice match.

Records expose the score of each partnership under both partners' seat names. Outcome `p1` means P1 and P3 won, `p2` means P2 and P4 won. The shared score is the leading partnership's total. There are no draws.

## Saves and verification

The seed selects one of a million deterministic deal sequences. A save contains the version, seed, human count, difficulty, cursor, reveal flag and one digit per accepted decision. Nineteen deals of up to 28 decisions each cap a save at 545 bytes. Restore replays every choice and checks computer decisions. Invalid saves open seed zero. The handoff screen hides cards on display. This is local play, and anyone with the seed or save can reconstruct the deal.

For a quick hotseat check send `uuuxzxzxzxz` one letter at a time. All four players have passed. P1 is on the handoff screen ready to name a different trump. For a full game use `b` until a partnership wins. Extra actions after the win leave the result unchanged. The Roc expectations in [Game.roc](game/Game.roc) cover the deal, bowers and suit restrictions, handoff, bidding, discards, lone hands, all scoring cases, difficulty levels, restoration and terminal play.

## Platforms and build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` at route `/euchre-table` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`), and `wasm_bundle = "web/euchre-table-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 20 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane RQ: `[<][>]`/`left`/`right` move, `play`/`pass`/`alone` words, legal cards marked `*`, bidding shows hand value, `c`/`cpu` runs all computer seats to your turn, `next` after a match deals a fresh match (seed+1).
