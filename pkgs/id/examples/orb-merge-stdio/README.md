# Orb Merge terminal play

Drop orbs into the bin at a horizontal position between 0 and 800. Matching
touching tiers fuse into a larger orb. Aim for tier A and avoid topping out.

- `drop 200` places the next orb at column 200.
- `next` shows three upcoming tiers without taking a turn.
- `orbs` shows exact tier and center coordinates under the ASCII bin.
- `seed 2` starts a reproducible run, and `restart` uses the same seed.

The bin is a discrete vertical-drop puzzle, not a real-time rigid-body
simulator. Builds and replay checks run through Fleet. In the pinned Roc
shell, the focused command is `cd ../id/examples/orb-merge-stdio &&
bash build.sh && python3 -B smoke.py ./orb-merge`.

`save` prints an `OM1` local practice token. `load <token>` replays only the
seed and accepted drop columns; it never trusts an external score or layout.
The optional final blocked drop is revalidated. `undo` first clears a top-out
or otherwise rewinds one accepted drop, including after a successful load.
Bad tokens leave the current state and undo history intact.

Use `scout <column>` to test the next drop without committing it. It
reports whether the orb would land, merge and earn points, or top out.
Scouting does not consume the next orb, change the score or board, or
write to OM1 checkpoints.
