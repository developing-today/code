# Boyer and Moore (1977): A Fast String Searching Algorithm

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track A (`A814-A816`)
- Batch: `21513-b615` (`code-producer-seat`)

## Citation

- **Authors**: Robert S. Boyer and J. Strother Moore
- **Title**: _A Fast String Searching Algorithm_
- **Venue**: _Communications of the ACM_ (CACM), Vol. 20, No. 10, October 1977, pp. 762-772

## Core Algorithmic Insight

Unlike left-to-right exact string searchers (such as Knuth-Morris-Pratt, 1977), the Boyer-Moore algorithm aligns the pattern `pat` of length `m` against the text `string` and compares characters **right-to-left**, starting from the **last character** of `pat`. Whenever a mismatch occurs at text index `i`, information from the mismatched text character and the already-matched suffix of `pat` allows the algorithm to advance the alignment by large jumps -- frequently skipping up to `m` characters without inspecting them at all.

## Key Properties & Shift Heuristics

1. **Sublinear Average Inspection**:
   - Because mismatches near the end of `pat` permit multi-character jumps, Boyer-Moore typically inspects **strictly fewer than `i` characters** before finding a match at position `i`.
   - The average fraction of inspected characters decreases as pattern length `m` increases; Boyer and Moore report that for a random English pattern of length `5`, the algorithm typically inspects approximately `i / 4` characters of the text before locating a match at `i`.
2. **Precomputed Shift Tables**:
   - **Bad-Character Rule (`delta_1`)**: Maps each alphabet character `c` to the distance from the right end of `pat` to its rightmost occurrence in `pat` (or `m` if `c` does not appear in `pat`). A mismatch on a character absent from `pat` shifts the entire pattern past that position in one step.
   - **Good-Suffix Rule (`delta_2`)**: Uses the matched suffix of `pat` to shift to the next plausible re-occurrence of that suffix (or matching prefix) within `pat`, taking `max(delta_1, delta_2)` at each mismatch.
3. **Worst-Case vs. Practical Trade-Offs**:
   - In the original formulation, periodic patterns and repetitive texts can induce quadratic character comparisons unless augmented with Galil's linear-time bound; on natural-language and log-scanning workloads, however, Boyer-Moore and its simplified Horspool/Sunday variants achieve sublinear memory bandwidth behavior.
   - Because it accesses text at non-contiguous strides, Boyer-Moore complements streaming linear-time automata like KMP (which never backs up the text pointer) and multi-pattern automata like Aho-Corasick.

## Production Impact

- Widely deployed in high-throughput text searchers -- notably **GNU `grep`**, where Boyer-Moore's right-to-left skip loop enables fast scanning of large files by touching only a small fraction of input bytes.

## Primary Sources

- Boyer & Moore (1977) Author Preprint (UT Austin CS): https://www.cs.utexas.edu/~moore/publications/fstrpos.pdf
- Semantic Scholar Record (CACM Vol. 20, pp. 762-772): https://www.semanticscholar.org/paper/A-fast-string-searching-algorithm-Boyer-Moore/4385c1e7c717095334f3f5cd1a8e1d2f1ae8cbd3
