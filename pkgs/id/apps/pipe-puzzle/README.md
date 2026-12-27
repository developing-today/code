# Pipe Puzzle

Turn pipe tiles on a 7 by 5 grid so water from the source (the `>` on the left edge) reaches the drain (the `>` on the right edge). Each seed first lays a route of straights and corners from source to drain, then fills the other squares and turns every tile at random, so every grid can be solved by rotation alone.

WASD moves the cursor `[ ]`. X turns the tile under it a quarter turn clockwise. Crosses never need turning, and a square the water has filled is locked. The water front is shown as `( )`.

Your first move starts the clock. The water waits eight beats, then enters one square every four beats on Easy, three on Normal or two on Hard. V before play picks the level. F pours one square at once. Water that meets a closed side, a filled square, or the grid edge anywhere but the drain ends the run.

Each filled square earns 10 points. Reaching the drain adds 200 plus 5 for every square you poured early. Saves replay at most 600 inputs, beats included. Reset returns to Normal with the same seed. In the terminal, enter `tick` for one beat.
