# River Crossing

Hop your frog (`Y`) from the bottom bank across three lanes of traffic, rest on the middle bank, then ride logs (`=`) and turtles (`o`) over the river into one of the three bays (`_`) on the far bank. Fill all three bays to win.

WASD hops one square. Every lane slides one column every few beats, cars (`C`) on the road and logs and turtles on the river. While you stand on a log or turtle you ride with it. Turtles dive for three beats in every twelve. Water, a diving turtle, a car, riding off the edge, a hedge (`#`), a filled bay (`@`) or letting a life's 40-beat clock run out costs one of three lives. V before play picks Easy (slower lanes), Normal or Hard (faster lanes).

Each new row reached on a crossing earns 10 points. A bay earns 50 plus 2 per beat left on the clock, and 150 more if the bonus fly (`!`) is in it. The fly moves to another bay every 20 beats. Winning adds 100 per life left. Lane positions, dives and the fly are pure functions of the beat count and the seed, so the same inputs always replay the same way. Saves replay at most 600 inputs, beats included. Your first hop starts the clock; in the terminal, enter `tick` for one beat.
