# Pairs Parlor

Rose and Teal share one screen. Remember the six pairs of calling cards and claim the most before the salon closes. Rose opens. Inputs from all participants control the active seat. This is a local hotseat game.

Move with `w`, `a`, `s`, `d`. The cursor wraps within each row and column. Press `x` to flip a hidden card, then choose a second. Identical cards give one point and another turn. Their spaces stay empty. After a miss both faces remain visible until someone presses `x` to cover them and change seats. Moving during review or choosing an empty space does nothing.

Play ends after six pairs or 36 attempts. Higher score wins, equal scores draw. `reset` restores the same deal. The low six seed bits select the teaching layout or a shuffled table. The P2 save records every accepted reveal and handoff, including a review in progress, in at most 329 bytes. The game hides unrevealed faces on screen. It does not conceal the deal from someone inspecting the seed or source.

For seed zero, send the following groups in succession. Each group collects one pair for Rose.

| Pair | Keys |
| --- | --- |
| AD | `xdssx` |
| 3S | `wwxsax` |
| 8C | `ddwxssx` |
| QH | `wwdxsax` |
| 2D | `axddsx` |
| 5C | `wxdsx` |

The final score is Rose 6, Teal 0 in six attempts.
