# Lantern Karts

Two drivers share one keyboard or touch screen. Race three laps of a 24-row festival circuit. Both start when either accelerates. The two views scroll independently. The same track lies ahead for each driver, and a kart one row behind its rival in the same lane earns one charge by drafting. Karts can pass through each other. The first to reach 72 wins, with simultaneous finishes scored as draws.

| Driver | High gear | Low gear | Steer | Boost |
| --- | --- | --- | --- | --- |
| A | w | s | a / d | x |
| B | i | k | j / l | m |

High gear advances two rows per tick, low gear one. Steering moves one lane before advancing. An asterisk grants one charge up to three. A boost spends one charge to cross two extra rows. Every intervening tile counts.

- Avoid **#**. Cross **~** in low gear without boost, or take the marked inside lane at either speed.
- A skid stops the kart on that tile and costs the following tick. You can steer during recovery.
- **=** marks a lap line. The panels show lap, total distance, gear (**!** for skid) and charges (**+** when boost is armed).
- Send **reset** to return to the grid. When running, the game requests `time.tick:300`. Line hosts may step manually with **tick**.

For a quick race, send **w** and **i** then advance 45 ticks. Staying in the centre lane gives a draw. Instead, steer A right before the first tick and use **x** before the second to pull two rows ahead. This is local multiplayer. No network seat ownership is implied.
