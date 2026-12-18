# Twelve Bridges

A two-player hotseat duel. Both players share one screen and take turns.

Nine islands sit in a three by three grid, joined by twelve bridges painted red (`r`), gold (`g`) or teal (`t`). Player A starts top left and player B bottom right.

- Each turn the mover draws a colour card from a shared, seeded deck of twelve.
- The mover must cross a bridge of the drawn colour when one leads from their island. With none, any bridge will do.
- Nobody may cross onto the rival's island.
- The crossed bridge burns behind the mover.

Before each draw the mover is checked. A player with no bridge left to cross is trapped and loses at once, before the next card is drawn. Every crossing burns a bridge, so a game lasts at most twelve crossings.

A and D pick among the bridges that may be crossed, shown in brackets, and X crosses it. Saves hold the seed, the cursor and one letter per crossed bridge, and restore replays and checks every crossing.
