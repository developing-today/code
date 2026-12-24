# Missile Command

A real-time arcade defence of six cities (`C`) and three silos (`A`) on the ground row of a 25 by 14 sky. Warheads (`v`) fall from the top toward a city or silo, and you stop them with interceptors.

Move the crosshair (`+`) with W, A, S and D and launch from the left, middle or right silo with J, K or L, or from the nearest silo with stock with F. Each interceptor (`^`) flies two cells a beat and bursts where the crosshair stood. Its cloud (`*`) grows from radius 1 to 2 and back over four beats. Every warhead caught in a cloud is destroyed for 25 points and bursts in a smaller cloud of its own for two beats, so one well-placed shot can set off a chain.

| Wave | Warheads | Launch gap | Fall speed      |
| ---: | -------: | ---------: | --------------- |
|    1 |        8 |    7 beats | 1 row / 4 beats |
|    2 |       10 |    6 beats | 1 row / 3 beats |
|    3 |       12 |    5 beats | 1 row / 2 beats |
|    4 |       14 |    4 beats | 1 row / 2 beats |
|    5 |       16 |    3 beats | 1 row / 2 beats |

From the second wave about one warhead in four is a MIRV (`V`). On row 5 it splits, sending two more warheads at targets of their own. A warhead that lands destroys the city or silo it was aimed at, and a destroyed silo loses its stock for the rest of the wave.

A wave ends when the sky is clear: each surviving city scores 100 and each unspent interceptor 5, then the silos are rebuilt and restocked with 10 each. Losing every city ends the game; surviving the fifth wave wins.

Where each warhead starts, what it aims at, which ones split and where their children go all come from one stream seeded by the run, so the same seed and keys always replay the same game. The first key starts the beat, one every 200 ms; in the terminal, enter `tick` for one beat. Saves replay at most 8,000 inputs, beats included.
