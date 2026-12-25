import kit.Commands
import kit.Panel
import util.Workspace
import util.WorkspaceCommands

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: append_all([button_row, hud_line(model)], lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 4000, "Count pasted text with count followed by the text. ${help} ${challenge_help} ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
}

title = "Text Counter"
app_id = "text-counter"
help = "Enter count followed by your text to count its words, characters and sentences. Type challenge for arcade mode."
challenge_help = "Arcade: challenge starts 5 rounds, answer <n> guesses a count (3 tries per round), hint costs 25 points, next banks a finished set and starts a harder one. Reach 300 points to win."
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
button_row = "[Challenge] [Hint] [Next] [Example] [Help] [Reset]"
challenge_goal : I64
challenge_goal = 300

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
}

example : Model -> Model
example = |model| apply(model, ["count", "The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog.", "The", "dog", "was", "not", "amused."])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "challenge" => start_challenge(model)
    "answer" => handle_answer(model, words)
    "hint" => handle_hint(model)
    "next" => handle_next(model)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) != "count" {
        { ..model, ok: Bool.False, extra_lines: [], message: "Try count followed by the text to analyse." }
    } else if List.len(words) < 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter some text after count." }
    } else {
        next = { ..model, words: List.drop_first(words, 1), ok: Bool.True, extra_lines: [], message: "Counted the text below." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot_body(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else if Str.starts_with(workspace.active.input, "challenge|") {
        { ..restore(workspace.active.input), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        if Commands.arg(words, 0) == "count" and List.len(words) >= 2 {
            { ..model, words: List.drop_first(words, 1), workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceCommands.preset(model, words, snapshot_body(model), summary_text(model), apply_workspace_snapshot)

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot_body(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

## The one counting implementation, shared by the lab readout and by the
## arcade challenge answers so the two can never disagree.
word_count : List(Str) -> U64
word_count = |words| List.len(words)

char_count : List(Str) -> U64
char_count = |words| if List.is_empty(words) { 0 } else { List.fold(words, 0, |sum, word| sum + Str.count_utf8_bytes(word)) + (List.len(words) - 1) }

sentence_count : List(Str) -> U64
sentence_count = |words| List.fold(words, 0, |sum, word| sum + if ends_sentence(word) { 1 } else { 0 })

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        count = word_count(model.words)
        chars = char_count(model.words)
        sentences = sentence_count(model.words)
        top = top_word(model.words)
        [
            "Words: ${count.to_str()}",
            "Characters: ${chars.to_str()}",
            "Sentences: ${sentences.to_str()}",
            "Paragraphs: 1",
            "Lines: 1",
            "Reading time: ${decimal1(count * 3)} seconds at 200 wpm",
            "Speaking time: ${decimal1(count * 4)} seconds at 150 wpm",
            "Top word: ${top.word} (${top.count.to_str()})",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Words are the whitespace-separated tokens of the submitted line; the
## character count restores the single spaces between them.
append_all : List(Str), List(Str) -> List(Str)
append_all = |first, second| List.fold(second, first, |acc, line| List.append(acc, line))

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        append_all(challenge_lines(model), calc_lines(model))
    }
}

ends_sentence : Str -> Bool
ends_sentence = |word| match List.last(Str.to_utf8(word)) {
    Ok(b) => b == 46 or b == 33 or b == 63
    Err(_) => Bool.False
}

## Normalise a token for frequency counting: ASCII-lowercase it and strip
## trailing sentence punctuation, so "Dog." and "dog" count together.
clean : Str -> Str
clean = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(drop_trailing_punct(bytes))
}

drop_trailing_punct : List(U8) -> List(U8)
drop_trailing_punct = |bytes| match List.last(bytes) {
    Ok(b) => if b == 46 or b == 44 or b == 33 or b == 63 or b == 59 or b == 58 { drop_trailing_punct(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => bytes
}

top_word : List(Str) -> { word : Str, count : U64 }
top_word = |words| {
    entries = List.fold(words, [], |acc, word| bump(acc, clean(word)))
    List.fold(entries, { word: "", count: 0 }, |best, entry| if entry.count > best.count { entry } else { best })
}

bump : List({ word : Str, count : U64 }), Str -> List({ word : Str, count : U64 })
bump = |entries, word| {
    if List.any(entries, |entry| entry.word == word) {
        List.map(entries, |entry| if entry.word == word { { ..entry, count: entry.count + 1 } } else { entry })
    } else {
        List.append(entries, { word, count: 1 })
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

## Arcade challenge mode: 5 escalating rounds per set. Each round asks for
## the word, character or sentence count of a fixed text; the answer is
## computed with word_count/char_count/sentence_count above, never stored.
## Scoring is 100/60/30 by try plus a streak bonus of 10 per consecutive
## correct round already banked in the streak; hint costs 25 (once per
## round). Reaching the 300-point goal by the end of round 5 wins.
hud_line : Model -> Str
hud_line = |model| "Goal: ${challenge_goal.to_str()} | Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Round: ${model.challenge_round.to_str()}/5 | Tries: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()}"

challenge_question : U64, U64 -> { text : Str, kind : Str }
challenge_question = |set, round| {
    if set == 1 and round == 1 {
        { text: "Cats sleep all day long", kind: "words" }
    } else if set == 1 and round == 2 {
        { text: "Wow! Really? Yes.", kind: "sentences" }
    } else if set == 1 and round == 3 {
        { text: "Hello brave world", kind: "characters" }
    } else if set == 1 and round == 4 {
        { text: "The quick brown fox jumps over the lazy dog", kind: "words" }
    } else if set == 1 {
        { text: "Stop! Wait. Go now? Yes! Done.", kind: "sentences" }
    } else if set == 2 and round == 1 {
        { text: "Silent rivers carry silver light across the valley floor", kind: "words" }
    } else if set == 2 and round == 2 {
        { text: "Bright stars shine", kind: "characters" }
    } else if set == 2 and round == 3 {
        { text: "Ready? Steady. Go! The crowd cheered loudly. Again?", kind: "sentences" }
    } else if set == 2 and round == 4 {
        { text: "Careful counters check each mark before they trust a total", kind: "words" }
    } else if set == 2 {
        { text: "Counting characters takes patience", kind: "characters" }
    } else if round == 1 {
        { text: "Wait... what?! Really. Hmm; yes: go! Done?", kind: "sentences" }
    } else if round == 2 {
        { text: "An old map shows ten red pins near the wide blue bay", kind: "words" }
    } else if round == 3 {
        { text: "Extraordinary counters measure everything", kind: "characters" }
    } else if round == 4 {
        { text: "First. Second! Third? Fourth; fifth: sixth. Seventh! Eighth?", kind: "sentences" }
    } else {
        { text: "When the last bell rings we check the big board twice more at noon", kind: "words" }
    }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |set, round| {
    question = challenge_question(set, round)
    words = Str.split_on(question.text, " ")
    match question.kind {
        "words" => word_count(words)
        "characters" => char_count(words)
        _ => sentence_count(words)
    }
}

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.challenge_set, model.challenge_round)
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    margin = answer / 3 + 2
    low = if answer > margin { answer - margin } else { 0 }
    high = answer + margin
    step = match question.kind {
        "words" => "count each space-separated token once, starting with the first word"
        "characters" => "add up the letters in each word, then add the spaces between words"
        _ => "count the tokens ending in . ! or ? one at a time"
    }
    "the answer is between ${low.to_str()} and ${high.to_str()}; first step: ${step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You reached the ${challenge_goal.to_str()}-point goal!" } else { "LOSE - round 5 finished below the ${challenge_goal.to_str()}-point goal." }

start_challenge : Model -> Model
start_challenge = |model| { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, message: "Challenge started! Reach ${challenge_goal.to_str()} points in 5 rounds. Round 1/5 is below; answer with answer <n>." }

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, ok: Bool.True, extra_lines: [], challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False, message: "Correct! +${points.to_str()} points (score ${score.to_str()}). Round ${(model.challenge_round + 1).to_str()}/5 is below." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, message: "Correct! +${points.to_str()} points. ${finish_banner(score)} Final score ${score.to_str()}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${model.challenge_round.to_str()}/5." } else { "Wrong. ${tries.to_str()} tries left in round ${model.challenge_round.to_str()}/5." }
        { ..model, ok: Bool.True, extra_lines: [], challenge_tries: tries, message }
    } else if model.challenge_round < 5 {
        { ..model, ok: Bool.True, extra_lines: [], challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, message: "Wrong. Out of tries - the answer was ${answer.to_str()}. Round ${(model.challenge_round + 1).to_str()}/5 is below." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, message: "Wrong. Out of tries - the answer was ${answer.to_str()}. ${finish_banner(model.challenge_score)} Final score ${model.challenge_score.to_str()}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set." }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    parsed = parse_u64(Commands.arg(words, 1))
    if !model.challenge_active {
        { ..model, ok: Bool.False, extra_lines: [], message: "No challenge round is active. Type challenge to start." }
    } else if List.len(words) != 2 or !parsed.ok {
        { ..model, ok: Bool.True, extra_lines: [], message: "Answer with a whole number, like answer 7. No try used." }
    } else if parsed.value == challenge_answer(model.challenge_set, model.challenge_round) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, ok: Bool.False, extra_lines: [], message: "No hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25
        { ..model, ok: Bool.True, extra_lines: [], challenge_score: score, challenge_hint_used: Bool.True, message: "Hint (-25 points, score ${score.to_str()}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, ok: Bool.True, extra_lines: [], message: "Finish this set first - round ${model.challenge_round.to_str()}/5 is still in play." }
    } else if model.challenge_set == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "No finished challenge to bank. Type challenge to start." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, message: "Banked ${model.challenge_score.to_str()} points (banked total ${banked.to_str()}). Harder set ${set.to_str()}: round 1/5, goal ${challenge_goal.to_str()}." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = challenge_question(model.challenge_set, model.challenge_round)
        base = [
            "Challenge set ${model.challenge_set.to_str()} - round ${model.challenge_round.to_str()}/5 - goal ${challenge_goal.to_str()}",
            "How many ${question.kind} are in this text?",
            "Text: ${question.text}",
            "Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Tries left: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${(challenge_goal - model.challenge_score).to_str()} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank ${model.challenge_score.to_str()} points and start a harder set, or challenge to restart.",
        ]
    }
}

digit_u64 : U8 -> U64
digit_u64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_u64 : Str -> { value : U64, ok : Bool }
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_u64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64_digits : List(U8) -> { value : I64, ok : Bool }
parse_i64_digits = |bytes| {
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64 : Str -> { value : I64, ok : Bool }
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        parsed = parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
        { value: 0 - parsed.value, ok: parsed.ok }
    } else {
        parse_i64_digits(Str.to_utf8(text))
    }
}

bool_digit : Bool -> Str
bool_digit = |value| if value { "1" } else { "0" }

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

## Legacy snapshots are unchanged: "" when empty, "count ..." for a lab
## count. Once a challenge has started the snapshot encodes the full
## challenge state (plus any lab words and the message, which rides last
## so it may itself contain "|") and restore parses it back exactly.
snapshot_body : Model -> Str
snapshot_body = |model| {
    if model.challenge_set == 0 {
        if List.is_empty(model.words) { "" } else { Str.concat("count ", Str.join_with(model.words, " ")) }
    } else {
        Str.join_with(["challenge", model.challenge_set.to_str(), model.challenge_round.to_str(), model.challenge_score.to_str(), model.challenge_banked.to_str(), model.challenge_tries.to_str(), model.challenge_streak.to_str(), bool_digit(model.challenge_hint_used), bool_digit(model.challenge_active), bool_digit(model.ok), Str.join_with(model.words, " "), model.message], "|")
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "challenge|") {
        restore_challenge(text)
    } else if Str.starts_with(text, "count ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

restore_challenge : Str -> Model
restore_challenge = |text| {
    parts = Str.split_on(text, "|")
    set = parse_u64(Commands.arg(parts, 1))
    round = parse_u64(Commands.arg(parts, 2))
    score = parse_i64(Commands.arg(parts, 3))
    banked = parse_i64(Commands.arg(parts, 4))
    tries = parse_u64(Commands.arg(parts, 5))
    streak = parse_u64(Commands.arg(parts, 6))
    hint_used = Commands.arg(parts, 7)
    active = Commands.arg(parts, 8)
    ok_flag = Commands.arg(parts, 9)
    words_text = Commands.arg(parts, 10)
    valid = List.len(parts) >= 12 and set.ok and round.ok and score.ok and banked.ok and tries.ok and streak.ok and set.value >= 1 and round.value >= 1 and round.value <= 5 and tries.value <= 3 and streak.value <= 5 and (hint_used == "0" or hint_used == "1") and (active == "0" or active == "1") and (ok_flag == "0" or ok_flag == "1") and (active == "0" or tries.value >= 1)
    words = if words_text == "" { [] } else { Str.split_on(words_text, " ") }
    if !valid {
        init(0)
    } else {
        { ..init(0), words, message: Str.join_with(List.drop_first(parts, 11), "|"), ok: ok_flag == "1", extra_lines: [], challenge_active: active == "1", challenge_set: set.value, challenge_round: round.value, challenge_score: score.value, challenge_banked: banked.value, challenge_tries: tries.value, challenge_streak: streak.value, challenge_hint_used: hint_used == "1" }
    }
}

## Oracles: the fixture paragraph counted by hand (14 words, 68 characters
## including the 13 spaces, 2 sentences, "the" three times), 200 wpm
## reading and 150 wpm speaking rates, and round-trip equality.
expect lines(example(init(0))) == ["Words: 14", "Characters: 68", "Sentences: 2", "Paragraphs: 1", "Lines: 1", "Reading time: 4.2 seconds at 200 wpm", "Speaking time: 5.6 seconds at 150 wpm", "Top word: the (3)"]
expect lines(update(init(0), 1, "count One")) == ["Words: 1", "Characters: 3", "Sentences: 0", "Paragraphs: 1", "Lines: 1", "Reading time: 0.3 seconds at 200 wpm", "Speaking time: 0.4 seconds at 150 wpm", "Top word: one (1)"]
expect !update(init(0), 1, "count").ok
expect !update(init(0), 1, "tally some words").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Top word: the (3)")
expect Str.contains(view(example(init(0))), "Text Counter")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "preset save greet")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load greet")
    m6 = update(m5, 1, "preset del greet")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot_body(m5) == "count Hello world!"
        and List.any(lines(m4), |l| Str.contains(l, "greet:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load greet").ok
        and restore_body("count The quick brown fox jumps over the lazy dog. The dog was not amused.") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 count The quick brown fox")
        and Str.contains(Commands.arg(lines(h), 1), "#1 count Hello world!")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot_body(u1) == "count Hello world!"
        and u2.ok and snapshot_body(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot_body(r1) == "count Hello world!"
        and r2.ok and snapshot_body(r2) == snapshot_body(example(init(0)))
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save sample")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:text-counter:preset:sample")
}

## Challenge oracle: button row and goal/score/round HUD are in the view.
expect Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
    and Str.count_utf8_bytes(button_row) <= 78
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")

## Challenge oracle: set 1 answers counted by hand (5 words, 3 sentences,
## 17 characters, 9 words, 5 sentences), all first-try, so scoring is
## 100+110+120+130+140 with the streak bonus = 600, WIN, grade S, and
## next banks the 600 and starts the harder set 2.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 5")
    c3 = update(c2, 1, "answer 3")
    c4 = update(c3, 1, "answer 17")
    c5 = update(c4, 1, "answer 9")
    c6 = update(c5, 1, "answer 5")
    n1 = update(c6, 1, "next")
    c1.challenge_active and c1.challenge_round == 1
        and c2.challenge_score == 100 and c3.challenge_score == 210
        and c4.challenge_score == 330 and c5.challenge_score == 460
        and c6.challenge_score == 600 and !c6.challenge_active
        and List.any(lines(c6), |l| Str.contains(l, "WIN"))
        and List.any(lines(c6), |l| Str.contains(l, "Grade: S"))
        and restore_body(snapshot_body(c6)) == c6
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
        and n1.challenge_score == 0 and n1.challenge_banked == 600
}

## Challenge oracle: second-try scores 60, third-try scores 30 plus the
## 10-point streak bonus, and the last try raises DANGER.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    a1 = update(w1, 1, "answer 5")
    w2 = update(a1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 3")
    w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
        and w3.challenge_tries == 1
        and List.any(lines(w3), |l| Str.contains(l, "DANGER"))
        and Str.contains(w3.message, "DANGER")
        and a2.challenge_score == 100 and a2.challenge_round == 3
}

## Challenge oracle: hint costs 25 once per round (even from zero), gives
## a range and a first step rather than the answer, and uses no try.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "hint")
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 5")
    h1 = update(c2, 1, "hint")
    h2 = update(h1, 1, "hint")
    a1 = update(h2, 1, "answer 3")
    s2.challenge_score == -25 and s2.challenge_hint_used
        and h1.challenge_score == 75 and h1.challenge_tries == 3
        and Str.contains(h1.message, "between 0 and 6")
        and h2.challenge_score == 75
        and a1.challenge_score == 185 and a1.challenge_round == 3
}

## Challenge oracle: losing every round (3 wrong answers each) ends below
## the goal after round 5 with the LOSE banner and grade D; next still
## banks the score and starts set 2.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    w2 = update(w1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    w4 = update(w3, 1, "answer 999")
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
    List.any(lines(w2), |l| Str.contains(l, "DANGER"))
        and w3.challenge_round == 2 and w3.challenge_tries == 3
        and !w15.challenge_active and w15.challenge_round == 5 and w15.challenge_score == 0
        and List.any(lines(w15), |l| Str.contains(l, "LOSE"))
        and List.any(lines(w15), |l| Str.contains(l, "Grade: D"))
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

## Challenge oracle: a mid-challenge snapshot encodes the challenge state
## and round-trips exactly; legacy snapshots restore unchanged.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 5")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 999")
    Str.starts_with(snapshot_body(c4), "challenge|")
        and restore_body(snapshot_body(c4)) == c4
        and snapshot_body(init(0)) == "" and restore_body("") == init(0)
        and snapshot_body(update(init(0), 1, "count Hello world!")) == "count Hello world!"
        and restore_body("count Hello world!") == update(init(0), 1, "count Hello world!")
}
