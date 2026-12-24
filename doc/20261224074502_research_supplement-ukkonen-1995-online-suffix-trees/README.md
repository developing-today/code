# Ukkonen (1995): On-line Construction of Suffix Trees

- **Primary Source**: Esko Ukkonen (1995), _On-line construction of suffix trees_, Algorithmica, Vol. 14, No. 3, pp. 249-260, DOI `10.1007/BF01206331` ([Author PDF](https://www.cs.helsinki.fi/u/ukkonen/SuffixT1withFigs.pdf), [DBLP](https://dblp.org/rec/journals/algorithmica/Ukkonen95))
- **Batch / Track**: `21513-b622` / Track A (`A823-A825`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Historical Context and Motivation

Earlier linear-time suffix tree algorithms -- Peter Weiner (1973, right-to-left) and Edward M. McCreight (1976, longest-to-shortest suffix) -- required access to the full input string up front and were widely considered difficult to implement. Ukkonen (1995) formulated an **on-line** left-to-right construction algorithm that processes a string `T = t_1 t_2 ... t_n` one symbol at a time, producing intermediate implicit suffix trees `STree(T_0), STree(T_1), ..., STree(T_n)` in `O(n)` total time for constant-size alphabets (and `O(n log |Sigma|)` in general).

## 2. Core Algorithmic Machinery

1. **From Quadratic Suffix Tries (`STrie`) to Linear Suffix Trees (`STree`)**:
   - Extending `STrie(T_{i-1})` to `STrie(T_i)` appends `t_i` to every suffix of `T_{i-1}` by walking the **boundary path** of suffix links `f` from the deepest state to the auxiliary bottom state (`_|_`). However, `STrie(T)` can have `O(|T|^2)` states.
   - `STree(T)` compresses non-branching chains into edge-labeled index pairs `(k, p)` over `T`, keeping only explicit branching states `Q_0 U {_|_}` in `O(n)` space.
2. **Three Extension Rules and Linear-Time Tricks**:
   - **Rule 1 (Leaf Extension)**: Open-ended leaf edges use a global end marker (`infinity` / current `i`), so all existing leaves extend automatically in `O(1)` time per phase.
   - **Rule 2 (Branching / Edge Split)**: When the current suffix does not continue with `t_i`, split the edge if needed to create a new explicit internal state, attach a new leaf, and link consecutive newly created internal states with **suffix links**.
   - **Rule 3 (Show-Stopper)**: When `t_i` already exists on the path, no further extensions in phase `i` are needed because all shorter suffixes are already present; the phase terminates immediately.
3. **Amortized `O(n)` Bound (Theorem 2)**:
   - Following a suffix link decreases the active state's string depth by `1`, while advancing across a `t_i`-transition increases depth by `1`, bounding total explicit transitions and link traversals linearly in `n`.
4. **Connection to Suffix Automata**:
   - Ukkonen also shows how modifying the trie construction to merge unessential states along suffix-link paths yields the minimal **suffix automaton** `SA(T)`.

## 3. Engineering Takeaways

- **Streaming Indexing**: Because `STree(T_i)` depends only on `t_1 ... t_i`, Ukkonen's algorithm supports incremental substring search, longest repeated substring queries, and bioinformatics/genomics indexing over streaming inputs.
