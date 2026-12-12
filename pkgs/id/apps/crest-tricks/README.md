# Crest Tricks

Two heralds play eight tricks with the jacks, queens, kings and aces of all four suits. You start. Use `a` and `d` to choose a card and `x` to play. `reset` restores the original deal.

Hearts H are always trump. D, C and S mean diamonds, clubs and spades. When replying, follow the lead's suit if you hold it. Otherwise any card is allowed. A higher card of the same suit wins. A heart beats any other suit. The winner gets one point and leads next. Five points guarantees victory, four each is a draw.

The solo rival plays the first winning legal reply it holds, or its first legal card when it cannot win. It leads its first remaining card. The table shows both cards from the previous trick beside the current lead. A blank lead means you open the trick.

The low six seed bits select the teaching deal or a shuffled pack. In seed zero `xxxxxxxx` wins 6 to 2. The second trick gives the CPU the lead and your queen of spades takes it back. C2 saves replay up to eight choices and preserve the cursor in at most 29 bytes.
