import maze.Game

MazeLoss := {}.{}

fresh : Game.State
fresh = (Game.program.init)(0)

open_race : Game.State
open_race = (Game.program.update)(fresh, 1, "d")

wait_for_ghost : Game.State, U64 -> Game.State
wait_for_ghost = |state, beats|
    List.fold(List.repeat("tick", beats), state, |next, event| (Game.program.update)(next, 1, event))

pre_loss : Game.State
pre_loss = wait_for_ghost(open_race, 175)

expected_tape : U64 -> Str
expected_tape = |beats| "MR1102d${Str.join_with(List.repeat(".", beats), "")}"

expect {
    checkpoint = (Game.program.snapshot)(pre_loss)
    reloaded = (Game.program.restore)(checkpoint)
    finished = (Game.program.update)(reloaded, 1, "tick")
    uninterrupted = wait_for_ghost(open_race, 176)
    before = (Game.program.records)(reloaded)
    after = (Game.program.records)(finished)
    checkpoint == expected_tape(175) and
        (Game.program.snapshot)(reloaded) == checkpoint and
        Str.contains(before, "\"beats\":175") and Str.contains(before, "\"outcome\":\"in_progress\"") and
        Str.contains((Game.program.wants)(reloaded), "time.tick:300") and
        (Game.program.snapshot)(finished) == expected_tape(176) and
        after == (Game.program.records)(uninterrupted) and
        Str.contains(after, "\"beats\":176") and Str.contains(after, "\"outcome\":\"lost\"") and
        !Str.contains((Game.program.wants)(finished), "time.tick:300")
}

expect {
    checkpoint = expected_tape(176)
    loaded = (Game.program.restore)(checkpoint)
    ignored = (Game.program.update)((Game.program.update)(loaded, 1, "d"), 1, "tick")
    reset = (Game.program.update)(loaded, 1, "reset")
    invalid = (Game.program.restore)("${checkpoint}d")
    (Game.program.snapshot)(loaded) == checkpoint and
        (Game.program.snapshot)(ignored) == checkpoint and
        (Game.program.snapshot)(reset) == (Game.program.snapshot)(fresh) and
        (Game.program.snapshot)(invalid) == (Game.program.snapshot)(fresh)
}
