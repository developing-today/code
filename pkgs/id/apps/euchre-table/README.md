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
| `c`      | Run every computer seat until a human is to act (or the match ends)                       |
| `b`      | Let the computer choose one action for the current seat, even a human one (never for a hidden hotseat hand) |
| `h`, `hint` | Toggle a private hint for the revealed human seat on turn                              |
| `w`, `undo` | Undo the last human decision and any computer replies after it                         |
| `next`, `rematch` | After the match, deal a fresh match with the next seed, keeping humans/CPU level/hint |
| `reset`  | Return to the opening deal, keeping humans/CPU level/hint                                 |

The public browser player advances computer seats automatically and disables the `b` practice shortcut for ranked play. The development player and line host support single-step practice.

Every screen ends with a declared button row for the current phase, such as `Buttons: [<] [>] [X play] [Hint] [Undo] [Reset]`; before the first decision it also declares `[U humans] [V cpu]`. Every declared label works verbatim — bracketed (`[X order]`), bare (`X order`), word (`pass`), or capitalized (`REVEAL`) — in text and terminal hosts alike. The finished match shows a grade by winning margin (S/A/B/C, or F for a solo loss) with the deal count. The goal line under the score always shows the target (first to 10), the leader or a tie, how many points each partnership still needs, and a `DANGER` warning at match point or when the defenders have two tricks and one more would euchre the call. A rejected key explains itself on a `!` line (unknown key, illegal card, dealer must call, alone/pass out of phase, setup locked, and so on) without changing the game.

The hint uses the Hard bot logic on the seat-on-turn's own cards plus the public table. It is shown only to a revealed human seat: during a hotseat handoff or a computer seat it prints a suppression line with no card suggestion, and it never appears in records. Undo replays the journal truncated to just before the last human decision, dropping computer replies after it; the reopened hotseat hand is hidden again until its owner reveals it. Undo also reopens a finished match.

Rank labels are 9, T (ten), J, Q, K and A. H and D are hearts and diamonds. C and S are clubs and spades. Brackets mark the selected card. In hotseat play the next person takes the device before pressing `x` to see their cards. The public table shows each play as a seat number and card, such as `1:9H`. The previous trick ends with the winning seat.

## Rules

1. P4 deals first. Each player gets five cards. The next card turns face up. Starting left of the dealer, everyone can order its suit as trump or pass. If ordered, the dealer takes the upcard and discards one card face down. The dealer may discard the upcard itself.
2. After four passes, choose any of the other three suits with `a` or `d`. The dealer must choose a suit if all others pass again. Calling alone sidelines the caller's partner for the entire hand. A sidelined dealer skips the pickup and discard.
3. The first active seat left of the dealer leads. Follow the led suit if possible. The jack of trump is the right bower. The jack of the other suit of that colour is the left bower and belongs to trump for **all** purposes. With hearts as trump, a player holding only the jack of diamonds and clubs must play that jack to a heart lead, and can play any card to a diamond lead.
4. The highest trump wins, or the highest card of the led suit if no trump appears. Trump ranks right bower, left bower, ace, king, queen, ten and nine. Other suits rank ace down to nine, omitting the left bower from its printed suit. The winner leads the next trick.
5. After five tricks the calling team scores one for taking three or four, two for taking all five, or four for a lone sweep. If they take fewer than three the defenders score two. The deal rotates clockwise.

## Opponents and scores

Easy selects the first legal card and bids by a fixed seat and upcard rule. Normal counts trump cards and plays high. Hard values bowers and outside aces, tries lone bids with strong hands, protects a winning partner and spends the cheapest winning card when following. All three use their own cards and the public table. In a practice host, use `b` repeatedly to watch a complete practice match.

Records expose the score of each partnership under both partners' seat names, plus the public `goal`, `leader` (`p1`, `p2` or `tied`) and match-point `danger` flag. Records never contain a hand, the hint, or the feedback note. Outcome `p1` means P1 and P3 won, `p2` means P2 and P4 won. The shared score is the leading partnership's total. There are no draws.

## Saves and verification

The seed selects one of a million deterministic deal sequences. A save contains the version, seed, human count, difficulty, cursor, reveal flag and one digit per accepted decision. Nineteen deals of up to 28 decisions each cap a legacy save at 545 bytes. When the hint is on or a feedback note is showing, the save appends a short `|<hint digit><note code>` suffix (at most 549 bytes); with neither, the save is byte-identical to the legacy form, and legacy saves restore unchanged. Restore replays every choice and checks computer decisions. Invalid saves open seed zero. The handoff screen hides cards on display. This is local play, and anyone with the seed or save can reconstruct the deal.

For a quick hotseat check send `uuuxzxzxzxz` one letter at a time. All four players have passed. P1 is on the handoff screen ready to name a different trump. For a full game use `b` until a partnership wins, then `next` or `rematch` for a fresh match on the next seed. Extra play actions after the win leave the result unchanged and explain why; `undo` deliberately reopens the last human decision. The Roc expectations in [Game.roc](game/Game.roc) cover the deal, bowers and suit restrictions, handoff, bidding, discards, lone hands, all scoring cases (win and lose), difficulty levels, restoration (including legacy saves), terminal play, the goal/DANGER line, hint privacy, undo, invalid-input feedback, verbatim button labels, setup-preserving restart, and solo win/loss played to completion with grades.

## Platforms and build

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` at route `/euchre-table` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`), and `wasm_bundle = "web/euchre-table-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 28 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Aliases: `[<][>]`/`left`/`right` move, `play`/`call`/`pass`/`alone`/`reveal` words, uppercase single letters, legal cards marked `*`, bidding shows hand value, and `c`/`cpu` runs all computer seats to your turn.
