# Centipede Trail

Shoot a ten-segment centipede as it winds down a field of mushrooms. You (`@`) move in the bottom four rows and cannot walk through mushrooms. W, A, S and D choose a step and X a shot for the next beat, and the last key before a beat counts. On each beat you act first, then your shot, then the centipede, then the visitors.

One shot (`|`) can be in the air, and it climbs three cells a beat. It takes a mushroom down a step (`M`, `m`, then `,`), or kills a segment, which turns into a fresh mushroom; the segment behind it becomes the head (`O`) of a new centipede. Every segment moves on its own: along its row, or, when the edge or a mushroom is in the way, down a row (or back up once it has reached the bottom) with its heading reversed. A segment that meets a poisoned mushroom (`P`) dives straight to the bottom row.

Visitors keep their own clocks. A flea (`F`) drops down a seeded column every 40 beats and may leave mushrooms behind. A spider (`S`) zigzags across your rows every 30 beats, eating mushrooms. A scorpion (`Z`) crosses a seeded upper row every 70 beats and poisons the mushrooms it passes. Touching a segment, the flea or the spider ends the run, as does reaching beat 600; clearing every segment wins.

The centipede moves every second beat on Easy, two beats in three on Normal and every beat on Hard; V before play picks the level. The field and every visitor's path come from a stream seeded by the run, so the same inputs always replay the same game. Heads are worth 100, body segments 10, a cleared mushroom 1, the flea 200, the spider 300 and the scorpion 1000, and clearing the centipede adds 500. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 1000 inputs, beats included.
