# Horde Survival

Stay alive for 480 beats while monsters pour into a 24 by 12 arena. W, A, S and D set the way you walk (`@`), one cell a beat, and X stops. Bats (`b`) come in from the edges from the start; zombies (`z`, 3 hit points) join at beat 120 and brutes (`B`, 6) at beat 300. Every monster walks straight at you, and one that reaches you bites for 1 hit point. You start with 10.

You never attack by hand. The wand hits the nearest monster within six steps, faster and harder as it levels. The whip hits everything next to you every third beat, and garlic stings everything within its level in steps every second beat. Slain monsters leave gems (`*`) worth 1, 2 or 3; gems within the magnet's reach roll toward you. Each level takes five times your level in gems. A level up pauses the game and offers three upgrades: a weapon level (up to 5), a heart (3 more hit points, healed) or a stronger magnet. Keys 1, 2 and 3 pick one.

Monsters come faster every 80 beats and in bigger groups every 160. Spawns, monster kinds and the upgrade offers all come from one stream seeded by the run, so the same seed and keys always replay the same run. The first key starts the beat, one every 250 ms; in the terminal, enter `tick` for one beat. Saves replay at most 3,000 inputs, beats included.
