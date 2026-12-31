import kit.Commands
import kit.Panel
import util.Workspace
import util.WorkspaceCommands
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: append_all(append_all(button_rows(model), [hud_line(model), status_line(model)]), lines(model)), message: model.message, ok: model.ok }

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
    challenge_guess : U64,
    challenge_attempt : U64,
    seed : U64,
}

title = "Text Counter"
app_id = "text-counter"
help = "Enter count followed by your text to count its words, characters and sentences. Type challenge for arcade mode; Buttons rows send the exact commands shown."
challenge_help = "Arcade: challenge starts 5 rounds; answer <n>, or guess +1/+10/-1/-10 then submit (button-only path). Hint costs points once per round, restart replays the set preserving banked score, next banks a finished set and starts a harder one (goal and hint cost rise, tries drop to 2 from set 4). The lab count is paused during a round so it cannot oracle the answer."
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
## Declared verbatim for the default-controls deck: each bracket sends
## exactly the command inside it, and the rows are state-aware so no
## button is dead or destructive in the state where it is shown. The
## same commands work typed in the text box / Quake terminal.
button_rows : Model -> List(Str)
button_rows = |model| {
    if model.challenge_active {
        ["Buttons: [guess -10] [guess -1] [guess +1] [guess +10] [submit]", "Buttons: [hint] [restart] [help]"]
    } else if model.challenge_set == 0 {
        ["Buttons: [challenge] [example] [help] [reset]"]
    } else {
        ["Buttons: [next] [restart] [challenge] [help]"]
    }
}

init : U64 -> Model
init = |seed| {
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
    challenge_guess: 0,
    challenge_attempt: 0,
    ## Normalised so the snapshot parser round-trips it exactly;
    ## 999999 is a multiple of 3, so seed % 3 bank rotation is kept.
    seed: seed % 999999,
}

## Example is a lab count, so it is paused mid-round like count itself:
## otherwise it would commit a mid-challenge snapshot to the workspace
## undo stack that could be replayed to farm tries.
example : Model -> Model
example = |model| if model.challenge_active { notice(model, "Example is paused during a challenge round - finish the round first. No try used.") } else { apply(model, ["count", "The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog.", "The", "dog", "was", "not", "amused."]) }

## A rejection is always a visible notice, never silent and never a
## consumed try: it keeps ok=True so the current question / finish
## banner stays on screen underneath the message.
notice : Model, Str -> Model
notice = |model, message| { ..model, ok: Bool.True, extra_lines: [], message }

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Command words are case-insensitive (ANSWER 5 works); the counted
## text and preset names keep their case. Workspace subcommands and
## pin slots are lowercased too so the kit sees its canonical forms.
replace_at : List(Str), U64, Str -> List(Str)
replace_at = |words, at, value| List.fold(words, { index: 0, acc: [] }, |state, word| { index: state.index + 1, acc: List.append(state.acc, if state.index == at { value } else { word }) }).acc

normalize_words : List(Str) -> List(Str)
normalize_words = |words| {
    cmd = lower_ascii(Commands.arg(words, 0))
    lowered_first = replace_at(words, 0, cmd)
    if (cmd == "preset" or cmd == "history" or cmd == "pin" or cmd == "export") and List.len(words) > 1 {
        replace_at(lowered_first, 1, lower_ascii(Commands.arg(words, 1)))
    } else {
        lowered_first
    }
}

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, raw_words| {
    words = normalize_words(raw_words)
    match Commands.arg(words, 0) {
        "challenge" => handle_challenge(model, words)
        "answer" => handle_answer(model, words)
        "guess" => handle_guess(model, words)
        "submit" => handle_submit(model, words)
        "hint" => handle_hint(model, words)
        "next" => handle_next(model, words)
        "restart" => handle_restart(model, words)
        "preset" => handle_preset(model, words)
        "presets" => handle_presets(model, words)
        "history" => handle_history(model, words)
        "pin" => handle_pin(model, words)
        "compare" => handle_compare(model, words)
        "undo" => handle_undo(model, words)
        "redo" => handle_redo(model, words)
        "export" => handle_export(model, words)
        "example" => if List.len(words) == 1 { example(model) } else { notice(model, "Type example on its own. Nothing changed, no try used.") }
        "help" => if List.len(words) == 1 { notice(model, "${help} ${challenge_help} ${workspace_help}") } else { notice(model, "Type help on its own. Nothing changed, no try used.") }
        "reset" => if List.len(words) == 1 { init(model.seed) } else { notice(model, "Type reset on its own to start over. Nothing changed, no try used.") }
        _ => apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if model.challenge_active and lower_ascii(Commands.arg(words, 0)) == "count" {
        ## The lab readout counts words/characters/sentences with the
        ## exact logic the challenge grades, so counting the challenge
        ## text (or any text, to derive it piecemeal) would be a free
        ## oracle. It is paused for the round; no try is consumed.
        notice(model, "Lab count is paused during a challenge round so it cannot oracle the answer. Use guess/submit, answer <n>, or hint. No try used.")
    } else if lower_ascii(Commands.arg(words, 0)) != "count" {
        if model.challenge_set > 0 {
            notice(model, "Unknown command. Buttons above send exact commands; type help for usage. Nothing changed.")
        } else {
            { ..model, ok: Bool.False, extra_lines: [], message: "Try count followed by the text to analyse." }
        }
    } else if List.len(words) < 2 {
        if model.challenge_set > 0 {
            notice(model, "Enter some text after count. Nothing changed.")
        } else {
            { ..model, ok: Bool.False, extra_lines: [], message: "Enter some text after count." }
        }
    } else {
        next = { ..model, words: List.drop_first(words, 1), ok: Bool.True, extra_lines: [], message: "Counted the text below." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(model.seed), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else if Str.starts_with(workspace.active.input, "challenge|") or Str.starts_with(workspace.active.input, "challenge2|") {
        { ..restore(workspace.active.input), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        if Commands.arg(words, 0) == "count" and List.len(words) >= 2 {
            { ..model, words: List.drop_first(words, 1), workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(model.seed), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

## Preset save/load and undo/redo restore whole snapshots, challenge
## state included: saving before a guess and loading after a wrong one
## would farm unlimited tries, and loading after banking would roll
## the banked score back. They are paused once a challenge has started
## (read-only history/presets/pin/compare/export still work); reset
## returns to the lab. Rejection is free.
workspace_paused : Model -> Bool
workspace_paused = |model| model.challenge_set > 0

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| if workspace_paused(model) { notice(model, "Presets are paused during a challenge so snapshots cannot farm tries. No try used.") } else { WorkspaceCommands.preset(model, words, snapshot(model), summary_text(model), apply_workspace_snapshot) }

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| WorkspaceCommands.presets(model, words)

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceCommands.history(model, words)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin(model, words, snapshot(model), summary_text(model))

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| WorkspaceCommands.compare(model, words)

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| if workspace_paused(model) { notice(model, "Undo is paused during a challenge so snapshots cannot farm tries. No try used.") } else { WorkspaceCommands.undo(model, words, apply_workspace_snapshot) }

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| if workspace_paused(model) { notice(model, "Redo is paused during a challenge so snapshots cannot farm tries. No try used.") } else { WorkspaceCommands.redo(model, words, apply_workspace_snapshot) }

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
        append_all(challenge_lines(model), model.extra_lines)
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
## edge punctuation, so "(Dog.)" and "dog" count together; a token of
## pure punctuation keeps its form instead of collapsing to empty.
clean : Str -> Str
clean = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    stripped = drop_trailing_punct(drop_leading_punct(bytes))
    if List.is_empty(stripped) { Str.from_utf8_lossy(bytes) } else { Str.from_utf8_lossy(stripped) }
}

is_edge_punct : U8 -> Bool
is_edge_punct = |b| b == 46 or b == 44 or b == 33 or b == 63 or b == 59 or b == 58 or b == 34 or b == 39 or b == 40 or b == 41 or b == 91 or b == 93

drop_leading_punct : List(U8) -> List(U8)
drop_leading_punct = |bytes| List.fold(bytes, { dropping: Bool.True, acc: [] }, |state, b| if state.dropping and is_edge_punct(b) { state } else { { dropping: Bool.False, acc: List.append(state.acc, b) } }).acc

drop_trailing_punct : List(U8) -> List(U8)
drop_trailing_punct = |bytes| match List.last(bytes) {
    Ok(b) => if is_edge_punct(b) { drop_trailing_punct(List.drop_last(bytes, 1)) } else { bytes }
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
## correct round already banked in the streak; a hint costs points once
## per round. Reaching the set goal by the end of round 5 wins.
## Escalation: every next set raises the goal and the hint price, and
## from set 4 the round allows 2 tries instead of 3. Points per round
## are unchanged, so a perfect set still scores 600 and the capped
## 550 goal stays reachable; grades shift up with the goal.
goal_for_set : U64 -> I64
goal_for_set = |set| match set {
    0 => 300
    1 => 300
    2 => 350
    3 => 400
    4 => 450
    5 => 500
    _ => 550
}

hint_cost_for_set : U64 -> I64
hint_cost_for_set = |set| match set {
    0 => 25
    1 => 25
    2 => 30
    3 => 35
    4 => 40
    5 => 45
    _ => 50
}

tries_for_set : U64 -> U64
tries_for_set = |set| if set >= 4 { 2 } else { 3 }

hud_line : Model -> Str
hud_line = |model| "Goal: ${goal_for_set(model.challenge_set).to_str()} | Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Round: ${model.challenge_round.to_str()}/5 | Tries: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()}"

## Second HUD line: current guess, live grade, and DANGER are always
## visible, not only in the finish banner.
status_line : Model -> Str
status_line = |model| {
    grade = if model.challenge_set == 0 { "-" } else { challenge_grade(model.challenge_score, model.challenge_set) }
    base = "Guess: ${model.challenge_guess.to_str()} | Grade: ${grade}"
    if danger_reason(model) == "" { base } else { "${base} | DANGER: ${danger_reason(model)}" }
}

danger_reason : Model -> Str
danger_reason = |model| {
    if !model.challenge_active {
        ""
    } else if model.challenge_score + max_remaining(model) < goal_for_set(model.challenge_set) {
        "goal out of reach - playing for grade now"
    } else if model.challenge_tries == 1 {
        "last try!"
    } else if model.challenge_round == 5 and model.challenge_score < goal_for_set(model.challenge_set) {
        "final round - ${(goal_for_set(model.challenge_set) - model.challenge_score).to_str()} more points to win!"
    } else {
        ""
    }
}

## Best score still available from this round onward, assuming every
## remaining answer is correct from here (streak bonus included).
max_remaining : Model -> I64
max_remaining = |model| try_points_used(tries_for_set(model.challenge_set) - model.challenge_tries) + streak_bonus(model.challenge_streak) + future_max(model.challenge_round + 1, model.challenge_streak + 1)

future_max : U64, U64 -> I64
future_max = |round, streak| if round > 5 { 0 } else { 100 + streak_bonus(streak) + future_max(round + 1, streak + 1) }

## Three text banks. The bank rotates with set, seed and restart
## attempt, so set 4+ (and a restarted set) does not replay the exact
## memorised answers of the set before it; seed 0 / attempt 0 keeps
## bank == set for sets 1-3, which the oracles below pin down.
challenge_question : U64, U64, U64, U64 -> { text : Str, kind : Str }
challenge_question = |set, round, seed, attempt| {
    bank = if set == 0 { 1 } else { ((set - 1) + (seed % 3) + attempt) % 3 + 1 }
    if bank == 1 and round == 1 {
        { text: "Cats sleep all day long", kind: "words" }
    } else if bank == 1 and round == 2 {
        { text: "Wow! Really? Yes.", kind: "sentences" }
    } else if bank == 1 and round == 3 {
        { text: "Hello brave world", kind: "characters" }
    } else if bank == 1 and round == 4 {
        { text: "The quick brown fox jumps over the lazy dog", kind: "words" }
    } else if bank == 1 {
        { text: "Stop! Wait. Go now? Yes! Done.", kind: "sentences" }
    } else if bank == 2 and round == 1 {
        { text: "Silent rivers carry silver light across the valley floor", kind: "words" }
    } else if bank == 2 and round == 2 {
        { text: "Bright stars shine", kind: "characters" }
    } else if bank == 2 and round == 3 {
        { text: "Ready? Steady. Go! The crowd cheered loudly. Again?", kind: "sentences" }
    } else if bank == 2 and round == 4 {
        { text: "Careful counters check each mark before they trust a total", kind: "words" }
    } else if bank == 2 {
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

challenge_answer : U64, U64, U64, U64 -> U64
challenge_answer = |set, round, seed, attempt| {
    question = challenge_question(set, round, seed, attempt)
    words = Str.split_on(question.text, " ")
    match question.kind {
        "words" => word_count(words)
        "characters" => char_count(words)
        _ => sentence_count(words)
    }
}

model_answer : Model -> U64
model_answer = |model| challenge_answer(model.challenge_set, model.challenge_round, model.seed, model.challenge_attempt)

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.challenge_set, model.challenge_round, model.seed, model.challenge_attempt)
    answer = model_answer(model)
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

## Points by tries already spent this round (0 spent = first try), so
## a 2-try set still pays 100 for a first-try answer.
try_points_used : U64 -> I64
try_points_used = |used| match used {
    0 => 100
    1 => 60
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

challenge_grade : I64, U64 -> Str
challenge_grade = |score, set| {
    goal = goal_for_set(set)
    s_line = if goal + 200 > 600 { 600 } else { goal + 200 }
    a_line = if goal + 100 > 550 { 550 } else { goal + 100 }
    if score >= s_line { "S" } else if score >= a_line { "A" } else if score >= goal { "B" } else if score >= goal - 100 { "C" } else { "D" }
}

finish_banner : I64, U64 -> Str
finish_banner = |score, set| if score >= goal_for_set(set) { "WIN! You reached the ${goal_for_set(set).to_str()}-point goal!" } else { "LOSE - round 5 finished below the ${goal_for_set(set).to_str()}-point goal." }

start_challenge : Model -> Model
start_challenge = |model| { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: tries_for_set(1), challenge_streak: 0, challenge_hint_used: Bool.False, challenge_guess: 0, challenge_attempt: 0, message: "Challenge started! Reach ${goal_for_set(1).to_str()} points in 5 rounds. Round 1/5 is below; answer with answer <n> or guess +/- then submit." }

## challenge mid-round used to silently wipe score and banked; now it
## is a free rejection pointing at restart (preserves setup) / next.
handle_challenge : Model, List(Str) -> Model
handle_challenge = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Type challenge on its own to start. Nothing changed, no try used.")
    } else if model.challenge_active {
        notice(model, "A challenge is already in round ${model.challenge_round.to_str()}/5 of set ${model.challenge_set.to_str()}. Restart replays this set preserving banked ${model.challenge_banked.to_str()}; nothing changed, no try used.")
    } else {
        start_challenge(model)
    }
}

## Restart preserves the setup - set, banked score, seed, lab words and
## workspace - discards only the unbanked score, and rotates the text
## bank so the replay is not the memorised answers again.
handle_restart : Model, List(Str) -> Model
handle_restart = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Type restart on its own to replay this set. Nothing changed, no try used.")
    } else if model.challenge_set == 0 {
        notice(model, "Nothing to restart - no challenge has started. Type challenge to start.")
    } else {
        attempt = if model.challenge_attempt >= 9999 { 0 } else { model.challenge_attempt + 1 }
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.True, challenge_round: 1, challenge_score: 0, challenge_tries: tries_for_set(model.challenge_set), challenge_streak: 0, challenge_hint_used: Bool.False, challenge_guess: 0, challenge_attempt: attempt, message: "Restarted set ${model.challenge_set.to_str()} with fresh texts; banked ${model.challenge_banked.to_str()} preserved, unbanked score discarded. Goal ${goal_for_set(model.challenge_set).to_str()}, round 1/5 below." }
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points_used(tries_for_set(model.challenge_set) - model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, ok: Bool.True, extra_lines: [], challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: tries_for_set(model.challenge_set), challenge_hint_used: Bool.False, challenge_guess: 0, message: "Correct! +${points.to_str()} points (score ${score.to_str()}). Round ${(model.challenge_round + 1).to_str()}/5 is below." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, message: "Correct! +${points.to_str()} points. ${finish_banner(score, model.challenge_set)} Final score ${score.to_str()}, grade ${challenge_grade(score, model.challenge_set)}. Type next to bank it and start a harder set, or restart to replay this set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    answer = model_answer(model)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${model.challenge_round.to_str()}/5." } else { "Wrong. ${tries.to_str()} tries left in round ${model.challenge_round.to_str()}/5." }
        { ..model, ok: Bool.True, extra_lines: [], challenge_tries: tries, message }
    } else if model.challenge_round < 5 {
        { ..model, ok: Bool.True, extra_lines: [], challenge_round: model.challenge_round + 1, challenge_tries: tries_for_set(model.challenge_set), challenge_streak: 0, challenge_hint_used: Bool.False, challenge_guess: 0, message: "Wrong. Out of tries - the answer was ${answer.to_str()}. Round ${(model.challenge_round + 1).to_str()}/5 is below." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, message: "Wrong. Out of tries - the answer was ${answer.to_str()}. ${finish_banner(model.challenge_score, model.challenge_set)} Final score ${model.challenge_score.to_str()}, grade ${challenge_grade(model.challenge_score, model.challenge_set)}. Type next to bank it and start a harder set, or restart to replay this set." }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    parsed = parse_u64(Commands.arg(words, 1))
    if !model.challenge_active {
        notice(model, "No challenge round is active. Type challenge to start, or next/restart after a finished set.")
    } else if List.len(words) != 2 or !parsed.ok or parsed.value > 999 {
        notice(model, "Answer with a whole number from 0 to 999, like answer 7. No try used.")
    } else if parsed.value == model_answer(model) {
        correct_answer({ ..model, challenge_guess: parsed.value })
    } else {
        wrong_answer({ ..model, challenge_guess: parsed.value })
    }
}

## Button-only play: guess +/- steps a visible guess, submit spends a
## try on it. Stepping is free and reveals nothing (no option list to
## brute-force); only submit/answer can be wrong.
handle_guess : Model, List(Str) -> Model
handle_guess = |model, words| {
    token = Commands.arg(words, 1)
    parsed = parse_u64(token)
    if !model.challenge_active {
        notice(model, "No challenge round is active, so there is nothing to guess. Type challenge to start.")
    } else if List.len(words) != 2 {
        notice(model, "Guess with guess +1, guess +10, guess -1, guess -10, or guess <n>. No try used.")
    } else if token == "+1" {
        adjust_guess(model, Bool.True, 1)
    } else if token == "+10" {
        adjust_guess(model, Bool.True, 10)
    } else if token == "-1" {
        adjust_guess(model, Bool.False, 1)
    } else if token == "-10" {
        adjust_guess(model, Bool.False, 10)
    } else if parsed.ok and parsed.value <= 999 {
        { ..model, ok: Bool.True, extra_lines: [], challenge_guess: parsed.value, message: "Guess set to ${parsed.value.to_str()}. Submit when ready - no try used yet." }
    } else {
        notice(model, "Guess with guess +1, guess +10, guess -1, guess -10, or a whole number 0-999. No try used.")
    }
}

adjust_guess : Model, Bool, U64 -> Model
adjust_guess = |model, up, amount| {
    if up and model.challenge_guess + amount > 999 {
        notice(model, "Guess stays at ${model.challenge_guess.to_str()} - the maximum guess is 999. No try used.")
    } else if !up and model.challenge_guess < amount {
        notice(model, "Guess stays at ${model.challenge_guess.to_str()} - it cannot go below 0. No try used.")
    } else {
        guess = if up { model.challenge_guess + amount } else { model.challenge_guess - amount }
        { ..model, ok: Bool.True, extra_lines: [], challenge_guess: guess, message: "Guess: ${guess.to_str()}. Submit when ready - no try used yet." }
    }
}

handle_submit : Model, List(Str) -> Model
handle_submit = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Type submit on its own to spend a try on guess ${model.challenge_guess.to_str()}. No try used.")
    } else if !model.challenge_active {
        notice(model, "No challenge round is active, so there is nothing to submit. Type challenge to start.")
    } else if model.challenge_guess == model_answer(model) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    cost = hint_cost_for_set(model.challenge_set)
    if List.len(words) != 1 {
        notice(model, "Type hint on its own. Nothing charged, no try used.")
    } else if !model.challenge_active {
        notice(model, "No hint available - no challenge round is active. Type challenge to start.")
    } else if model.challenge_hint_used {
        notice(model, "Hint already used this round (no extra charge): ${challenge_hint_text(model)}")
    } else {
        score = model.challenge_score - cost
        { ..model, ok: Bool.True, extra_lines: [], challenge_score: score, challenge_hint_used: Bool.True, message: "Hint (-${cost.to_str()} points, score ${score.to_str()}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        notice(model, "Type next on its own to bank a finished set. Nothing changed, no try used.")
    } else if model.challenge_active {
        notice(model, "Finish this set first - round ${model.challenge_round.to_str()}/5 of set ${model.challenge_set.to_str()} is still in play. No try used.")
    } else if model.challenge_set == 0 {
        notice(model, "No finished challenge to bank. Type challenge to start.")
    } else if model.challenge_set >= 99 {
        notice(model, "Set 99 is the last set - banked ${model.challenge_banked.to_str()} stands. Type challenge for a fresh run or restart to replay set 99.")
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, ok: Bool.True, extra_lines: [], challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: tries_for_set(set), challenge_streak: 0, challenge_hint_used: Bool.False, challenge_guess: 0, message: "Banked ${model.challenge_score.to_str()} points (banked total ${banked.to_str()}). Harder set ${set.to_str()}: round 1/5, goal ${goal_for_set(set).to_str()}, ${tries_for_set(set).to_str()} tries per round, hint ${hint_cost_for_set(set).to_str()} points." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = challenge_question(model.challenge_set, model.challenge_round, model.seed, model.challenge_attempt)
        base = [
            "Challenge set ${model.challenge_set.to_str()} - round ${model.challenge_round.to_str()}/5 - goal ${goal_for_set(model.challenge_set).to_str()}",
            "How many ${question.kind} are in this text?",
            "Text: ${question.text}",
            "Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Tries left: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()} | Guess: ${model.challenge_guess.to_str()}",
        ]
        with_danger = if danger_reason(model) == "" { base } else { List.append(base, "DANGER: ${danger_reason(model)}") }
        if model.challenge_hint_used { List.append(with_danger, "Hint: ${challenge_hint_text(model)}") } else { with_danger }
    } else {
        [
            finish_banner(model.challenge_score, model.challenge_set),
            "Final score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Grade: ${challenge_grade(model.challenge_score, model.challenge_set)}",
            "Type next to bank ${model.challenge_score.to_str()} points and start a harder set, restart to replay set ${model.challenge_set.to_str()} preserving banked, or challenge for a fresh run.",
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

## Legacy snapshots are unchanged: "" when empty, "count ..." for a lab
## count, and the first-pass "challenge|..." form still restores (guess
## 0, attempt 0, seed 0). New challenge snapshots are additive
## "challenge2|..." carrying guess/attempt/seed as well; the message
## rides last so it may itself contain "|".
##
## Restore validates the state against what play can actually reach,
## so a forged snapshot cannot bank points never earned: a finished
## set must be at round 5, score must lie between the hint-only floor
## and the perfect-play ceiling for the rounds completed, banked must
## lie within what previous sets could have banked (set 1 banks 0),
## and tries/streak must fit the round. A snapshot inside those bounds
## is indistinguishable from play and is accepted.
snapshot : Model -> Str
snapshot = |model| {
    if model.challenge_set == 0 {
        if List.is_empty(model.words) { "" } else { Str.concat("count ", Str.join_with(model.words, " ")) }
    } else {
        Str.join_with(["challenge2", model.challenge_set.to_str(), model.challenge_round.to_str(), model.challenge_score.to_str(), model.challenge_banked.to_str(), model.challenge_tries.to_str(), model.challenge_streak.to_str(), bool_digit(model.challenge_hint_used), bool_digit(model.challenge_active), bool_digit(model.ok), model.challenge_guess.to_str(), model.challenge_attempt.to_str(), model.seed.to_str(), Str.join_with(model.words, " "), model.message], "|")
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge2|") {
        restore_challenge2(text)
    } else if Str.starts_with(text, "challenge|") {
        restore_challenge(text)
    } else if Str.starts_with(text, "count ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

max_score_completed : U64 -> I64
max_score_completed = |completed| match completed {
    0 => 0
    1 => 100
    2 => 210
    3 => 330
    4 => 460
    _ => 600
}

banked_ceiling : U64 -> I64
banked_ceiling = |set| if set <= 1 { 0 } else if set > 99 { 999999 } else { 600 + banked_ceiling(set - 1) }

banked_floor : U64 -> I64
banked_floor = |set| if set <= 1 { 0 } else if set > 99 { 0 - 999999 } else { banked_floor(set - 1) - 250 }

challenge_state_valid : U64, U64, I64, I64, U64, U64, Bool, U64, U64, List(Str), Str -> Bool
challenge_state_valid = |set, round, score, banked, tries, streak, active, guess, attempt, words, message| {
    completed = if active and round >= 1 { round - 1 } else if active { 0 } else { 5 }
    hint_rounds = if active { completed + 1 } else { 5 }
    score_floor = 0 - hint_cost_for_set(set) * (match hint_rounds { 0 => 0, 1 => 1, 2 => 2, 3 => 3, 4 => 4, _ => 5 })
    set >= 1 and set <= 99 and round >= 1 and round <= 5
        and tries <= tries_for_set(set)
        and (if active { tries >= 1 and streak + 1 <= round } else { round == 5 and streak <= 5 })
        and score <= max_score_completed(completed) and score >= score_floor
        and banked <= banked_ceiling(set) and banked >= banked_floor(set)
        and (active or score <= 460 or streak >= 1) and (active or score < 600 or streak == 5)
        and guess <= 999 and attempt <= 9999
        and Str.count_utf8_bytes(Str.join_with(words, " ")) <= 4000
        and Str.count_utf8_bytes(message) <= 2000
}

build_challenge : U64, U64, I64, I64, U64, U64, Bool, Bool, Bool, U64, U64, U64, List(Str), Str -> Model
build_challenge = |set, round, score, banked, tries, streak, hint_used, active, ok_flag, guess, attempt, seed, words, message| { ..init(seed), words, message, ok: ok_flag, extra_lines: [], challenge_active: active, challenge_set: set, challenge_round: round, challenge_score: score, challenge_banked: banked, challenge_tries: tries, challenge_streak: streak, challenge_hint_used: hint_used, challenge_guess: guess, challenge_attempt: attempt }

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
    words = if words_text == "" { [] } else { Str.split_on(words_text, " ") }
    message = Str.join_with(List.drop_first(parts, 11), "|")
    valid = List.len(parts) >= 12 and set.ok and round.ok and score.ok and banked.ok and tries.ok and streak.ok and (hint_used == "0" or hint_used == "1") and (active == "0" or active == "1") and (ok_flag == "0" or ok_flag == "1") and challenge_state_valid(set.value, round.value, score.value, banked.value, tries.value, streak.value, active == "1", 0, 0, words, message)
    if !valid {
        init(0)
    } else {
        build_challenge(set.value, round.value, score.value, banked.value, tries.value, streak.value, hint_used == "1", active == "1", ok_flag == "1", 0, 0, 0, words, message)
    }
}

restore_challenge2 : Str -> Model
restore_challenge2 = |text| {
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
    guess = parse_u64(Commands.arg(parts, 10))
    attempt = parse_u64(Commands.arg(parts, 11))
    seed = parse_u64(Commands.arg(parts, 12))
    words_text = Commands.arg(parts, 13)
    words = if words_text == "" { [] } else { Str.split_on(words_text, " ") }
    message = Str.join_with(List.drop_first(parts, 14), "|")
    valid = List.len(parts) >= 15 and set.ok and round.ok and score.ok and banked.ok and tries.ok and streak.ok and guess.ok and attempt.ok and seed.ok and (hint_used == "0" or hint_used == "1") and (active == "0" or active == "1") and (ok_flag == "0" or ok_flag == "1") and challenge_state_valid(set.value, round.value, score.value, banked.value, tries.value, streak.value, active == "1", guess.value, attempt.value, words, message)
    if !valid {
        init(0)
    } else {
        build_challenge(set.value, round.value, score.value, banked.value, tries.value, streak.value, hint_used == "1", active == "1", ok_flag == "1", guess.value, attempt.value, seed.value, words, message)
    }
}

## Oracles: the fixture paragraph counted by hand (14 words, 68 characters
## including the 13 spaces, 2 sentences, "the" three times), 200 wpm
## reading and 150 wpm speaking rates, and round-trip equality.
expect lines(example(init(0))) == ["Words: 14", "Characters: 68", "Sentences: 2", "Paragraphs: 1", "Lines: 1", "Reading time: 4.2 seconds at 200 wpm", "Speaking time: 5.6 seconds at 150 wpm", "Top word: the (3)"]
expect lines(update(init(0), 1, "count One")) == ["Words: 1", "Characters: 3", "Sentences: 0", "Paragraphs: 1", "Lines: 1", "Reading time: 0.3 seconds at 200 wpm", "Speaking time: 0.4 seconds at 150 wpm", "Top word: one (1)"]
expect !update(init(0), 1, "count").ok
expect !update(init(0), 1, "tally some words").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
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
    m2.ok and m5.ok and snapshot(m5) == "count Hello world!"
        and List.any(lines(m4), |l| Str.contains(l, "greet:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load greet").ok
        and restore("count The quick brown fox jumps over the lazy dog. The dog was not amused.") == example(init(0))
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
    u1.ok and snapshot(u1) == "count Hello world!"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "count Hello world!"
        and r2.ok and snapshot(r2) == snapshot(example(init(0)))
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
expect Str.contains(view(init(0)), "Buttons: [challenge] [example] [help] [reset]")
    and !List.any(button_rows(init(0)), |row| Str.count_utf8_bytes(row) > 78)
    and !List.any(button_rows(update(init(0), 1, "challenge")), |row| Str.count_utf8_bytes(row) > 78)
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
        and restore(snapshot(c6)) == c6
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
        and w9.challenge_round == 4 and List.any(lines(w9), |l| Str.contains(l, "goal out of reach"))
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
    Str.starts_with(snapshot(c4), "challenge2|")
        and restore(snapshot(c4)) == c4
        and snapshot(init(0)) == "" and restore("") == init(0)
        and snapshot(update(init(0), 1, "count Hello world!")) == "count Hello world!"
        and restore("count Hello world!") == update(init(0), 1, "count Hello world!")
}

## Second-pass oracle: Buttons rows are verbatim and state-aware - the
## deck only ever offers commands that work in the current state, and
## GOAL / grade / guess are always in the HUD.
expect {
    idle = init(0)
    active = update(idle, 1, "challenge")
    finished = restore("challenge2|1|5|600|0|3|5|0|0|1|5|0|0||done")
    button_rows(idle) == ["Buttons: [challenge] [example] [help] [reset]"]
        and button_rows(active) == ["Buttons: [guess -10] [guess -1] [guess +1] [guess +10] [submit]", "Buttons: [hint] [restart] [help]"]
        and button_rows(finished) == ["Buttons: [next] [restart] [challenge] [help]"]
        and Str.contains(view(active), "Goal: 300") and Str.contains(view(active), "Grade: D")
        and Str.contains(view(active), "Guess: 0")
        and Str.contains(view(finished), "Grade: S")
}

## Second-pass oracle: button-only WIN. Only commands a deck button can
## send (challenge, guess +/-, submit, next) play set 1 to completion:
## answers 5, 3, 17, 9, 5 stepped to with +1/+10/-1, all first-try.
expect {
    c0 = update(init(0), 1, "challenge")
    g1 = update(update(update(update(update(c0, 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1")
    r1 = update(g1, 1, "submit")
    r2 = update(update(update(update(r1, 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "submit")
    g3 = update(update(update(update(update(update(update(update(r2, 1, "guess +10"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1")
    r3 = update(g3, 1, "submit")
    r4 = update(update(update(r3, 1, "guess +10"), 1, "guess -1"), 1, "submit")
    r5 = update(update(update(update(update(update(r4, 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "guess +1"), 1, "submit")
    n1 = update(r5, 1, "next")
    g1.challenge_guess == 5 and g1.challenge_tries == 3
        and r1.challenge_round == 2 and r1.challenge_guess == 0 and r1.challenge_score == 100
        and g3.challenge_guess == 17 and r3.challenge_round == 4
        and !r5.challenge_active and r5.challenge_score == 600
        and List.any(lines(r5), |l| Str.contains(l, "WIN"))
        and List.any(lines(r5), |l| Str.contains(l, "Grade: S"))
        and n1.challenge_set == 2 and n1.challenge_banked == 600
}

## Second-pass oracle: button-only LOSE. Submitting guess 0 fifteen
## times (3 tries x 5 rounds) ends below goal with LOSE and grade D;
## guess stepping itself never spends a try or moves the score.
expect {
    c0 = update(init(0), 1, "challenge")
    stepped = update(update(c0, 1, "guess +10"), 1, "guess -10")
    s1 = update(stepped, 1, "submit")
    s2 = update(s1, 1, "submit")
    s3 = update(s2, 1, "submit")
    s4 = update(s3, 1, "submit")
    s5 = update(s4, 1, "submit")
    s6 = update(s5, 1, "submit")
    s7 = update(s6, 1, "submit")
    s8 = update(s7, 1, "submit")
    s9 = update(s8, 1, "submit")
    s10 = update(s9, 1, "submit")
    s11 = update(s10, 1, "submit")
    s12 = update(s11, 1, "submit")
    s13 = update(s12, 1, "submit")
    s14 = update(s13, 1, "submit")
    s15 = update(s14, 1, "submit")
    stepped.challenge_guess == 0 and stepped.challenge_tries == 3 and stepped.challenge_score == 0
        and s3.challenge_round == 2 and s15.challenge_round == 5
        and !s15.challenge_active and s15.challenge_score == 0
        and List.any(lines(s15), |l| Str.contains(l, "LOSE"))
        and List.any(lines(s15), |l| Str.contains(l, "Grade: D"))
}

## Second-pass oracle: no oracle leak and no snapshot time travel.
## Counting the challenge text, example, preset save/load and undo are
## all free rejections mid-round; the question stays visible, score /
## tries / round do not move, and re-entering challenge cannot wipe a
## run. Case-insensitive commands work; extra words are rejected free.
expect {
    c1 = update(init(0), 1, "Challenge")
    a1 = update(c1, 1, "ANSWER 5")
    oracle = update(a1, 1, "count Wow! Really? Yes.")
    ex = update(a1, 1, "example")
    ps = update(a1, 1, "preset save farm")
    pl = update(a1, 1, "preset load farm")
    un = update(a1, 1, "undo")
    re = update(a1, 1, "challenge")
    extra = update(a1, 1, "hint please")
    nxt = update(a1, 1, "next now")
    typo = update(a1, 1, "answr 3")
    c1.challenge_active and a1.challenge_score == 100 and a1.challenge_round == 2
        and oracle.challenge_score == 100 and oracle.challenge_tries == 3 and oracle.challenge_round == 2
        and Str.contains(oracle.message, "paused") and List.any(lines(oracle), |l| Str.contains(l, "Wow! Really? Yes."))
        and ex.challenge_score == 100 and Str.contains(ex.message, "paused")
        and ps.challenge_score == 100 and pl.challenge_score == 100 and un.challenge_score == 100
        and re.challenge_score == 100 and re.challenge_round == 2 and Str.contains(re.message, "already")
        and extra.challenge_score == 100 and !extra.challenge_hint_used
        and nxt.challenge_round == 2 and typo.challenge_tries == 3
        and List.any(lines(typo), |l| Str.contains(l, "Wow! Really? Yes."))
}

## Second-pass oracle: restart preserves setup (set + banked) while
## rotating texts; next escalates goal/hint price and, from set 4,
## drops to 2 tries with first-try points intact.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 5")
    c3 = update(c2, 1, "answer 3")
    c4 = update(c3, 1, "answer 17")
    c5 = update(c4, 1, "answer 9")
    c6 = update(c5, 1, "answer 5")
    n1 = update(c6, 1, "next")
    h1 = update(n1, 1, "hint")
    rs = update(h1, 1, "restart")
    set4 = update(restore("challenge2|3|5|600|1200|3|5|0|0|1|14|0|0||done"), 1, "next")
    a4 = update(set4, 1, "answer 999")
    n1.challenge_set == 2 and Str.contains(hud_line(n1), "Goal: 350")
        and h1.challenge_score == 0 - 30
        and rs.challenge_set == 2 and rs.challenge_banked == 600 and rs.challenge_score == 0
        and rs.challenge_round == 1 and rs.challenge_attempt == 1
        and List.any(lines(rs), |l| Str.contains(l, "Wait... what?!"))
        and set4.challenge_set == 4 and set4.challenge_banked == 1800 and set4.challenge_tries == 2
        and Str.contains(hud_line(set4), "Goal: 450")
        and a4.challenge_tries == 1 and List.any(lines(a4), |l| Str.contains(l, "DANGER"))
}

## Second-pass oracle: seed rotates the text bank and round-trips in
## the snapshot; legacy challenge snapshots still restore; forged
## snapshots outside reachable play are rejected to a fresh model.
expect {
    seeded = update(init(7), 1, "challenge")
    stepped = update(seeded, 1, "guess +1")
    legacy = restore("challenge|1|2|100|0|3|1|0|1|1||Round 2")
    forged_bank = restore("challenge|1|1|600|0|3|0|0|0|1||forged")
    forged_score = restore("challenge2|1|5|9999|0|3|5|0|0|1|5|0|0||forged")
    forged_banked = restore("challenge2|1|5|600|9999|3|5|0|0|1|5|0|0||forged")
    forged_tries = restore("challenge2|4|1|0|1800|3|0|0|1|1|0|0|0||forged")
    List.any(lines(seeded), |l| Str.contains(l, "Silent rivers"))
        and restore(snapshot(stepped)) == stepped
        and legacy.challenge_active and legacy.challenge_round == 2 and legacy.challenge_score == 100
        and legacy.challenge_guess == 0 and legacy.seed == 0
        and forged_bank.challenge_set == 0 and forged_score.challenge_set == 0
        and forged_banked.challenge_set == 0 and forged_tries.challenge_set == 0
}

## Second-pass oracle: guess bounds are free rejections, and the lab
## top word ignores edge punctuation without collapsing to empty.
expect {
    c1 = update(init(0), 1, "challenge")
    low = update(c1, 1, "guess -1")
    high = update(c1, 1, "guess 1000")
    set_guess = update(c1, 1, "guess 5")
    lab = update(init(0), 1, "count (dog) Dog. !!!")
    low.challenge_guess == 0 and low.challenge_tries == 3 and Str.contains(low.message, "below 0")
        and high.challenge_guess == 0 and high.challenge_tries == 3
        and set_guess.challenge_guess == 5 and set_guess.challenge_tries == 3
        and List.any(lines(lab), |l| l == "Top word: dog (2)")
}

## Second-pass oracle: host commands typed in any case reach the same
## handlers the Buttons rows send, and extra words cannot wipe a run.
expect {
    ex = update(init(0), 1, "EXAMPLE")
    hp = update(update(init(0), 1, "challenge"), 1, "HELP")
    List.len(ex.words) == 14
        and Str.contains(hp.message, "Buttons") and hp.challenge_active
}
