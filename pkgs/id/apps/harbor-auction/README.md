# Harbor Auction

Four players start with matching hands of ranks 1 through 13. Ten, jack,
queen and king appear as T, J, Q and K. A shuffled prize deck reveals a
new cargo value each round. Bid a rank face down and spend it permanently.
The highest bidder wins the entire pot. Tied high bids carry the pot
forward and tied cargo on the final round goes unclaimed. Highest prize
total wins, with joint leaders drawing.

- **U** sets 1–4 local humans before the first bid. CPUs fill empty seats.
  **V** cycles difficulty. Easy picks a remaining rank at random, normal
  bids near the prize, and hard considers the pot and rivals' public
  remaining ranks. No CPU can inspect other bids in the current round.
- Pass the device, then **X** reveals the hand in shared play.
  Select with **A/D** and seal your bid with **X**. Only after P4 bids
  does the table show all four ranks and the result.
- **B** automates a human bid. **C** advances a CPU manually when needed.
  **reset** returns to the opening deal.

The deterministic seed and replay contain private choices. The hand
cover is for trusted pass-and-play, not cryptographic secrecy.
