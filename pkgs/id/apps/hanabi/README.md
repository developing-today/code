# Hanabi

A deterministic hidden-information deal foundation for Plaza. Seats `p0` through `p4` may join (2–5 seats); each receives five cards with 2–3 seats and four with 4–5 seats. Select the viewer with `as pN`. The projection shows every other seat's hand and replaces the selected viewer's hand with a card count. `as spectator` is read-only and sees the hands.

The current slice covers the seeded deal, inverse per-viewer projection, and validated color/rank clues to another seat. Legal clues must match at least one card in the target hand and consume one of eight clue tokens; clue-token counts survive snapshots. Plays, discards, fuses, score, and the shared journal are follow-up slices.

From `pkgs/id`, in the Roc toolchain environment:

```sh
roc test apps/hanabi/program/main.roc
```
