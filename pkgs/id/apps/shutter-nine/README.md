# Shutter Nine

Shut the nine numbered tiles for 45 points. Every closed number adds its face value to the score. If no subset of the remaining tiles can make your next roll, the game ends with the points already earned.

## Play

- Use `a` and `d` to move left and right. The cursor wraps around.
- Use `x` to pick or unpick the highlighted open tile. A plus marks each pick. A hash marks each closed tile.
- Use `z` to shut the picked tiles. They must add up to exactly the displayed target. Then the cursor returns to tile 1 and the next roll appears.
- Use `reset` to restart the same dice sequence.

The box starts with two dice. Once 7, 8 and 9 are all shut, each new roll uses just one die. A dash takes the place of the second die. Some sequences cannot close the entire box. Aim to keep small tiles available for the last few rolls.

## Seed-zero route

Send one letter per input.

| Keys | Tiles shut | Next target |
| --- | --- | --- |
| `aaaxz` | 7 | 8 |
| `aaxz` | 8 | 7 |
| `dxdddxz` | 2 and 5 | 10 |
| `dddxddxz` | 4 and 6 | 3 |
| `ddxz` | 3 | 9 |
| `axz` | 9 | 3 |

Only tile 1 remains. The result is `blocked` with 44 points in six turns. Shutting every tile gives `won`.

## Portability

This solo game needs no clock or network. Seed values repeat every 6,000 starting positions. The S1 save records the seed, the sets already shut, the cursor and pending picks in at most 37 bytes. Restoring replays each set and checks its encoding. Malformed saves restart at seed zero.
