import cells.Game
import sim.SparseSet

CellsEcs := {}.{}

## Rebuild only occupied components, in reverse insertion order. Export
## using slot lookups so the new dense ordering cannot change the board.
reconstruct : Game.State -> { state : Game.State, insertion : List(U64) }
reconstruct = |reopened| {
    empty = SparseSet.empty(25, 25) ?? crash "valid finite board"
    indices = List.map_with_index(List.repeat(0.U8, 25), |_, index| index)
    store = List.fold(indices, empty, |acc, index| {
        slot = 24 - index
        if List.get(reopened.cells, slot) == Ok(1) {
            SparseSet.put(acc, slot, 1.U8) ?? crash "finite board has room for every live cell"
        } else {
            acc
        }
    })
    cells = List.map(indices, |index| SparseSet.get(store, index) ?? 0.U8)
    { state: { ..reopened, cells }, insertion: SparseSet.dense_keys(store) }
}

expect {
    cleared = (Game.program.update)((Game.program.init)(1), 1, "clear")
    setup = [
        "{\"kind\":\"SetLive\",\"x\":1,\"y\":2}",
        "{\"kind\":\"SetLive\",\"x\":2,\"y\":2}",
        "{\"kind\":\"SetLive\",\"x\":3,\"y\":2}",
    ]
    center = List.fold(setup, cleared, |state, input| (Game.program.update)(state, 1, input))
    vertical = (Game.program.update)(center, 1, "step")
    checkpoint = (Game.program.snapshot)(vertical)
    rebuilt = reconstruct((Game.program.restore)(checkpoint))
    next = (Game.program.update)(rebuilt.state, 1, "{\"kind\":\"Step\"}")
    uninterrupted = (Game.program.update)(vertical, 1, "step")

    vertical.width == 5 and vertical.height == 5 and !vertical.toroidal and
        rebuilt.insertion == [17, 12, 7] and
        (Game.program.snapshot)(rebuilt.state) == checkpoint and
        (Game.program.records)(next) == (Game.program.records)(uninterrupted) and
        next.generation == 2 and next.outcome == "stepped" and
        Str.contains((Game.program.snapshot)(next), "\"cells\":\"...........###...........\"")
}
