# Karp & Rabin (1987): Efficient Randomized Pattern-Matching Algorithms

- **Primary Source**: Richard M. Karp and Michael O. Rabin (1987), _Efficient Randomized Pattern-Matching Algorithms_, IBM Journal of Research and Development, Vol. 31, No. 2, pp. 249-260, DOI `10.1147/rd.312.0249` ([Semantic Scholar record](https://www.semanticscholar.org/paper/Efficient-Randomized-Pattern-Matching-Algorithms-Karp-Rabin/c47d151f09c567013761632c89e237431c6291a2))
- **Batch / Track**: `21513-b620` / Track A (`A820-A822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Formulation and Rolling Fingerprints

Given a binary pattern string `X` of length `n` and a text string `Y` of length `m`, the goal is to locate the first occurrence of `X` as a contiguous substring of `Y`. Instead of constructing a finite automaton or prefix-function table (as in Knuth-Morris-Pratt or Aho-Corasick), Karp and Rabin map each length-`n` window to an integer **fingerprint** computed modulo a randomly selected prime `p` from a set `S = {p <= M : p prime}`.

Because the rolling fingerprint updates incrementally as the window slides by one bit (requiring a fixed number of elementary operations per input bit: two additions, two comparisons, and up to two subtractions), the algorithm uses only a **constant number of storage locations** and never backs up over the text in its Monte Carlo form.

## 2. The Three Randomized Algorithms

1. **Algorithm 1 (Monte Carlo, Real-Time, Parallelizable)**:
   - Draws `k` independent primes from `S` and declares a match whenever all `k` fingerprints of `X` and the current text window `Y(r)` agree.
   - Never backs up over the text, runs in strict real time per input bit, and parallelizes naturally because the `k` fingerprints compute independently; false-match probability is bounded strictly via the prime-divisor bound over the product of unequal window differences, even against an adaptive adversary who knows the algorithm.
2. **Algorithm 2 (Las Vegas, Exact Verification)**:
   - Draws a single random prime `p` and performs an explicit bit-by-bit comparison `X = Y(r)` whenever the fingerprints match, continuing the scan if the collision was spurious.
3. **Algorithm 3 (Adaptive Re-Randomization)**:
   - Like Algorithm 2, verifies fingerprint matches bit-by-bit, but whenever a false match occurs it draws a fresh random prime `p < n * m^2` and reinitializes the search at `i + 1`, achieving expected running time `m + c` ("nearly real-time") for every input pair `(X, Y)`.

## 3. Generalization and Engineering Takeaways

- **Higher-Dimensional Pattern Matching**: The fingerprinting scheme generalizes cleanly to locating an `s x s` binary block inside an `m x m` binary array by encoding rows and sliding fingerprints in two dimensions.
- **Systems Relevance**: Prime-modulus rolling fingerprints underpin content-defined chunking (CDC), deduplicating backup/storage engines, plagiarism detection, and multi-pattern substring filters where `O(1)` working memory and streaming updates matter.
