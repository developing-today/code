# Summit Dice

Reach three peaks before nightfall. Each of six numbered trails needs three steps. You have twelve pitches and two ropes. A fresh pair of dice shows which trails you can climb on this pitch.

## Play

- Press `a` to take the left die or `d` to take the right. Its number identifies the trail. Climb one step there.
- On doubles, either choice climbs two steps on that trail.
- Press `x` on two different dice to spend a rope and climb one step on each trail in a single pitch.
- Use `reset` to restart with the same pairs.

Every climb spends a pitch. Steps beyond a summit are lost. If the dice both point to finished trails, choose either die to advance to the next pitch. A rope cannot be spent on doubles. The third summit counts even if you reach it on the final pitch.

Each step earns one point and each summit adds five. On success, each unused pitch adds another two. A split climb can even finish two peaks at once.

## Seed-zero route

Send `xdxdadaadd` one letter per input. The first three pitches use both ropes to finish trail 5 and put two steps on trail 2. Take two steps on trail 4, then finish trail 2. Use the remaining pitches to finish trail 1. The double five on pitch nine costs a pitch with no progress.

The result is `summited` with eleven steps, three peaks and two unused pitches for 30 points. Finishing twelve pitches short of the goal gives `nightfall`.

## Portability

This solo game has no timer or network seats. Seeds repeat every 6,000 starting positions. The M1 save stores the seed and up to twelve committed choices in at most 18 bytes. Loading replays the choices and checks the exact encoding. Bad data restarts at seed zero.
