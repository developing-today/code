import cells.Game

CellsBlinker := {}.{}

fresh : Game.State
fresh = (Game.program.update)((Game.program.init)(42), 1, "clear")

centered : Game.State
centered = List.fold([
    "{\"kind\":\"SetLive\",\"x\":1,\"y\":2}",
    "{\"kind\":\"SetLive\",\"x\":2,\"y\":2}",
    "{\"kind\":\"SetLive\",\"x\":3,\"y\":2}",
], fresh, |state, input| (Game.program.update)(state, 1, input))

boundary : Game.State
boundary = List.fold([
    "{\"kind\":\"SetLive\",\"x\":4,\"y\":1}",
    "{\"kind\":\"SetLive\",\"x\":4,\"y\":2}",
    "{\"kind\":\"SetLive\",\"x\":4,\"y\":3}",
], fresh, |state, input| (Game.program.update)(state, 1, input))

# Literal row-major B3/S23 results: horizontal/vertical center blinker.
expect {
    vertical = (Game.program.update)(centered, 1, "step")
    checkpoint = (Game.program.snapshot)(vertical)
    recovered = (Game.program.restore)(checkpoint)
    next = (Game.program.update)(recovered, 1, "{\"kind\":\"Step\"}")
    uninterrupted = (Game.program.update)(vertical, 1, "step")
    checkpoint == "{\"v\":1,\"generation\":1,\"cells\":\".......#....#....#.......\",\"outcome\":\"stepped\"}" and
        (Game.program.snapshot)(recovered) == checkpoint and
        (Game.program.snapshot)(next) == "{\"v\":1,\"generation\":2,\"cells\":\"...........###...........\",\"outcome\":\"stepped\"}" and
        (Game.program.records)(next) == (Game.program.records)(uninterrupted)
}

# The east edge is dead: a two-cell remainder does not wrap west and dies.
expect {
    remainder = (Game.program.update)(boundary, 1, "step")
    checkpoint = (Game.program.snapshot)(remainder)
    recovered = (Game.program.restore)(checkpoint)
    gone = (Game.program.update)(recovered, 1, "{\"kind\":\"Step\"}")
    checkpoint == "{\"v\":1,\"generation\":1,\"cells\":\".............##..........\",\"outcome\":\"stepped\"}" and
        (Game.program.snapshot)(gone) == "{\"v\":1,\"generation\":2,\"cells\":\".........................\",\"outcome\":\"stepped\"}"
}
