# Fleet Five

Bring home at least 14 cargo points across three voyages. Each ship needs a 6, a 5 and a 4 for the ship, captain and crew. Collect them in any order. The other two dice score their sum as cargo, including any duplicate sixes, fives or fours.

## Play

- The first roll of each voyage is automatic. Use `a` and `d` to move the cursor among the five dice.
- Use `x` to hold a die or release it. Holds persist until you release them or the voyage ends.
- Use `z` to reroll every free die, from left to right. At least one must be free. The third roll settles automatically.
- Use `b` to bank a complete ship early. The next voyage starts with a fresh hand.
- Use `reset` to play the same starting seed again.

A plus beside a role means the current hand includes it. You can still lose that die on a reroll unless you hold it. Missing any role at settlement scores zero for the voyage. The previous hand and its cargo stay visible when the next voyage opens.

## Seed-zero route

Send one key at a time. Each row begins with the cursor on the first die.

| Voyage | Keys | Final hand | Cargo |
| --- | --- | --- | --- |
| 1 | `dxzb` | 2, 5, 6, 4, 1 | 3 |
| 2 | `dxdxzz` | 1, 5, 4, 6, 3 | 4 |
| 3 | `ddxdxzdxz` | 6, 4, 4, 4, 5 | 8 |

All three ships arrive for 15 cargo and the outcome `delivered`. A final total below 14 gives `short`.

## Portability

This solo game needs no clock or network. Seed values repeat every 6,000 starting positions. A held die consumes no draw, so different holds change the dice available later. The F1 save records the seed, up to six reroll or bank actions, the cursor and the current holds in at most 28 bytes. Loading replays and checks the exact encoding. A malformed save restarts at seed zero.
