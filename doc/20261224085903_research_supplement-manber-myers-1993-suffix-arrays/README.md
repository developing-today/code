# Manber and Myers (1993): Suffix Arrays for On-Line String Searches

- **Track / Cells**: Track A (`A826-A828`)
- **Batch**: `21513-b624`
- **Primary Sources**:
  - [Udi Manber and Gene Myers, "Suffix Arrays: A New Method for On-Line String Searches", _SIAM Journal on Computing_, Vol. 22, Issue 5, pp. 935-948 (October 1993), DOI: 10.1137/0222058](https://epubs.siam.org/doi/10.1137/0222058)
  - [Suffix Arrays Lecture Notes (FU Berlin)](https://www.mi.fu-berlin.de/wiki/pub/ABI/RnaSeqP4/suffix-array.pdf)

## Overview

Introduced at SODA 1990 and published in full in _SIAM Journal on Computing_ (1993), Udi Manber and Gene Myers proposed the **suffix array** as a space-efficient, cache-friendly alternative to suffix trees for on-line substring search over a static text $S$ of length $n$. Rather than storing pointer-heavy tree nodes (often 13-15+ bytes per character in tuned suffix-tree implementations), a suffix array stores a flat permutation of integer offsets $1..n$ giving the lexicographic order of all suffixes of $S$ (typically $4n$ bytes for 32-bit offsets).

## Core Algorithms

1. **Prefix-Doubling Construction**:
   - Suffixes are first bucketed by their initial character (prefix length $h = 1$).
   - In each subsequent stage, $h$ doubles ($h \leftarrow 2h$): suffixes already sorted by their length-$h$ prefixes induce the ordering of their length-$2h$ prefixes via their bucket ranks at offset $+h$.
   - Completes in $O(\log n)$ stages and $O(n \log n)$ worst-case time (with an augmented expected-$O(n)$ variant also described in the paper).

2. **On-Line Pattern Search**:
   - Plain binary search over the suffix array answers queries for a pattern $P$ of length $m$ in $O(m \log n)$ time.
   - By maintaining Longest Common Prefix (LCP) information alongside the left and right binary-search boundaries $L$ and $R$, redundant character comparisons are avoided, improving query time to $O(m + \log n)$ (plus $O(p)$ to enumerate $p$ occurrences) with strong spatial locality.

## Relevance to `developing-today/code`

Establishes the theoretical and practical foundation for compact full-text indexing, prefix-doubling sorting, and LCP-accelerated binary search in search engines, code-indexing tools, and bioinformatics pipelines.
