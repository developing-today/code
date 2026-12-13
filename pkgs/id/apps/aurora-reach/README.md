# Aurora Reach

Sail from lighthouse to lighthouse and keep a chain of perfect crossings. The world wraps after 4,096 cells on each axis. Every 64-cell square has 16 lights, spaced 16 cells apart. The voyage works offline, including the score, destination, next direction, and the last three ports.

- Use `w`, `a`, `s`, `d` to sail north, west, south or east one cell.
- Start at (4, 8). Go east four times to deliver your first light. It earns 125 points. Your next light is at (24, 8).
- Earn 100 points per destination. Match the shortest route to earn an extra 25 points per consecutive perfect trip, up to 100 extra. Every eighth delivery adds another 100. Every fifth destination opens a longer crossing.
- Use `sail 72 72` to travel to another crew. Coordinates range from 0 to 4095. Travel keeps points and deliveries, starts a new leg and clears the chain. Travel itself never earns points.
- Use `reset` for a new voyage.

Each browser, Plaza and terminal instance runs the same pure Roc rules. `records` includes your position, heading (north is zero, then clockwise), sector, destination, route statistics, and the lighthouse index in row order (16 when at sea). Your personal course is independent of the cooperative lights visible in the [shared world](https://id-launchpad.developing-today.workers.dev/try/reach/).

The `AR1` checkpoint contains only the current leg, counters and three port IDs. It is bounded to 128 bytes and never includes remote identities or network traffic. Personal scores are for play, with no proof of authorship. The counters saturate at one billion deliveries or steps per leg and 300 billion points.

Run `roc test apps/aurora-reach/program/main.roc` from `pkgs/id` on Fleet. After `bash apps/aurora-reach/web/build.sh`, run `node apps/aurora-reach/test-web.mjs` for generated routes, cross-instance restores, malformed inputs and seam crossings.
