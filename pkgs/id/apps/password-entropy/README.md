# Password Entropy & Passphrase Estimator

Estimate how many bits of entropy a password or passphrase has, and how long trying every guess takes at a stated rate. `estimate 12 all` reads "12 characters from 94 symbols" and "Entropy: 78.7 bits", and a five-word passphrase from the 7,776-word list reads "Entropy: 64.6 bits".

## Commands and limits

Inputs are single-line and limited to 200 UTF-8 bytes (multiline input is rejected). Commands work the same on every host:

- `check <password>` measures a printable ASCII password (`0x20`–`0x7E`, 1 to 128 characters, reading raw bytes after `check` and one space or tab) by its length and character classes: `lowercase` (26), `uppercase` (26), `digits` (10), `symbols` (32), and `space` (1). The password itself is never stored, shown, or saved in a snapshot; only its length and classes are kept.
- `estimate <length> <classes...>` sizes a password of `1` to `200` characters drawn from the named classes (`lower`/`lowercase`, `upper`/`uppercase`, `digits`/`digit`, `symbols`/`symbol`, `space`, or `all`, where `all` means lower, upper, digits, and symbols = 94 symbols, excluding space).
- `phrase [3-12]` draws `3` to `12` words (default `5` when omitted) from a deterministic 64-bit xorshift generator (seed `0` uses internal state `88172645463325252`). `seed <n>` restarts the generator from a non-negative integer of 1 to 16 digits (`0` to `9999999999999999`), so anyone with the seed can draw the same words. Roll real dice for a passphrase nobody can reproduce: `dice 16655` looks up the word for five dice (`1`–`6`).
- `rate <n>` adds a custom guess rate (`1` to `1,000,000,000,000,000` guesses per second) to the two baseline rates the app always shows: `1,000` guesses a second (online) and `10,000,000,000` guesses a second (offline).
- `example` loads `estimate 12 all`, `stronger` levels up the current result (+4 characters, +1 passphrase word, dice to a 5-word passphrase, blank to 16 all-class characters), and `help` prints command usage. Commands are case-insensitive, with aliases `play`/`start` (challenge), `continue` (next), `clue` (hint), `passphrase`, `up`/`level` (stronger), `est` (estimate) and `restart`/`clear` (reset). Extra words are refused with a reason and change nothing — `reset now` does not wipe anything — and unknown commands are named, not silently ignored.
- `reset` clears the current result and any live round, but keeps the setup: seed, custom rate, generator position, score, best and round all survive, so the next passphrase continues the sequence instead of replaying an identical one. Forfeiting a live round costs the same penalty as losing it.

`snapshot` emits newline-separated commands starting with `seed <n>`, followed by any custom `rate <n>`, each `phrase <k>` drawn since seeding, and the active `estimate` or `dice` state (never a raw password). Legacy tool-mode snapshots are byte-identical to before and restore exactly as before, with no score invented. Two additive lines exist: `clear` when a reset kept the generator history but cleared the result, and a trailing checksummed `game <score> <best> <round> <phase> <moves> <check>` line once a challenge has been played; a hand-edited game line fails its checksum and the whole snapshot falls back to `init(0)`, as does any other invalid snapshot.

Entropy assumes every character or word was picked at random, so a password a person makes up is usually much weaker than its figure. Times are for trying every guess, in Julian years of 365.25 days. The app computes in whole numbers with 30 fractional bits, so every host gives the same figures.

The word list is the [EFF large wordlist](https://www.eff.org/dice) by the Electronic Frontier Foundation, under [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/), copied from the fleet crate's copy in `pkgs/fleet/crates/fleet/src/generate/eff_large_wordlist.txt`.

## Platforms and manifest

Declared in `app.toml` (`id = "password-entropy"`, `version = "0.1.0"`, web adapter route `/password-entropy`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/password-entropy-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`; no network requests)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Arcade pass (2026-12-24, lanes TE + WN/FJ)

Every tool result carries a grade verdict against an 80-bit goal
(DANGER weak / fair / strong / excellent), and the view declares a
state-valid `Buttons: [...]` row whose lowercase labels are exactly the
commands they send — the same commands the text box and terminal accept,
case-insensitively, with the aliases listed above. The stdio view shows
the same verdict and buttons.

`challenge` starts a scored round: land a result inside a bit window
before the move budget runs out. The window climbs 15 bits a round,
narrows as rounds rise, and the budget shrinks, so later rounds are not
the first replayed. `estimate`, `check`, `phrase`, `dice`, `example` and
`stronger` each spend a move; invalid input spends nothing and says why.
Exact entropy and crack times are hidden during a live round (only
below/above the window is shown) and revealed when the round ends, so
overshooting the window is a wasted move rather than a free win. Winning
scores for the round, moves to spare and closeness to the top of the
window, and advances to the next round; losing costs points (floored at
zero) and `next` retries the same round — neither ending is a dead end,
and result commands are refused until `next` or `reset`. `hint` costs
15 points and is refused when the score cannot pay it, so it is never
free and there is no undo to refund it. `seed` is locked during a round
so a passphrase cannot be rerolled, and reset keeps score, round and
generator position, so neither reset nor reseeding can farm a round.
