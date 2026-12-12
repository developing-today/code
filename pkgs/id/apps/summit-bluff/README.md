# Summit Bluff

A pass-and-play version of Liar's Dice. Four seats get three dice each.
**U** sets 1–4 local humans and **V** cycles difficulty before the opening
bid. In shared play, pass the device before pressing **X** to see your cup.

1. A bid claims there are at least the stated number of dice showing
   that face across all cups. Ones are ordinary. **A/D** step through
   higher bids, **W/S** jump six steps and **X** commits a bid.
   Three twos beat three ones. Four ones beat three sixes.
2. Instead of raising, press **Z** to challenge the previous bid.
   The bidder loses one die if the count falls short. Otherwise the
   challenger loses a die. The table reports the count after each call.
3. Reroll after each challenge. The loser opens, or the next surviving
   player opens if the loser is out. Last player with dice wins.

**B** plays one decision automatically. **C** advances a CPU in manual
hosts. Easy makes small raises, normal considers its own dice and the
number of unseen dice, and hard compares support for all six faces.
Bots receive no information about other cups. **reset** restarts.

The deterministic replay contains enough information to reproduce
every roll. The cover screen is intended for trusted local games.
