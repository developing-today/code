# Aho and Corasick (1975): Efficient String Matching: An Aid to Bibliographic Search

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track A (`A817-A819`)
- Batch: `21513-b617` (`code-producer-seat`)

## Citation

- **Authors**: Alfred V. Aho and Margaret J. Corasick (Bell Laboratories)
- **Title**: _Efficient String Matching: An Aid to Bibliographic Search_
- **Venue**: _Communications of the ACM_ (CACM), Vol. 18, No. 6, June 1975, pp. 333-340

## Core Automaton Construction

Aho and Corasick generalize single-pattern linear string matching to locating **all occurrences of any finite set of keywords** $K = \{y_1, y_2, \dots, y_k\}$ in an input text string in a single linear pass, compiling $K$ into a finite-state pattern matching machine defined by three functions:

1. **Goto Function (`g`, Algorithm 2)**:
   - Inserts each keyword $y_i$ into a prefix trie rooted at start state `0`, recording $y_i$ in `output(state)` at its terminal node.
   - Any symbol $a$ without an explicit outgoing transition from state `0` loops back to `0` ($g(0, a) = 0$), guaranteeing the machine always makes progress from the root.
2. **Failure Function (`f`, Algorithm 3) & Output Merging**:
   - Constructed via breadth-first traversal (queue ordered by trie depth `d`), setting `f(s) = 0` for all depth-1 states and computing deeper states from depth `d - 1`.
   - **Lemma 1**: If state $s$ is represented by string $u$ and state $t$ by string $v$, then $f(s) = t$ if and only if $v$ is the **longest proper suffix** of $u$ that is also a prefix of some keyword in $K$.
   - Whenever $f(s) = t$ is determined, `output(t)` is merged into `output(s)` (for example, merging `{he}` into `{she}` so matching `she` simultaneously reports the suffix keyword `he`).
3. **Eliminating Redundant Failure Transitions (`f'` / Deterministic Automaton)**:
   - Aho and Corasick observe that `f` can perform unnecessary intermediate failure hops when the outgoing transitions of `f(s)` are a subset of those already tested at `s`; replacing `f` with an optimized next function `f'` (or precomputing a full DFA transition table `delta(s, a)`) eliminates redundant failure traversals during scanning.

## Complexity & Engineering Impact

- Preprocessing runs in time linear in the sum of keyword lengths $\sum |y_i|$, and scanning runs in $O(|x| + z)$ where $|x|$ is the text length and $z$ is the number of reported matches -- independent of the number of keywords $k$.
- Forms the algorithmic foundation of Unix `fgrep`, intrusion-detection signature engines, DLP/secret scanners, and Rust's `aho-corasick` crate.

## Primary Sources

- Aho & Corasick (1975) Original Paper PDF: https://cr.yp.to/bib/1975/aho.pdf
