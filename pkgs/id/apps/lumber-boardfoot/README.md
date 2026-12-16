# Lumber Board-Foot

Work out board feet and cost for lumber, and how many deck boards cover a width. A nominal 2×6 that is 8 feet long is 2 × 6 × 8 / 12 = 8 board feet; ten of them at $4.50 a board foot cost $360.00. A 4 m by 3 m deck of 140 mm boards with 5 mm gaps takes 21 boards, 84 m of decking, and the boards cover 3.04 m, so 40 mm comes off the last one.

Enter `board 2 6 8` on the line-based host, or `board 2 6 8 10 4.50` to add a count and a price per board foot. Enter `deck 4 3 140 5` for a deck: its length and width in metres, then the board width and the gap in whole millimetres. The `example`, `help` and `reset` commands work across hosts.

Board thickness runs from 0.01 to 24 inches, width from 0.01 to 48 inches, length from 0.01 to 100 feet, the count from 1 to 10000 and the price from $0.01 to $1000. Deck sides run from 0.01 to 999.99 metres, boards from 1 to 1000 mm and gaps from 0 to 100 mm. Boards run along the deck's length, and the count is the fewest boards whose faces and gaps reach the width. All arithmetic is in integers; board feet round half up to the hundredth and the cost is that total times the price, rounded to the cent. It makes no network requests.
