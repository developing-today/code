## Exposed by `package.roc` for portable pure-Roc guests compiled against
## Plaza ABI v1 (`ABI.md`) or `roc-web-wasm` ABI v1 (`../roc-web-wasm/ABI.md`).
## Keeps one step of a large program a compiled function of its own.
##
## The pinned compiler copies a function that has a single caller into that
## caller. In a game with a large state, a dispatcher that reaches every
## command that way becomes one function of several megabytes, and a browser
## needs gigabytes of memory to compile it. Star Sector BBS crashed the tab on
## its first command until its handlers were kept apart.
##
## `pkgs/id-explorer/test/play-catalog.mjs` stops a release that needs this.
RocApart := {}.{
	## `step(value)`, called from two places so that the step is not copied
	## into the caller. Both do the same thing, so `either` can be any fact
	## that is only known while the program runs, such as `m.turn == 0`.
	run : Bool, a, (a -> b) -> b
	run = |either, value, step| if either { step(value) } else { step(value) }
}

expect RocApart.run(Bool.True, 3, |n| n + 1) == 4 and RocApart.run(Bool.False, 3, |n| n + 1) == 4
