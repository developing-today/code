# Set Daily

A daily-style Set puzzle: 12 cards are dealt, each varying in shape, count, colour and shading. A set is three cards where every attribute is either all the same or all different across the three cards. The deal always contains exactly 6 sets — find them all.

## Play

- The board lists the 12 cards by position (0–11). Each card code reads count, shape, colour, shading: for example `2ORF` is count 2, shape O, colour R, shading F — shapes are O (oval), W (squiggle/wave) and D (diamond); colours are R (red), G (green) and P (purple); shadings are F (filled), H (hatched) and E (empty/open).
- Send three positions such as `0 4 7` to call those cards a set. A correct call is recorded; a wrong call, a repeated set, or a malformed call changes nothing on the board.
- `reset` deals the same seed again.

## Deals and saves

Deals are seeded: the deck is shuffled with a seeded xorshift generator and deals are drawn until one contains exactly 6 sets, so the same seed always deals the same board with the same 6 sets. There is no hidden information. The save stores the seed, the board as two-digit decimal card ids, the found set keys and the last outcome; loading validates the encoding, that the board holds 12 distinct cards with exactly 6 sets, and the exact snapshot text, and bad data restarts with a fresh deal for seed 0.
