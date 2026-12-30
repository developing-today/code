# Research Supplement: Knuth, Morris, and Pratt (1977) -- Fast Pattern Matching in Strings

- **Batch**: `21513-b613` (`Track A`, cells `A811-A813`, backfill for released `21513-b612`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - D. E. Knuth, J. H. Morris, Jr., and V. R. Pratt, "Fast Pattern Matching in Strings", SIAM Journal on Computing, Vol. 6, No. 2, pp. 323-350 (June 1977) -- https://epubs.siam.org/doi/10.1137/0206024
  - Reprint PDF -- https://www.cs.jhu.edu/~misha/Spring23/Knuth77.pdf

## 1. Core Algorithm and Linear-Time Guarantee

Knuth, Morris, and Pratt (KMP) eliminate the `O(m * n)` worst-case quadratic behavior of naive substring search by never moving the text input pointer backward. Given a pattern of length `m` and a text of length `n`, KMP finds all occurrences in `O(m + n)` worst-case time and `O(m)` auxiliary space.

## 2. Failure Function (Prefix Table) Mechanics

During an `O(m)` preprocessing pass over the pattern alone, KMP computes a failure/border table `next[j]` recording the length of the longest proper prefix of `pattern[0..j]` that is also a suffix of `pattern[0..j]`:

- On a character match, both text and pattern indices advance by one.
- On a mismatch at pattern position `j`, the algorithm shifts the pattern index to `next[j]` while holding the text pointer fixed, reusing the already-verified prefix match.
- Because the pattern index can only decrease as many times as it was previously incremented, total character comparisons across the entire scan are strictly bounded by `2n`.

## 3. Theoretical and Practical Extensions in the 1977 Paper

Beyond standard string searching, Knuth, Morris, and Pratt apply the linear-time border/automaton machinery to prove that the language of concatenations of even palindromes (`{alpha * alpha^R}*`) is recognizable in linear time, and analyze average-case faster sublinear-scan alternatives alongside KMP's strict streaming worst-case guarantee.
