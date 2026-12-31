app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { game : Game.State, reply : Str }

summary : Game.State -> Str
summary = |g| "tick=${g.core.ticks.to_str()} score=${g.core.score.to_str()}"

status : Game.State -> Str
status = |g| "outcome=${g.core.outcome} ${summary(g)}"

program = Inspect.stdio_status(Game.program, "rhythm-lanes", summary, status)
