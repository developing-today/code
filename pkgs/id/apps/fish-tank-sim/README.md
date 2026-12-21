# Fish Tank

Keep a small aquarium healthy for eight days of 30 beats each. The tank is 20 columns of water seven rows deep over a sandy floor.

Fish swim back and forth (`>` or `<`) and drift toward the middle of the school. Every beat they get a little hungrier; a hungry fish (`}`, hunger 40 or more) swims straight to the nearest food pellet (`*`), and eating one eases its hunger by 40. A fish that reaches hunger 100 starves.

Fish dirty the water on a fixed schedule, uneaten pellets rot after 20 beats on the sand, and a starved fish fouls the water more. Plants (their height shows in the sand) grow every 15 beats while the water has some nutrients, up to height 5, and every 10 beats they clean the water by a third of their total height. Water at 80% dirt or more stresses the fish so they get hungry three times as fast. Every 40 beats, if the water is under 40% dirt and at least two fish are well fed, a fry is born next to one of them.

A and D move the feeder (`v`). F drops a pellet (at most 6 in the water), G plants a weed on the sand below the feeder (at most 8 plants), and C changes some water, taking 30 off the dirt, three times a game. P starts or pauses the clock, one beat every 250 ms, and N steps a beat while paused; in the terminal, enter `tick` for one beat.

V before play picks the level: Easy starts with 4 fish that dirty the water every 12 beats, Normal 6 fish every 10 beats and Hard 8 fish every 8 beats. The tank ends after 240 beats, or sooner if every fish is gone. It scores 100 for each fish, 50 for each fry born, 10 for each plant level and a point for each percent of clean water. Saves hold the seed, the level and every accepted input, beats included, at most 900, and restore replays them.
