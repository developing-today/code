import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Quote of the Day (QOTD) — Pure deterministic daily quote viewer.
##
## Features:
## - Curated built-in corpus of 10 classic programming and systems quotes.
## - Deterministic daily quote selection by `YYYY-MM-DD` date string or numeric
##   day seed (identical date always selects the identical quote).
## - Empty-corpus fallback (`clear_corpus`): cleanly falls back to a curated
##   quote with `fallback: true` and non-empty text.
## - Quote submission (`submit <author> | <text>` or `add <text>`), date
##   selection (`date <YYYY-MM-DD>`), navigation (`next`, `prev`), corpus reset
##   (`reset_corpus`), and oversize banner test (`oversize`).
## - Who-said-it quiz (`play`/`quiz`, 10 rounds) and an additive arcade
##   challenge (`challenge [seed]`, 6 escalating rounds, 3 lives, 600+ wins;
##   `answer`/`guess`, escalating-cost `hint`, `next` skips, `restart`,
##   `quit` leaves the challenge). Declared button row:
##   `[Challenge] [Hint] [Next] [Help]`.
## - Unicode-aware banner truncation: `banner` is guaranteed `<= 120` chars;
##   any formatted quote exceeding 120 chars truncates to 119 chars + `…` (`\u(2026)`).

Quote : {
    author : Str,
    text : Str,
}

ResolvedQuote : {
    author : Str,
    text : Str,
    banner : Str,
    banner_chars : U64,
    fallback : Bool,
    selected_index : U64,
}

Model : {
    corpus : List(Quote),
    date_seed : Str,
    offset : U64,
    oversize_mode : Bool,
    steps : U64,
    last_msg : Str,
    quiz_round : U64,
    quiz_total : U64,
    quiz_score : U64,
    quiz_streak : U64,
    quiz_best : U64,
    quiz_correct : U64,
    quiz_target : U64,
    quiz_choices : List(U64),
    quiz_hint : Bool,
    quiz_seed : U64,
    ch_round : U64,
    ch_total : U64,
    ch_score : U64,
    ch_lives : U64,
    ch_streak : U64,
    ch_best : U64,
    ch_correct : U64,
    ch_target : U64,
    ch_choices : List(U64),
    ch_hint_level : U64,
    ch_seed : U64,
}

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

default_corpus : List(Quote)
default_corpus = [
    { author: "Edsger W. Dijkstra", text: "Simplicity is prerequisite for reliability." },
    { author: "Ken Thompson", text: "When in doubt, use brute force." },
    { author: "Brian Kernighan", text: "Debugging is twice as hard as writing the code in the first place." },
    { author: "Donald Knuth", text: "Premature optimization is the root of all evil." },
    { author: "C. A. R. Hoare", text: "Make it so simple that there are obviously no deficiencies." },
    { author: "Alan Perlis", text: "Simplicity does not precede complexity, but follows it." },
    { author: "Rob Pike", text: "Data dominates; choose the right data structures and algorithms follow." },
    { author: "Butler Lampson", text: "All problems in computer science can be solved by another level of indirection." },
    { author: "Fred Brooks", text: "Adding manpower to a late software project makes it later." },
    { author: "Barbara Liskov", text: "Modular design is the key to building systems that endure." },
]

fallback_quote : Quote
fallback_quote = {
    author: "Edsger W. Dijkstra",
    text: "Simplicity is prerequisite for reliability.",
}

oversize_quote : Quote
oversize_quote = {
    author: "Systems Engineering Handbook",
    text: "Reliable distributed systems emerge when every protocol boundary enforces strict invariants, explicit capability separation, deterministic replay, lossless snapshots, and calm legible degradation under partial failure across every transport surface.",
}

init : U64 -> Model
init = |seed| {
    date_seed = if seed == 0 { "2026-11-30" } else { U64.to_str(seed) }
    {
        corpus: default_corpus,
        date_seed: date_seed,
        offset: 0,
        oversize_mode: Bool.False,
        steps: 0,
        last_msg: "READY qotd date=${date_seed} corpus=${U64.to_str(List.len(default_corpus))} [play] who-said-it quiz [Challenge] [Hint] [Next] [Help]",
        quiz_round: 0,
        quiz_total: 0,
        quiz_score: 0,
        quiz_streak: 0,
        quiz_best: 0,
        quiz_correct: 0,
        quiz_target: 0,
        quiz_choices: [],
        quiz_hint: Bool.False,
        quiz_seed: seed,
        ch_round: 0,
        ch_total: 6,
        ch_score: 0,
        ch_lives: 3,
        ch_streak: 0,
        ch_best: 0,
        ch_correct: 0,
        ch_target: 0,
        ch_choices: [],
        ch_hint_level: 0,
        ch_seed: 42,
    }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => model
        "date" => handle_date(model, cmd)
        "submit" => handle_submit(model, cmd)
        "add" => handle_add(model, cmd)
        "play" => start_quiz(model)
        "quiz" => start_quiz(model)
        "challenge" => start_challenge(model, cmd)
        "answer" => handle_answer(model, cmd)
        "guess" => if ch_active(model) { handle_answer(model, cmd) } else { handle_guess(model, cmd) }
        "1" => if ch_active(model) { ch_answer_index(model, 0) } else { guess_index(model, 0) }
        "2" => if ch_active(model) { ch_answer_index(model, 1) } else { guess_index(model, 1) }
        "3" => if ch_active(model) { ch_answer_index(model, 2) } else { guess_index(model, 2) }
        "4" => if ch_active(model) { ch_answer_index(model, 3) } else { guess_index(model, 3) }
        "hint" => if ch_active(model) { ch_hint_cmd(model) } else { quiz_hint_cmd(model) }
        "skip" => if ch_active(model) { ch_skip(model) } else { guess_index(model, 99) }
        "restart" => restart_challenge(model)
        "next" => if ch_active(model) { ch_skip(model) } else if quiz_active(model) { guess_index(model, 99) } else { handle_step(model, Bool.True) }
        "prev" => handle_step(model, Bool.False)
        "clear_corpus" => {
            ..model,
            corpus: [],
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            quiz_round: 0,
            quiz_choices: [],
            ch_round: 0,
            ch_choices: [],
            last_msg: "CORPUS_CLEARED fallback=true",
        }
        "reset_corpus" => reset_corpus_cmd(model)
        "reset" => reset_corpus_cmd(model)
        "oversize" => {
            next_m = {
                ..model,
                oversize_mode: Bool.True,
                steps: model.steps + 1,
                last_msg: "",
            }
            resolved = active_quote(next_m)
            {
                ..next_m,
                last_msg: "OVERSIZE_BANNER chars=${U64.to_str(resolved.banner_chars)} ${resolved.banner}",
            }
        }
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: [Challenge] [Hint] [Next] [Help] | challenge [seed] arcade: 6 rounds, 3 lives, 600+ wins (answer/guess 1-4 or author name, hint costs escalating points, next skips a round, restart same seed, quit leaves challenge) | [quiz] [hint] [next] [prev] [help] [reset] | [play] who-said-it quiz (guess 1-4, [skip]) | date <YYYY-MM-DD> | submit <author> | <text> | add <text> | clear_corpus | reset_corpus | oversize | quit",
        }
        "quit" => quit_cmd(model)
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command}",
        }
    }
}


# --- Who-said-it quiz -------------------------------------------------------
# 10 rounds (or corpus size): quote shown without its author, four author
# choices as [1]-[4] buttons. Correct pays 100 + streak bonus, hint costs
# 25 and reveals initials, 600+ wins. Authors are masked in the view while
# a quiz is live so the corpus list cannot leak the answer.
quiz_active : Model -> Bool
quiz_active = |model| model.quiz_round >= 1 and model.quiz_round <= model.quiz_total

quiz_grade : U64 -> Str
quiz_grade = |score| if score >= 1200 { "S" } else if score >= 900 { "A" } else if score >= 600 { "B" } else if score >= 350 { "C" } else { "D" }

quiz_pick : U64, U64, U64 -> U64
quiz_pick = |seed, round, n| (hash_seed("${seed.to_str()}:${round.to_str()}") + round * 7) % n

quiz_choices_for : Model, U64, U64 -> List(U64)
quiz_choices_for = |model, round, target| {
    n = List.len(model.corpus)
    want = if n < 4 { n } else { 4 }
    slot = quiz_pick(model.quiz_seed + 99, round, want)
    others = List.keep_if(List.map_with_index(model.corpus, |_q, i| i), |i| i != target)
    start = quiz_pick(model.quiz_seed + 7, round, n)
    rotated = List.concat(List.drop_first(others, start % List.len(others)), List.take_first(others, start % List.len(others)))
    picked = List.take_first(rotated, want - 1)
    List.concat(List.concat(List.take_first(picked, slot), [target]), List.drop_first(picked, slot))
}

quiz_prompt : Model -> Str
quiz_prompt = |model| {
    q = List.get(model.corpus, model.quiz_target) ?? fallback_quote
    choices = Str.join_with(List.map_with_index(model.quiz_choices, |idx, i| {
        author = (List.get(model.corpus, idx) ?? fallback_quote).author
        "[${(i + 1).to_str()}] ${author}"
    }), "  ")
    hint = if model.quiz_hint { " Hint: initials ${initials(q.author)}." } else { "" }
    danger = if model.quiz_round + 2 >= model.quiz_total and model.quiz_score < 350 { " DANGER: ${ (600 - model.quiz_score).to_str() } points still needed to win." } else { "" }
    streak_callout = if model.quiz_streak >= 3 { " STREAK x${model.quiz_streak.to_str()} on fire!" } else { "" }
    "QUIZ round ${model.quiz_round.to_str()}/${model.quiz_total.to_str()} score ${model.quiz_score.to_str()} streak ${model.quiz_streak.to_str()} (600 wins). Who said: \"${q.text}\" ${choices} [hint] [skip]${hint}${danger}${streak_callout}"
}

initials : Str -> Str
initials = |author| Str.join_with(List.map(Str.split_on(author, " "), |word| {
    first = List.get(Str.to_utf8(word), 0) ?? 63
    Str.from_utf8_lossy([first])
}), ".")

start_quiz : Model -> Model
start_quiz = |model| {
    n = List.len(model.corpus)
    if n < 2 {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: quiz needs at least 2 quotes; reset_corpus first." }
    } else {
        total = if n < 10 { n } else { 10 }
        seed = model.quiz_seed + model.steps + 1
        base = { ..model, quiz_round: 1, quiz_total: total, quiz_score: 0, quiz_streak: 0, quiz_best: 0, quiz_correct: 0, quiz_hint: Bool.False, quiz_seed: seed, ch_round: 0, ch_choices: [], oversize_mode: Bool.False, steps: model.steps + 1 }
        target = quiz_pick(seed, 1, n)
        ready = { ..base, quiz_target: target, quiz_choices: quiz_choices_for(base, 1, target) }
        { ..ready, last_msg: quiz_prompt(ready) }
    }
}

quiz_hint_cmd : Model -> Model
quiz_hint_cmd = |model| {
    if !quiz_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: enter play to start the quiz first." }
    } else if model.quiz_hint {
        { ..model, steps: model.steps + 1, last_msg: quiz_prompt(model) }
    } else {
        next = { ..model, quiz_hint: Bool.True, quiz_score: if model.quiz_score >= 25 { model.quiz_score - 25 } else { 0 }, steps: model.steps + 1 }
        { ..next, last_msg: quiz_prompt(next) }
    }
}

handle_guess : Model, Line.Command -> Model
handle_guess = |model, cmd| {
    rest = trim_str(RocText.split_first_word(cmd.raw).rest)
    if rest == "1" { guess_index(model, 0) }
    else if rest == "2" { guess_index(model, 1) }
    else if rest == "3" { guess_index(model, 2) }
    else if rest == "4" { guess_index(model, 3) }
    else if rest == "" { { ..model, steps: model.steps + 1, last_msg: "ERROR: guess 1, 2, 3 or 4." } }
    else {
        # Free-text author guess: match a choice by full name or surname.
        found = List.fold_with_index(model.quiz_choices, 99, |acc, idx, i| {
            author = (List.get(model.corpus, idx) ?? fallback_quote).author
            if acc == 99 and (author == rest or Str.ends_with(author, " ${rest}")) { i } else { acc }
        })
        if found == 99 {
            { ..model, steps: model.steps + 1, last_msg: "ERROR: not one of the choices; guess 1-4." }
        } else {
            guess_index(model, found)
        }
    }
}

guess_index : Model, U64 -> Model
guess_index = |model, choice| {
    if !quiz_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: enter play to start the quiz first." }
    } else {
        answer = List.get(model.corpus, model.quiz_target) ?? fallback_quote
        picked = List.get(model.quiz_choices, choice)
        hit = picked == Ok(model.quiz_target)
        streak = if hit { model.quiz_streak + 1 } else { 0 }
        points = if hit { 100 + model.quiz_streak * 25 } else { 0 }
        verdict = if hit {
            "Correct: ${answer.author} (+${points.to_str()})."
        } else if choice == 99 {
            "Skipped: it was ${answer.author}."
        } else {
            "Wrong: it was ${answer.author}."
        }
        advanced = {
            ..model,
            quiz_score: model.quiz_score + points,
            quiz_streak: streak,
            quiz_best: if streak > model.quiz_best { streak } else { model.quiz_best },
            quiz_correct: model.quiz_correct + (if hit { 1 } else { 0 }),
            quiz_hint: Bool.False,
            steps: model.steps + 1,
        }
        if model.quiz_round >= model.quiz_total {
            done = { ..advanced, quiz_round: model.quiz_total + 1, quiz_choices: [] }
            result = if done.quiz_score >= 600 { "QUIZ WON" } else { "QUIZ LOST" }
            { ..done, last_msg: "${verdict} ${result}: score ${done.quiz_score.to_str()} grade ${quiz_grade(done.quiz_score)}, ${done.quiz_correct.to_str()}/${done.quiz_total.to_str()} correct, best streak ${done.quiz_best.to_str()}. [play] rematch" }
        } else {
            round = model.quiz_round + 1
            target = quiz_pick(model.quiz_seed, round, List.len(model.corpus))
            ready = { ..advanced, quiz_round: round, quiz_target: target, quiz_choices: quiz_choices_for(advanced, round, target) }
            { ..ready, last_msg: "${verdict} ${quiz_prompt(ready)}" }
        }
    }
}

# --- Arcade challenge -------------------------------------------------------
# Additive to the quiz above (`play` stays the quiz alias; `guess`/`hint`/
# `next`/bare 1-4 route here only while a challenge is live). 6 escalating
# who-said-it rounds, deterministic from the seed (default 42): base points
# rise 100/125/150/175/200/225 plus a 10-per-streak bonus, 3 lives, a wrong
# answer costs a life, `next` skips (streak lost, no life), hints escalate
# within a round and across rounds, 600+ with lives left wins. Authors are
# masked in view/layout/stdio/records while live, like the quiz.
# Round encoding mirrors the quiz: 0 idle, 1..6 live, 7 finished.
ch_active : Model -> Bool
ch_active = |model| model.ch_round >= 1 and model.ch_round <= model.ch_total

ch_target_for : U64, U64, U64 -> U64
ch_target_for = |seed, round, n| {
    step = match seed % 4 {
        0 => 1
        1 => 3
        2 => 7
        _ => 9
    }
    rounds_in = if round >= 1 { round - 1 } else { 0 }
    (quiz_pick(seed, 1, n) + rounds_in * step) % n
}

ch_choices_for : Model, U64, U64 -> List(U64)
ch_choices_for = |model, round, target| {
    n = List.len(model.corpus)
    slot = quiz_pick(model.ch_seed + 99, round, 4)
    others = List.keep_if(List.map_with_index(model.corpus, |_q, i| i), |i| i != target)
    start = quiz_pick(model.ch_seed + 7, round, n)
    rotated = List.concat(List.drop_first(others, start % List.len(others)), List.take_first(others, start % List.len(others)))
    picked = List.take_first(rotated, 3)
    List.concat(List.concat(List.take_first(picked, slot), [target]), List.drop_first(picked, slot))
}

ch_base_points : U64 -> U64
ch_base_points = |round| 100 + (if round >= 1 { round - 1 } else { 0 }) * 25

ch_hint_cost : U64, U64 -> U64
ch_hint_cost = |round, level| 25 * level + (if round >= 1 { round - 1 } else { 0 }) * 5

ch_hint_text : Model -> Str
ch_hint_text = |model| {
    q = List.get(model.corpus, model.ch_target) ?? fallback_quote
    words = Str.split_on(q.author, " ")
    surname = List.get(words, if List.is_empty(words) { 0 } else { List.len(words) - 1 }) ?? q.author
    eliminated = List.fold(model.ch_choices, "", |acc, idx| {
        author = (List.get(model.corpus, idx) ?? fallback_quote).author
        if acc == "" and idx != model.ch_target { author } else { acc }
    })
    body = match model.ch_hint_level {
        1 => "initials ${initials(q.author)}"
        2 => "surname starts with ${initials(surname)}, quote has ${U64.to_str(List.len(Str.split_on(q.text, " ")))} words"
        _ => "not ${eliminated}"
    }
    " Hint (-${U64.to_str(ch_hint_cost(model.ch_round, model.ch_hint_level))}): ${body}."
}

ch_prompt : Model -> Str
ch_prompt = |model| {
    q = List.get(model.corpus, model.ch_target) ?? fallback_quote
    choices = Str.join_with(List.map_with_index(model.ch_choices, |idx, i| {
        author = (List.get(model.corpus, idx) ?? fallback_quote).author
        "[${(i + 1).to_str()}] ${author}"
    }), "  ")
    hint = if model.ch_hint_level >= 1 { ch_hint_text(model) } else { "" }
    danger = if model.ch_lives == 1 { " DANGER: 1 life left - one more wrong answer ends the challenge!" } else { "" }
    streak_callout = if model.ch_streak >= 3 { " STREAK x${model.ch_streak.to_str()} on fire!" } else { "" }
    "CHALLENGE round ${model.ch_round.to_str()}/${model.ch_total.to_str()} score ${model.ch_score.to_str()} lives ${model.ch_lives.to_str()} streak ${model.ch_streak.to_str()} (goal: 600+ and survive; this round pays ${U64.to_str(ch_base_points(model.ch_round))}+streak bonus). Who said: \"${q.text}\" ${choices} answer 1-4 or author name [Challenge] [Hint] [Next] [Help]${hint}${danger}${streak_callout}"
}

ch_status : Model -> Str
ch_status = |model| {
    if ch_active(model) {
        "Challenge round ${model.ch_round.to_str()}/${model.ch_total.to_str()} score ${model.ch_score.to_str()} lives ${model.ch_lives.to_str()} streak ${model.ch_streak.to_str()} goal 600+ [Challenge] [Hint] [Next] [Help]"
    } else if model.ch_total >= 1 and model.ch_round > model.ch_total {
        if Str.contains(model.last_msg, "WIN") or Str.contains(model.last_msg, "GAME OVER") {
            "${model.last_msg} [Challenge] [Hint] [Next] [Help]"
        } else {
            "Challenge finished score ${model.ch_score.to_str()} lives ${model.ch_lives.to_str()} correct ${model.ch_correct.to_str()}/${model.ch_total.to_str()} [Challenge] [Hint] [Next] [Help]"
        }
    } else {
        "Challenge: 6 escalating rounds, 3 lives, 600+ wins - type challenge [seed]. [Challenge] [Hint] [Next] [Help]"
    }
}

start_challenge : Model, Line.Command -> Model
start_challenge = |model, cmd| {
    rest = trim_str(RocText.split_first_word(cmd.raw).rest)
    if rest == "" {
        start_challenge_with_seed(model, 42)
    } else if List.all(Str.to_utf8(rest), is_date_digit) {
        start_challenge_with_seed(model, parse_u64_or(rest, 0))
    } else {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: challenge seed must be a number, e.g. challenge 42." }
    }
}

start_challenge_with_seed : Model, U64 -> Model
start_challenge_with_seed = |model, seed| {
    n = List.len(model.corpus)
    if n < 4 {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: challenge needs at least 4 quotes; reset_corpus first." }
    } else {
        base = { ..model, quiz_round: 0, quiz_choices: [], ch_round: 1, ch_total: 6, ch_score: 0, ch_lives: 3, ch_streak: 0, ch_best: 0, ch_correct: 0, ch_hint_level: 0, ch_seed: seed, oversize_mode: Bool.False, steps: model.steps + 1 }
        target = ch_target_for(seed, 1, n)
        ready = { ..base, ch_target: target, ch_choices: ch_choices_for(base, 1, target) }
        { ..ready, last_msg: ch_prompt(ready) }
    }
}

restart_challenge : Model -> Model
restart_challenge = |model| start_challenge_with_seed(model, model.ch_seed)

quit_cmd : Model -> Model
quit_cmd = |model| {
    if ch_active(model) {
        { ..model, ch_round: 0, ch_choices: [], ch_hint_level: 0, steps: model.steps + 1, last_msg: "BYE qotd (challenge abandoned at round ${model.ch_round.to_str()}/${model.ch_total.to_str()} score ${model.ch_score.to_str()}; challenge to retry)" }
    } else {
        { ..model, steps: model.steps + 1, last_msg: "BYE qotd" }
    }
}

ch_hint_cmd : Model -> Model
ch_hint_cmd = |model| {
    if !ch_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: no challenge in progress; enter challenge to start." }
    } else if model.ch_hint_level >= 3 {
        { ..model, steps: model.steps + 1, last_msg: "${ch_prompt(model)} Hint: no more hints this round." }
    } else {
        level = model.ch_hint_level + 1
        cost = ch_hint_cost(model.ch_round, level)
        nxt = { ..model, ch_hint_level: level, ch_score: if model.ch_score >= cost { model.ch_score - cost } else { 0 }, steps: model.steps + 1 }
        { ..nxt, last_msg: ch_prompt(nxt) }
    }
}

handle_answer : Model, Line.Command -> Model
handle_answer = |model, cmd| {
    if !ch_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: no challenge in progress; enter challenge to start." }
    } else {
        rest = trim_str(RocText.split_first_word(cmd.raw).rest)
        if rest == "1" { ch_answer_index(model, 0) }
        else if rest == "2" { ch_answer_index(model, 1) }
        else if rest == "3" { ch_answer_index(model, 2) }
        else if rest == "4" { ch_answer_index(model, 3) }
        else if rest == "" { { ..model, steps: model.steps + 1, last_msg: "ERROR: answer 1, 2, 3 or 4 (or an author name)." } }
        else {
            found = List.fold_with_index(model.ch_choices, 99, |acc, idx, i| {
                author = (List.get(model.corpus, idx) ?? fallback_quote).author
                if acc == 99 and (author == rest or Str.ends_with(author, " ${rest}")) { i } else { acc }
            })
            if found == 99 {
                { ..model, steps: model.steps + 1, last_msg: "ERROR: not one of the choices; answer 1-4." }
            } else {
                ch_answer_index(model, found)
            }
        }
    }
}

ch_answer_index : Model, U64 -> Model
ch_answer_index = |model, choice| {
    if !ch_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: no challenge in progress; enter challenge to start." }
    } else if choice >= List.len(model.ch_choices) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: answer 1, 2, 3 or 4 (or an author name)." }
    } else {
        answer = List.get(model.corpus, model.ch_target) ?? fallback_quote
        picked_idx = List.get(model.ch_choices, choice) ?? model.ch_target
        picked = List.get(model.corpus, picked_idx) ?? fallback_quote
        hit = picked_idx == model.ch_target
        points = if hit { ch_base_points(model.ch_round) + model.ch_streak * 10 } else { 0 }
        streak = if hit { model.ch_streak + 1 } else { 0 }
        lives = if hit { model.ch_lives } else if model.ch_lives >= 1 { model.ch_lives - 1 } else { 0 }
        verdict = if hit {
            "Correct: ${answer.author} (+${points.to_str()})."
        } else {
            "Wrong: you picked ${picked.author}; it was ${answer.author}. Lives left ${lives.to_str()}."
        }
        ch_advance(model, verdict, model.ch_score + points, lives, streak, model.ch_correct + (if hit { 1 } else { 0 }))
    }
}

ch_skip : Model -> Model
ch_skip = |model| {
    if !ch_active(model) {
        { ..model, steps: model.steps + 1, last_msg: "ERROR: no challenge in progress; enter challenge to start." }
    } else {
        answer = List.get(model.corpus, model.ch_target) ?? fallback_quote
        ch_advance(model, "Skipped: it was ${answer.author}.", model.ch_score, model.ch_lives, 0, model.ch_correct)
    }
}

ch_advance : Model, Str, U64, U64, U64, U64 -> Model
ch_advance = |model, verdict, score, lives, streak, correct| {
    advanced = {
        ..model,
        ch_score: score,
        ch_lives: lives,
        ch_streak: streak,
        ch_best: if streak > model.ch_best { streak } else { model.ch_best },
        ch_correct: correct,
        ch_hint_level: 0,
        steps: model.steps + 1,
    }
    if lives == 0 or model.ch_round >= model.ch_total {
        done = { ..advanced, ch_round: model.ch_total + 1, ch_choices: [] }
        result = if lives >= 1 and score >= 600 { "WIN" } else { "GAME OVER" }
        { ..done, last_msg: "${verdict} ${result}: challenge score ${done.ch_score.to_str()} (goal 600), lives ${done.ch_lives.to_str()}, ${done.ch_correct.to_str()}/${done.ch_total.to_str()} correct, best streak ${done.ch_best.to_str()}. [Challenge] rematch, restart for same seed" }
    } else {
        round = model.ch_round + 1
        target = ch_target_for(model.ch_seed, round, List.len(model.corpus))
        ready = { ..advanced, ch_round: round, ch_target: target, ch_choices: ch_choices_for(advanced, round, target) }
        { ..ready, last_msg: "${verdict} ${ch_prompt(ready)}" }
    }
}

reset_corpus_cmd : Model -> Model
reset_corpus_cmd = |model| {
    ..model,
    corpus: default_corpus,
    offset: 0,
    oversize_mode: Bool.False,
    steps: model.steps + 1,
    quiz_round: 0,
    quiz_choices: [],
    ch_round: 0,
    ch_choices: [],
    last_msg: "CORPUS_RESET size=${U64.to_str(List.len(default_corpus))}",
}

handle_date : Model, Line.Command -> Model
handle_date = |model, cmd| {
    d = trim_str(Line.format_line(RocText.split_first_word(cmd.raw).rest))
    if d == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_date",
        }
    } else if !valid_date_seed(d) {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_date",
        }
    } else {
        next_m = {
            ..model,
            date_seed: d,
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "",
        }
        resolved = active_quote(next_m)
        {
            ..next_m,
            last_msg: "DATE=${d} index=${U64.to_str(resolved.selected_index)} ${resolved.banner}",
        }
    }
}

# Keep decimal seeds opaque for stable hashing; only calendar-shaped
# inputs are interpreted using the proleptic Gregorian month lengths.
valid_date_seed : Str -> Bool
valid_date_seed = |value| {
    bytes = Str.to_utf8(value)
    if !List.is_empty(bytes) and List.all(bytes, is_date_digit) {
        Bool.True
    } else if List.len(bytes) != 10 or byte_at(bytes, 4) != 45 or byte_at(bytes, 7) != 45 {
        Bool.False
    } else {
        year_bytes = List.sublist(bytes, { start: 0, len: 4 })
        month_bytes = List.sublist(bytes, { start: 5, len: 2 })
        day_bytes = List.sublist(bytes, { start: 8, len: 2 })
        if List.all(year_bytes, is_date_digit) and List.all(month_bytes, is_date_digit) and List.all(day_bytes, is_date_digit) {
            year = date_part(year_bytes)
            month = date_part(month_bytes)
            day = date_part(day_bytes)
            leap = year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
            last = match month {
                2 => if leap { 29 } else { 28 }
                4 | 6 | 9 | 11 => 30
                _ => 31
            }
            year > 0 and month >= 1 and month <= 12 and day >= 1 and day <= last
        } else {
            Bool.False
        }
    }
}

is_date_digit : U8 -> Bool
is_date_digit = |b| b >= 48 and b <= 57

date_part : List(U8) -> U64
date_part = |digits| List.fold(digits, 0.U64, |acc, b| acc * 10 + (b - 48).to_u64())

handle_submit : Model, Line.Command -> Model
handle_submit = |model, cmd| {
    body = trim_str(RocText.split_first_word(cmd.raw).rest)
    if body == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_quote",
        }
    } else {
        split = split_once_byte(body, 124)
        author = if split.found {
            a = trim_str(split.left)
            if a == "" { "Anonymous" } else { a }
        } else {
            "Anonymous"
        }
        text = if split.found {
            trim_str(split.right)
        } else {
            trim_str(split.left)
        }
        if text == "" {
            {
                ..model,
                steps: model.steps + 1,
                last_msg: "ERROR: empty_quote_text",
            }
        } else {
            append_quote_and_select(model, { author: author, text: text })
        }
    }
}

handle_add : Model, Line.Command -> Model
handle_add = |model, cmd| {
    text = trim_str(RocText.split_first_word(cmd.raw).rest)
    if text == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_quote_text",
        }
    } else {
        append_quote_and_select(model, { author: "Anonymous", text: text })
    }
}

append_quote_and_select : Model, Quote -> Model
append_quote_and_select = |model, q| {
    new_corpus = List.append(model.corpus, q)
    n = List.len(new_corpus)
    target_idx = n - 1
    base_idx = hash_seed(model.date_seed) % n
    new_offset = if target_idx >= base_idx {
        target_idx - base_idx
    } else {
        n - (base_idx - target_idx)
    }
    banner = format_banner(q)
    {
        ..model,
        corpus: new_corpus,
        offset: new_offset,
        oversize_mode: Bool.False,
        steps: model.steps + 1,
        last_msg: "SUBMITTED size=${U64.to_str(n)} ${banner}",
    }
}

handle_step : Model, Bool -> Model
handle_step = |model, forward| {
    n = List.len(model.corpus)
    if n == 0 {
        {
            ..model,
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "FALLBACK_ACTIVE corpus=0",
        }
    } else {
        next_offset = if forward {
            (model.offset + 1) % n
        } else {
            (model.offset + n - (1 % n)) % n
        }
        next_m = {
            ..model,
            offset: next_offset,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "",
        }
        resolved = active_quote(next_m)
        dir_label = if forward { "NEXT" } else { "PREV" }
        {
            ..next_m,
            last_msg: "${dir_label} index=${U64.to_str(resolved.selected_index)} ${resolved.banner}",
        }
    }
}

# --- Deterministic Selection & Banner Truncation ---------------------------

active_quote : Model -> ResolvedQuote
active_quote = |model| {
    if model.oversize_mode {
        banner = format_banner(oversize_quote)
        {
            author: oversize_quote.author,
            text: oversize_quote.text,
            banner: banner,
            banner_chars: count_chars(banner),
            fallback: List.is_empty(model.corpus),
            selected_index: 0,
        }
    } else {
        n = List.len(model.corpus)
        if n == 0 {
            banner = format_banner(fallback_quote)
            {
                author: fallback_quote.author,
                text: fallback_quote.text,
                banner: banner,
                banner_chars: count_chars(banner),
                fallback: Bool.True,
                selected_index: 0,
            }
        } else {
            idx = (hash_seed(model.date_seed) + model.offset) % n
            q = List.get(model.corpus, idx) ?? fallback_quote
            banner = format_banner(q)
            {
                author: q.author,
                text: q.text,
                banner: banner,
                banner_chars: count_chars(banner),
                fallback: Bool.False,
                selected_index: idx,
            }
        }
    }
}

hash_seed : Str -> U64
hash_seed = |seed_str| {
    bytes = Str.to_utf8(seed_str)
    List.fold(bytes, 5381, |acc, b| {
        ((acc * 33) + b.to_u64() + 17) % 1000000007
    })
}

format_banner : Quote -> Str
format_banner = |q| {
    clean_text = Line.format_line(q.text)
    clean_author = Line.format_line(q.author)
    raw = "\"${clean_text}\" — ${clean_author}"
    truncate_banner_120(raw)
}

## Truncate UTF-8 text to at most 120 Unicode scalar characters.
## If > 120 chars, take first 119 chars and append `…` (U+2026: 0xE2 0x80 0xA6).
truncate_banner_120 : Str -> Str
truncate_banner_120 = |raw| {
    bytes = Str.to_utf8(raw)
    total_chars = utf8_char_count_bytes(bytes)
    if total_chars <= 120 {
        RocText.text_of(bytes)
    } else {
        cut = byte_offset_for_chars(bytes, 0, List.len(bytes), 0, 119)
        prefix = List.sublist(bytes, { start: 0, len: cut })
        with_ellipsis = List.concat(prefix, [226, 128, 166])
        RocText.text_of(with_ellipsis)
    }
}

count_chars : Str -> U64
count_chars = |s| utf8_char_count_bytes(Str.to_utf8(s))

utf8_char_count_bytes : List(U8) -> U64
utf8_char_count_bytes = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)

byte_offset_for_chars : List(U8), U64, U64, U64, U64 -> U64
byte_offset_for_chars = |bytes, idx, len, seen, limit| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        is_lead = b < 128 or b >= 192
        if is_lead and seen >= limit {
            idx
        } else {
            next_seen = if is_lead { seen + 1 } else { seen }
            byte_offset_for_chars(bytes, idx + 1, len, next_seen, limit)
        }
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    q = active_quote(model)
    badge = if q.fallback {
        Ui.alert("warning", "Empty corpus fallback active (curated quote displayed)")
    } else if model.oversize_mode {
        Ui.alert("info", "Oversize banner truncated to ${U64.to_str(q.banner_chars)} chars")
    } else {
        Ui.alert("success", "Deterministic daily quote for ${model.date_seed}")
    }

    corpus_items = if quiz_active(model) or ch_active(model) {
        [Ui.item_text("(authors hidden during the quiz)")]
    } else if List.is_empty(model.corpus) {
        [Ui.item_text("(corpus empty — curated fallback active)")]
    } else {
        List.map_with_index(model.corpus, |item, idx| {
            marker = if idx == q.selected_index and !model.oversize_mode { "* " } else { "  " }
            Ui.item_text("${marker}${item.author}: ${item.text}")
        })
    }

    status_bar = Ui.status_bar_text(
        "qotd",
        "date=${model.date_seed} corpus=${U64.to_str(List.len(model.corpus))} fallback=${bool_str(q.fallback)} banner_chars=${U64.to_str(q.banner_chars)} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("Quote of the Day", [
            Ui.heading(1, "Quote of the Day"),
            badge,
            Ui.card("Daily Banner (<= 120 chars)", if quiz_active(model) or ch_active(model) {
                [Ui.strong(model.last_msg)]
            } else {
                [
                    Ui.strong(q.banner),
                    Ui.text("Text: ${q.text}"),
                    Ui.emphasis("— ${q.author}"),
                ]
            }),
            Ui.panel("Curated Corpus (${U64.to_str(List.len(model.corpus))})", [
                Ui.list("ordered", corpus_items),
            ]),
            status_bar,
            Ui.text(ch_status(model)),
            Ui.text("[quiz] [hint] [next] [prev] [help] [reset]"),
        ]),
    ])

    doc = Ui.doc("Quote of the Day", root, [
        Ui.action("challenge", "challenge", "Challenge"),
        Ui.action("restart", "restart", "Restart Challenge"),
        Ui.action("play", "play", "Play Quiz"),
        Ui.action("quiz", "quiz", "Quiz"),
        Ui.action("guess1", "1", "Choice 1"),
        Ui.action("guess2", "2", "Choice 2"),
        Ui.action("guess3", "3", "Choice 3"),
        Ui.action("guess4", "4", "Choice 4"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("skip", "skip", "Skip"),
        Ui.action("prev", "prev", "Previous"),
        Ui.action("next", "next", "Next"),
        Ui.action("help", "help", "Help"),
        Ui.action("oversize", "oversize", "Test Oversize Banner"),
        Ui.action("clear", "clear_corpus", "Clear Corpus"),
        Ui.action("reset", "reset_corpus", "Reset Corpus"),
    ])
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    q = active_quote(model)
    header = "QOTD date=${model.date_seed} corpus=${U64.to_str(List.len(model.corpus))} fallback=${bool_str(q.fallback)} index=${U64.to_str(q.selected_index)} banner_chars=${U64.to_str(q.banner_chars)}"
    banner_line = if ch_active(model) { "CHALLENGE: ${model.last_msg}" } else if quiz_active(model) { "QUIZ: ${model.last_msg}" } else { "BANNER: ${q.banner}" }
    Line.format_lines([header, banner_line, model.last_msg, ch_status(model), "[quiz] [hint] [next] [prev] [help] [reset]"])
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    q = active_quote(model)
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("qotd") },
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "date", value: RocJson.String(model.date_seed) },
            { key: "author", value: RocJson.String(if ch_active(model) { "hidden" } else { q.author }) },
            { key: "text", value: RocJson.String(q.text) },
            { key: "banner", value: RocJson.String(if ch_active(model) { "hidden during challenge" } else { q.banner }) },
            { key: "banner_chars", value: RocJson.Number(U64.to_str(q.banner_chars)) },
            { key: "fallback", value: RocJson.Bool(q.fallback) },
            { key: "oversize", value: RocJson.Bool(model.oversize_mode) },
            { key: "corpus_size", value: RocJson.Number(U64.to_str(List.len(model.corpus))) },
            { key: "selected_index", value: RocJson.Number(U64.to_str(q.selected_index)) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "quiz_round", value: RocJson.Number(U64.to_str(model.quiz_round)) },
            { key: "quiz_score", value: RocJson.Number(U64.to_str(model.quiz_score)) },
            { key: "quiz_correct", value: RocJson.Number(U64.to_str(model.quiz_correct)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.ch_round)) },
            { key: "challenge_score", value: RocJson.Number(U64.to_str(model.ch_score)) },
            { key: "challenge_lives", value: RocJson.Number(U64.to_str(model.ch_lives)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.ch_streak)) },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    corpus_j = List.map(model.corpus, |item| {
        RocJson.Object([
            { key: "author", value: RocJson.String(item.author) },
            { key: "text", value: RocJson.String(item.text) },
        ])
    })
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.String("QOTD1") },
            { key: "corpus", value: RocJson.Array(corpus_j) },
            { key: "date_seed", value: RocJson.String(model.date_seed) },
            { key: "offset", value: RocJson.Number(U64.to_str(model.offset)) },
            { key: "oversize_mode", value: RocJson.Bool(model.oversize_mode) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "quiz_round", value: RocJson.Number(U64.to_str(model.quiz_round)) },
            { key: "quiz_total", value: RocJson.Number(U64.to_str(model.quiz_total)) },
            { key: "quiz_score", value: RocJson.Number(U64.to_str(model.quiz_score)) },
            { key: "quiz_streak", value: RocJson.Number(U64.to_str(model.quiz_streak)) },
            { key: "quiz_best", value: RocJson.Number(U64.to_str(model.quiz_best)) },
            { key: "quiz_correct", value: RocJson.Number(U64.to_str(model.quiz_correct)) },
            { key: "quiz_target", value: RocJson.Number(U64.to_str(model.quiz_target)) },
            { key: "quiz_choices", value: RocJson.Array(List.map(model.quiz_choices, |i| RocJson.Number(U64.to_str(i)))) },
            { key: "quiz_hint", value: RocJson.Bool(model.quiz_hint) },
            { key: "quiz_seed", value: RocJson.Number(U64.to_str(model.quiz_seed)) },
            { key: "ch_round", value: RocJson.Number(U64.to_str(model.ch_round)) },
            { key: "ch_total", value: RocJson.Number(U64.to_str(model.ch_total)) },
            { key: "ch_score", value: RocJson.Number(U64.to_str(model.ch_score)) },
            { key: "ch_lives", value: RocJson.Number(U64.to_str(model.ch_lives)) },
            { key: "ch_streak", value: RocJson.Number(U64.to_str(model.ch_streak)) },
            { key: "ch_best", value: RocJson.Number(U64.to_str(model.ch_best)) },
            { key: "ch_correct", value: RocJson.Number(U64.to_str(model.ch_correct)) },
            { key: "ch_target", value: RocJson.Number(U64.to_str(model.ch_target)) },
            { key: "ch_choices", value: RocJson.Array(List.map(model.ch_choices, |i| RocJson.Number(U64.to_str(i)))) },
            { key: "ch_hint_level", value: RocJson.Number(U64.to_str(model.ch_hint_level)) },
            { key: "ch_seed", value: RocJson.Number(U64.to_str(model.ch_seed)) },
        ]),
    "{}")
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "QOTD1" {
            init(0)
        } else {
            date_seed = RocJson.get_string_or(obj, "date_seed", "2026-11-30")
            {
                corpus: decode_corpus(obj),
                date_seed: if date_seed == "" { "2026-11-30" } else { date_seed },
                offset: json_u64_or(obj, "offset", 0),
                oversize_mode: RocJson.get_bool_or(obj, "oversize_mode", Bool.False),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: RocJson.get_string_or(obj, "last_msg", "READY qotd"),
                quiz_round: json_u64_or(obj, "quiz_round", 0),
                quiz_total: json_u64_or(obj, "quiz_total", 0),
                quiz_score: json_u64_or(obj, "quiz_score", 0),
                quiz_streak: json_u64_or(obj, "quiz_streak", 0),
                quiz_best: json_u64_or(obj, "quiz_best", 0),
                quiz_correct: json_u64_or(obj, "quiz_correct", 0),
                quiz_target: json_u64_or(obj, "quiz_target", 0),
                quiz_choices: decode_choices(obj, "quiz_choices"),
                quiz_hint: RocJson.get_bool_or(obj, "quiz_hint", Bool.False),
                quiz_seed: json_u64_or(obj, "quiz_seed", 0),
                ch_round: json_u64_or(obj, "ch_round", 0),
                ch_total: json_u64_or(obj, "ch_total", 6),
                ch_score: json_u64_or(obj, "ch_score", 0),
                ch_lives: json_u64_or(obj, "ch_lives", 3),
                ch_streak: json_u64_or(obj, "ch_streak", 0),
                ch_best: json_u64_or(obj, "ch_best", 0),
                ch_correct: json_u64_or(obj, "ch_correct", 0),
                ch_target: json_u64_or(obj, "ch_target", 0),
                ch_choices: decode_choices(obj, "ch_choices"),
                ch_hint_level: json_u64_or(obj, "ch_hint_level", 0),
                ch_seed: json_u64_or(obj, "ch_seed", 42),
            }
        }
}

decode_choices : RocJson, Str -> List(U64)
decode_choices = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.map(items, |it| match RocJson.as_number(it) {
            Ok(s) => parse_u64_or(s, 0)
            Err(_) => 0
        })
        Err(_) => []
    }
    Err(_) => []
}

decode_corpus : RocJson -> List(Quote)
decode_corpus = |obj| match RocJson.get(obj, "corpus") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            t = RocJson.get_string_or(it, "text", "")
            a = RocJson.get_string_or(it, "author", "Anonymous")
            if t != "" {
                List.append(acc, { author: a, text: t })
            } else {
                acc
            }
        })
        Err(_) => default_corpus
    }
    Err(_) => default_corpus
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
}

split_once_byte : Str, U8 -> { found : Bool, left : Str, right : Str }
split_once_byte = |s, sep| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    pos = find_byte(bytes, sep, 0, len)
    if pos >= len {
        { found: Bool.False, left: RocText.text_of(bytes), right: "" }
    } else {
        left_b = List.sublist(bytes, { start: 0, len: pos })
        right_b = List.sublist(bytes, { start: pos + 1, len: len - pos - 1 })
        { found: Bool.True, left: RocText.text_of(left_b), right: RocText.text_of(right_b) }
    }
}

find_byte : List(U8), U8, U64, U64 -> U64
find_byte = |bytes, needle, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == needle { idx } else { find_byte(bytes, needle, idx + 1, len) }

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

trim_str : Str -> Str
trim_str = |s| RocText.text_of(trim_spaces_bytes(Str.to_utf8(Line.format_line(s))))

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

# --- Unit Expect Tests -----------------------------------------------------

# 1. Built-in curated corpus has >= 8 quotes and deterministic date selection
expect {
    m0 = init(0)
    m_a = update(m0, 1, "date 2026-11-30")
    m_b = update(update(m0, 1, "date 2026-12-01"), 1, "date 2026-11-30")
    qa = active_quote(m_a)
    qb = active_quote(m_b)
    List.len(m0.corpus) >= 8
    and !qa.fallback
    and qa.text == qb.text
    and qa.author == qb.author
    and qa.banner == qb.banner
}

# 2. Empty-corpus fallback sets fallback == true and returns non-empty curated text
expect {
    m0 = init(0)
    m1 = update(m0, 1, "clear_corpus")
    q = active_quote(m1)
    m2 = update(m1, 1, "reset_corpus")
    q2 = active_quote(m2)
    q.fallback
    and q.text != ""
    and q.banner != ""
    and List.is_empty(m1.corpus)
    and !q2.fallback
    and List.len(m2.corpus) >= 8
}

# 3. Quote submission via submit <author> | <text> and add <text>
expect {
    m0 = init(0)
    n0 = List.len(m0.corpus)
    m1 = update(m0, 1, "submit Grace Hopper | One accurate measurement is worth a thousand expert opinions.")
    q1 = active_quote(m1)
    m2 = update(m1, 1, "add Keep calm and verify invariants.")
    q2 = active_quote(m2)
    List.len(m1.corpus) == n0 + 1
    and q1.author == "Grace Hopper"
    and q1.text == "One accurate measurement is worth a thousand expert opinions."
    and List.len(m2.corpus) == n0 + 2
    and q2.author == "Anonymous"
    and q2.text == "Keep calm and verify invariants."
}

# 4. Oversize banner truncation: <= 120 chars and ends with U+2026 ellipsis
expect {
    m0 = init(0)
    m1 = update(m0, 1, "oversize")
    q = active_quote(m1)
    q.banner_chars <= 120
    and q.banner_chars == 120
    and Str.ends_with(q.banner, "\u(2026)")
    and !Line.has_escape(q.banner)
}

# 5. Next/prev navigation wraps deterministically across corpus
expect {
    m0 = init(0)
    q0 = active_quote(m0)
    m1 = update(m0, 1, "next")
    q1 = active_quote(m1)
    m2 = update(m1, 1, "prev")
    q2 = active_quote(m2)
    q1.selected_index != q0.selected_index
    and q2.selected_index == q0.selected_index
    and q2.text == q0.text
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants, escape-free stdio
expect {
    m0 = init(0)
    v = view(m0)
    l = layout(m0, 100, 30)
    r = records(m0)
    sv = stdio_view(m0)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"qotd\"")
    and Str.contains(r, "\"fallback\":false")
    and wants(m0) == "{}"
    and !Line.has_escape(sv)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "date 2026-12-15")
    m2 = update(m1, 1, "submit Ada Lovelace | Analytical elegance endures.")
    m3 = update(m2, 1, "oversize")
    s1 = snapshot(m3)
    rt = restore(s1)
    bad = restore("not-a-valid-snapshot")
    snapshot(rt) == s1
    and records(rt) == records(m3)
    and view(rt) == view(m3)
    and snapshot(bad) == snapshot(init(0))
}

expect {
    leap = update(init(0), 1, "date 2000-02-29")
    viewed = update(leap, 1, "next")
    bad_century = update(viewed, 1, "date 1900-02-29")
    bad_month = update(viewed, 1, "date 2026-13-01")
    bad_text = update(viewed, 1, "date tomorrow")
    numeric = update(viewed, 1, "date 123")
    leap.date_seed == "2000-02-29"
    and bad_century.last_msg == "ERROR: invalid_date"
    and bad_century.date_seed == viewed.date_seed
    and bad_century.offset == viewed.offset
    and bad_month.last_msg == "ERROR: invalid_date"
    and bad_text.last_msg == "ERROR: invalid_date"
    and numeric.date_seed == "123"
    and numeric.offset == 0
}

# Who-said-it quiz: play to completion, masking, scoring, snapshot.
expect {
    m1 = update(init(0), 1, "play")
    quiz_active(m1)
    and m1.quiz_total == 10
    and List.len(m1.quiz_choices) == 4
    and List.contains(m1.quiz_choices, m1.quiz_target)
    and Str.contains(m1.last_msg, "[1]")
    and Str.contains(view(m1), "authors hidden")
    and Str.contains(stdio_view(m1), "QUIZ:")
}
expect {
    # Answer every round correctly by picking the target's choice slot.
    done = List.fold(List.repeat(0, 10), update(init(0), 1, "play"), |m, _x| {
        slot = List.fold_with_index(m.quiz_choices, 0, |acc, idx, i| if idx == m.quiz_target { i } else { acc })
        guess_index(m, slot)
    })
    done.quiz_correct == 10
    and done.quiz_score >= 600
    and Str.contains(done.last_msg, "QUIZ WON")
    and Str.contains(done.last_msg, "grade")
    and !quiz_active(done)
    and quiz_active(update(done, 1, "play"))
    and restore(snapshot(done)).quiz_score == done.quiz_score
}
expect {
    m1 = update(init(0), 1, "play")
    hinted = update(m1, 1, "hint")
    skipped = List.fold(List.repeat(0, 10), m1, |m, _x| update(m, 1, "skip"))
    hinted.quiz_hint
    and Str.contains(hinted.last_msg, "initials")
    and skipped.quiz_correct == 0
    and Str.contains(skipped.last_msg, "QUIZ LOST")
    and Str.contains(update(init(0), 1, "guess 1").last_msg, "ERROR")
    and Str.contains(update(update(init(0), 1, "clear_corpus"), 1, "play").last_msg, "ERROR")
}

# Declared button row: every bracketed word is an accepted command.
expect {
    m0 = init(0)
    row = "[quiz] [hint] [next] [prev] [help] [reset]"
    quiz = update(m0, 1, "quiz")
    hinted = update(quiz, 1, "hint")
    reset = update(update(m0, 1, "clear_corpus"), 1, "reset")
    Str.contains(view(m0), row)
    and Str.contains(layout(m0, 80, 24), row)
    and Str.contains(stdio_view(m0), row)
    and quiz_active(quiz)
    and hinted.quiz_hint
    and !Str.contains(update(m0, 1, "next").last_msg, "unknown_command")
    and !Str.contains(update(m0, 1, "prev").last_msg, "unknown_command")
    and Str.contains(update(m0, 1, "help").last_msg, "COMMANDS:")
    and List.len(reset.corpus) == List.len(m0.corpus)
    and !active_quote(reset).fallback
}

# Streak callout appears at streak >= 3 (and not before).
expect {
    m2 = List.fold(List.repeat(0, 2), update(init(0), 1, "quiz"), |m, _x| {
        slot = List.fold_with_index(m.quiz_choices, 0, |acc, idx, i| if idx == m.quiz_target { i } else { acc })
        guess_index(m, slot)
    })
    m3 = List.fold(List.repeat(0, 1), m2, |m, _x| {
        slot = List.fold_with_index(m.quiz_choices, 0, |acc, idx, i| if idx == m.quiz_target { i } else { acc })
        guess_index(m, slot)
    })
    m2.quiz_streak == 2
    and !Str.contains(m2.last_msg, "STREAK x")
    and m3.quiz_streak == 3
    and Str.contains(m3.last_msg, "STREAK x3")
}

# Arcade challenge: perfect run wins with the exact escalating score.
# Bases 100+125+150+175+200+225 = 975, streak bonus 0+10+20+30+40+50 = 150.
expect {
    done = List.fold(List.repeat(0, 6), update(init(0), 1, "challenge"), |m, _x| {
        slot = List.fold_with_index(m.ch_choices, 0, |acc, idx, i| if idx == m.ch_target { i } else { acc })
        update(m, 1, "answer ${(slot + 1).to_str()}")
    })
    done.ch_seed == 42
    and done.ch_correct == 6
    and done.ch_score == 1125
    and done.ch_lives == 3
    and done.ch_best == 6
    and !ch_active(done)
    and Str.contains(done.last_msg, "WIN")
    and Str.contains(view(done), "WIN")
}

# Arcade challenge: three wrong answers lose all lives -> GAME OVER,
# with named feedback and a DANGER warning at 1 life.
expect {
    wrong = |m| {
        slot = List.fold_with_index(m.ch_choices, 0, |acc, idx, i| if idx != m.ch_target and acc == 0 { i } else { acc })
        update(m, 1, "answer ${(slot + 1).to_str()}")
    }
    m2 = wrong(wrong(update(init(0), 1, "challenge 7")))
    m3 = wrong(m2)
    m2.ch_lives == 1
    and Str.contains(m2.last_msg, "Wrong: you picked")
    and Str.contains(m2.last_msg, "DANGER")
    and m3.ch_lives == 0
    and m3.ch_correct == 0
    and !ch_active(m3)
    and Str.contains(m3.last_msg, "GAME OVER")
    and Str.contains(view(m3), "GAME OVER")
}

# Arcade challenge: hints escalate in cost (round 2: -30, -55, -80 floored).
expect {
    m1 = update(init(0), 1, "challenge")
    slot = List.fold_with_index(m1.ch_choices, 0, |acc, idx, i| if idx == m1.ch_target { i } else { acc })
    m2 = update(m1, 1, "answer ${(slot + 1).to_str()}")
    h1 = update(m2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    m2.ch_score == 100
    and h1.ch_score == 70
    and h1.ch_hint_level == 1
    and Str.contains(h1.last_msg, "Hint (-30): initials")
    and h2.ch_score == 15
    and h3.ch_score == 0
    and h3.ch_hint_level == 3
    and h4.ch_hint_level == 3
    and Str.contains(h4.last_msg, "no more hints")
    and Str.contains(view(h1), "authors hidden")
}

# Arcade challenge: deterministic seed, next skips, restart replays the
# same seed, guess alias accepts the author's full name.
expect {
    a = update(init(0), 1, "challenge 7")
    b = update(init(0), 1, "challenge 7")
    skipped = update(a, 1, "next")
    restarted = update(skipped, 1, "restart")
    author = (List.get(restarted.corpus, restarted.ch_target) ?? fallback_quote).author
    guessed = update(restarted, 1, "guess ${author}")
    a.ch_target == b.ch_target
    and a.last_msg == b.last_msg
    and List.len(a.ch_choices) == 4
    and List.contains(a.ch_choices, a.ch_target)
    and skipped.ch_round == 2
    and skipped.ch_lives == 3
    and Str.contains(skipped.last_msg, "Skipped:")
    and restarted.ch_round == 1
    and restarted.ch_score == 0
    and restarted.ch_seed == 7
    and restarted.ch_target == a.ch_target
    and guessed.ch_correct == 1
    and guessed.ch_score == 100
    and Str.contains(update(init(0), 1, "challenge banana").last_msg, "ERROR")
    and Str.contains(update(update(init(0), 1, "clear_corpus"), 1, "challenge").last_msg, "ERROR")
}

# Declared challenge button row in view/layout/stdio; every word accepted.
expect {
    m0 = init(0)
    row = "[Challenge] [Hint] [Next] [Help]"
    started = update(m0, 1, "challenge")
    hinted = update(started, 1, "hint")
    skipped = update(started, 1, "next")
    helped = update(started, 1, "help")
    Str.contains(view(m0), row)
    and Str.contains(layout(m0, 80, 24), row)
    and Str.contains(stdio_view(m0), row)
    and Str.contains(view(started), row)
    and Str.contains(stdio_view(started), "CHALLENGE:")
    and ch_active(started)
    and hinted.ch_hint_level == 1
    and skipped.ch_round == 2
    and Str.contains(helped.last_msg, row)
    and !Str.contains(started.last_msg, "unknown_command")
    and !Str.contains(helped.last_msg, "unknown_command")
}

# Legacy snapshot (no challenge fields) restores with the challenge idle;
# a live challenge round-trips through snapshot/restore exactly.
expect {
    legacy = restore("{\"v\":\"QOTD1\",\"date_seed\":\"2026-12-01\",\"offset\":1,\"steps\":3,\"last_msg\":\"READY qotd\"}")
    m1 = update(init(0), 1, "challenge 9")
    slot = List.fold_with_index(m1.ch_choices, 0, |acc, idx, i| if idx == m1.ch_target { i } else { acc })
    m2 = update(m1, 1, "answer ${(slot + 1).to_str()}")
    rt = restore(snapshot(m2))
    legacy.ch_round == 0
    and !ch_active(legacy)
    and legacy.ch_seed == 42
    and legacy.date_seed == "2026-12-01"
    and List.len(legacy.corpus) == 10
    and ch_active(update(legacy, 1, "challenge"))
    and rt.ch_round == m2.ch_round
    and rt.ch_score == m2.ch_score
    and rt.ch_target == m2.ch_target
    and rt.ch_choices == m2.ch_choices
    and snapshot(rt) == snapshot(m2)
}

# Idle answer is a clean error (no round arithmetic on round 0); quit
# leaves a live challenge and normal commands work afterwards.
expect {
    idle = update(init(0), 1, "answer 1")
    started = update(init(0), 1, "challenge")
    quit = update(started, 1, "quit")
    dated = update(quit, 1, "date 2026-12-15")
    stepped = update(dated, 1, "next")
    idle.ch_round == 0
    and Str.contains(idle.last_msg, "ERROR: no challenge in progress")
    and !ch_active(quit)
    and Str.contains(quit.last_msg, "BYE qotd")
    and Str.contains(update(quit, 1, "answer 1").last_msg, "ERROR")
    and dated.date_seed == "2026-12-15"
    and Str.contains(stepped.last_msg, "NEXT")
    and update(init(0), 1, "quit").last_msg == "BYE qotd"
}
