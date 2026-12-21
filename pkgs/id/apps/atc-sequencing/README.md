# Tower Control

A deterministic air-traffic sequencing puzzle. Plane schedules are seeded; each `time.tick` advances fuel burn by one fixed step. Assign one aircraft to the runway, hold others in the pattern, and respect the two-tick runway separation. No real-world air-traffic data or wall clock is used by the simulation.

The pure game model is shared by the `roc-world`, `roc-web-wasm`, and `roc-stdio` adapters. Saves contain the seed and accepted action/tick tape; restore replays that tape and accepts only a canonical snapshot.

## Play

- `A`, `B`, `C`: assign the matching plane to land when it has arrived and the runway is clear.
- Wait for the clock between landings; each host tick burns one fuel unit and the host advances one deterministic tick at a time.
- `reset`: restart the same seeded schedule.

The seed-zero example lands the low-fuel plane first, waits for runway separation, and verifies the complete replay after a mid-game save/restore.

## Test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/atc-sequencing/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/atc-sequencing/stdio/build.sh
```
