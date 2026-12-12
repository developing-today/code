# Pig Picnic

Two people share one set of controls. Pack 30 points before your picnic rival. The die starts unrolled, shown as zero in text.

## Play

- Press `x` to roll. Two through six add that many treats to your basket. A one loses the entire basket and passes play to the other person.
- Press `z` to pack a nonempty basket into your permanent score and pass play.
- Use `reset` to restart the match with the same dice sequence.

When your score plus your basket reaches 30, the basket packs automatically and you win immediately. Roll 60 ends the picnic even if neither player reached 30. A one still empties the basket on that roll. Otherwise the active player packs it. The higher score wins, with equal scores recorded as a draw.

## Seed-zero route

Send `xxxxzxxxzxzxxxx` one letter at a time.

| Player | Keys | Rolls | Packed total |
| --- | --- | --- | --- |
| P1 | `xxxxz` | 2, 5, 3, 5 | 15 |
| P2 | `xxxz` | 5, 2, 6 | 13 |
| P1 | `xz` | 4 | 19 |
| P2 | `x` | 1 | 13 |
| P1 | `xxx` | 2, 5, 4 | 30 |

P1 wins on roll 12. For a quick look at a lost basket, start at seed 2453 and press `x` twice.

## Portability

This is local hotseat play. The game tracks whose turn it is, and both people can use the same device. There are no network seats or timers. Seed values repeat every 6,000 starting positions. P1 saves contain a version, seed and accepted commands. The 60-roll limit and one pack per successful roll bound the save to 126 bytes. Restore checks the replay against the original save and falls back to seed zero on malformed data.
