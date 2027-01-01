# Euchre Table

Four players share a 24-card deck. P1 partners with P3, and P2 partners with P4. The first partnership to reach 10 points wins. One through four people can take the first seats on the same device. The computer fills every remaining seat.

## Controls

| Key         | Action                                                                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `u`         | Cycle the human count before the first bid or pass                                                                                                                       |
| `v`         | Cycle Easy, Normal and Hard before the first bid or pass                                                                                                                 |
| `x`         | Reveal your hand after a handoff, order up, name trump, discard or play the selected card                                                                                |
| `a`, `d`    | Move left or right through the allowed suits or cards                                                                                                                    |
| `z`         | Pass during bidding, unless the dealer must call                                                                                                                         |
| `f`         | Call the displayed suit and play alone                                                                                                                                   |
| `c`         | Run every computer seat until a human is to act (or the match ends)                                                                                                      |
| `b`         | `[B auto]`: let the computer choose one action for a human seat, spending one of 6 assists per match (never for a hidden hotseat hand; stepping a computer seat is free) |
| `h`, `hint` | One-shot private hint for the revealed human seat on turn; turning it on spends one of 6 assists per match and any committed decision switches it off                    |
| `w`, `undo` | Undo the last human decision and any computer replies after it (3 per match, never after the match ends, never refunds an assist)                                        |
| `next`      | After the match, deal a fresh match on the next seed, keeping humans; a P1+P3 win raises the CPU level (to Hard at most)                                                 |
| `rematch`   | After the match, deal a fresh match on the next seed, keeping humans and CPU level                                                                                       |
| `reset`     | Abandon the match for a fresh deal sequence (seed jumps, so no replaying a memorised shoe), keeping humans/CPU level                                                     |

The public browser player advances computer seats automatically and disables the `b` assist for ranked play. The development player and line host support it within the assist cap. The screen always shows the remaining budgets as `Assists n/6  Undos n/3`; any assist or undo caps the end-of-match grade at B.

Every screen ends with a declared button row for the current phase, such as `Buttons: [<] [>] [X play] [B auto] [Hint] [Undo] [Reset]`; before the first decision it also declares `[U humans] [V cpu]`, a hidden handoff declares only `[X reveal] [Undo] [Reset]` (plus setup), a computer seat `[C cpu] [Undo] [Reset]`, and the finished match `[Next] [Rematch] [Reset]`. Every declared label works verbatim — bracketed (`[X order]`), bare (`X order`), word (`pass`), or any capitalisation (`[x OrDeR]`, `ReVeAl`) — in text and terminal hosts alike; stray spaces or extra words are rejected loudly with no state change. The finished match shows a grade by winning margin (S/A/B/C, or F for a solo loss, capped at B if any assist or undo was spent) with the deal count. The goal line under the score always shows the target (first to 10), the leader or a tie, how many points each partnership still needs, and a `DANGER` warning at match point or when the defenders have two tricks and one more would euchre the call. A rejected key explains itself on a `!` line (unknown key, illegal card, dealer must call, alone/pass out of phase, setup locked, assists/undos exhausted, hint pressed for a hidden or computer seat, and so on) without changing the game. Humans and CPU level lock once any decision has ever been made — undoing back to the opening does not re-open them.

The hint uses the Hard bot logic on the seat-on-turn's own cards plus the public table. It can only be switched on by a revealed human seat: pressing Hint during a hotseat handoff or on a computer seat is rejected with no suggestion and no assist spent, and the hint never appears in records. Undo replays the journal truncated to just before the last human decision, dropping computer replies after it; the reopened hotseat hand is hidden again until its owner reveals it, spent assists stay spent, and a finished match cannot be reopened.

Rank labels are 9, T (ten), J, Q, K and A. H and D are hearts and diamonds. C and S are clubs and spades. Brackets mark the selected card. In hotseat play the next person takes the device before pressing `x` to see their cards. The public table shows each play as a seat number and card, such as `1:9H`. The previous trick ends with the winning seat.

## Rules

1. P4 deals first. Each player gets five cards. The next card turns face up. Starting left of the dealer, everyone can order its suit as trump or pass. If ordered, the dealer takes the upcard and discards one card face down. The dealer may discard the upcard itself.
2. After four passes, choose any of the other three suits with `a` or `d`. The dealer must choose a suit if all others pass again. Calling alone sidelines the caller's partner for the entire hand. A sidelined dealer skips the pickup and discard.
3. The first active seat left of the dealer leads. Follow the led suit if possible. The jack of trump is the right bower. The jack of the other suit of that colour is the left bower and belongs to trump for **all** purposes. With hearts as trump, a player holding only the jack of diamonds and clubs must play that jack to a heart lead, and can play any card to a diamond lead.
4. The highest trump wins, or the highest card of the led suit if no trump appears. Trump ranks right bower, left bower, ace, king, queen, ten and nine. Other suits rank ace down to nine, omitting the left bower from its printed suit. The winner leads the next trick.
5. After five tricks the calling team scores one for taking three or four, two for taking all five, or four for a lone sweep. If they take fewer than three the defenders score two. The deal rotates clockwise.

## Opponents and scores

Easy selects the first legal card and bids by a fixed seat and upcard rule. Normal counts trump cards and plays high. Hard values bowers and outside aces, tries lone bids with strong hands, protects a winning partner and spends the cheapest winning card when following. All three use their own cards and the public table. The displayed hand value is always on the Hard scale the 12+/21+ bidding thresholds describe, whatever level is selected.

Records expose the score of each partnership under both partners' seat names, plus the public `goal`, `leader` (`p1`, `p2` or `tied`), match-point `danger` flag, `grade` (`-` until the match ends), and the spent `assists`/`undos` counts. Records never contain a hand, the hint, or the feedback note. Outcome `p1` means P1 and P3 won, `p2` means P2 and P4 won. The shared score is the leading partnership's total. There are no draws.

## Saves and verification

The seed selects one of a million deterministic deal sequences, and different seeds deal different shoes. A save contains the version, seed, human count, difficulty, cursor, reveal flag and one digit per accepted decision. Nineteen deals of up to 28 decisions each cap the base save at 545 bytes. When the hint is on, a feedback note is showing, or any assist/undo budget has been spent, the save appends a fixed 6-byte `|<hint><note:2 digits><undos><assists>` suffix (at most 551 bytes), so restoring never refills a spent budget; with none of those, the save is byte-identical to the legacy form. Legacy saves restore unchanged, including the old `|<hint><note>` suffix form; out-of-range budgets/notes and non-canonical suffixes are rejected. Restore replays every choice and checks computer decisions. Invalid saves open seed zero. The handoff screen hides cards on display. This is local play, and anyone with the seed or save can reconstruct the deal.

For a quick hotseat check send `uuuxzxzxzxz` one letter at a time. All four players have passed. P1 is on the handoff screen ready to name a different trump. For a full game, bid and play your seat and press `c` after each decision to run the computer seats, until a partnership wins; then `next` (escalating after a P1+P3 win) or `rematch` deals a fresh match on the next seed. Extra play actions after the win — including `undo` and `hint` — leave the result unchanged and explain why. The Roc expectations in [Game.roc](game/Game.roc) cover the deal, bowers and suit restrictions, handoff, bidding, discards, lone hands, all scoring cases (win and lose), difficulty levels, restoration (including legacy saves and forged budgets), terminal play, the goal/DANGER line, hint privacy, capped one-shot assists, capped undo with no terminal resurrection or setup re-unlock, invalid-input feedback, verbatim button labels in any capitalisation, exact-arity rejection, setup-preserving seed-advancing restart with Next escalation, grade capping, and solo win/loss played to completion with grades.

## Platforms and build

`app.toml` (`id = "euchre-table"`, `name = "Euchre Table"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/euchre-table"`) declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:630-631` returns `wants = |_m| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), and `wasm_bundle = "web/euchre-table-web.wasm"`.

From the repository root inside the `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/euchre-table/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/euchre-table/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/euchre-table/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/euchre-table/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/euchre-table/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/euchre-table/game/main.roc   # 33 expect checks in game/Game.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app euchre-table
nix develop ./pkgs/id --command bash pkgs/id/apps/euchre-table/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/euchre-table/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/euchre-table/stdio/build.sh
```

Aliases: `[<][>]`/`left`/`right` move, `play`/`call`/`pass`/`alone`/`reveal`/`auto` words, any capitalisation of any label, legal cards marked `*`, bidding shows hand value, and `c`/`cpu` runs all computer seats to your turn.

## Host ABI & Platform Contract

`euchre-table` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `[interfaces.web]` `mode = "adapter"` on route `/euchre-table` (`wasm_bundle = "web/euchre-table-web.wasm"`).

- **`roc-world` Plaza guest (`program/main.roc` -> `Game.program` at `game/Game.roc:20-30`):** binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) to export linear `memory` and the 16 `plaza_*` Wasm32 symbols (Plaza guest ABI v1, wired to the 8-callback Roc `Program` record) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `Game.program` at `game/Game.roc:20-30`):** binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) to export an import-free Wasm32 linear-memory module with the 14 `web_*` symbols (12 required + 2 optional diagnostics) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc:12` -> `Inspect.stdio(Game.program)`):** wraps `Game.program` via `id-midway-kit` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) for the newline-delimited host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract (`game/Game.roc:630-631`):** returns `"{}"` (no host subscriptions or capability requests; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), matching `app.toml:22-23` (`purity = "pure"`, `permissions = []`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T15:03:07Z` / `2027-01-01T09:03:07-06:00` (base `2da4429b767b694e5d86818ab4bb768b87b82342`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T15:03:07Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source alignment                                                                                                                                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "euchre-table"`, `name = "Euchre Table"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`                            | Matches `records` (`game/Game.roc:633-634+`) and directory `pkgs/id/apps/euchre-table/`.                                                                                                             |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | `program/main.roc:10` binds `Game.program` (`game/Game.roc:20-30`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                                                                 |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/euchre-table"`                                                                                                             | `web/main.roc:15` binds `Game.program` with `wasm_bundle = "web/euchre-table-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.                                                |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`; `line_mode = true` | `stdio/main.roc:12` binds `Inspect.stdio(Game.program)`; `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 1,119 lines and 33 inline `expect` checks (`L751-1108`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                     | `wants =                                                                                                                                                                                             | _m  | "{}"` (`game/Game.roc:630-631`) matches zero runtime capability requests. |
