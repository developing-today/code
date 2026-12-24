import lib.RocText

## Saves that list every command a game accepted: a tag, the seed, the
## number of commands, then the commands joined by `;`, as in
## `AS1:42:2:fire;wait`. Restoring replays the commands from the seed and
## keeps the result only when it saves back to exactly the same text.
CommandLog := {}.{
    ## The save text for `seed` and its commands.
    write : Str, U64, List(Str) -> Str
    write = |tag, seed, log| "${tag}:${seed.to_str()}:${List.len(log).to_str()}:${Str.join_with(log, ";")}"

    ## Replay a save made with `write`. Seeds must be below 1,000,000 and the
    ## count at most `max_count` and equal to the number of non-empty
    ## commands; anything else, or a replay that saves differently, gives
    ## `start(0)`. `step` applies one command.
    restore : Str, Str, U64, (U64 -> m), (m, Str -> m), (m -> Str) -> m
    restore = |raw, tag, max_count, start, step, snapshot| {
        match Str.split_on(raw, ":") {
            [found, seed_str, count_str, tape] if found == tag => {
                match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
                    (Ok(seed), Ok(count)) => {
                        if seed >= 1000000 or count > max_count {
                            start(0)
                        } else if count == 0 {
                            if tape == "" { start(seed) } else { start(0) }
                        } else {
                            cmds = Str.split_on(tape, ";")
                            if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                                start(0)
                            } else {
                                replayed = List.fold(cmds, start(seed), |acc, cmd| step(acc, cmd))
                                if snapshot(replayed) == raw { replayed } else { start(0) }
                            }
                        }
                    }
                    _ => start(0)
                }
            }
            _ => start(0)
        }
    }
}
