# Loomdeep Realms

Extend Loomdeep with worlds where players can arrive and leave independently. Retain the original local solo and duel contracts and their L1 checkpoints. A separate Roc program reuses the workers, corruption rules, projects, seasons and food accounting.

## Boundaries

A realm is a 4096 by 4096 torus. Only occupied sites have stored state. Terrain is computed from the sector and realm number. Signed-in players can found a hall, navigate, send supplies and link to nearby memory. A fixed roster of 128 stable seats per world keeps simultaneous decisions bounded. Sixteen numbered worlds can run independently. A defeated hall rebuilds with its owner and permanent progression intact.

The server owns the clock and identity mapping. Time accrues at one game day per five real minutes and advances in bounded batches on access. No alarms run for idle rooms. Advances never skip a day or require every player to answer. A delayed order must wait until the world reaches the present. Persist a current, versioned checkpoint with the clock and seat decisions in one transaction. A cold start must refuse an incompatible checkpoint instead of silently overwriting it. The public response exposes numeric seats and game data only.

## Verification

**Verified when** the same Wasm replays identically after a cold load, the world clock survives extended absence and simultaneous readers, each of 128 accounts can claim and control its own seat, stale orders cannot spend twice, and the original games still run. Test the hosted API in workerd and inspect mobile navigation. Report measured execution times and save sizes separately from theoretical capacity.
