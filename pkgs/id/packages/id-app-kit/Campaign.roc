import foundation.Tokens

## The eight-job practice campaign that the household calculators share:
## a level, score, lives, tries, a pick, hints, a streak and a status, with
## one step of undo, saved as one `game ...` line after the calculator's own
## save.
##
## The calls work on any model with the flat fields `game_level`,
## `game_score`, `game_lives`, `game_tries`, `game_pick`, `game_hints`,
## `game_streak`, `game_status`, the same eight with `prev_` in place of
## `game_`, and `has_prev`. Status 0 means no campaign, 1 a job in progress,
## 2 a win and 3 a loss. The calls change only those fields, so an app sets
## its own `ok`, `message` and any other field after them.
Campaign := {}.{
    ## The model with the campaign fields copied into the undo slot.
    save_prev = |m| { ..m,
        prev_level: m.game_level,
        prev_score: m.game_score,
        prev_lives: m.game_lives,
        prev_tries: m.game_tries,
        prev_pick: m.game_pick,
        prev_hints: m.game_hints,
        prev_streak: m.game_streak,
        prev_status: m.game_status,
        has_prev: Bool.True,
    }

    ## The model with the undo slot copied back and emptied.
    undone = |m| { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
    }

    ## The model with no campaign and an empty undo slot.
    cleared = |m| { ..m,
        game_level: 0,
        game_score: 0,
        game_lives: 3,
        game_tries: 3,
        game_pick: 1,
        game_hints: 0,
        game_streak: 0,
        game_status: 0,
        prev_level: 0,
        prev_score: 0,
        prev_lives: 0,
        prev_tries: 0,
        prev_pick: 1,
        prev_hints: 0,
        prev_streak: 0,
        prev_status: 0,
        has_prev: Bool.False,
    }

    ## The model at job 1 of a fresh campaign, with an empty undo slot.
    started = |m| {
        fresh = cleared(m)
        { ..fresh, game_level: 1, game_status: 1 }
    }

    ## The usual score line: the job in progress, the final score after a
    ## win or a loss, or how to start.
    score_text = |m| if m.game_status == 1 {
        "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
    } else if m.game_status == 2 {
        "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
    } else if m.game_status == 3 {
        "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
    } else {
        "No game running. Type play to start the 8-job challenge."
    }

    ## The campaign as one save line: `game` and the seventeen numbers.
    text = |m| {
        prev_flag = if m.has_prev { "1" } else { "0" }
        "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
    }

    ## The app's own save `base` with the campaign line after it, on a new
    ## line when the base has several, or `base` alone when no campaign runs.
    attach = |base, m| if m.game_status == 0 {
        base
    } else if base == "" {
        text(m)
    } else if Str.contains(base, "\n") {
        "${base}\n${text(m)}"
    } else {
        "${base} ${text(m)}"
    }

    ## A save cut into the app's own part and the campaign line's words,
    ## which are empty when the save has no campaign.
    split : Str -> { base : Str, game_words : List(Str) }
    split = |saved| {
        nl_parts = Str.split_on(saved, "\ngame ")
        sp_parts = Str.split_on(saved, " game ")
        if List.len(nl_parts) == 2 {
            { base: Tokens.arg(nl_parts, 0), game_words: Str.split_on("game ${Tokens.arg(nl_parts, 1)}", " ") }
        } else if Str.starts_with(saved, "game ") {
            { base: "", game_words: Str.split_on(saved, " ") }
        } else if List.len(sp_parts) == 2 {
            { base: Tokens.arg(sp_parts, 0), game_words: Str.split_on("game ${Tokens.arg(sp_parts, 1)}", " ") }
        } else {
            { base: saved, game_words: [] }
        }
    }

    ## Whether `words` are a campaign line this kit wrote, with every number
    ## in range and picks from 1 to `max_pick`.
    valid_words : List(Str), U64 -> Bool
    valid_words = |words, max_pick| {
        n = |i| count(Tokens.arg(words, i))
        List.len(words) == 18
            and Tokens.arg(words, 0) == "game"
            and n(1) >= 1 and n(1) <= 8 and n(2) <= 100000
            and n(3) <= 3 and n(4) <= 3 and n(5) >= 1 and n(5) <= max_pick
            and n(6) <= 3 and n(7) <= 8 and n(8) >= 1 and n(8) <= 3
            and n(9) <= 8
            and n(10) <= 100000
            and n(11) <= 3
            and n(12) <= 3
            and n(13) >= 1
            and n(13) <= max_pick
            and n(14) <= 3
            and n(15) <= 8
            and n(16) <= 3
            and n(17) <= 1
    }

    ## The model with the campaign read back from checked `words`.
    from_words = |m, words| {
        n = |i| count(Tokens.arg(words, i))
        { ..m,
            game_level: n(1),
            game_score: n(2),
            game_lives: n(3),
            game_tries: n(4),
            game_pick: n(5),
            game_hints: n(6),
            game_streak: n(7),
            game_status: n(8),
            prev_level: n(9),
            prev_score: n(10),
            prev_lives: n(11),
            prev_tries: n(12),
            prev_pick: n(13),
            prev_hints: n(14),
            prev_streak: n(15),
            prev_status: n(16),
            has_prev: n(17) == 1,
        }
    }

    ## Restore a save: `base` reads the app's own part, `valid` checks the
    ## campaign words and `with_game` applies them. A save whose campaign
    ## line is not valid gives `fallback`.
    restore = |saved, base, valid, with_game, fallback| {
        parts = split(saved)
        if List.is_empty(parts.game_words) {
            base(parts.base)
        } else if valid(parts.game_words) {
            with_game(base(parts.base), parts.game_words)
        } else {
            fallback
        }
    }
}

## One to six ASCII digits, or a sentinel above every valid field.
count : Str -> U64
count = |word| {
    bytes = Str.to_utf8(word)
    if List.is_empty(bytes) or List.len(bytes) > 6 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        1000000000
    } else {
        List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
    }
}
