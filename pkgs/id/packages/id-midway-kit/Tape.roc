## Save a seeded game as a header and the keys it accepted, and restore it by
## replaying them. The header is a tag, the seed plus 10 as two digits and the
## level as one digit, so seeds run below 90 and levels from 1 to 9.
Tape := {}.{
    Header : { seed : U64, difficulty : U64, keys : Str }

    Limits : { seeds : U64, levels : U64, budget : U64 }

    ## Write the header and the keys.
    write : Str, U64, U64, Str -> Str
    write = |tag, seed, difficulty, keys| "${tag}${(seed + 10).to_str()}${difficulty.to_str()}${keys}"

    ## Read a header back. Refuse another tag, a text shorter than the header
    ## or longer than the header plus the key budget, a seed at or past
    ## `seeds`, and a level outside 1 to `levels`.
    read : Str, Str, Limits -> Try(Header, [WrongTag, BadLength, BadSeed, BadLevel])
    read = |text, tag, limits| {
        bytes = Str.to_utf8(text)
        start = Str.count_utf8_bytes(tag)
        header_len = start + 3
        if List.len(bytes) < header_len or List.len(bytes) - header_len > limits.budget {
            Err(BadLength)
        } else if List.take_first(bytes, start) != Str.to_utf8(tag) {
            Err(WrongTag)
        } else {
            seed = U64.from_str(as_text(List.sublist(bytes, { start, len: 2 }))) ?? 0
            difficulty = U64.from_str(as_text(List.sublist(bytes, { start: start + 2, len: 1 }))) ?? 0
            max_seeds = if limits.seeds > 90 { 90 } else { limits.seeds }
            max_levels = if limits.levels > 9 { 9 } else { limits.levels }
            if seed < 10 or seed - 10 >= max_seeds {
                Err(BadSeed)
            } else if difficulty < 1 or difficulty > max_levels {
                Err(BadLevel)
            } else {
                Ok({ seed: seed - 10, difficulty, keys: as_text(List.drop_first(bytes, header_len)) })
            }
        }
    }

    ## Feed every byte of `keys` to `step` as a one-character key.
    play : s, Str, (s, Str -> s) -> s
    play = |state, keys, step| List.fold(Str.to_utf8(keys), state, |acc, b| step(acc, as_text([b])))

    ## Restore a save: read its header, start that game, replay its keys and
    ## accept the result only when it saves back to the same text, so a tape
    ## with a key the game ignores, or any other edit, is refused.
    replay : Str, Str, Limits, (U64, U64 -> s), (s, Str -> s), (s -> Str) -> Try(s, [Refused])
    replay = |text, tag, limits, start, step, snapshot| match read(text, tag, limits) {
        Ok(header) => same_text(text, play(start(header.seed, header.difficulty), header.keys, step), snapshot)
        Err(_) => Err(Refused)
    }

    ## A save with no level digit: the tag, the seed plus 10 as two digits,
    ## then the keys.
    write_seed : Str, U64, Str -> Str
    write_seed = |tag, seed, keys| "${tag}${(seed + 10).to_str()}${keys}"

    ## `replay` for a `write_seed` save. Refuse another tag, a text shorter
    ## than the header or longer than it plus `budget` keys, and a seed at or
    ## past `seeds`.
    replay_seed : Str, Str, { seeds : U64, budget : U64 }, (U64 -> s), (s, Str -> s), (s -> Str) -> Try(s, [Refused])
    replay_seed = |text, tag, limits, start, step, snapshot| {
        bytes = Str.to_utf8(text)
        head = Str.count_utf8_bytes(tag)
        header_len = head + 2
        seed = U64.from_str(as_text(List.sublist(bytes, { start: head, len: 2 }))) ?? 0
        if List.len(bytes) < header_len or List.len(bytes) - header_len > limits.budget or List.take_first(bytes, head) != Str.to_utf8(tag) {
            Err(Refused)
        } else if seed < 10 or seed - 10 >= limits.seeds {
            Err(Refused)
        } else {
            same_text(text, play(start(seed - 10), as_text(List.drop_first(bytes, header_len)), step), snapshot)
        }
    }

    ## A game still `in_progress` whose key path reached `max_path` keys is
    ## `lost`, so no tape outgrows its budget. Needs `phase` and `path`.
    capped = |m, max_path| if is_running(m.phase) and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: lost } } else { m }
}

same_text : Str, s, (s -> Str) -> Try(s, [Refused])
same_text = |text, state, snapshot| if snapshot(state) == text { Ok(state) } else { Err(Refused) }

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

is_running : Str -> Bool
is_running = |phase| phase == "in_progress"

lost : Str
lost = "lost"
