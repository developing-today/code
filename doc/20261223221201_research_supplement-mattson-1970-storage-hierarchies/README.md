# Mattson, Gecsei, Slutz & Traiger (1970): Evaluation Techniques for Storage Hierarchies

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track A (`A799-A801`)
- **Batch**: `21513-b603` (`code-producer-seat`)

## 1. Paper Summary & Core Contribution

Published in _IBM Systems Journal_, Vol. 9, No. 2 (1970, pp. 78-117; DOI `10.1147/sj.92.0078`), Richard L. Mattson, Jan Gecsei, Donald R. Slutz, and Irving L. Traiger introduce **stack processing**, an exact single-pass trace-driven evaluation method for determining hit ratios and access frequencies across all cache/buffer capacities simultaneously for a broad class of demand-paged, multilevel linear storage hierarchies.

## 2. Analytical Model & Key Invariants

1. **Linear Storage Hierarchy & Mapping Classes**:
   - Models an `H`-level linear hierarchy (`M_1, M_2, ..., M_H`) where pages move directly between adjacent levels `M_i` and `M_{i+1}`.
   - Classifies page-to-frame mapping schemes into **unconstrained** (fully associative: any page can occupy any frame), **fully constrained** (direct-mapped: each page maps to a single frame), and **partially constrained** (set-associative via **congruence mapping**).
2. **Access Frequencies & Effective Access Time**:
   - For a two-level hierarchy with buffer capacity `C` and trace length `L`, relative access frequencies `F_1 = F(C)` (buffer successes) and `F_2 = 1 - F(C)` (backing-store accesses) depend solely on the address trace, capacity `C`, and replacement algorithm.
   - Combines capacity-dependent access frequencies with level access times (`T_1`, `T_2`) to compute average hierarchy access time `T = F_1 * T_1 + F_2 * T_2`.
3. **Single-Pass Stack Processing**:
   - Exploits inclusion properties of stack replacement algorithms (such as LRU and OPT/MIN) so one pass over a fixed address trace yields the exact success function `F(C)` for every capacity `C`, avoiding repeated per-capacity simulations.

## 3. Primary References

- R. L. Mattson, J. Gecsei, D. R. Slutz, and I. L. Traiger, "Evaluation Techniques for Storage Hierarchies", _IBM Systems Journal_, Vol. 9, No. 2, 1970, pp. 78-117: https://www.semanticscholar.org/paper/Evaluation-Techniques-for-Storage-Hierarchies-Mattson-Gecsei/4a58e3066f12bb86d7aef2776e9d8a2a4e4daf3e
- DBLP Record (IBM Systems Journal Vol. 9, 1970): https://dblp.org/db/journals/ibmsj/ibmsj9
