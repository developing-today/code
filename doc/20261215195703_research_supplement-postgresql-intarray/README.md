# Research Supplement: PostgreSQL `contrib/intarray`

- **Batch**: `21513-b220` (`offset-producer-seat`)
- **Track / Tasks**: Track H (`H289`, `H290`, `H291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _F.19. intarray -- manipulate arrays of integers_: https://www.postgresql.org/docs/current/intarray.html

## 1. Domain Constraints, Functions, and Set Operators (H289)

`contrib/intarray` provides specialized functions, operators, and index operator classes for **null-free, one-dimensional `integer[]` (32-bit `int4`) arrays**:

- **Strict non-NULL rule**: Every `intarray` function and operator throws an error if an input array contains any `NULL` element.
- **Dimensionality**: Operations are designed for 1-D arrays; higher-dimensional arrays are flattened and treated as linear arrays in storage order.
- **Core functions**: `icount(integer[])`, `sort(integer[], 'asc'|'desc')`, `uniq(integer[])` (removes adjacent duplicates; pair with `sort()` for full deduplication), `idx(integer[], int)` (1-based index of first match, or `0` if absent), `subarray(integer[], start[, len])`, and `intset(int)`.
- **Core operators**: Overlap (`&&`), contains (`@>`), contained-by (`<@`), element count (`# int[]`), push/concat (`+`), element/array removal (`-`), union (`|`), and intersection (`&`).

## 2. Boolean Query Type: `query_int` and `@@` (H290)

`intarray` defines the `query_int` type for evaluating boolean expressions over integer membership using the `integer[] @@ query_int` operator (and its commutator `query_int ~~ integer[]`):

- Supported boolean operators: `&` (AND), `|` (OR), `!` (NOT), and parentheses `(...)`.
- Example: `sections @@ '1&(2|3)'::query_int` matches arrays containing `1` and at least one of `2` or `3`.

## 3. Specialized GiST and GIN Operator Classes (H291)

`intarray` ships three specialized index operator classes with distinct size, precision, and update trade-offs:

| Operator Class     | Index Type        | Internal Approximation & Tunable Parameter                                                                                                                                                   | Best Workload                                                                               |
| :----------------- | :---------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| `gist__int_ops`    | GiST (RD-tree)    | Approximates an integer set as an array of integer ranges. Parameter `numranges` (default `100`, valid `1..=253`): higher values increase search precision at the cost of larger index keys. | Frequently updated tables with modest or clustered integer sets.                            |
| `gist__intbig_ops` | GiST (RD-tree)    | Approximates an integer set as a lossy bitmap signature. Parameter `siglen` (default `16` bytes, valid `1..=2024` bytes).                                                                    | Frequently updated tables with large or wide-spread integer sets.                           |
| `gin__int_ops`     | GIN (non-default) | Inverted posting lists supporting `&&`, `@>`, `@@`, and `<@`.                                                                                                                                | Read-heavy / static datasets where faster lookups outweigh slower index builds and updates. |

## 4. Implementation Checklist for Spec-Gen Tooling

- Enforce non-NULL `integer[]` check constraints or application validation before invoking `intarray` operators to avoid runtime errors.
- Always call `uniq(sort(arr))` rather than bare `uniq(arr)` when full set deduplication is intended.
- Choose `gin__int_ops` for read-dominated tag/section filtering and `gist__int_ops` / `gist__intbig_ops` (tuning `numranges` or `siglen`) for write-heavy tables.
