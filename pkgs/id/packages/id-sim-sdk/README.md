# id-sim-sdk

The pure `BitBoard` primitive packs an 8×8 board into one `U64`. The least significant bit is the top-left cell, and `slot(x, y)` maps checked coordinates to a row-major bit. Use `insert`, `remove`, `toggle`, and `contains` for checked access to a slot. Slots above 63 fail rather than wrapping. Set algebra operates on a full word. Cardinal steps drop cells crossing any edge, and `neighbors` returns the union of all four steps (including occupied neighbors where appropriate).

`Fixed` provides signed Q16.16 values backed by an `I32` (65,536 raw units per whole unit). Addition, subtraction and negation return `Overflow` rather than wrapping. Multiplication and division keep `I64` intermediates and truncate the result toward zero; division by zero is distinct from overflow. The native raw range is −2,147,483,648 to 2,147,483,647.

Dense grid, ECS storage, and host integration are not implemented in this slice.
