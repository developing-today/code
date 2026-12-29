# ABI.md drift audit (2026-12-28T18:22:20Z, base 4b6a3aad2b58, Refs #20792, Refs #20785):
# Stdio app entrypoint binding `pkgs/id/examples/roc-stdio/platform.roc` and wrapping
# `pkgs/id/apps/twinstick-arena/game/main.roc` via `Inspect.stdio_status` from
# `pkgs/id/packages/id-midway-kit/package.roc`.
# Matches the 3-callback (`init`/`update`/`view`) `roc-stdio` platform contract
# with zero custom host FFI shims or ABI drift.

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { game : Game.State, reply : Str }

summary : Game.State -> Str
summary = |g| "tick=${g.ticks.to_str()} score=${g.score.to_str()}"

status : Game.State -> Str
status = |g| "outcome=${g.outcome} ${summary(g)}"

program = Inspect.stdio_status(Game.program, "twinstick-arena", summary, status)
