# Mirror Market

A street market has a row of stalls on each side. Every stall hangs a sign showing its ware, a letter, and which way the sign faces, `<` or `>`. Make your south row the reflection of the north row: the same stalls read right to left, with every sign turned around. The `Mirror` line shows the row you are aiming for.

A trade mirrors a span of your stalls. The stalls in it swap ends, and every sign in it turns. Trading the same pair twice puts the display back, and picking the same stall for both ends turns just that one sign.

A and D move the cursor. X picks one end of a span, and X again picks the other end and makes the trade. U lets go of a picked end, or else takes back the last trade. The `Match` line marks each stall that already matches with `ok`, so nothing depends on colour.

V before play picks the level. The Tutorial is one fixed street of four stalls, two trades from solved. Normal has five stalls and Hard has six. Those are dealt from the seed: the north row is shuffled, and your row starts as its reflection, mixed by random trades. Par is the number of mixing trades, at least three on Normal and five on Hard, and a street that would end one trade from solved gets another. Because the mix is made of trades, every street can be solved.

A solve scores 500, plus 25 for every trade under twice the par. Saves hold the seed, the level and every input, at most 600, and restore replays them.
