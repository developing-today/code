# Rain Diver

Descend 30 rows of a clock tower before rising water seals the exit on beat 24. Bring at least one gust to cushion the landing.

| Key | Movement on the next beat |
| --- | --- |
| A / D | Move one lane left or right and drop one row |
| W | Drift down one row, also the default |
| S | Dive straight down two rows |
| X | Spend a gust to cross three rows, including solid grates |

Collect updrafts (^) to carry up to three gusts. Empty tanks make **X** a drift. A grate (#) stops an unprotected dive even on the first of two rows. You can steer through the openings instead. Odd seeds mirror the shaft. The diver is **v**, or **V** on a gust.

Each row scores 10 points. Each collected gust adds 10 and each remaining gust adds 25. Landing safely awards five more points per beat left. The water wins a tie.

This is a solo game. The latest command is applied on each 510 ms beat. The first command starts the clock. Use **tick** on line hosts and **reset** to restart. The R1 checkpoint stores up to 24 completed beats and any queued command.

The seed-zero route `s.s.s.x.s.s.s.x.s.s.x.s.s.s.` uses a period for each tick. It collects four gusts and spends three to land on beat 14 with 415 points.
