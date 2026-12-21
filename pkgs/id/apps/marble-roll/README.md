# Marble Roll

Tilt a marble (`O`) down a seeded course to the goal (`G`) before par. The course is a heightfield drawn with skewed rows for an isometric look: a winding track of floor tiles, each showing its height, that steps down from 3 to 0, with checkpoints (`C`) along the way.

W, A, S and D tilt the course up, left, down or right; a tilt stays until you change it, and up or down can combine with left or right. X levels the course. The first tilt starts the clock, one beat every 120 ms; in the terminal, enter `tick` for one beat.

Positions and speeds are whole numbers in sixteenths of a tile. Each beat the tilt adds 1 to the speed on each tilted axis, friction takes an eighth, and the speed is capped at 8. Rolling down a step is fine, but a step up or a rim (`#`) bounces the marble back at half speed, one axis at a time. Rolling off an open edge drops it back on the last checkpoint, still and level. On Normal and Hard a two-tile gap in the track is crossed by a moving platform (`=`) that waits at each end and carries the marble with it.

V before play picks the level: Easy has rims all along the track and no platform; Normal has open edges on about half the sides and a platform that waits 10 beats; Hard has no rims at all and a platform that waits 7 beats. Par is 4 beats for every tile of track.

Reaching the goal scores 1000, plus 5 for every beat under par or less 2 for every beat over, less 100 for every fall. After 600 beats the run is over. Saves hold the seed, the level and every tilt and beat, at most 900, and restore replays them.
