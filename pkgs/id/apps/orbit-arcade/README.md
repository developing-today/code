# Gravity Gunner

An orbital shooter with no direct steering. Three rings circle a central mass, each split into 24 sectors, and everything on a ring orbits with it: ring 1 moves three sectors a beat, ring 2 two and ring 3 one. Destroy all six satellites (`o`) within 100 beats.

W burns outward and S burns inward, moving your ship (`A`) to the next ring at the same sector for one unit of fuel out of 12. Because inner rings run faster, changing rings is how you catch up with a satellite or let it come round to you. X fires a shot (`-`) that follows your ring at four sectors a beat for four beats, so it curves with the orbit. Only one shot flies at a time.

Debris (`*`) orbits the wrong way, one sector a beat. A shot clears it; meeting it costs one of three hull points. V before play picks Easy, Normal or Hard with one, two or three pieces of debris.

Each satellite earns 100 points and each piece of debris cleared earns 20. A win adds 200, 2 per unused beat, 10 per unit of fuel left and 50 per hull point. Your first input starts the clock. Every beat runs four fixed sub-steps, so the same seed and inputs always replay the same way, and saves replay at most 400 inputs, beats included. In the terminal, enter `tick` for one beat.
