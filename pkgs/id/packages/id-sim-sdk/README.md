# id-sim-sdk

The pure `BitBoard` primitive packs an 8×8 board into one `U64`. The least significant bit is the top-left cell, and `slot(x, y)` maps checked coordinates to a row-major bit. Use `insert`, `remove`, `toggle`, and `contains` for checked access to a slot. Slots above 63 fail rather than wrapping. Set algebra operates on a full word. Cardinal steps drop cells crossing any edge, and `neighbors` returns the union of all four steps (including occupied neighbors where appropriate).

This slice does not implement a dense grid, fixed-point arithmetic, ECS storage, or host integration.
