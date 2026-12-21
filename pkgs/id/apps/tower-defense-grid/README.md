# Tower Defense

Hold an 11 by 7 grid against six waves of walkers. Walkers enter at the left gate (`>`) on the middle row and take the shortest open route (`:`) to the right gate. Each one that gets through costs a life. Lose every life and the run is over; hold all six waves to win.

WASD moves the cursor (`+`). X builds a tower for 10 gold on open ground, or raises the tower under the cursor: level 2 costs 10 more and level 3 costs 20 more. F sends the next wave. Rocks (`^`) and towers block squares, so every build recomputes the walkers' route. A build that would wall off the exit or trap a walker is refused.

| Level | Damage | Fires | Range |
| ----- | ------ | ----- | ----- |
| 1 | 1 | every other beat | 1 square |
| 2 | 1 | every beat | 1 square |
| 3 | 2 | every beat | 2 squares |

Each tower aims at the walker in reach that is closest to the exit. Wave N has 3 + N walkers, one every two beats, and walkers step every two beats. A kill pays 3 gold and clearing a wave pays 5 + N. You start with 30 gold and 10 lives. V before play picks Easy (walkers have fewer hit points and step every three beats), Normal or Hard (5 lives).

The score is 10 per kill, plus 20 per life left and the gold left over on a win. The rocks come from the seed and every rule is deterministic, so the same inputs always replay the same way. Saves replay at most 900 inputs, beats included. In the terminal, enter `tick` for one beat while a wave is running.
