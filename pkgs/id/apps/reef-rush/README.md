# Reef Rush

A deterministic, integer-state simulation core for schooling agents around a shrinking reef. The first slice provides a pure Roc game package with seeded initialization, explicit manual stepping, replay, a deterministic state checksum, and a neighborhood-steering oracle.

- Pure game core: `game/Game.roc`
- Package entry: `game/main.roc`
- Correctness oracle: sampled steering results for selected agents in a seeded 4096-agent state are compared against an independent all-pairs neighborhood scan.

This slice establishes simulation correctness only. A registered playable app/manifest, compiled hosts, performance measurements, touch controls, 360 px verification, and Fleet host checks remain later acceptance. The other seven games in #23605 are independent and not included.
