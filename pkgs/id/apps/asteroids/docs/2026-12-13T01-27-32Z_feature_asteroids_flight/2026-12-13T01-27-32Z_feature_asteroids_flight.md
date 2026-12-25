# Asteroids flight and collision model

The old fire command selected the largest object in the arena without checking
its position. Replace that shortcut with a simulation in the shared Roc game.
The host advances fixed steps every 33 ms and supplies key presses. Rendering
and input use the same records on the web and in Android's bundled edition.

Projectiles inherit ship velocity and expire. Test each against the relative
motion of the nearest wrapped copy of each rock, selecting the first contact.
A volley can only hit each original rock once. Fragments become targets on
the next tick. The ship uses the same collision rule. All geometry uses
integers so a replay or checkpoint restores the same score and motion.

**Verified when** the Roc expectations show that a sideways shot misses,
a direct shot splits its target, a fast shot cannot tunnel through a small rock,
wrapping and respawn work, and a checkpoint resumes an in-flight shot. The
browser scenario must also show continuous movement and aim-dependent results.
