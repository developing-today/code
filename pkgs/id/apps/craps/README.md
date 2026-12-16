# Roc Craps world

A one-player Craps world program for `id`, sharing the platform in
`../../examples/roc-world`. It is played with play chips only: the player
starts with 100 chips and plays until they have doubled them to 200 or lost
them all. Each round the player puts 10 chips on the pass line or on don't
pass, then rolls two dice.

The first roll of a round is the come-out roll. Pass wins on 7 or 11 and
loses on 2, 3 or 12; don't pass wins on 2 or 3, loses on 7 or 11, and stands
off on 12. Any other total becomes the point, and the player rolls again
until the point comes back (pass wins) or a 7 does (don't pass wins).

Inputs are `pass` or `dont` to bet, `roll`, and `reset`. Click-classified
primary pointer `release`s on row 1 work too: on `[pass]`, `[don't]` or
`[roll]`.

It is the starter library's Craps witness for seeded randomness (#21553): the
dice come from a xorshift generator seeded by the host and kept in the state,
so a replayed journal or a restored snapshot rolls exactly the same dice on
every peer.

Records are published as JSON: the last roll, the bank, the bet, the point,
the wins and losses, and an `app_result` block of kind `score`. A snapshot is
fixed width: the bet, the point, the dice, the bank, the tallies, how the last
round ended, then the generator state and the seed. One that play could not
leave (a point with no bet, a bank off the 10-chip steps or past 200, or a bet
after the game ended) restores a new game.

## Build and test

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
roc test main.roc
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.
