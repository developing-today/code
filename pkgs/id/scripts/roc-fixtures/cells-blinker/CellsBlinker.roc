import cells.Game

CellsBlinker := {}.{}

fresh : Game.State
fresh = (Game.program.update)((Game.program.init)(1), 1, "clear")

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

# Use classic 5x5 and check the row-major board independently of v2 metadata.
expect {
    vertical = (Game.program.update)(centered, 1, "step")
    checkpoint = (Game.program.snapshot)(vertical)
    recovered = (Game.program.restore)(checkpoint)
    next = (Game.program.update)(recovered, 1, "{\"kind\":\"Step\"}")
    uninterrupted = (Game.program.update)(vertical, 1, "step")
    vertical.width == 5 and vertical.height == 5 and !vertical.toroidal and
        vertical.generation == 1 and vertical.outcome == "stepped" and
        Str.contains(checkpoint, "\"cells\":\".......#....#....#.......\"") and
        (Game.program.snapshot)(recovered) == checkpoint and
        next.generation == 2 and next.outcome == "stepped" and
        Str.contains((Game.program.snapshot)(next), "\"cells\":\"...........###...........\"") and
        (Game.program.records)(next) == (Game.program.records)(uninterrupted)
}

# The east edge is dead: a two-cell remainder does not wrap west and dies.
expect {
    remainder = (Game.program.update)(boundary, 1, "step")
    checkpoint = (Game.program.snapshot)(remainder)
    recovered = (Game.program.restore)(checkpoint)
    gone = (Game.program.update)(recovered, 1, "{\"kind\":\"Step\"}")
    !remainder.toroidal and remainder.generation == 1 and
        Str.contains(checkpoint, "\"cells\":\".............##..........\"") and
        (Game.program.snapshot)(recovered) == checkpoint and
        gone.generation == 2 and gone.outcome == "stepped" and
        Str.contains((Game.program.snapshot)(gone), "\"cells\":\".........................\"")
}
