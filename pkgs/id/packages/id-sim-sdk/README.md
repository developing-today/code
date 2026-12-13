# id-sim-sdk

The pure `BitBoard` primitive packs an 8×8 board into one `U64`. The least significant bit is the top-left cell, and `slot(x, y)` maps checked coordinates to a row-major bit. Use `insert`, `remove`, `toggle`, and `contains` for checked access to a slot. Slots above 63 fail rather than wrapping. Set algebra operates on a full word. Cardinal steps drop cells crossing any edge, and `neighbors` returns the union of all four steps (including occupied neighbors where appropriate).

`Fixed` provides signed Q16.16 values backed by an `I32` (65,536 raw units per whole unit). Addition, subtraction and negation return `Overflow` rather than wrapping. Multiplication and division keep `I64` intermediates and truncate the result toward zero; division by zero is distinct from overflow. The native raw range is −2,147,483,648 to 2,147,483,647.

`DenseGrid` stores generic values in row-major order. Construction requires nonzero dimensions, an explicit caller cell budget, and a maximum of 65,536 cells. Use `filled` or an exact-length `from_cells` import, then check coordinates with `get`, `set` or `replace`. A replacement also returns the previous cell. The grid does not grow or wrap on access.

`SparseSet` maps caller-owned integer keys to a compact pair of dense key and component lists. An explicit occupancy limit is independent of key order. Replacing an existing component does not use another slot; removing one swaps in the last component and repairs its lookup. Do not treat dense indices as stable identities. Roc can reuse list storage when uniquely owned, but callers retaining an old value may incur copies. Entity generations, multi-component ECS queries, scheduling, and host integration are out of scope.
