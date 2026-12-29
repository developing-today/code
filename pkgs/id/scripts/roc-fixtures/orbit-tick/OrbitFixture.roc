import orbit.Game

OrbitFixture := {}.{}

step : Game.State, Str -> Game.State
step = |state, cmd| (Game.program.update)(state, 1, cmd)

initial = (Game.program.init)(1)
order = "{\"kind\":\"QueueControls\",\"id\":\"target-right\",\"for_tick\":1,\"steer\":1,\"fire\":true}"
render = "{\"kind\":\"RenderFrames\",\"count\":120}"
gap = "{\"kind\":\"Tick\",\"number\":2,\"event\":\"too-early\"}"
first_tick = "{\"kind\":\"Tick\",\"number\":1,\"event\":\"first-tick\"}"
redeliver = "{\"kind\":\"Redeliver\",\"ref\":\"target-right\"}"
queued = step(initial, order)

expect {
    s = step(step(step(queued, render), gap), redeliver)
    queued.outcome == "queued" and s.outcome == "already-folded" and
    s.tick == 0 and s.score == 0 and s.cannon == 2 and List.len(s.pending) == 1 and s.shots == []
}

expect {
    staged = step(step(queued, render), gap)
    staged.outcome == "refused-gap" and
    {
        restored = (Game.program.restore)((Game.program.snapshot)(staged))
        clean = step(queued, first_tick)
        replayed = step(step(restored, redeliver), first_tick)
        replayed.tick == 1 and replayed.score == 10 and replayed.cannon == 3 and
        replayed.pending == [] and replayed.enemies == [] and
        (Game.program.snapshot)(replayed) == (Game.program.snapshot)(clean)
    }
}

expect {
    s = step(step(step(queued, first_tick), first_tick), redeliver)
    s.outcome == "already-folded" and s.tick == 1 and s.score == 10 and s.pending == []
}
