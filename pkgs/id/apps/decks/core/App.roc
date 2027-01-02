import primitives.Primitives
import transclude.Transclude
import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Pure Multi-Platform Decks (Markdown Slide Viewer).
##
## Features:
## - Built-in 4-slide Markdown deck separated by `---` lines
## - Per-slide `# Title`, body items, and speaker notes (`Note: ...`)
## - Safe total index clamping (`goto -5` -> 0, `goto 999` -> total - 1; never `OUT_OF_RANGE`)
## - Toggleable speaker notes (`notes`) and overview grid mode (`overview` / `outline`)
## - Dynamic deck loading (`load <md>`)
## - Arcade challenge mode (`challenge`): 5 escalating rounds of deterministic
##   questions about the built-in deck, answers computed from the parsed deck
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

Slide : {
    index : U64,
    title : Str,
    body : List(Str),
    speaker_notes : Str,
}

Model : {
    deck_md : Str,
    slide_index : U64,
    show_notes : Bool,
    outline_mode : Bool,
    steps : U64,
    last_msg : Str,
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
    seed : U64,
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

default_deck_md : Str
default_deck_md = Str.join_with(
    [
        "# ID Multiplatform Architecture",
        "- One pure Roc core compiles to roc-world, roc-web-wasm, and roc-stdio",
        "- Zero WASM host imports for deterministic execution everywhere",
        "Note: Welcome! Emphasize single-source pure Roc apps across web, server, and stdio.",
        "---",
        "# Semantic JSON v1 Surfaces",
        "- Declarative semantic trees adapt cleanly to HTML, Gopher, Gemini, Telnet, and SSH",
        "- Native HTML presentation requires zero client JavaScript",
        "Note: Walk through how Ui.render_json produces accessible views across every protocol.",
        "---",
        "# Total Snapshots and Purity",
        "- Pure apps declare zero capability requests via empty wants",
        "- Snapshot and restore round-trip identically and never trap on corrupt input",
        "Note: Demonstrate restoring arbitrary malformed input safely back to initial state.",
        "---",
        "# Viewer Ecosystem Showcase",
        "- Docs Viewer with deterministic id-pdf 1.4 export",
        "- Decks, Image Viewer terminal ladders, and Media Viewer WebVTT captions",
        "Note: Close with a quick tour of all four pure viewer apps and Q&A.",
    ],
    "\n",
)

init : U64 -> Model
init = |seed| {
    deck_md: default_deck_md,
    slide_index: 0,
    show_notes: Bool.True,
    outline_mode: Bool.False,
    steps: 0,
    last_msg: "READY decks slide=1/4 index=0",
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0.I64,
    challenge_banked: 0.I64,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
    seed: seed,
}

# Declared verbatim, state-aware controls: every bracketed label works
# typed exactly as shown (brackets included), in text and Quake surfaces.
buttons_line : Model -> Str
buttons_line = |model|
    if model.challenge_active {
        "Buttons: [Hint] [Next] [Prev] [Notes] [Overview] [Help]"
    } else if model.challenge_set > 0 {
        "Buttons: [Next] [Prev] [Notes] [Overview] [Help]"
    } else {
        "Buttons: [Challenge] [Next] [Prev] [Notes] [Overview] [Help]"
    }

challenge_help : Str
challenge_help = "Arcade: challenge starts 5 rounds about the built-in deck (seed rotates question order), answer <n> or a bare number guesses (3 tries per round, 2 from set 4; 100/60/30 points plus streak bonus), hint costs 25 points, next banks a finished set and starts a harder one (goal +50 per set, capped at 500). A set cannot be restarted mid-play or before banking, so revealed answers cannot be farmed. Reach the goal to win."

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    parsed_ev = split_raw_command(raw_ev)
    rest_lower = lowercase_ascii(Line.format_line(RocText.text_of(strip_cmd_punct(trim_ascii_ws(parsed_ev.rest_bytes)))))
    # Multi-word button labels typed verbatim canonicalise to one command.
    phrase = if (parsed_ev.cmd == "prev" or parsed_ev.cmd == "p") and rest_lower == "slide" {
        { cmd: "prev", rest_bytes: [] }
    } else if (parsed_ev.cmd == "next" or parsed_ev.cmd == "n") and rest_lower == "slide" {
        { cmd: "next", rest_bytes: [] }
    } else if parsed_ev.cmd == "hide" and rest_lower == "notes" {
        { cmd: "notes", rest_bytes: Str.to_utf8("off") }
    } else if parsed_ev.cmd == "show" and rest_lower == "notes" {
        { cmd: "notes", rest_bytes: Str.to_utf8("on") }
    } else if parsed_ev.cmd == "overview" and rest_lower == "grid" {
        { cmd: "overview", rest_bytes: Str.to_utf8("on") }
    } else if parsed_ev.cmd == "slide" and rest_lower == "view" {
        { cmd: "overview", rest_bytes: Str.to_utf8("off") }
    } else {
        parsed_ev
    }
    cmd = canonical_alias(phrase.cmd)
    rest_bytes = phrase.rest_bytes
    has_rest = !List.is_empty(trim_ascii_ws(rest_bytes))
    if cmd == "" {
        { ..model, steps: model.steps + 1, last_msg: "Nothing entered. Type help, or use a label from the Buttons row exactly as shown." }
    } else if is_no_arg_cmd(cmd) and has_rest {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: ${cmd} takes no arguments. Nothing changed; type help for usage." }
    } else if cmd == "challenge" {
        start_challenge(model)
    } else if cmd == "answer" {
        handle_answer(model, Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
    } else if cmd == "hint" {
        handle_hint(model)
    } else if model.challenge_active and is_integer_text(cmd) and !has_rest {
        handle_answer(model, cmd)
    } else if cmd == "next" and (model.challenge_active or model.challenge_set > 0) {
        handle_next(model)
    } else if cmd == "next" or cmd == "n" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        next_idx = clamp_i64_index(model.slide_index.to_i64_wrap() + 1.I64, total)
        { ..model,
            slide_index: next_idx,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "SLIDE ${U64.to_str(next_idx + 1)}/${U64.to_str(total)} index=${U64.to_str(next_idx)}${if next_idx == model.slide_index { " (already at the last slide)" } else { "" }}",
        }
    } else if cmd == "prev" or cmd == "p" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        prev_i = if model.slide_index > 0 { model.slide_index - 1 } else { 0 }
        clamped = clamp_u64_index(prev_i, total)
        { ..model,
            slide_index: clamped,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "SLIDE ${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)}${if clamped == model.slide_index and model.slide_index == 0 { " (already at the first slide)" } else { "" }}",
        }
    } else if cmd == "goto" or cmd == "slide" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        arg_str = Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes)))
        if !is_integer_text(arg_str) {
            { ..model, steps: model.steps + 1, last_msg: "Rejected: goto needs one whole number, like goto 2. Slide unchanged." }
        } else {
            raw_idx = parse_i64_or(arg_str, 0.I64)
            clamped = clamp_i64_index(raw_idx, total)
            clamp_note = if raw_idx < 0.I64 or raw_idx >= total.to_i64_wrap() { " (clamped to the deck)" } else { "" }
            { ..model,
                slide_index: clamped,
                outline_mode: Bool.False,
                steps: model.steps + 1,
                last_msg: "SLIDE ${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)}${clamp_note}",
            }
        }
    } else if cmd == "notes" and !is_toggle_arg(lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))) {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: notes takes on, off, or nothing. Notes setting unchanged." }
    } else if cmd == "notes" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        next_show = if arg == "on" or arg == "show" or arg == "true" {
            Bool.True
        } else if arg == "off" or arg == "hide" or arg == "false" {
            Bool.False
        } else {
            !model.show_notes
        }
        flag_str = if next_show { "on" } else { "off" }
        { ..model,
            show_notes: next_show,
            steps: model.steps + 1,
            last_msg: "NOTES ${flag_str}",
        }
    } else if (cmd == "overview" or cmd == "outline") and !is_toggle_arg(lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))) {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: overview takes on, off, or nothing. View mode unchanged." }
    } else if cmd == "overview" or cmd == "outline" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        next_outline = if arg == "on" or arg == "show" or arg == "true" {
            Bool.True
        } else if arg == "off" or arg == "hide" or arg == "false" {
            Bool.False
        } else {
            !model.outline_mode
        }
        mode_str = if next_outline { "on" } else { "off" }
        { ..model,
            outline_mode: next_outline,
            steps: model.steps + 1,
            last_msg: "OVERVIEW ${mode_str}",
        }
    } else if cmd == "load" and !has_rest {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: load needs Markdown, or load default for the built-in deck. Current deck unchanged." }
    } else if cmd == "load" {
        decoded = RocText.text_of(unescape_newlines_bytes(trim_end_crlf_bytes(rest_bytes)))
        decoded_lower = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        new_md = if decoded_lower == "default" or decoded_lower == "builtin" or decoded_lower == "built-in" { default_deck_md } else { decoded }
        slides = parse_deck(new_md)
        total = slide_count(slides)
        { ..model,
            deck_md: new_md,
            slide_index: 0,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "LOAD ok slides=${U64.to_str(total)}",
        }
    } else if cmd == "help" or cmd == "usage" {
        { ..model,
            steps: model.steps + 1,
            last_msg: help_text,
        }
    } else if cmd == "status" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        clamped = clamp_u64_index(model.slide_index, total)
        { ..model, steps: model.steps + 1, last_msg: "STATUS slide=${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)} | ${hud_line(model)}" }
    } else if cmd == "reset" or cmd == "clear" {
        # Restart preserves setup: loaded deck, notes/overview preferences,
        # seed, and any challenge score/banked (no reset farming).
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        { ..model,
            slide_index: 0,
            steps: model.steps + 1,
            last_msg: "RESET slide=1/${U64.to_str(total)} index=0 (deck, notes/overview setup, and challenge progress preserved)",
        }
    } else if cmd == "quit" {
        { ..model,
            steps: model.steps + 1,
            last_msg: "BYE",
        }
    } else if is_integer_text(cmd) and !has_rest {
        msg = if model.challenge_set > 0 { "That set is finished. Type next to bank it and start a harder set; no try was used." } else { "No challenge round is active, so that number was not an answer. Type challenge to start." }
        { ..model, steps: model.steps + 1, last_msg: msg }
    } else {
        { ..model, steps: model.steps + 1, last_msg: "Unknown command ${safe_echo(cmd)}. Nothing changed; type help for commands." }
    }
}

canonical_alias : Str -> Str
canonical_alias = |cmd|
    if cmd == "play" or cmd == "start" {
        "challenge"
    } else if cmd == "clue" {
        "hint"
    } else if cmd == "guess" {
        "answer"
    } else if cmd == "back" or cmd == "previous" {
        "prev"
    } else if cmd == "forward" {
        "next"
    } else if cmd == "restart" {
        "reset"
    } else if cmd == "?" {
        "help"
    } else {
        cmd
    }

is_no_arg_cmd : Str -> Bool
is_no_arg_cmd = |cmd| List.contains(["challenge", "hint", "help", "usage", "quit", "reset", "clear", "status", "prev", "p", "next", "n"], cmd)

is_toggle_arg : Str -> Bool
is_toggle_arg = |arg| List.contains(["", "on", "off", "show", "hide", "true", "false"], arg)

safe_echo : Str -> Str
safe_echo = |cmd| {
    bytes = Str.to_utf8(cmd)
    if !List.is_empty(bytes) and List.len(bytes) <= 24 and List.all(bytes, |b| b >= 33 and b <= 126) {
        "'${cmd}'"
    } else {
        "(unprintable)"
    }
}

help_text : Str
help_text = "Commands: next (n) | prev (p) | goto <n> | notes [on|off] | overview [on|off] | load <md>|default | challenge (play) | answer <n> (guess) | hint (clue) | status | reset/restart (preserves deck, setup, and challenge progress) | help | quit. Buttons row labels work typed verbatim, brackets included. ${challenge_help} While a challenge set is in play or finished, next banks/waits instead of advancing a slide; n still advances."

# =========================================================================
# Arcade Challenge Mode
# =========================================================================
# 5 escalating rounds per set about the built-in deck. Every answer is
# computed below from `parse_deck(default_deck_md)` (slide/body/note/title
# counts), never stored as a literal, so the quiz cannot drift from the deck
# even after `load` replaces the displayed deck. Scoring is 100/60/30 by
# try plus a streak bonus of 10 per consecutive correct round already in the
# streak (capped at 40); a hint costs 25 once per round. Reaching the
# 300-point goal by the end of round 5 wins. `next` banks a finished set
# and starts a harder one (set 2, then set 3+); before any challenge, and
# via `n` at any time, slide navigation is unchanged.

hud_line : Model -> Str
hud_line = |model| "Goal: ${effective_goal(model.challenge_set).to_str()} | Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

# Escalation: goal rises 50 per set (capped 500); from set 4 only 2 tries.
effective_goal : U64 -> I64
effective_goal = |set|
    if set <= 1 {
        300.I64
    } else if set == 2 {
        350.I64
    } else if set == 3 {
        400.I64
    } else if set == 4 {
        450.I64
    } else {
        500.I64
    }

max_tries : U64 -> U64
max_tries = |set| if set >= 4 { 2 } else { 3 }

# Seed rotates question order within a set; sets past 3 rotate the three
# question banks instead of repeating set 3 forever.
challenge_question_for : Model -> { prompt : Str, answer : U64, step : Str }
challenge_question_for = |model| {
    bank = if model.challenge_set <= 3 { model.challenge_set } else { 1 + (model.challenge_set - 1) % 3 }
    round = if model.challenge_round < 1 { 1 } else { model.challenge_round }
    rotated = (round - 1 + model.seed % 5) % 5 + 1
    challenge_question(bank, rotated)
}

count_words : Str -> U64
count_words = |text| {
    st = List.fold(Str.to_utf8(text), { count: 0, in_word: Bool.False }, |acc, b| {
        if b == 32 or b == 9 or b == 10 or b == 13 {
            { count: acc.count, in_word: Bool.False }
        } else if acc.in_word {
            acc
        } else {
            { count: acc.count + 1, in_word: Bool.True }
        }
    })
    st.count
}

count_chars : Str -> U64
count_chars = |text| List.len(Str.to_utf8(text))

total_body_items : List(Slide) -> U64
total_body_items = |slides| List.fold(slides, 0, |sum, s| sum + List.len(s.body))

slides_with_notes : List(Slide) -> U64
slides_with_notes = |slides| List.fold(slides, 0, |sum, s| sum + if s.speaker_notes != "" { 1 } else { 0 })

total_notes_words : List(Slide) -> U64
total_notes_words = |slides| List.fold(slides, 0, |sum, s| sum + count_words(s.speaker_notes))

total_title_words : List(Slide) -> U64
total_title_words = |slides| List.fold(slides, 0, |sum, s| sum + count_words(s.title))

total_title_chars : List(Slide) -> U64
total_title_chars = |slides| List.fold(slides, 0, |sum, s| sum + count_chars(s.title))

challenge_question : U64, U64 -> { prompt : Str, answer : U64, step : Str }
challenge_question = |set, round| {
    slides = parse_deck(default_deck_md)
    total = slide_count(slides)
    s1 = active_slide(slides, 0)
    s2 = active_slide(slides, 1)
    s3 = active_slide(slides, 2)
    s4 = active_slide(slides, 3)
    if set == 1 and round == 1 {
        { prompt: "How many slides are in the built-in deck?", answer: total, step: "count the --- separators, then add one" }
    } else if set == 1 and round == 2 {
        { prompt: "How many body items are on slide 1, \"${s1.title}\"?", answer: List.len(s1.body), step: "count the dash items under the first title, not the Note: line" }
    } else if set == 1 and round == 3 {
        { prompt: "How many slides in the built-in deck have speaker notes?", answer: slides_with_notes(slides), step: "check each slide for a Note: line" }
    } else if set == 1 and round == 4 {
        { prompt: "How many body items are there across all slides of the built-in deck?", answer: total_body_items(slides), step: "count the dash items slide by slide and add them up" }
    } else if set == 1 {
        { prompt: "How many words are in the speaker notes on slide 4, \"${s4.title}\"?", answer: count_words(s4.speaker_notes), step: "count each space-separated word in the last Note: line" }
    } else if set == 2 and round == 1 {
        { prompt: "How many words are in the title of slide 2, \"${s2.title}\"?", answer: count_words(s2.title), step: "count the space-separated words after the # on slide 2" }
    } else if set == 2 and round == 2 {
        { prompt: "Body items on slide 3 plus the total number of slides equals what?", answer: List.len(s3.body) + total, step: "count slide 3's dash items, then add the slide count" }
    } else if set == 2 and round == 3 {
        { prompt: "How many words are in the speaker notes on slide 1, \"${s1.title}\"?", answer: count_words(s1.speaker_notes), step: "count each space-separated word in the first Note: line" }
    } else if set == 2 and round == 4 {
        { prompt: "How many characters, including spaces, are in the title of slide 1, \"${s1.title}\"?", answer: count_chars(s1.title), step: "add the letters in each title word, then add the spaces" }
    } else if set == 2 {
        { prompt: "How many words are in the speaker notes of the whole built-in deck?", answer: total_notes_words(slides), step: "count the words in each Note: line and add the four counts" }
    } else if round == 1 {
        { prompt: "How many characters, including spaces, are in the title of slide 3, \"${s3.title}\"?", answer: count_chars(s3.title), step: "add the letters in each title word, then add the spaces" }
    } else if round == 2 {
        { prompt: "Words in slide 2's speaker notes plus words in slide 4's title equals what?", answer: count_words(s2.speaker_notes) + count_words(s4.title), step: "count the Note: words on slide 2, then add the title words on slide 4" }
    } else if round == 3 {
        { prompt: "How many words are in all four slide titles of the built-in deck combined?", answer: total_title_words(slides), step: "count the words in each title and add the four counts" }
    } else if round == 4 {
        { prompt: "How many characters, including spaces, are in all four slide titles combined?", answer: total_title_chars(slides), step: "count each title's characters including spaces, then add them" }
    } else {
        { prompt: "Speaker-note words plus body items plus slides, across the whole built-in deck, equals what?", answer: total_notes_words(slides) + total_body_items(slides) + total, step: "total the Note: words, the dash items, and the slides, then add the three totals" }
    }
}

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question_for(model)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(high)}; first step: ${question.step}."
}

try_points : U64, U64 -> I64
try_points = |tries_left, set| {
    used = if tries_left >= max_tries(set) { 0 } else { max_tries(set) - tries_left }
    match used {
        0 => 100.I64
        1 => 60.I64
        _ => 30.I64
    }
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0.I64
    1 => 10.I64
    2 => 20.I64
    3 => 30.I64
    _ => 40.I64
}

challenge_grade : I64, I64 -> Str
challenge_grade = |score, goal| if score >= goal + 200.I64 { "S" } else if score >= goal + 100.I64 { "A" } else if score >= goal { "B" } else if score >= goal - 100.I64 { "C" } else { "D" }

finish_banner : I64, I64 -> Str
finish_banner = |score, goal| if score >= goal { "WIN! You reached the ${goal.to_str()}-point goal!" } else { "LOSE - the set finished below the ${goal.to_str()}-point goal." }

start_challenge : Model -> Model
start_challenge = |model| {
    if model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: a challenge set is already in play (round ${U64.to_str(model.challenge_round)}/5). Finish it; restarting would farm revealed answers." }
    } else if model.challenge_set > 0 {
        { ..model, steps: model.steps + 1, last_msg: "Rejected: the finished set is unbanked. Type next to bank ${model.challenge_score.to_str()} points and start a harder set." }
    } else {
        { ..model, steps: model.steps + 1, challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0.I64, challenge_banked: 0.I64, challenge_tries: max_tries(1), challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "GOAL: reach ${effective_goal(1).to_str()} points in 5 rounds about the built-in deck. Round 1/5 is below; answer with answer <n> or a bare number." }
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries, model.challenge_set) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, steps: model.steps + 1, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: max_tries(model.challenge_set), challenge_hint_used: Bool.False, last_msg: "Correct! +${points.to_str()} points (score ${score.to_str()}). Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, steps: model.steps + 1, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, last_msg: "Correct! +${points.to_str()} points. ${finish_banner(score, effective_goal(model.challenge_set))} Final score ${score.to_str()}, grade ${challenge_grade(score, effective_goal(model.challenge_set))}. Type next to bank it and start a harder set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = if model.challenge_tries > 0 { model.challenge_tries - 1 } else { 0 }
    question = challenge_question_for(model)
    answer = question.answer
    if tries > 0 {
        msg = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        { ..model, steps: model.steps + 1, challenge_tries: tries, last_msg: msg }
    } else if model.challenge_round < 5 {
        { ..model, steps: model.steps + 1, challenge_round: model.challenge_round + 1, challenge_tries: max_tries(model.challenge_set), challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, steps: model.steps + 1, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. ${finish_banner(model.challenge_score, effective_goal(model.challenge_set))} Final score ${model.challenge_score.to_str()}, grade ${challenge_grade(model.challenge_score, effective_goal(model.challenge_set))}. Type next to bank it and start a harder set." }
    }
}

is_integer_text : Str -> Bool
is_integer_text = |text| {
    bytes = trim_ascii_ws(Str.to_utf8(text))
    digits = if List.len(bytes) > 0 and (RocText.byte_at(bytes, 0) == 45 or RocText.byte_at(bytes, 0) == 43) {
        List.drop_first(bytes, 1)
    } else {
        bytes
    }
    !List.is_empty(digits) and List.all(digits, |b| b >= 48 and b <= 57)
}

handle_answer : Model, Str -> Model
handle_answer = |model, arg| {
    question = challenge_question_for(model)
    if !model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "No challenge round is active. Type challenge to start." }
    } else if !is_integer_text(arg) {
        { ..model, steps: model.steps + 1, last_msg: "Answer with a whole number, like answer 4. No try used." }
    } else if parse_i64_or(arg, 0.I64 - 1.I64) == question.answer.to_i64_wrap() {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "No hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, steps: model.steps + 1, last_msg: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25.I64
        { ..model, steps: model.steps + 1, challenge_score: score, challenge_hint_used: Bool.True, last_msg: "Hint (-25 points, score ${score.to_str()}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, steps: model.steps + 1, last_msg: "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play. (n still advances a slide.)" }
    } else if model.challenge_set == 0 {
        { ..model, steps: model.steps + 1, last_msg: "No finished challenge to bank. Type challenge to start." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, steps: model.steps + 1, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0.I64, challenge_banked: banked, challenge_tries: max_tries(set), challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Banked ${model.challenge_score.to_str()} points (banked total ${banked.to_str()}). GOAL: harder set ${U64.to_str(set)}: round 1/5, goal ${effective_goal(set).to_str()}, ${U64.to_str(max_tries(set))} tries per round." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = challenge_question_for(model)
        base = [
            "Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - GOAL ${effective_goal(model.challenge_set).to_str()}",
            question.prompt,
            "Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        goal = effective_goal(model.challenge_set)
        needed = goal - model.challenge_score
        max_future = try_points(model.challenge_tries, model.challenge_set) + streak_bonus(model.challenge_streak) + (5 - model.challenge_round).to_i64_wrap() * 140.I64
        with_final = if model.challenge_score + max_future < goal {
            List.append(with_danger, "DANGER: the ${goal.to_str()}-point goal is out of reach this set - play for grade and banked points, then next.")
        } else if model.challenge_round == 5 and model.challenge_score < goal {
            List.append(with_danger, "DANGER: final round - you need ${needed.to_str()} more points to win!")
        } else {
            with_danger
        }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score, effective_goal(model.challenge_set)),
            "Final score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Grade: ${challenge_grade(model.challenge_score, effective_goal(model.challenge_set))}",
            "Type next to bank ${model.challenge_score.to_str()} points and start a harder set, or challenge to restart.",
        ]
    }
}

# =========================================================================
# Markdown Deck Parser (`---` delimiter, `# Title`, `Note: ...`)
# =========================================================================

parse_deck : Str -> List(Slide)
parse_deck = |md| {
    lines = Line.split_newlines_bytes(Str.to_utf8(md))
    chunks = split_slide_chunks(lines)
    slides = List.map_with_index(chunks, |chunk_lines, idx| build_slide(chunk_lines, idx))
    if List.is_empty(slides) {
        [{ index: 0, title: "Untitled Slide", body: [], speaker_notes: "" }]
    } else {
        slides
    }
}

split_slide_chunks : List(List(U8)) -> List(List(List(U8)))
split_slide_chunks = |lines| {
    acc0 = List.fold(lines, { chunks: [], cur: [], fence: no_fence }, |acc, ln| {
        trimmed = trim_ascii_ws(ln)
        next_fence = advance_fence(acc.fence, trimmed)
        if acc.fence.width > 0 or next_fence.width > 0 {
            { ..acc, cur: List.append(acc.cur, trimmed), fence: next_fence }
        } else if is_slide_divider(trimmed) {
            if List.is_empty(acc.cur) {
                acc
            } else {
                { ..acc, chunks: List.append(acc.chunks, acc.cur), cur: [] }
            }
        } else if List.is_empty(trimmed) {
            acc
        } else {
            { ..acc, cur: List.append(acc.cur, trimmed) }
        }
    })
    if List.is_empty(acc0.cur) {
        if List.is_empty(acc0.chunks) { [[]] } else { acc0.chunks }
    } else {
        List.append(acc0.chunks, acc0.cur)
    }
}

Fence : { marker : U8, width : U64 }

no_fence : Fence
no_fence = { marker: 0, width: 0 }

# Accept backtick and tilde fences in the viewer's trimmed line syntax.
# Only a bare run of the same marker (at least as long) can close it.
advance_fence : Fence, List(U8) -> Fence
advance_fence = |fence, line| {
    marker = RocText.byte_at(line, 0)
    if marker != 96 and marker != 126 {
        fence
    } else {
        width = count_markers(line, marker, 0)
        valid_info = marker != 96 or List.all(List.drop_first(line, width), |b| b != 96)
        if fence.width == 0 and width >= 3 and valid_info {
            { marker: marker, width: width }
        } else if fence.width > 0 and marker == fence.marker and width >= fence.width and width == List.len(line) {
            no_fence
        } else {
            fence
        }
    }
}

count_markers : List(U8), U8, U64 -> U64
count_markers = |line, marker, width|
    if width < List.len(line) and RocText.byte_at(line, width) == marker {
        count_markers(line, marker, width + 1)
    } else {
        width
    }

is_slide_divider : List(U8) -> Bool
is_slide_divider = |trimmed| {
    len = List.len(trimmed)
    len >= 3 and List.all(trimmed, |b| b == 45)
}

build_slide : List(List(U8)), U64 -> Slide
build_slide = |chunk_lines, idx| {
    st = List.fold(chunk_lines, { title: "", body: [], notes: [], fence: no_fence }, |acc, line_bytes| {
        len = List.len(line_bytes)
        next_fence = advance_fence(acc.fence, line_bytes)
        if acc.fence.width > 0 or next_fence.width > 0 {
            ln = Line.format_line(RocText.text_of(line_bytes))
            { ..acc, body: List.append(acc.body, ln), fence: next_fence }
        } else if acc.title == "" and len >= 2 and RocText.byte_at(line_bytes, 0) == 35 and RocText.byte_at(line_bytes, 1) == 32 {
            t = Line.format_line(RocText.text_of(trim_ascii_ws(List.sublist(line_bytes, { start: 2, len: len - 2 }))))
            { ..acc, title: t }
        } else if is_note_prefix(line_bytes) {
            note_body = Line.format_line(RocText.text_of(trim_ascii_ws(List.sublist(line_bytes, { start: 5, len: len - 5 }))))
            { ..acc, notes: List.append(acc.notes, note_body) }
        } else {
            ln = Line.format_line(RocText.text_of(line_bytes))
            { ..acc, body: List.append(acc.body, ln) }
        }
    })
    final_title = if st.title == "" { "Slide ${U64.to_str(idx + 1)}" } else { st.title }
    {
        index: idx,
        title: final_title,
        body: st.body,
        speaker_notes: Str.join_with(st.notes, " "),
    }
}

is_note_prefix : List(U8) -> Bool
is_note_prefix = |bytes| {
    if List.len(bytes) < 5 {
        Bool.False
    } else {
        lower5 = RocText.lowercase_bytes(List.sublist(bytes, { start: 0, len: 5 }))
        RocText.byte_at(lower5, 0) == 110
        and RocText.byte_at(lower5, 1) == 111
        and RocText.byte_at(lower5, 2) == 116
        and RocText.byte_at(lower5, 3) == 101
        and RocText.byte_at(lower5, 4) == 58
    }
}

slide_count : List(Slide) -> U64
slide_count = |slides| {
    n = List.len(slides)
    if n == 0 { 1 } else { n }
}

clamp_u64_index : U64, U64 -> U64
clamp_u64_index = |idx, total| {
    if total == 0 {
        0
    } else if idx >= total {
        total - 1
    } else {
        idx
    }
}

clamp_i64_index : I64, U64 -> U64
clamp_i64_index = |idx, total| {
    if total == 0 or idx <= 0.I64 {
        0
    } else {
        u = idx.to_u64_wrap()
        if u >= total { total - 1 } else { u }
    }
}

active_slide : List(Slide), U64 -> Slide
active_slide = |slides, idx| {
    clamped = clamp_u64_index(idx, slide_count(slides))
    List.get(slides, clamped) ?? { index: 0, title: "Untitled Slide", body: [], speaker_notes: "" }
}

# =========================================================================
# Semantic JSON v1 (`view` / `layout`), `stdio_view`, `records`, `snapshot`/`restore`
# =========================================================================

view : Model -> Str
view = |model| render_semantic(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, w, h| render_semantic(model, w, h)

render_semantic : Model, U64, U64 -> Str
render_semantic = |model, _w, _h| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)

    toolbar = Ui.toolbar(
        "Deck Controls",
        [
            Ui.button("prev", "Prev Slide"),
            Ui.button("next", "Next Slide"),
            Ui.button("notes", if model.show_notes { "Hide Notes" } else { "Show Notes" }),
            Ui.button("overview", if model.outline_mode { "Slide View" } else { "Overview Grid" }),
            Ui.button("challenge", "Challenge"),
            Ui.button("hint", "Hint"),
            Ui.button("help", "Help"),
        ],
    )

    overview_items = List.map(slides, |s| {
        marker = if s.index == clamped { "*" } else { " " }
        Ui.item([
            Ui.link_action(
                "#slide-${U64.to_str(s.index)}",
                "${marker} ${U64.to_str(s.index + 1)}. ${s.title}",
                "goto ${U64.to_str(s.index)}",
            ),
        ])
    })
    overview_panel = Ui.nav("Overview Grid", [Ui.list("ordered", overview_items)])

    main_panel = if model.outline_mode {
        grid_cards = List.map(slides, |s| {
            badge = if s.index == clamped { " [active]" } else { "" }
            Ui.card(
                "Slide ${U64.to_str(s.index + 1)}${badge}: ${s.title}",
                [
                    Ui.text(if s.speaker_notes == "" { "(no speaker notes)" } else { s.speaker_notes }),
                    Ui.button("goto ${U64.to_str(s.index)}", "Open Slide ${U64.to_str(s.index + 1)}"),
                ],
            )
        })
        Ui.section("Overview Grid (${U64.to_str(total)} Slides)", grid_cards)
    } else {
        body_nodes = List.map(cur.body, |line| Ui.text(line))
        notes_nodes = if model.show_notes and cur.speaker_notes != "" {
            [Ui.section("Speaker Notes", [Ui.note(cur.speaker_notes)])]
        } else {
            []
        }
        slide_card = Ui.card(
            "Slide ${U64.to_str(clamped + 1)} of ${U64.to_str(total)} - ${cur.title}",
            List.concat([Ui.heading(1.U8, cur.title)], List.concat(body_nodes, notes_nodes)),
        )
        Ui.split("h", [28.U16, 72.U16], [overview_panel, slide_card])
    }

    notes_flag = if model.show_notes { "on" } else { "off" }
    mode_flag = if model.outline_mode { "overview" } else { "slide" }
    status = Ui.status_bar_text(
        "Deck Status",
        "Slide ${U64.to_str(clamped + 1)}/${U64.to_str(total)} (index=${U64.to_str(clamped)}) | notes=${notes_flag} | mode=${mode_flag} | ${model.last_msg}",
    )

    challenge_nodes = List.map(challenge_lines(model), |line| Ui.text(line))
    root = Ui.document([
        Ui.page(
            "Decks - ${cur.title}",
            List.concat(
                [toolbar, Ui.text(buttons_line(model)), Ui.text(hud_line(model))],
                List.concat(challenge_nodes, [main_panel, Ui.text(help_text), status]),
            ),
        ),
    ])

    actions = [
        Ui.action("prev", "prev", "Previous Slide"),
        Ui.action("next", "next", "Next Slide"),
        Ui.action("notes", "notes", "Toggle Speaker Notes"),
        Ui.action("overview", "overview", "Toggle Overview Grid"),
        Ui.action("challenge", "challenge", "Start Challenge"),
        Ui.action("hint", "hint", "Challenge Hint"),
        Ui.action("reset", "reset", "Reset Deck"),
        Ui.action("help", "help", "Show Help"),
    ]

    Ui.render_json(Ui.doc("Decks - ${cur.title}", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)
    notes_flag = if model.show_notes { "on" } else { "off" }
    mode_flag = if model.outline_mode { "overview" } else { "slide" }

    header = [
        "DECKS slide=${U64.to_str(clamped + 1)}/${U64.to_str(total)} clamped_index=${U64.to_str(clamped)} notes=${notes_flag} mode=${mode_flag}",
        buttons_line(model),
        hud_line(model),
        "TITLE: ${cur.title}",
    ]

    content_lines = if model.outline_mode {
        List.map(slides, |s| {
            mark = if s.index == clamped { "*" } else { " " }
            "  ${mark} [${U64.to_str(s.index)}] ${s.title}"
        })
    } else {
        body_lines = List.map(cur.body, |ln| "  ${ln}")
        note_lines = if model.show_notes and cur.speaker_notes != "" {
            ["NOTE: ${cur.speaker_notes}"]
        } else {
            []
        }
        List.concat(body_lines, note_lines)
    }

    Line.format_lines(List.concat(header, List.concat(content_lines, List.append(challenge_lines(model), model.last_msg))))
}

records : Model -> Str
records = |model| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)

    overview_json = List.map(slides, |s| {
        RocJson.Object([
            { key: "index", value: RocJson.Number(U64.to_str(s.index)) },
            { key: "title", value: RocJson.String(s.title) },
            { key: "active", value: RocJson.Bool(s.index == clamped) },
            { key: "has_notes", value: RocJson.Bool(s.speaker_notes != "") },
        ])
    })

    body_json = List.map(cur.body, |ln| RocJson.String(ln))

    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("decks") },
            { key: "transclude_refs", value: RocJson.Array(List.map(decks_transclude_refs(model.deck_md), |s| RocJson.String(s))) },
            { key: "clamped_index", value: RocJson.Number(U64.to_str(clamped)) },
            { key: "total_slides", value: RocJson.Number(U64.to_str(total)) },
            { key: "title", value: RocJson.String(cur.title) },
            { key: "body", value: RocJson.Array(body_json) },
            { key: "speaker_notes", value: RocJson.String(cur.speaker_notes) },
            { key: "show_notes", value: RocJson.Bool(model.show_notes) },
            { key: "outline_mode", value: RocJson.Bool(model.outline_mode) },
            { key: "overview", value: RocJson.Array(overview_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "challenge_active", value: RocJson.Bool(model.challenge_active) },
            { key: "challenge_set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.Number(model.challenge_score.to_str()) },
            { key: "challenge_banked", value: RocJson.Number(model.challenge_banked.to_str()) },
            { key: "challenge_tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.challenge_hint_used) },
            { key: "challenge_goal", value: RocJson.Number(effective_goal(model.challenge_set).to_str()) },
            { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
        ]),
    "{}")
}

# Snapshots are byte-identical to the legacy form until a challenge starts;
# after that, additive challenge_* keys ride along (signed scores as strings
# so negative hint scores round-trip through the digits-only JSON reader).
# Legacy snapshots without those keys restore with challenge defaults.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "v", value: RocJson.Number("1") },
        { key: "deck_md", value: RocJson.String(model.deck_md) },
        { key: "slide_index", value: RocJson.Number(U64.to_str(model.slide_index)) },
        { key: "show_notes", value: RocJson.Bool(model.show_notes) },
        { key: "outline_mode", value: RocJson.Bool(model.outline_mode) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    with_seed = if model.seed == 0 {
        base
    } else {
        List.concat(base, [{ key: "seed", value: RocJson.Number(U64.to_str(model.seed)) }])
    }
    fields = if model.challenge_set == 0 {
        with_seed
    } else {
        List.concat(with_seed, [
            { key: "challenge_active", value: RocJson.Bool(model.challenge_active) },
            { key: "challenge_set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.String(model.challenge_score.to_str()) },
            { key: "challenge_banked", value: RocJson.String(model.challenge_banked.to_str()) },
            { key: "challenge_tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.challenge_hint_used) },
        ])
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = RocJson.get_digits_u64_or(obj, "v", 19, 0)
            md = RocJson.get_string_or(obj, "deck_md", "")
            if ver != 1 or md == "" {
                init(0)
            } else {
                slides = parse_deck(md)
                total = slide_count(slides)
                idx = clamp_u64_index(RocJson.get_digits_u64_or(obj, "slide_index", 19, 0), total)
                c_set_raw = RocJson.get_digits_u64_or(obj, "challenge_set", 19, 0)
                c_set = if c_set_raw > 99 { 99 } else { c_set_raw }
                c_round_raw = RocJson.get_digits_u64_or(obj, "challenge_round", 19, 0)
                c_round0 = if c_set == 0 { 0 } else if c_round_raw < 1 { 1 } else if c_round_raw > 5 { 5 } else { c_round_raw }
                c_tries_raw = RocJson.get_digits_u64_or(obj, "challenge_tries", 19, 3)
                c_tries0 = if c_tries_raw > max_tries(c_set) { max_tries(c_set) } else { c_tries_raw }
                # A forged "finished" snapshot before round 5 resumes play
                # instead of becoming bankable; scores/banked clamp to what
                # legitimate play could have reached by this round/set.
                raw_active = RocJson.get_bool_or(obj, "challenge_active", Bool.False)
                resumed = if c_set > 0 and !raw_active and c_round0 < 5 {
                    if c_tries0 > 0 {
                        { active: Bool.True, round: c_round0, tries: c_tries0 }
                    } else {
                        { active: Bool.True, round: c_round0 + 1, tries: max_tries(c_set) }
                    }
                } else {
                    { active: c_set > 0 and raw_active and c_tries0 > 0, round: c_round0, tries: c_tries0 }
                }
                c_streak_raw = RocJson.get_digits_u64_or(obj, "challenge_streak", 19, 0)
                max_streak = if resumed.active { resumed.round - 1 } else { 5 }
                max_score = if c_set == 0 { 0.I64 } else if resumed.active { (resumed.round - 1).to_i64_wrap() * 140.I64 } else { 600.I64 }
                min_score = if c_set == 0 { 0.I64 } else { 0.I64 - resumed.round.to_i64_wrap() * 25.I64 }
                max_banked = if c_set == 0 { 0.I64 } else { (c_set - 1).to_i64_wrap() * 600.I64 }
                {
                    deck_md: md,
                    slide_index: idx,
                    show_notes: RocJson.get_bool_or(obj, "show_notes", Bool.True),
                    outline_mode: RocJson.get_bool_or(obj, "outline_mode", Bool.False),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    last_msg: RocJson.get_string_or(obj, "last_msg", "RESTORED"),
                    challenge_active: resumed.active,
                    challenge_set: c_set,
                    challenge_round: resumed.round,
                    challenge_score: clamp_i64(parse_i64_or(RocJson.get_string_or(obj, "challenge_score", "0"), 0.I64), min_score, max_score),
                    challenge_banked: clamp_i64(parse_i64_or(RocJson.get_string_or(obj, "challenge_banked", "0"), 0.I64), 0.I64, max_banked),
                    challenge_tries: resumed.tries,
                    challenge_streak: if c_streak_raw > max_streak { max_streak } else { c_streak_raw },
                    challenge_hint_used: c_set > 0 and RocJson.get_bool_or(obj, "challenge_hint_used", Bool.False),
                    seed: RocJson.get_digits_u64_or(obj, "seed", 19, 0),
                }
            }
        }
    }
}

# =========================================================================
# Wasm32-Safe Byte, Signed Integer & JSON Helpers
# =========================================================================

split_raw_command : Str -> { cmd : Str, rest_bytes : List(U8) }
split_raw_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    if start >= len {
        { cmd: "", rest_bytes: [] }
    } else {
        end_cmd = find_ascii_ws(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: end_cmd - start })
        cmd_no_lead = if List.len(cmd_raw) > 1 and (RocText.byte_at(cmd_raw, 0) == 47 or RocText.byte_at(cmd_raw, 0) == 91) {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        cmd_clean = strip_cmd_punct(cmd_no_lead)
        cmd = RocText.text_of(RocText.lowercase_bytes(cmd_clean))
        rest_start = if end_cmd < len and (RocText.byte_at(bytes, end_cmd) == 32 or RocText.byte_at(bytes, end_cmd) == 9) {
            end_cmd + 1
        } else {
            end_cmd
        }
        rest = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        { cmd: cmd, rest_bytes: rest }
    }
}

# "[Challenge]", "challenge!", "hint:" all canonicalise to the bare command.
strip_cmd_punct : List(U8) -> List(U8)
strip_cmd_punct = |bytes| {
    len = List.len(bytes)
    if len > 1 {
        last = RocText.byte_at(bytes, len - 1)
        if last == 93 or last == 33 or last == 46 or last == 44 or last == 58 or last == 59 {
            strip_cmd_punct(List.sublist(bytes, { start: 0, len: len - 1 }))
        } else {
            bytes
        }
    } else {
        bytes
    }
}

unescape_newlines_bytes : List(U8) -> List(U8)
unescape_newlines_bytes = |bytes| unescape_nl_loop(bytes, 0, List.len(bytes), [])

unescape_nl_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_nl_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 92 and idx + 1 < len and RocText.byte_at(bytes, idx + 1) == 110 {
            unescape_nl_loop(bytes, idx + 2, len, List.append(acc, 10.U8))
        } else {
            unescape_nl_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

skip_ascii_ws : List(U8), U64, U64 -> U64
skip_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            skip_ascii_ws(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

find_ascii_ws : List(U8), U64, U64 -> U64
find_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            idx
        } else {
            find_ascii_ws(bytes, idx + 1, len)
        }
    }
}

trim_ascii_ws : List(U8) -> List(U8)
trim_ascii_ws = |bytes| {
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    end = trim_end_ws(bytes, len)
    if start >= end {
        []
    } else {
        List.sublist(bytes, { start: start, len: end - start })
    }
}

trim_end_ws : List(U8), U64 -> U64
trim_end_ws = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = RocText.byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_ws(bytes, end - 1)
        } else {
            end
        }
    }
}

trim_end_crlf_bytes : List(U8) -> List(U8)
trim_end_crlf_bytes = |bytes| {
    end = trim_end_crlf(bytes, List.len(bytes))
    List.sublist(bytes, { start: 0, len: end })
}

trim_end_crlf : List(U8), U64 -> U64
trim_end_crlf = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = RocText.byte_at(bytes, end - 1)
        if b == 10 or b == 13 {
            trim_end_crlf(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

parse_i64_or : Str, I64 -> I64
parse_i64_or = |s, fallback| {
    bytes = trim_ascii_ws(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        b0 = RocText.byte_at(bytes, 0)
        if b0 == 45 {
            if len == 1 {
                fallback
            } else {
                parse_i64_digits(bytes, 1, len, 0.I64, Bool.True, fallback)
            }
        } else if b0 == 43 {
            if len == 1 {
                fallback
            } else {
                parse_i64_digits(bytes, 1, len, 0.I64, Bool.False, fallback)
            }
        } else {
            parse_i64_digits(bytes, 0, len, 0.I64, Bool.False, fallback)
        }
    }
}

parse_i64_digits : List(U8), U64, U64, I64, Bool, I64 -> I64
parse_i64_digits = |bytes, idx, len, acc, neg, fallback| {
    if idx >= len {
        if neg { 0.I64 - acc } else { acc }
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            next_acc = if acc > 1000000000.I64 {
                1000000000.I64
            } else {
                acc * 10.I64 + (b - 48).to_u64().to_i64_wrap()
            }
            parse_i64_digits(bytes, idx + 1, len, next_acc, neg, fallback)
        } else {
            fallback
        }
    }
}

# =========================================================================
# Inline Expect Tests
# =========================================================================

# Default 4-slide deck splits on --- cleanly and renders Semantic JSON v1 without OUT_OF_RANGE or ESC
expect {
    m0 = init(0)
    slides = parse_deck(m0.deck_md)
    v = view(m0)
    sv = stdio_view(m0)
    rec = records(m0)
    List.len(slides) == 4
    and Str.contains(v, "\"kind\":\"semantic\"")
    and !Str.contains(v, "OUT_OF_RANGE")
    and !Line.has_escape(sv)
    and Str.contains(rec, "\"clamped_index\":0")
    and Str.contains(rec, "\"total_slides\":4")
    and Str.contains(rec, "\"overview\":[")
    and wants(m0) == "{}"
}

# Navigation next / prev advances and retreats slide content cleanly
expect {
    m0 = init(0)
    m1 = update(m0, 1, "next")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "prev")
    m1.slide_index == 1
    and m2.slide_index == 2
    and m3.slide_index == 1
    and Str.contains(records(m1), "\"title\":\"Semantic JSON v1 Surfaces\"")
}

# Safe index clamping: goto -5 clamps to 0, goto 999 clamps to total - 1, NEVER OUT_OF_RANGE
expect {
    m0 = init(0)
    m_neg = update(m0, 1, "goto -5")
    m_over = update(m0, 1, "goto 999")
    m_neg.slide_index == 0
    and m_over.slide_index == 3
    and Str.contains(records(m_neg), "\"clamped_index\":0")
    and Str.contains(records(m_over), "\"clamped_index\":3")
    and !Str.contains(view(m_neg), "OUT_OF_RANGE")
    and !Str.contains(view(m_over), "OUT_OF_RANGE")
    and !Str.contains(stdio_view(m_neg), "OUT_OF_RANGE")
    and !Str.contains(stdio_view(m_over), "OUT_OF_RANGE")
}

# Speaker notes toggle and overview / outline mode
expect {
    m0 = init(0)
    m_hide = update(m0, 1, "notes")
    m_show = update(m_hide, 1, "notes")
    m_ov = update(m_show, 1, "overview")
    m_out = update(m_ov, 1, "outline")
    !m_hide.show_notes
    and m_show.show_notes
    and m_ov.outline_mode
    and !m_out.outline_mode
    and Str.contains(records(m_ov), "\"outline_mode\":true")
    and Str.contains(records(m_show), "\"speaker_notes\":")
    and Str.contains(stdio_view(m_show), "NOTE:")
}

# Custom load splits on --- lines and clamps correctly
expect {
    m0 = init(0)
    m1 = update(m0, 1, "load # Alpha\\nFirst point\\nNote: Alpha note\\n---\\n# Beta\\nSecond point\\nNote: Beta note")
    m2 = update(m1, 1, "goto 50")
    slides = parse_deck(m1.deck_md)
    List.len(slides) == 2
    and m2.slide_index == 1
    and Str.contains(records(m2), "\"title\":\"Beta\"")
    and Str.contains(records(m2), "\"speaker_notes\":\"Beta note\"")
}

# Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(update(init(0), 1, "goto 2"), 1, "notes"), 1, "overview")
    rt = restore(snapshot(m1))
    bad = restore("<<<malformed-not-json-\u(00)-snapshot>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and records(rt) == records(m1)
    and bad.slide_index == 0
    and bad.show_notes
    and !bad.outline_mode
}

# Markdown source examples are body text, not separators or slide metadata.
expect {
    md = Str.join_with(["````md", "# literal code", "Note: literal code", "```", "~~~", "---", "````", "# Actual start", "Note: actual speaker", "```inline```", "---", "# Second", "~~~text", "---", "~~~", "---", "# Last"], "\\n")
    loaded = update(init(0), 1, "load ${md}")
    slides = parse_deck(loaded.deck_md)
    first = active_slide(slides, 0)
    second = active_slide(slides, 1)
    last = active_slide(slides, 2)
    List.len(slides) == 3
    and first.title == "Actual start"
    and first.speaker_notes == "actual speaker"
    and List.any(first.body, |line| line == "# literal code")
    and List.any(first.body, |line| line == "Note: literal code")
    and List.any(first.body, |line| line == "---")
    and List.any(first.body, |line| line == "```inline```")
    and second.title == "Second"
    and List.any(second.body, |line| line == "---")
    and last.title == "Last"
}

# UX conformance oracle: help/usage preserve deck state; reset/clear/restart preserve the loaded deck and notes/overview setup; semantic view exposes help and reset.
expect {
    m_mod = update(update(update(init(0), 1, "load # Custom\\nBody"), 1, "notes off"), 1, "overview on")
    m_help = update(m_mod, 1, "help")
    m_usage = update(m_mod, 1, "usage")
    m_after = update(m_help, 1, "next")
    m_reset = update(m_mod, 1, "reset")
    m_clear = update(m_mod, 1, "clear")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.deck_md == m_mod.deck_md
    and !m_help.show_notes
    and m_help.outline_mode
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.deck_md == m_mod.deck_md
    and m_reset.slide_index == 0
    and !m_reset.show_notes
    and m_reset.outline_mode
    and Str.contains(m_reset.last_msg, "preserved")
    and m_clear.deck_md == m_mod.deck_md
    and update(m_mod, 1, "load default").deck_md == default_deck_md
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

# Challenge oracle: button row and goal/score/round HUD are in both views,
# and pre-challenge snapshots carry no challenge keys (legacy form).
expect {
    Str.contains(view(init(0)), "Buttons: [Challenge] [Next] [Prev] [Notes] [Overview] [Help]")
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(stdio_view(init(0)), "Buttons: [Challenge] [Next] [Prev] [Notes] [Overview] [Help]")
    and !Str.contains(snapshot(init(0)), "challenge_")
    and update(init(0), 1, "next").slide_index == 1
}

# Challenge oracle (win): set 1 answers computed from the built-in deck by
# hand -- 4 slides, 2 body items on slide 1, 4 slides with notes, 8 body
# items total, 13 words in slide 4's notes. All first-try (one bare number)
# scores 100+110+120+130+140 = 600 with streak bonuses: WIN, grade S.
# next then banks the 600 and starts harder set 2 (answers 4, 6, 11, 29, 44).
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 4")
    c3 = update(c2, 1, "2")
    c4 = update(c3, 1, "answer 4")
    c5 = update(c4, 1, "answer 8")
    c6 = update(c5, 1, "answer 13")
    n1 = update(c6, 1, "next")
    c1.challenge_active and c1.challenge_round == 1
    and c2.challenge_score == 100.I64 and c3.challenge_score == 210.I64
    and c4.challenge_score == 330.I64 and c5.challenge_score == 460.I64
    and c6.challenge_score == 600.I64 and !c6.challenge_active
    and Str.contains(c6.last_msg, "WIN")
    and Str.contains(stdio_view(c6), "Grade: S")
    and challenge_question(2, 1).answer == 4
    and challenge_question(2, 2).answer == 6
    and challenge_question(2, 3).answer == 11
    and challenge_question(2, 4).answer == 29
    and challenge_question(2, 5).answer == 44
    and challenge_question(3, 1).answer == 26
    and challenge_question(3, 2).answer == 13
    and challenge_question(3, 3).answer == 14
    and challenge_question(3, 4).answer == 105
    and challenge_question(3, 5).answer == 56
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
    and n1.challenge_score == 0.I64 and n1.challenge_banked == 600.I64
}

# Challenge oracle (lose): three wrong answers per round exhaust every
# round; the last try raises DANGER, round 5 ends at 0 with LOSE/grade D,
# and next still banks (0) and starts set 2.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    w2 = update(w1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    w4 = update(w3, 1, "999")
    w5 = update(w4, 1, "answer 999")
    w6 = update(w5, 1, "answer 999")
    w7 = update(w6, 1, "answer 999")
    w8 = update(w7, 1, "answer 999")
    w9 = update(w8, 1, "answer 999")
    w10 = update(w9, 1, "answer 999")
    w11 = update(w10, 1, "answer 999")
    w12 = update(w11, 1, "answer 999")
    w13 = update(w12, 1, "answer 999")
    w14 = update(w13, 1, "answer 999")
    w15 = update(w14, 1, "answer 999")
    n1 = update(w15, 1, "next")
    w2.challenge_tries == 1
    and Str.contains(w2.last_msg, "DANGER")
    and Str.contains(stdio_view(w2), "DANGER: last try!")
    and w3.challenge_round == 2 and w3.challenge_tries == 3
    and Str.contains(w3.last_msg, "the answer was 4")
    and !w15.challenge_active and w15.challenge_round == 5
    and w15.challenge_score == 0.I64
    and Str.contains(w15.last_msg, "LOSE")
    and Str.contains(stdio_view(w15), "Grade: D")
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0.I64
}

# Challenge oracle: hint costs 25 once per round (even from zero), uses no
# try, second/third-try correct answers score 60/30 plus streak bonus,
# next mid-set waits, and a mid-challenge snapshot round-trips exactly
# while a legacy snapshot restores with challenge defaults.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "hint")
    mid_next = update(h2, 1, "next")
    w1 = update(mid_next, 1, "answer 999")
    a1 = update(w1, 1, "answer 4")
    w2 = update(a1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 2")
    rt = restore(snapshot(a2))
    legacy = restore("{\"v\":1,\"deck_md\":\"# A\\n- x\\nNote: n\",\"slide_index\":0,\"show_notes\":true,\"outline_mode\":false,\"steps\":3,\"last_msg\":\"READY\"}")
    h1.challenge_score == 0.I64 - 25.I64 and h1.challenge_hint_used and h1.challenge_tries == 3
    and Str.contains(h1.last_msg, "between 1 and 7")
    and h2.challenge_score == h1.challenge_score
    and mid_next.challenge_round == 1 and Str.contains(mid_next.last_msg, "Finish this set first")
    and a1.challenge_score == 35.I64 and a1.challenge_streak == 1
    and w3.challenge_tries == 1 and Str.contains(w3.last_msg, "DANGER")
    and a2.challenge_score == 75.I64 and a2.challenge_round == 3
    and Str.contains(snapshot(a2), "challenge_set")
    and snapshot(rt) == snapshot(a2)
    and view(rt) == view(a2) and records(rt) == records(a2)
    and legacy.challenge_set == 0 and !legacy.challenge_active
    and legacy.challenge_score == 0.I64 and legacy.steps == 3
    and !Str.contains(snapshot(legacy), "challenge_")
}

# Second pass: Buttons labels work verbatim typed (brackets, case, multi-word
# toolbar labels, aliases), and the row is state-aware.
expect {
    b1 = update(init(0), 1, "[Challenge]")
    b2 = update(b1, 1, "[HINT]")
    b3 = update(init(0), 1, "Hide Notes")
    b4 = update(update(init(0), 1, "overview on"), 1, "Slide View")
    b5 = update(init(0), 1, "[Next Slide]")
    b6 = update(init(0), 1, "PLAY")
    b1.challenge_active and b1.challenge_round == 1
    and Str.contains(stdio_view(b1), "Buttons: [Hint] [Next] [Prev] [Notes] [Overview] [Help]")
    and !Str.contains(buttons_line(b1), "[Challenge]")
    and b2.challenge_hint_used and b2.challenge_score == 0.I64 - 25.I64
    and !b3.show_notes and !b4.outline_mode
    and b5.slide_index == 1
    and b6.challenge_active
    and Str.contains(update(b1, 1, "[Help]").last_msg, "Commands:")
    and update(init(0), 1, "[Notes]").show_notes == Bool.False
    and update(init(0), 1, "[Overview]").outline_mode
    and update(update(init(0), 1, "next"), 1, "[Prev]").slide_index == 0
}

# Second pass exploit regression: revealed answers cannot be farmed by
# restarting the challenge or resetting; reset preserves deck/setup/banked.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    w2 = update(w1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    again = update(w3, 1, "challenge")
    custom = update(update(update(w3, 1, "load # Mine\\n- x"), 1, "notes off"), 1, "overview on")
    reset = update(custom, 1, "reset")
    w3.challenge_round == 2 and Str.contains(w3.last_msg, "the answer was 4")
    and again.challenge_round == 2 and again.challenge_score == w3.challenge_score
    and Str.contains(again.last_msg, "Rejected")
    and reset.deck_md == custom.deck_md and !reset.show_notes and reset.outline_mode
    and reset.challenge_active and reset.challenge_round == 2
    and reset.challenge_score == custom.challenge_score
    and reset.slide_index == 0
}

# Second pass: empty/unknown/invalid inputs get a notice and change nothing
# but steps; status is a real command; extra arguments are rejected.
expect {
    m0 = update(init(0), 1, "goto 1")
    e1 = update(m0, 1, "")
    e2 = update(m0, 1, "frobnicate")
    e3 = update(m0, 1, "goto banana")
    e4 = update(m0, 1, "notes banana")
    e5 = update(m0, 1, "load")
    e6 = update(m0, 1, "challenge please")
    e7 = update(m0, 1, "7")
    st = update(m0, 1, "status")
    e1.slide_index == 1 and Str.contains(e1.last_msg, "Nothing entered")
    and e2.slide_index == 1 and Str.contains(e2.last_msg, "Unknown command 'frobnicate'")
    and e3.slide_index == 1 and Str.contains(e3.last_msg, "Rejected: goto")
    and e4.show_notes == m0.show_notes and Str.contains(e4.last_msg, "Rejected: notes")
    and e5.deck_md == m0.deck_md and Str.contains(e5.last_msg, "Rejected: load")
    and !e6.challenge_active and Str.contains(e6.last_msg, "takes no arguments")
    and Str.contains(e7.last_msg, "No challenge round is active")
    and Str.contains(st.last_msg, "STATUS slide=2/4")
    and Str.contains(update(init(0), 1, "prev").last_msg, "already at the first slide")
}

# Second pass: forged snapshots clamp to legitimately reachable values and
# a forged early "finished" set resumes play instead of banking; seed
# rotates question order and rides snapshots additively.
expect {
    forged = restore("{\"v\":1,\"deck_md\":\"# A\",\"slide_index\":0,\"show_notes\":true,\"outline_mode\":false,\"steps\":0,\"last_msg\":\"x\",\"challenge_active\":false,\"challenge_set\":2,\"challenge_round\":1,\"challenge_score\":\"999999\",\"challenge_banked\":\"999999\",\"challenge_tries\":3,\"challenge_streak\":5,\"challenge_hint_used\":false}")
    seeded = update(init(1), 1, "challenge")
    seeded_rt = restore(snapshot(seeded))
    forged.challenge_active and forged.challenge_round == 1
    and forged.challenge_score == 0.I64 and forged.challenge_banked == 600.I64
    and forged.challenge_streak == 0
    and Str.contains(update(forged, 1, "next").last_msg, "Finish this set first")
    and challenge_question_for(seeded).answer == 2
    and update(seeded, 1, "answer 2").challenge_score == 100.I64
    and seeded_rt.seed == 1 and snapshot(seeded_rt) == snapshot(seeded)
    and !Str.contains(snapshot(init(0)), "\"seed\"")
}

# Second pass escalation: set 2 goal is 350, set 4 has goal 450 and only
# 2 tries (first-try correct still scores 100), questions rotate banks.
expect {
    c1 = update(init(0), 1, "challenge")
    win = update(update(update(update(update(c1, 1, "answer 4"), 1, "answer 2"), 1, "answer 4"), 1, "answer 8"), 1, "answer 13")
    set2 = update(win, 1, "next")
    set4 = update(restore("{\"v\":1,\"deck_md\":\"# A\",\"slide_index\":0,\"show_notes\":true,\"outline_mode\":false,\"steps\":0,\"last_msg\":\"x\",\"challenge_active\":false,\"challenge_set\":3,\"challenge_round\":5,\"challenge_score\":\"400\",\"challenge_banked\":\"900\",\"challenge_tries\":0,\"challenge_streak\":2,\"challenge_hint_used\":false}"), 1, "next")
    Str.contains(win.last_msg, "WIN")
    and set2.challenge_set == 2 and Str.contains(hud_line(set2), "Goal: 350")
    and set2.challenge_tries == 3
    and set4.challenge_set == 4 and set4.challenge_tries == 2
    and Str.contains(hud_line(set4), "Goal: 450")
    and Str.contains(buttons_line(win), "Buttons: [Next]")
    and update(set4, 1, "answer 4").challenge_score == 100.I64
    and effective_goal(9) == 500.I64 and max_tries(9) == 2
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("decks", "deck", id)

expect {
    u = canonical_item_uri("d-1")
    u == "id.decks/v1:deck:d-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

decks_transclude_refs : Str -> List(Str)
decks_transclude_refs = |md|
    match Transclude.parse_directives(md) {
        Ok(dirs) => List.map(dirs, |d| d.target)
        Err(_) => []
    }

expect Str.contains(records(init(0)), "\"transclude_refs\":")
