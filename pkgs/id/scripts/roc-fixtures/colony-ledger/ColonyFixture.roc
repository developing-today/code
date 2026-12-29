import colony.Game

ColonyFixture := {}.{}

## Independent invariant, not a duplicate of the movement or mining rules.
total : Game.State -> U64
total = |s| List.len(s.ore_cells) + s.pack_ore + s.stored_ore

initial = (Game.program.init)(1)
mine_one = "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"mine-1\"}"
walk_west = "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"w-1\"}"
deposit_one = "{\"kind\":\"Deposit\",\"event\":\"deposit-1\"}"
first = [mine_one, mine_one, deposit_one, walk_west, deposit_one, "{\"kind\":\"Deposit\",\"event\":\"deposit-legal\"}"]
second = [
    "{\"kind\":\"Walk\",\"direction\":\"E\",\"event\":\"e-1\"}",
    "{\"kind\":\"Walk\",\"direction\":\"E\",\"event\":\"e-2\"}",
    "{\"kind\":\"Mine\",\"direction\":\"E\",\"event\":\"mine-2\"}",
    "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"w-2\"}",
    "{\"kind\":\"Walk\",\"direction\":\"W\",\"event\":\"w-3\"}",
    "{\"kind\":\"Deposit\",\"event\":\"deposit-legal\"}",
    "{\"kind\":\"Deposit\",\"event\":\"deposit-final\"}",
]

trace = |start, commands| List.fold(commands, { state: start, totals: [], counts: [] }, |acc, cmd| {
    s = (Game.program.update)(acc.state, 1, cmd)
    { state: s, totals: List.append(acc.totals, total(s)),
      counts: List.append(acc.counts, [List.len(s.ore_cells), s.pack_ore, s.stored_ore]) }
})

expect total(initial) == 2
expect trace(initial, first).totals == [2, 2, 2, 2, 2, 2]
expect trace(initial, first).counts == [[1, 1, 0], [1, 1, 0], [1, 1, 0], [1, 1, 0], [1, 1, 0], [1, 0, 1]]

expect {
    checkpoint = trace(initial, first).state
    restored = (Game.program.restore)((Game.program.snapshot)(checkpoint))
    resumed = trace(restored, second)
    uninterrupted = trace(checkpoint, second)
    resumed.totals == [2, 2, 2, 2, 2, 2, 2] and
    resumed.counts == [[1, 0, 1], [1, 0, 1], [0, 1, 1], [0, 1, 1], [0, 1, 1], [0, 1, 1], [0, 0, 2]] and
    resumed.state.phase == "supplied" and
    (Game.program.snapshot)(resumed.state) == (Game.program.snapshot)(uninterrupted.state)
}
