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
