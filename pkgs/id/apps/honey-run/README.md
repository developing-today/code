# Honey Run

Fly a worker bee through a meadow before dusk. Bring at least 10 honey to the moving hive within 48 beats.

- **W A S D** move one cell. **X** hovers. The bee also hovers when no new command arrives.
- Land on fresh flowers (*) to collect 1, then 2, then 3 pollen and so on. Four flowers yield 10. Leaving and revisiting any picked bloom (-) breaks the chain and empties your load. Hovering in place is safe.
- The wasps (!) move one cell per beat. Sharing their landing cell drops your load. Banked honey stays safe.
- Meet the hive (H) anywhere on the rail. It shifts every other beat. You can wait for it. Docking (@) banks all pollen as honey and refreshes the flowers.

Each honey scores 10 points. A successful harvest also scores one point per unused beat. Odd seeds reverse the patrols and hive travel.

The first command starts the clock at 460 ms per beat. The latest command wins. Send **tick** manually on a line host or **reset** to replay the same meadow. In this solo seed-zero route a period means one tick.

`w.d.d.w.w.a.a.w.w....` finishes in 12 beats with 10 honey and 136 points. The H1 checkpoint stores the course, pending command and up to 48 beats.
