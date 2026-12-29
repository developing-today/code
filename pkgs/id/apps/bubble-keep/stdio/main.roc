app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)

expect {
    gp = Game.program
    init_fn = gp.init
    rec_fn = gp.records
    wants_fn = gp.wants
    s0 = init_fn(0)
    r0 = rec_fn(s0)
    w0 = wants_fn(s0)
    Str.contains(r0, "\"app_id\":\"bubble-keep\"") and Str.contains(w0, "time.tick:")
}

expect {
    gp = Game.program
    init_fn = gp.init
    upd_fn = gp.update
    wants_fn = gp.wants
    view_fn = gp.view
    s0 = init_fn(42)
    s1 = upd_fn(s0, 0, "p")
    w1 = wants_fn(s1)
    v1 = view_fn(s1)
    w1 == "{}" and Str.contains(v1, "PAUSED")
}

expect {
    gp = Game.program
    init_fn = gp.init
    upd_fn = gp.update
    snap_fn = gp.snapshot
    rest_fn = gp.restore
    s0 = init_fn(7)
    s1 = upd_fn(s0, 0, "f")
    snap = snap_fn(s1)
    restored = rest_fn(snap)
    snap_fn(restored) == snap
}

expect {
    gp = Game.program
    init_fn = gp.init
    upd_fn = gp.update
    s0 = init_fn(99)
    s1 = upd_fn(s0, 0, "?")
    v1 = (gp.view)(s1)
    Str.contains(v1, "BUBBLE KEEP HELP")
}
