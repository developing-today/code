# ID starter Solitaire: deterministic single-writer witness

Design for [#19636](https://github.com/developing-today/code/issues/19636), IDEA-0452 / IDEA-0484. The [starter catalogue](../pkgs/id/book/research/starter-catalogue.md) remains unchanged. This record does not ship an app or alter the Decks package.

## One complete game

Use a fixed-rule, draw-one Klondike variant. A deal is an explicit ordered permutation of 52 distinct standard cards, with suits C/D/H/S and ranks A, 2–10, J, Q, K. The first card in the order is dealt first. Deal left to right in seven passes: on pass `i` (0-based), put one card in columns `i` through 6. Only the final top card in each column is face up; the 24 remaining cards become stock, next card first. Reject a duplicate, missing or unknown card before creating a game. There is no clock, random source, shuffle service, user-asset requirement, or second writer. Future deal generation can produce the same explicit input but is not part of this witness.

- **Draw** exposes one stock card on the waste. When stock is empty, a separate **Recycle** may turn the waste over once, preserving the original draw order of cards still in waste (not cards already moved elsewhere). It clears waste and does not draw a card. Empty waste and a second recycle are both invalid.
- **Move to tableau** moves the exposed waste card, or a face-up suffix of another tableau column that is already descending by one rank and alternating red/black. A nonempty destination accepts only an alternating card exactly one rank lower than its top card. An empty destination accepts only a king-led suffix or one king. C/S are black; D/H are red.
- **Move to foundation** moves one exposed waste or tableau card to its own suit pile, starting at ace and climbing one rank at a time. Piles are not sources. After any legal departure from a tableau column, flip its newly exposed top card if still face down; this is part of the same transition.
- No move may name its own source as destination, reach hidden cards, or mutate a won game. Invalid commands return an explicit refusal and do not alter canonical state, sequence, or journal. There is no auto-move or undo in v1.
- The position is **won** exactly when all four foundations contain 13 cards. A stuck position may stay active; the witness is a complete game with a reachable win, not a solver that certifies an unwinnable deal.

## Replay and records

One writer submits ordered commands. The deal and accepted commands are the replay source; a snapshot is an optimization, never an independent second writer. Start with sequence zero and increment it once per accepted command; restore the rules version, exact deal identity, sequence, stock and waste order, tableau card order and visibility, foundations, and remaining recycle allowance. Reject invalid snapshot shapes or a rules/deal mismatch rather than silently repairing them. The canonical result records the version, sequence and active/won status; it excludes renderer state, timestamps and refusal text. A view redraw is not a command. Replay from the same explicit deal must produce the same checkpoint and result even when views run between accepted moves.

## Acceptance fixtures and catalogue gate

| Fixture | Required observation |
| --- | --- |
| Suit-major deal C, D, H, S, ranks ascending inside each suit | Seven tableau lengths are 1–7, exactly one visible card per column (CA, C8, DA, D6, D10, DK, H2 from left to right), and the first draw after the 28 dealt cards is H3; the first draw increments sequence once. |
| Stock consumed then recycled | After all 24 draws without moves, recycle then draw again; H3 is exposed first again. After consuming that stock again, a second recycle fails without a journal entry. |
| An exposed red Q with a face-down card underneath, a black K and black 9 atop separate destination columns, and an empty column | A red Q can move onto black K, cannot move onto black 9, and cannot enter an empty column. A hidden top card exposed by the legal departure flips in the same accepted command. |
| Finish state with C/D/H foundations complete, S foundation through Q and exposed KS as the last card | Moving KS to foundation yields won once; drawing afterward is refused. A stored checkpoint before KS and uninterrupted play reach identical canonical result and snapshot. |
| Published full deal with a legal solving sequence | The normal app starts from its 52-card deal and reaches won with no second writer; at least one resumed run from a midgame checkpoint matches uninterrupted replay exactly. The targeted verifier consumes the actual fixture, not only the near-finish state. |

The eventual app PR must land the runnable guest, a verified declared surface, the full-deal replay witness above, and the catalogue flip together. No later chapter cleanup substitutes for the proof. Later milestones can add selectable documented deals (3 months), journal portability (1 year), reusable card fixtures (2 years), and alternate rule versions that preserve replay of older deals (5 years); none is a prerequisite for this witness.
