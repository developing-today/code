import primitives.Primitives
import lib.Line
import lib.RocJson
import lib.Ui
import primitives.OptionalCap

title = "Lending Desk"
app_id = "lending"

Equipment : { code : Str, name : Str }
Borrower : { code : Str, name : Str }
Loan : { equipment_code : Str, borrower_code : Str }

## Challenge state. Status: 0 idle, 1 playing, 2 won, 3 lost.
## Idle snapshots keep their legacy bytes and records only gain an
## additive `buttons` field; the HUD and `challenge` record/snapshot key
## appear only during or after a run. Every surface declares a
## state-aware `Buttons:` row (CSV stays pure CSV). Preview never shows
## the challenge; during a run the desk is locked and borrower-masked.
ChallengeState : {
    status : U64,
    round_num : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hints : U64,
    variant : U64,
}

RestoredDesk : { loans : List(Loan), challenge : ChallengeState }

idle_challenge : ChallengeState
idle_challenge = { status: 0, round_num: 0, score: 0, lives: 3, streak: 0, hints: 0, variant: 0 }

button_row : Str
button_row = "Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Quit] [Help]"

## Declared, state-aware button rows. Every label works typed verbatim
## (brackets included, any case) on text and terminal surfaces alike,
## and the same labels are the form/deck actions in the layout.
buttons_for : U64 -> Str
buttons_for = |status| match status {
    1 => button_row
    2 => "Buttons: [Next] [Challenge] [Quit] [Help] [List] [Glance] [Reset]"
    3 => "Buttons: [Next] [Challenge] [Quit] [Help] [List] [Glance] [Reset]"
    _ => "Buttons: [Challenge] [Help] [List] [Example] [Glance] [Reset]"
}

Model : {
    equipment : List(Equipment),
    borrowers : List(Borrower),
    loans : List(Loan),
    equipment_input : Str,
    borrower_input : Str,
    message : Str,
    ok : Bool,
    preview : Bool,
    csv_preview : Bool,
    challenge : ChallengeState,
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
    program = { init, update, view, layout, records, wants, snapshot: kept_snapshot, restore: kept_restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: stdio_update,
        view: stdio_view,
    }
}

init : U64 -> Model
init = |seed| {
    equipment: [
        { code: "DRILL-01", name: "Cordless drill" },
        { code: "LADDER-02", name: "Step ladder" },
        { code: "SAW-03", name: "Hand saw" },
    ],
    borrowers: [
        { code: "BORROWER-ALICE", name: "Alice (sample)" },
        { code: "BORROWER-BOB", name: "Bob (sample)" },
    ],
    loans: [],
    equipment_input: "",
    borrower_input: "",
    message: "Try checkout DRILL-01 BORROWER-ALICE, then return DRILL-01 BORROWER-ALICE.",
    ok: Bool.True,
    preview: Bool.False,
    csv_preview: Bool.False,
    challenge: { ..idle_challenge, variant: seed % 4 },
    seed: seed % 4,
}

active_for : Model, Str -> List(Loan)
active_for = |model, equipment_code| List.keep_if(model.loans, |loan| loan.equipment_code == equipment_code)

active_loan_count : Model, Str -> U64
active_loan_count = |model, equipment_code| List.len(active_for(model, equipment_code))

equipment_exists : Model, Str -> Bool
equipment_exists = |model, code| List.len(List.keep_if(model.equipment, |item| item.code == code)) > 0

borrower_exists : Model, Str -> Bool
borrower_exists = |model, code| List.len(List.keep_if(model.borrowers, |borrower| borrower.code == code)) > 0

equipment_name : Model, Str -> Str
equipment_name = |model, code| {
    matches = List.keep_if(model.equipment, |item| item.code == code)
    match List.get(matches, 0) {
        Ok(item) => item.name
        Err(_) => "Unknown equipment"
    }
}

borrower_name : Model, Str -> Str
borrower_name = |model, code| {
    matches = List.keep_if(model.borrowers, |borrower| borrower.code == code)
    match List.get(matches, 0) {
        Ok(borrower) => borrower.name
        Err(_) => "Unknown borrower"
    }
}

available : Model, Str -> Bool
available = |model, equipment_code| equipment_exists(model, equipment_code) and active_loan_count(model, equipment_code) == 0

checkout_item : Model, Str, Str -> Model
checkout_item = |model, equipment_code, borrower_code| {
    if !equipment_exists(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown equipment code" }
    } else if !borrower_exists(model, borrower_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown borrower code" }
    } else if !available(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR ${equipment_code} is already on loan" }
    } else {
        loan = { equipment_code, borrower_code }
        { ..model, loans: List.append(model.loans, loan), equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.True, message: "CHECKED OUT ${equipment_code} (${equipment_name(model, equipment_code)}) to ${borrower_code} (${borrower_name(model, borrower_code)})" }
    }
}

return_item : Model, Str, Str -> Model
return_item = |model, equipment_code, borrower_code| {
    if !equipment_exists(model, equipment_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown equipment code" }
    } else if !borrower_exists(model, borrower_code) {
        { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR unknown borrower code" }
    } else {
        loans = active_for(model, equipment_code)
        match List.get(loans, 0) {
            Err(_) => { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR ${equipment_code} is already available" }
            Ok(loan) => if loan.borrower_code != borrower_code {
                { ..model, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.False, message: "ERR borrower code does not match the active sample loan" }
            } else {
                remaining = List.keep_if(model.loans, |existing| existing.equipment_code != equipment_code)
                { ..model, loans: remaining, equipment_input: equipment_code, borrower_input: borrower_code, ok: Bool.True, message: "RETURNED ${equipment_code} (${equipment_name(model, equipment_code)})" }
            }
        }
    }
}

lower_ascii : Str -> Str
lower_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(lowered) => lowered
        Err(_) => text
    }
}

upper_ascii : Str -> Str
upper_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(uppered) => uppered
        Err(_) => text
    }
}

strip_brackets : Str -> Str
strip_brackets = |text| {
    bytes = List.keep_if(Str.to_utf8(text), |b| b != 91 and b != 93)
    match Str.from_utf8(bytes) {
        Ok(stripped) => stripped
        Err(_) => text
    }
}

locked_notice : Model -> Model
locked_notice = |model|
    { ..model, ok: Bool.False, message: "NOTICE: desk locked during the challenge - checkout, return, list, example, glance, csv and reset are masked until you win, lose or quit. Answer, hint, restart, quit or help." }

reset_model : Model -> Model
reset_model = |model|
    { ..init(model.seed), message: "NOTICE: sample desk reset; loans cleared. Type challenge to play or checkout DRILL-01 BORROWER-ALICE to try the desk." }

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    trimmed = Str.trim(Line.sanitize(raw))
    if List.len(Str.to_utf8(raw)) > 160 {
        { ..model, ok: Bool.False, message: "NOTICE: ERR command too long" }
    } else if trimmed == "1" or trimmed == "2" or trimmed == "3" or trimmed == "4" {
        update_line(model, raw)
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => apply_form_event(model, doc)
            Err(_) => update_line(model, raw)
        }
    }
}

apply_form_event : Model, RocJson -> Model
apply_form_event = |model, doc| {
    action = strip_brackets(lower_ascii(Str.trim(RocJson.get_string_or(doc, "action", RocJson.get_string_or(doc, "action_id", "")))))
    kind = strip_brackets(lower_ascii(Str.trim(RocJson.get_string_or(doc, "kind", ""))))
    verb = if action != "" { action } else { kind }
    values = json_value_or(doc, "values")
    equipment_code = upper_ascii(Str.trim(RocJson.get_string_or(values, "equipment", "")))
    borrower_code = upper_ascii(Str.trim(RocJson.get_string_or(values, "borrower", "")))
    answer_code = Str.trim(RocJson.get_string_or(values, "answer", ""))
    answer_pick = if answer_code != "" { answer_code } else { Str.trim(RocJson.get_string_or(values, "choice", "")) }
    playing = model.challenge.status == 1
    if verb == "desk" or verb == "back" {
        { ..model, preview: Bool.False, ok: Bool.True, message: "NOTICE: back at the lending desk." }
    } else if model.preview {
        { ..model, ok: Bool.False, message: "NOTICE: preview is read-only; type desk to return." }
    } else if playing and (verb == "glance" or verb == "preview" or verb == "checkout" or verb == "check-out" or verb == "return" or verb == "check-in" or verb == "reset" or verb == "list" or verb == "refresh" or verb == "example" or verb == "demo" or verb == "csv") {
        locked_notice(model)
    } else if verb == "glance" or verb == "preview" {
        { ..model, preview: Bool.True }
    } else if verb == "challenge" or verb == "play" or verb == "start" {
        apply_play(model)
    } else if verb == "hint" or verb == "h" {
        apply_hint(model)
    } else if verb == "next" or verb == "continue" {
        apply_next(model)
    } else if verb == "restart" or verb == "retry" {
        apply_restart(model)
    } else if verb == "help" or verb == "?" {
        challenge_reply(model, model.challenge, help_text_for(model), Bool.True)
    } else if verb == "quit" or verb == "leave" {
        quit_challenge(model)
    } else if verb == "answer" {
        apply_answer(model, answer_pick)
    } else if verb == "answer-1" or verb == "answer 1" {
        apply_answer(model, "1")
    } else if verb == "answer-2" or verb == "answer 2" {
        apply_answer(model, "2")
    } else if verb == "answer-3" or verb == "answer 3" {
        apply_answer(model, "3")
    } else if verb == "answer-4" or verb == "answer 4" {
        apply_answer(model, "4")
    } else if verb == "checkout" or verb == "check-out" {
        checkout_item(model, equipment_code, borrower_code)
    } else if verb == "return" or verb == "check-in" {
        return_item(model, equipment_code, borrower_code)
    } else if verb == "reset" {
        reset_model(model)
    } else if verb == "list" or verb == "refresh" {
        { ..model, ok: Bool.True, message: "NOTICE: availability refreshed." }
    } else if verb == "example" or verb == "demo" {
        checkout_item(model, "DRILL-01", "BORROWER-ALICE")
    } else {
        { ..model, ok: Bool.False, message: "NOTICE: unknown action; type help for commands. ${buttons_for(model.challenge.status)}" }
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| {
    text = strip_brackets(Str.trim(Line.sanitize(raw)))
    words = List.keep_if(Str.split_on(text, " "), |word| word != "")
    command = lower_ascii(word_at(words, 0))
    equipment_code = upper_ascii(word_at(words, 1))
    borrower_code = upper_ascii(word_at(words, 2))
    playing = model.challenge.status == 1
    if command == "desk" or command == "back" {
        if List.len(words) == 1 {
            { ..model, preview: Bool.False, ok: Bool.True, message: "NOTICE: back at the lending desk." }
        } else {
            { ..model, ok: Bool.False, message: "NOTICE: ERR usage: desk" }
        }
    } else if model.preview {
        { ..model, ok: Bool.False, message: "NOTICE: preview is read-only; type desk to return." }
    } else if playing and (command == "glance" or command == "preview" or command == "checkout" or command == "check-out" or command == "return" or command == "check-in" or command == "reset" or command == "list" or command == "refresh" or command == "example" or command == "demo" or command == "csv") {
        locked_notice(model)
    } else if (command == "glance" or command == "preview") and List.len(words) == 1 {
        { ..model, preview: Bool.True }
    } else if (command == "challenge" or command == "play" or command == "start") and List.len(words) == 1 {
        apply_play(model)
    } else if (command == "hint" or command == "h") and List.len(words) == 1 {
        apply_hint(model)
    } else if (command == "next" or command == "continue") and List.len(words) == 1 {
        apply_next(model)
    } else if (command == "restart" or command == "retry") and List.len(words) == 1 {
        apply_restart(model)
    } else if (command == "help" or command == "?") and List.len(words) == 1 {
        challenge_reply(model, model.challenge, help_text_for(model), Bool.True)
    } else if (command == "quit" or command == "leave") and List.len(words) == 1 {
        quit_challenge(model)
    } else if command == "answer" and List.len(words) == 2 {
        apply_answer(model, word_at(words, 1))
    } else if (command == "1" or command == "2" or command == "3" or command == "4") and List.len(words) == 1 {
        apply_answer(model, command)
    } else if (command == "checkout" or command == "check-out") and List.len(words) == 3 {
        checkout_item(model, equipment_code, borrower_code)
    } else if (command == "return" or command == "check-in") and List.len(words) == 3 {
        return_item(model, equipment_code, borrower_code)
    } else if (command == "list" or command == "refresh") and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: "NOTICE: availability list refreshed." }
    } else if (command == "example" or command == "demo") and List.len(words) == 1 {
        checkout_item(model, "DRILL-01", "BORROWER-ALICE")
    } else if command == "reset" and List.len(words) == 1 {
        reset_model(model)
    } else if command == "" {
        { ..model, ok: Bool.True, message: "NOTICE: type help for commands. ${buttons_for(model.challenge.status)}" }
    } else {
        usage = if model.challenge.status == 0 {
            "NOTICE: ERR usage: checkout <equipment-code> <borrower-code> | return <equipment-code> <borrower-code> | list | glance | reset | challenge | help"
        } else {
            "NOTICE: ERR usage: answer <n> or bare 1-4 | hint | next | restart | quit | help"
        }
        { ..model, ok: Bool.False, message: usage }
    }
}

word_at : List(Str), U64 -> Str
word_at = |words, index| List.get(words, index) ?? ""

json_value_or : RocJson, Str -> RocJson
json_value_or = |doc, key| match RocJson.get(doc, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

# --- Arcade Challenge -------------------------------------------------------
# 6-round challenge over this desk's own rules, as hypotheticals about the
# sample catalog: double checkout, wrong-borrower return, unknown-code
# check order, borrower-free sharing, duplicate-loan snapshot rejection,
# and a combined checkout/return sequence (always the finale). The seed
# picks one of 4 question orders (variant); restart/next/quit advance the
# variant so a memorised order cannot be farmed verbatim. Prompts never
# read live loans. While a run is live the desk tool is LOCKED and masked:
# checkout/return/list/example/glance/csv/reset answer NOTICE and change
# nothing, borrower codes vanish from rows and records, so the live desk
# cannot be used as an oracle for the hypotheticals. Loans themselves are
# preserved untouched across start, restart, win, lose and quit.
# A correct answer banks 75 + 25*round, plus 10 per current streak, minus
# the hint cost (20 + 10*(round-1) per hint, max 3 staged hints a round;
# repeats after the cap are free but add nothing). A wrong answer costs
# 10 + 5*(round-1) points (floor 0), resets the streak, and costs one of
# 3 lives; the round is retried until cleared or lives run out.
# GOAL: clear all 6 rounds before the lives run out. Grade S/A/B/C/D.

help_text : Str
help_text = Str.join_with([
    "COMMANDS: checkout <equipment-code> <borrower-code>",
    "return <equipment-code> <borrower-code>",
    "list | example | glance | desk | reset | help",
    "csv (terminal only, then desk to return)",
    "CHALLENGE: challenge/play starts 6 rounds, 3 lives",
    "answer <n> or bare 1-4",
    "hint (costs 20+10*(round-1) award, max 3 per round; desk locked and masked mid-run)",
    "next (restart after win/lose) | restart (loans preserved, new order) | quit leaves the challenge",
    "commands, aliases and codes are case-insensitive; buttons work typed verbatim",
    "${button_row}",
], " | ")

help_text_for : Model -> Str
help_text_for = |model|
    "NOTICE: ${help_text} | ${buttons_for(model.challenge.status)}"

challenge_start_message : Str -> Str
challenge_start_message = |prefix|
    "NOTICE: ${prefix}: 6 rounds, 3 lives. GOAL: clear every round before the lives run out (grade S at 1000+). Desk locked and borrower codes masked during the run; loans preserved. Answer with answer <n> or bare 1-4."

## Seed/restart variant permutes the first five questions; the combined
## sequence is always the round-6 finale, so difficulty still escalates.
question_for : U64, U64 -> U64
question_for = |variant, round_num| {
    if round_num >= 6 {
        6
    } else if variant == 1 {
        match round_num {
            1 => 2
            2 => 4
            3 => 1
            4 => 5
            _ => 3
        }
    } else if variant == 2 {
        match round_num {
            1 => 3
            2 => 1
            3 => 5
            4 => 2
            _ => 4
        }
    } else if variant == 3 {
        match round_num {
            1 => 4
            2 => 5
            3 => 2
            4 => 3
            _ => 1
        }
    } else {
        round_num
    }
}

hint_cost : U64 -> U64
hint_cost = |round_num| 20 + 10 * (round_num - 1)

wrong_cost : U64 -> U64
wrong_cost = |round_num| 10 + 5 * (round_num - 1)

challenge_prompt : U64 -> Str
challenge_prompt = |round_num| match round_num {
    1 => "DRILL-01 is available. Alice checks it out, then Bob tries to check out DRILL-01. What happens?"
    2 => "LADDER-02 is on loan to Alice. Bob tries to return LADDER-02. What happens?"
    3 => "You type: checkout DRILL-99 BORROWER-UNKNOWN. Which error comes back?"
    4 => "You must share availability without borrower codes. Which output is safe to share?"
    5 => "A saved snapshot lists DRILL-01 twice, once for Alice and once for Bob. What does restore do?"
    _ => "Start empty: checkout LADDER-02 to Bob, checkout SAW-03 to Alice, return SAW-03 as Bob, checkout LADDER-02 to Alice, return LADDER-02 as Bob. What is available at the end?"
}

challenge_options : U64 -> Str
challenge_options = |round_num| match round_num {
    1 => "1) Bob replaces Alice  2) Bob is rejected; Alice keeps the loan  3) Two loans are made  4) DRILL-01 becomes available"
    2 => "1) It is returned  2) The loan moves to Bob  3) Rejected; still on loan to Alice  4) A second ladder appears"
    3 => "1) ERR unknown equipment code  2) ERR unknown borrower code  3) ERR already on loan  4) It is checked out"
    4 => "1) The full desk  2) A saved snapshot  3) Desk records  4) CSV: equipment_code,name,available"
    5 => "1) First loan wins  2) Rejected; no loans restored  3) Second loan wins  4) Both loans restored"
    _ => "1) DRILL-01 and LADDER-02; SAW-03 stays with Alice  2) Everything  3) Only DRILL-01  4) LADDER-02 and SAW-03; DRILL-01 is on loan"
}

challenge_answer : U64 -> U64
challenge_answer = |round_num| match round_num {
    1 => 2
    2 => 3
    3 => 1
    4 => 4
    5 => 2
    _ => 1
}

challenge_answer_text : U64 -> Str
challenge_answer_text = |round_num| match round_num {
    1 => "2) Bob is rejected; Alice keeps the loan"
    2 => "3) Rejected; still on loan to Alice"
    3 => "1) ERR unknown equipment code"
    4 => "4) CSV: equipment_code,name,available"
    5 => "2) Rejected; no loans restored"
    _ => "1) DRILL-01 and LADDER-02; SAW-03 stays with Alice"
}

challenge_hint_text : U64, U64 -> Str
challenge_hint_text = |round_num, which| {
    if which == 1 {
        match round_num {
            1 => "One equipment code carries at most one active loan."
            2 => "A return must name the borrower on the active loan."
            3 => "Checkout validates the two codes in a fixed order."
            4 => "Desk, records and snapshots all name the borrower."
            5 => "Restore validates the whole snapshot before trusting it."
            _ => "Track each item separately; rejected steps change nothing."
        }
    } else if which == 2 {
        match round_num {
            1 => "Available means the active-loan count for the item is zero."
            2 => "Bob is a known borrower, but he is not this loan's borrower."
            3 => "The equipment catalog is checked before the borrower list."
            4 => "Preview and CSV show equipment fields only."
            5 => "A duplicate equipment code makes the snapshot invalid."
            _ => "The wrong-borrower return and the duplicate checkout both fail."
        }
    } else {
        match round_num {
            1 => "Ask whether a second checkout can succeed while a loan is active."
            2 => "Ask what a mismatch error does to the existing loan."
            3 => "One of the two codes is reported before the other is even read."
            4 => "Count the columns: the safe output has exactly three."
            5 => "Ask whether restore is all-or-nothing or row-by-row."
            _ => "Only one of the five steps after the first two changes anything."
        }
    }
}

challenge_grade : U64 -> Str
challenge_grade = |score|
    if score >= 1000 { "S" } else if score >= 850 { "A" } else if score >= 650 { "B" } else if score >= 400 { "C" } else { "D" }

challenge_hud : ChallengeState -> Str
challenge_hud = |ch|
    "CHALLENGE HUD Round ${U64.to_str(ch.round_num)}/6 Score: ${U64.to_str(ch.score)} Lives: ${U64.to_str(ch.lives)} Streak: ${U64.to_str(ch.streak)} Hints: ${U64.to_str(ch.hints)}/3"

# HUD/prompt lines exist only during or after a challenge, never when idle,
# and never on the preview or CSV surfaces.
challenge_lines : ChallengeState -> List(Str)
challenge_lines = |ch| {
    if ch.status == 1 {
        danger = if ch.lives == 1 {
            "DANGER: last life - one more wrong answer ends the challenge."
        } else {
            "DANGER: a wrong answer costs 1 of ${U64.to_str(ch.lives)} lives, ${U64.to_str(wrong_cost(ch.round_num))} points and your streak."
        }
        finale = if ch.round_num >= 5 { " Final stretch: hints and mistakes cost most here." } else { "" }
        [
            challenge_hud(ch),
            "GOAL: clear all 6 rounds before 3 lives run out; grade S at 1000+, A 850+, B 650+, C 400+.${finale}",
            danger,
            "Round ${U64.to_str(ch.round_num)}/6: ${challenge_prompt(question_for(ch.variant, ch.round_num))}",
            challenge_options(question_for(ch.variant, ch.round_num)),
            "Answer with answer <n> or bare 1-4. hint costs ${U64.to_str(hint_cost(ch.round_num))} off this round award (max 3). Desk locked; quit leaves the challenge.",
        ]
    } else if ch.status == 2 {
        [challenge_hud(ch), "YOU WIN! Challenge complete. Grade ${challenge_grade(ch.score)}. Type next to play again or quit to leave."]
    } else if ch.status == 3 {
        [challenge_hud(ch), "GAME OVER. Challenge complete. Grade ${challenge_grade(ch.score)}. Type next to retry or quit to leave."]
    } else {
        []
    }
}

# Challenge transitions preserve loans, inputs and preview flags exactly;
# only the challenge state, message and ok flag change.
challenge_reply : Model, ChallengeState, Str, Bool -> Model
challenge_reply = |model, ch, message, ok|
    { ..model, challenge: ch, message: message, ok: ok }

start_challenge : Model, Str, U64 -> Model
start_challenge = |model, message, variant| {
    ch = { status: 1, round_num: 1, score: 0, lives: 3, streak: 0, hints: 0, variant: variant % 4 }
    # Loans (the setup) are preserved exactly; typed codes are cleared so
    # no borrower code rides into the masked challenge view.
    { ..model, challenge: ch, message: message, ok: Bool.True, equipment_input: "", borrower_input: "" }
}

apply_play : Model -> Model
apply_play = |model| {
    if model.challenge.status == 1 {
        message = "NOTICE: CHALLENGE already running at round ${U64.to_str(model.challenge.round_num)}/6. Answer, hint, restart, or quit."
        challenge_reply(model, model.challenge, message, Bool.True)
    } else if model.challenge.status == 0 {
        start_challenge(model, challenge_start_message("CHALLENGE START"), model.challenge.variant)
    } else {
        start_challenge(model, challenge_start_message("CHALLENGE RESTART"), model.challenge.variant + 1)
    }
}

apply_next : Model -> Model
apply_next = |model| {
    if model.challenge.status == 1 {
        message = "NOTICE: finish round ${U64.to_str(model.challenge.round_num)}/6 first: answer, hint, restart, or quit. next restarts after a win or loss."
        challenge_reply(model, model.challenge, message, Bool.True)
    } else if model.challenge.status == 0 {
        message = "NOTICE: no challenge to continue. Type challenge to start. ${buttons_for(0)}"
        challenge_reply(model, model.challenge, message, Bool.False)
    } else {
        start_challenge(model, challenge_start_message("CHALLENGE RESTART"), model.challenge.variant + 1)
    }
}

## Setup-preserving restart: loans survive, score/lives reset, and the
## question order advances so restart cannot farm a memorised run.
apply_restart : Model -> Model
apply_restart = |model| {
    if model.challenge.status == 0 {
        message = "NOTICE: no challenge running to restart. Type challenge to start. ${buttons_for(0)}"
        challenge_reply(model, model.challenge, message, Bool.False)
    } else {
        start_challenge(model, challenge_start_message("CHALLENGE RESTART"), model.challenge.variant + 1)
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    if model.challenge.status == 0 {
        message = "NOTICE: no challenge running to quit. ${buttons_for(0)}"
        challenge_reply(model, model.challenge, message, Bool.False)
    } else {
        message = "NOTICE: CHALLENGE QUIT at round ${U64.to_str(model.challenge.round_num)}/6 with score ${U64.to_str(model.challenge.score)}. Loans preserved; desk unlocked. Type challenge to start again."
        challenge_reply(model, { ..idle_challenge, variant: (model.challenge.variant + 1) % 4 }, message, Bool.True)
    }
}

apply_hint : Model -> Model
apply_hint = |model| {
    ch = model.challenge
    if ch.status != 1 {
        message = "NOTICE: no challenge running. Type challenge to start, then hint during a round."
        challenge_reply(model, ch, message, Bool.False)
    } else if ch.hints >= 3 {
        message = "NOTICE: HINT 3/3: ${challenge_hint_text(question_for(ch.variant, ch.round_num), 3)} No hints left this round; no extra cost."
        challenge_reply(model, ch, message, Bool.True)
    } else {
        hints = ch.hints + 1
        next_ch = { ..ch, hints: hints }
        message = "NOTICE: HINT ${U64.to_str(hints)}/3 (-${U64.to_str(hint_cost(ch.round_num))} award): ${challenge_hint_text(question_for(ch.variant, ch.round_num), hints)}"
        challenge_reply(model, next_ch, message, Bool.True)
    }
}

apply_answer : Model, Str -> Model
apply_answer = |model, pick_text| {
    ch = model.challenge
    if ch.status != 1 {
        message = "NOTICE: no challenge running. Type challenge to start, then answer <n> or bare 1-4."
        challenge_reply(model, ch, message, Bool.False)
    } else if pick_text != "1" and pick_text != "2" and pick_text != "3" and pick_text != "4" {
        message = "NOTICE: invalid answer: use answer <n> or bare 1-4. No life lost."
        challenge_reply(model, ch, message, Bool.False)
    } else {
        pick = if pick_text == "1" { 1 } else if pick_text == "2" { 2 } else if pick_text == "3" { 3 } else { 4 }
        settle_answer(model, pick)
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    ch = model.challenge
    question = question_for(ch.variant, ch.round_num)
    if pick == challenge_answer(question) {
        award = 75 + 25 * ch.round_num + 10 * ch.streak - hint_cost(ch.round_num) * ch.hints
        score = ch.score + award
        streak = ch.streak + 1
        if ch.round_num >= 6 {
            next_ch = { status: 2, round_num: 6, score: score, lives: ch.lives, streak: streak, hints: 0, variant: ch.variant }
            message = "NOTICE: Correct! +${U64.to_str(award)} points. YOU WIN! Final score ${U64.to_str(score)} (grade ${challenge_grade(score)}). Desk unlocked. Type next to play again or quit to leave."
            challenge_reply(model, next_ch, message, Bool.True)
        } else {
            next_ch = { status: 1, round_num: ch.round_num + 1, score: score, lives: ch.lives, streak: streak, hints: 0, variant: ch.variant }
            message = "NOTICE: Correct! +${U64.to_str(award)} points. Streak ${U64.to_str(streak)}. Round ${U64.to_str(next_ch.round_num)}/6 is harder."
            challenge_reply(model, next_ch, message, Bool.True)
        }
    } else {
        penalty = wrong_cost(ch.round_num)
        score = if ch.score >= penalty { ch.score - penalty } else { 0 }
        lives = ch.lives - 1
        if lives == 0 {
            next_ch = { status: 3, round_num: ch.round_num, score: score, lives: 0, streak: 0, hints: ch.hints, variant: ch.variant }
            message = "NOTICE: Wrong. GAME OVER: out of lives. The correct answer was ${challenge_answer_text(question)}. Final score ${U64.to_str(score)} (grade ${challenge_grade(score)}). Desk unlocked. Type next to retry or quit to leave."
            challenge_reply(model, next_ch, message, Bool.False)
        } else {
            next_ch = { status: 1, round_num: ch.round_num, score: score, lives: lives, streak: 0, hints: ch.hints, variant: ch.variant }
            message = "NOTICE: Wrong choice. -${U64.to_str(penalty)} points, streak reset, ${U64.to_str(lives)} lives left. Retry round ${U64.to_str(ch.round_num)}/6."
            challenge_reply(model, next_ch, message, Bool.False)
        }
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| if model.preview {
    heading = "Equipment availability"
    body = List.concat([Ui.heading(1.U8, heading)], List.concat(List.map(model.equipment, |item| Ui.text(glance_line(model, item))), [Ui.text("Buttons: [Desk]")]))
    Ui.render_json(Ui.doc(heading, Ui.document([Ui.page(heading, body)]), [
        Ui.action("desk", "desk", "Desk"),
    ]))
} else {
    playing = model.challenge.status == 1
    equipment_rows = List.map(model.equipment, |item| Ui.text(availability_line(model, item)))
    desk_node = if playing {
        Ui.text("Desk locked during the challenge: borrower codes masked, checkout and return disabled until you win, lose or quit.")
    } else {
        Ui.form("lending", [
            Ui.field("text", "Equipment code", "equipment", model.equipment_input),
            Ui.field("text", "Borrower code", "borrower", model.borrower_input),
            Ui.button("checkout", "Check out"),
            Ui.button("return", "Return"),
        ])
    }
    sample_line = if playing {
        "Borrower codes are masked while the challenge runs."
    } else {
        "Sample borrower codes: BORROWER-ALICE and BORROWER-BOB."
    }
    base_body = List.concat([
        Ui.heading(1.U8, title),
        Ui.text(sample_line),
        Ui.text("Codes identify synthetic examples; they do not grant authority."),
    ], List.concat(equipment_rows, [desk_node, Ui.text(model.message)]))
    body = if model.challenge.status == 0 {
        List.append(base_body, Ui.text(buttons_for(0)))
    } else {
        challenge_nodes = List.map(List.append(challenge_lines(model.challenge), buttons_for(model.challenge.status)), |line| Ui.text(line))
        List.concat(base_body, challenge_nodes)
    }
    actions = if model.challenge.status == 0 {
        [
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("help", "help", "Help"),
            Ui.action("list", "list", "List"),
            Ui.action("example", "example", "Example"),
            Ui.action("glance", "glance", "Glance"),
            Ui.action("reset", "reset", "Reset"),
        ]
    } else if playing {
        [
            Ui.action("answer-1", "answer 1", "Answer 1"),
            Ui.action("answer-2", "answer 2", "Answer 2"),
            Ui.action("answer-3", "answer 3", "Answer 3"),
            Ui.action("answer-4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
        ]
    } else {
        [
            Ui.action("next", "next", "Next"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
            Ui.action("list", "list", "List"),
            Ui.action("glance", "glance", "Glance"),
            Ui.action("reset", "reset", "Reset"),
        ]
    }
    Ui.render_json(Ui.doc(title, Ui.document([Ui.page(title, body)]), actions))
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw| {
    command = lower_ascii(strip_brackets(Str.trim(Line.sanitize(raw))))
    if model.csv_preview {
        if command == "desk" or command == "back" {
            { ..model, csv_preview: Bool.False, preview: Bool.False, ok: Bool.True, message: "NOTICE: back at the lending desk." }
        } else {
            { ..model, ok: Bool.False, message: "NOTICE: CSV is read-only; type desk to return." }
        }
    } else if command == "csv" {
        if model.challenge.status == 1 {
            locked_notice(model)
        } else if model.preview {
            { ..model, ok: Bool.False, message: "NOTICE: preview is read-only; type desk to return." }
        } else {
            { ..model, csv_preview: Bool.True }
        }
    } else {
        update_line(model, raw)
    }
}

csv_cell : Str -> Str
csv_cell = |text| {
    # Equipment labels are the fixed safe synthetic catalog. Quote fields
    # as CSV so a comma or literal quotation mark stays in one column.
    escaped = Str.join_with(Str.split_on(text, "\""), "\"\"")
    "\"${escaped}\""
}

availability_csv : Model -> Str
availability_csv = |model| {
    rows = List.map(model.equipment, |item| {
        status = if available(model, item.code) { "true" } else { "false" }
        code = csv_cell(item.code)
        name = csv_cell(item.name)
        "${code},${name},${status}"
    })
    Str.join_with(List.concat(["equipment_code,name,available"], rows), "\n")
}

stdio_view : Model -> Str
stdio_view = |model| if model.csv_preview {
    availability_csv(model)
} else if model.preview {
    rows = List.map(model.equipment, |item| glance_line(model, item))
    Line.format_lines(List.concat(["Equipment availability"], List.concat(rows, ["Type desk to return.", "Buttons: [Desk]"])))
} else {
    rows = List.map(model.equipment, |item| availability_line(model, item))
    base_lines = List.concat([title], List.append(rows, model.message))
    if model.challenge.status == 0 {
        Line.format_lines(List.append(base_lines, buttons_for(0)))
    } else {
        Line.format_lines(List.concat(base_lines, List.append(challenge_lines(model.challenge), buttons_for(model.challenge.status))))
    }
}

glance_line : Model, Equipment -> Str
glance_line = |model, item| {
    status = if available(model, item.code) { "available" } else { "unavailable" }
    "${item.code} · ${item.name} · ${status}"
}

availability_line : Model, Equipment -> Str
availability_line = |model, item| {
    loans = active_for(model, item.code)
    match List.get(loans, 0) {
        Ok(loan) => if model.challenge.status == 1 {
            "${item.code} · ${item.name} · on loan (borrower hidden during challenge)"
        } else {
            "${item.code} · ${item.name} · on loan to ${loan.borrower_code}"
        }
        Err(_) => "${item.code} · ${item.name} · available"
    }
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

records : Model -> Str
records = |model| if model.preview {
    match RocJson.encode(RocJson.Object([
        { key: "equipment", value: RocJson.Array(List.map(model.equipment, |item| RocJson.Object([
            { key: "code", value: RocJson.String(item.code) },
            { key: "name", value: RocJson.String(item.name) },
            { key: "available", value: RocJson.Bool(available(model, item.code)) },
        ]))) },
    ])) {
        Ok(text) => text
        Err(_) => "{}"
    }
} else {
    desk_records(model)
}

challenge_json : ChallengeState -> RocJson
challenge_json = |ch| RocJson.Object([
    { key: "status", value: RocJson.Number(U64.to_str(ch.status)) },
    { key: "round", value: RocJson.Number(U64.to_str(ch.round_num)) },
    { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
    { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
    { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
    { key: "hints", value: RocJson.Number(U64.to_str(ch.hints)) },
    { key: "variant", value: RocJson.Number(U64.to_str(ch.variant)) },
    { key: "grade", value: RocJson.String(if ch.status == 2 or ch.status == 3 { challenge_grade(ch.score) } else { "" }) },
    { key: "buttons", value: RocJson.String(buttons_for(ch.status)) },
])

# Empty when idle, so idle snapshots keep their legacy bytes; records
# gain only the additive buttons field.
challenge_json_fields : ChallengeState -> List({ key : Str, value : RocJson })
challenge_json_fields = |ch|
    if ch.status == 0 { [] } else { [{ key: "challenge", value: challenge_json(ch) }] }

desk_records : Model -> Str
desk_records = |model| {
    base_fields = [
        { key: "app_id", value: RocJson.String(app_id) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "ok", value: RocJson.Bool(model.ok) },
        { key: "active_loan_count", value: RocJson.Number(U64.to_str(List.len(model.loans))) },
        { key: "buttons", value: RocJson.String(buttons_for(model.challenge.status)) },
        { key: "equipment", value: RocJson.Array(List.map(model.equipment, |item| {
            loan = active_for(model, item.code)
            borrower = match List.get(loan, 0) {
                Ok(active) => if model.challenge.status == 1 { RocJson.Null } else { RocJson.String(active.borrower_code) }
                Err(_) => RocJson.Null
            }
            RocJson.Object([
                { key: "code", value: RocJson.String(item.code) },
                { key: "name", value: RocJson.String(item.name) },
                { key: "available", value: RocJson.Bool(List.is_empty(loan)) },
                { key: "borrower_code", value: borrower },
            ])
        })) },
    ]
    match RocJson.encode(RocJson.Object(List.concat(base_fields, challenge_json_fields(model.challenge)))) {
        Ok(text) => text
        Err(_) => "{}"
    }
}

snapshot : Model -> Str
snapshot = |model| {
    base_fields = [
        { key: "format", value: RocJson.String("id.lending-desk.loans.v1") },
        { key: "loans", value: RocJson.Array(List.map(model.loans, |loan| RocJson.Object([
            { key: "equipment", value: RocJson.String(loan.equipment_code) },
            { key: "borrower", value: RocJson.String(loan.borrower_code) },
        ]))) },
    ]
    match RocJson.encode(RocJson.Object(List.concat(base_fields, challenge_json_fields(model.challenge)))) {
        Ok(text) => text
        Err(_) => ""
    }
}

# A malformed or unreachable challenge block is dropped to idle; it never
# blocks or alters loan restore, and legacy snapshots have no challenge
# key at all (challenge snapshots without "variant" restore as variant 0).
# Reachability bounds stop a forged snapshot claiming, say, a perfect
# score in round 1; with no secret in a pure guest, a forged but
# reachable state cannot be distinguished from a played one.
max_score_through : U64 -> U64
max_score_through = |completed| match completed {
    0 => 0
    1 => 100
    2 => 235
    3 => 405
    4 => 610
    5 => 850
    _ => 1125
}

restore_challenge : RocJson -> ChallengeState
restore_challenge = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => idle_challenge
    Ok(obj) => {
        status = RocJson.get_number_u64_or(obj, "status", 999)
        round_num = RocJson.get_number_u64_or(obj, "round", 999)
        score = RocJson.get_number_u64_or(obj, "score", 999999)
        lives = RocJson.get_number_u64_or(obj, "lives", 999)
        streak = RocJson.get_number_u64_or(obj, "streak", 999)
        hints = RocJson.get_number_u64_or(obj, "hints", 999)
        variant = RocJson.get_number_u64_or(obj, "variant", 0)
        completed = if status == 2 { 6 } else if round_num >= 1 { round_num - 1 } else { 999 }
        valid = status >= 1 and status <= 3
            and round_num >= 1 and round_num <= 6
            and variant <= 3
            and lives <= 3
            and hints <= 3
            and streak <= completed
            and score <= max_score_through(completed)
            and (status != 1 or lives >= 1)
            and (status != 2 or (round_num == 6 and lives >= 1 and streak >= 1 and hints == 0))
            and (status != 3 or (lives == 0 and streak == 0))
        if valid {
            { status: status, round_num: round_num, score: score, lives: lives, streak: streak, hints: hints, variant: variant }
        } else {
            idle_challenge
        }
    }
}

restore_rows : Model, List(RocJson) -> Try(List(Loan), [BadSnapshot])
restore_rows = |initial, rows| {
    if List.len(rows) > List.len(initial.equipment) {
        Err(BadSnapshot)
    } else {
        List.fold(rows, Ok([]), |state, row| match state {
            Err(_) => Err(BadSnapshot)
            Ok(loans) => {
                equipment_code = RocJson.get_string_or(row, "equipment", "")
                borrower_code = RocJson.get_string_or(row, "borrower", "")
                duplicate = List.any(loans, |loan| loan.equipment_code == equipment_code)
                if duplicate or !equipment_exists(initial, equipment_code) or !borrower_exists(initial, borrower_code) {
                    Err(BadSnapshot)
                } else {
                    Ok(List.append(loans, { equipment_code, borrower_code }))
                }
            }
        })
    }
}

restore_document : Model, Str -> Try(RestoredDesk, [BadSnapshot])
restore_document = |initial, text| match RocJson.decode(text) {
    Err(_) => Err(BadSnapshot)
    Ok(doc) => {
        if RocJson.get_string_or(doc, "format", "") == "id.lending-desk.loans.v1" {
            match RocJson.as_array(json_value_or(doc, "loans")) {
                Ok(rows) => match restore_rows(initial, rows) {
                    Ok(loans) => Ok({ loans: loans, challenge: restore_challenge(doc) })
                    Err(_) => Err(BadSnapshot)
                }
                Err(_) => Err(BadSnapshot)
            }
        } else {
            Err(BadSnapshot)
        }
    }
}

## The trusted host owns saving the guest bytes. This is not an exported
## public availability report, and does not claim durable host storage.
restore : Str -> Model
restore = |text| {
    initial = init(0)
    rejected = { ..initial, ok: Bool.False, message: "ERR invalid lending snapshot; no loans restored" }
    if text == "" {
        initial
    } else if List.len(Str.to_utf8(text)) > 2048 {
        rejected
    } else {
        match restore_document(initial, text) {
            Ok(restored) => { ..initial, loans: restored.loans, challenge: restored.challenge, seed: restored.challenge.variant, message: "Local sample loans restored." }
            Err(_) => rejected
        }
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the program's snapshot
## keeps it on a line after the desk JSON. The desk snapshot itself is
## unchanged, and a snapshot without the line restores as before.
status_marker : Str
status_marker = "\n#status "

kept_snapshot : Model -> Str
kept_snapshot = |model| {
    flag = if model.ok { "1 " } else { "0 " }
    Str.concat(Str.concat(Str.concat(snapshot(model), status_marker), flag), Str.join_with(Str.split_on(model.message, "\n"), " "))
}

kept_restore : Str -> Model
kept_restore = |text| {
    parts = Str.split_on(text, status_marker)
    body = List.first(parts) ?? ""
    status = List.last(parts) ?? ""
    restored = restore(body)
    if List.len(parts) == 2 and (Str.starts_with(status, "1 ") or Str.starts_with(status, "0 ")) and snapshot(restored) == body {
        { ..restored, ok: Str.starts_with(status, "1 "), message: Str.drop_prefix(Str.drop_prefix(status, "1 "), "0 ") }
    } else {
        restore(text)
    }
}

## A checkpoint keeps the status line, and the desk JSON stays as it was.
expect {
    lent = update_line(init(0), "lend DRILL-01 BORROWER-ALICE")
    back = kept_restore(kept_snapshot(lent))
    back.message == lent.message and back.ok == lent.ok and snapshot(back) == snapshot(lent)
    and kept_restore(snapshot(lent)) == restore(snapshot(lent))
}

form_event : Str, Str, Str -> Str
form_event = |action, equipment_code, borrower_code| match RocJson.encode(RocJson.Object([
    { key: "cap", value: RocJson.String("form.result") },
    { key: "form_id", value: RocJson.String("lending") },
    { key: "action", value: RocJson.String(action) },
    { key: "values", value: RocJson.Object([
        { key: "equipment", value: RocJson.String(equipment_code) },
        { key: "borrower", value: RocJson.String(borrower_code) },
    ]) },
])) {
    Ok(json) => json
    Err(_) => "{}"
}

challenge_form_event : Str, Str -> Str
challenge_form_event = |action, answer| match RocJson.encode(RocJson.Object([
    { key: "cap", value: RocJson.String("form.result") },
    { key: "form_id", value: RocJson.String("lending") },
    { key: "action", value: RocJson.String(action) },
    { key: "values", value: RocJson.Object([
        { key: "answer", value: RocJson.String(answer) },
    ]) },
])) {
    Ok(json) => json
    Err(_) => "{}"
}

## Oracle: one equipment code has at most one active loan; returning that
## exact loan from the second presenter makes the same equipment available.
expect {
    initial = init(0)
    checked_out = update_line(initial, "checkout DRILL-01 BORROWER-ALICE")
    retried = update(checked_out, 1, form_event("checkout", "DRILL-01", "BORROWER-ALICE"))
    returned = update(retried, 1, form_event("return", "DRILL-01", "BORROWER-ALICE"))
    active_loan_count(checked_out, "DRILL-01") == 1
    and active_loan_count(retried, "DRILL-01") == 1
    and active_loan_count(returned, "DRILL-01") == 0
    and available(initial, "DRILL-01")
    and !available(checked_out, "DRILL-01")
    and available(returned, "DRILL-01")
    and Str.contains(records(checked_out), "\"available\":false")
    and Str.contains(view(checked_out), "on loan to BORROWER-ALICE")
    and Str.contains(stdio_view(returned), "DRILL-01 · Cordless drill · available")
}

## Oracle: unknown typed codes and mismatched returns cannot change availability.
expect {
    initial = init(0)
    unknown_item = checkout_item(initial, "DRILL-99", "BORROWER-ALICE")
    unknown_borrower = checkout_item(initial, "DRILL-01", "BORROWER-UNKNOWN")
    checked_out = checkout_item(initial, "DRILL-01", "BORROWER-ALICE")
    wrong_return = return_item(checked_out, "DRILL-01", "BORROWER-BOB")
    !unknown_item.ok
    and available(unknown_item, "DRILL-01")
    and !unknown_borrower.ok
    and available(unknown_borrower, "DRILL-01")
    and !wrong_return.ok
    and !available(wrong_return, "DRILL-01")
}

## Two distinct borrowers with identical availability produce identical preview
## output. Neither presenter can mutate loans without leaving the preview.
expect {
    initial = init(0)
    alice = update_line(initial, "checkout DRILL-01 BORROWER-ALICE")
    bob = update_line(initial, "checkout DRILL-01 BORROWER-BOB")
    a = update(alice, 1, form_event("glance", "", ""))
    b = update_line(bob, "glance")
    blocked = update(a, 1, form_event("return", "DRILL-01", "BORROWER-ALICE"))
    blocked_again = update_line(blocked, "reset")
    desk = update_line(blocked_again, "desk")
    released = update_line(desk, "return DRILL-01 BORROWER-ALICE")
    a.preview
    and b.preview
    and view(a) == view(b)
    and stdio_view(a) == stdio_view(b)
    and records(a) == records(b)
    and Str.contains(view(a), "DRILL-01 · Cordless drill · unavailable")
    and Str.contains(stdio_view(a), "DRILL-01 · Cordless drill · unavailable")
    and !Str.contains(view(a), "Borrower code")
    and !Str.contains(records(a), "borrower_code")
    and !Str.contains(records(a), "message")
    and !available(blocked_again, "DRILL-01")
    and !desk.preview
    and available(released, "DRILL-01")
}

## The exported CSV has only equipment fields, and entering it cannot
## modify a loan or leave a borrower name in the emitted rows.
expect {
    base = init(0)
    alice = stdio_update(base, "checkout DRILL-01 BORROWER-ALICE")
    bob = stdio_update(base, "checkout DRILL-01 BORROWER-BOB")
    report = stdio_update(alice, "csv")
    other = stdio_update(bob, "csv")
    blocked = stdio_update(report, "return DRILL-01 BORROWER-ALICE")
    desk = stdio_update(blocked, "desk")
    output = stdio_view(report)
    output == stdio_view(other)
    and output == stdio_view(blocked)
    and Str.contains(output, "equipment_code,name,available")
    and Str.contains(output, "\"DRILL-01\",\"Cordless drill\",false")
    and !Str.contains(output, "BORROWER")
    and !desk.csv_preview
    and !available(desk, "DRILL-01")
    and csv_cell("kit, \"large\"") == "\"kit, \"\"large\"\"\""
}

expect {
    live = update_line(init(0), "checkout DRILL-01 BORROWER-ALICE")
    framed = snapshot(live)
    restored = restore(framed)
    retried = update_line(restored, "checkout DRILL-01 BORROWER-ALICE")
    returned = update_line(retried, "return DRILL-01 BORROWER-ALICE")
    snapshot(restored) == framed
    and restored.ok
    and active_loan_count(restored, "DRILL-01") == 1
    and active_loan_count(retried, "DRILL-01") == 1
    and !retried.ok
    and available(returned, "DRILL-01")
    and available(restore(snapshot(returned)), "DRILL-01")
    and !restored.preview
    and !restored.csv_preview
}

expect {
    duplicate = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-ALICE\"},{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-BOB\"}]}")
    unknown = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"LADDER-02\",\"borrower\":\"UNKNOWN\"}]}")
    wrong_version = restore("{\"format\":\"id.lending-desk.loans.v2\",\"loans\":[]}")
    !duplicate.ok
    and !unknown.ok
    and !wrong_version.ok
    and available(duplicate, "DRILL-01")
    and available(unknown, "LADDER-02")
    and restore("").ok
}

## Challenge win to completion: bare and answer forms, perfect score.
## Awards 100, 135, 170, 205, 240, 275 (base plus streak) total 1125,
## grade S. A live loan taken before play is untouched by the run.
expect {
    ready = update_line(init(0), "checkout DRILL-01 BORROWER-ALICE")
    play = update_line(ready, "challenge")
    won = update_line(update_line(update_line(update_line(update_line(update_line(play, "2"), "answer 3"), "1"), "answer 4"), "2"), "answer 1")
    play.challenge.status == 1
    and play.challenge.round_num == 1
    and play.challenge.lives == 3
    and Str.contains(play.message, "CHALLENGE START")
    and Str.contains(stdio_view(play), "CHALLENGE HUD Round 1/6")
    and Str.contains(stdio_view(play), "GOAL: clear all 6 rounds")
    and Str.contains(stdio_view(play), "DANGER: a wrong answer costs")
    and Str.contains(stdio_view(play), "Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Quit] [Help]")
    and Str.contains(view(play), "Buttons: [Answer 1]")
    and !Str.contains(view(play), "\"id\":\"challenge\"")
    and Str.contains(view(play), "\"id\":\"answer-2\"")
    and !Str.contains(view(play), "BORROWER-ALICE")
    and !Str.contains(records(play), "BORROWER-ALICE")
    and won.challenge.status == 2
    and won.challenge.round_num == 6
    and won.challenge.score == 1125
    and won.challenge.streak == 6
    and won.challenge.lives == 3
    and challenge_grade(won.challenge.score) == "S"
    and Str.contains(won.message, "YOU WIN!")
    and Str.contains(won.message, "grade S")
    and Str.contains(view(won), "YOU WIN!")
    and Str.contains(stdio_view(won), "CHALLENGE HUD Round 6/6")
    and Str.contains(stdio_view(won), "Buttons: [Next] [Challenge] [Quit] [Help] [List] [Glance] [Reset]")
    and Str.contains(view(won), "on loan to BORROWER-ALICE")
    and active_loan_count(won, "DRILL-01") == 1
    and !available(won, "DRILL-01")
    and snapshot(restore(snapshot(won))) == snapshot(won)
    and restore(snapshot(won)).challenge.status == 2
}

## Challenge loss to completion: three wrong answers cost all 3 lives,
## DANGER shows on the last life, grade D, next restarts, quit leaves
## and the idle snapshot carries no challenge key again.
expect {
    play = update_line(init(0), "challenge")
    miss1 = update_line(play, "answer 1")
    miss2 = update_line(miss1, "1")
    lost = update_line(miss2, "answer 1")
    again = update_line(lost, "next")
    quit = update_line(again, "quit")
    miss1.challenge.lives == 2
    and miss1.challenge.round_num == 1
    and !miss1.ok
    and miss2.challenge.lives == 1
    and Str.contains(stdio_view(miss2), "DANGER: last life")
    and Str.contains(view(miss2), "DANGER: last life")
    and lost.challenge.status == 3
    and lost.challenge.lives == 0
    and lost.challenge.score == 0
    and challenge_grade(lost.challenge.score) == "D"
    and Str.contains(lost.message, "GAME OVER")
    and Str.contains(lost.message, "grade D")
    and Str.contains(lost.message, "2) Bob is rejected")
    and Str.contains(view(lost), "GAME OVER")
    and snapshot(restore(snapshot(lost))) == snapshot(lost)
    and again.challenge.status == 1
    and again.challenge.round_num == 1
    and again.challenge.lives == 3
    and again.challenge.score == 0
    and again.challenge.variant == 1
    and quit.challenge.status == 0
    and Str.contains(quit.message, "CHALLENGE QUIT")
    and !Str.contains(snapshot(quit), "\"challenge\"")
    and !Str.contains(stdio_view(quit), "CHALLENGE HUD")
}

## Hints cost 20 award in round 1, escalating by round (max 3 per
## round, then free repeats that add nothing),
## invalid answers cost no life, and a mid-challenge snapshot
## round-trips score, round and hints with the loans.
expect {
    play = update_line(init(0), "play")
    hinted = update_line(play, "hint")
    bad = update_line(hinted, "answer 9")
    round2 = update_line(bad, "answer 2")
    maxed = update_line(update_line(update_line(update_line(round2, "hint"), "hint"), "hint"), "hint")
    hinted.challenge.hints == 1
    and Str.contains(hinted.message, "HINT 1/3 (-20 award)")
    and bad.challenge.lives == 3
    and bad.challenge.round_num == 1
    and Str.contains(bad.message, "No life lost")
    and round2.challenge.round_num == 2
    and round2.challenge.score == 80
    and round2.challenge.hints == 0
    and maxed.challenge.hints == 3
    and Str.contains(maxed.message, "No hints left")
    and Str.contains(records(maxed), "\"challenge\"")
    and Str.contains(records(maxed), "Buttons: [Answer 1]")
    and snapshot(restore(snapshot(maxed))) == snapshot(maxed)
    and restore(snapshot(maxed)).challenge.score == 80
    and restore(snapshot(maxed)).challenge.round_num == 2
    and restore(snapshot(maxed)).challenge.hints == 3
}

## Legacy idle snapshot bytes are preserved and a literal legacy snapshot
## re-snapshots exactly. During a run the desk is locked and masked:
## glance/csv/checkout/reset answer NOTICE and change nothing, borrower
## codes vanish, and preview entered before play blocks starting.
expect {
    m0 = init(0)
    legacy = "{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-ALICE\"}]}"
    ready = update_line(m0, "checkout DRILL-01 BORROWER-ALICE")
    play = update_line(ready, "challenge")
    glanced = update_line(play, "glance")
    csv = stdio_update(play, "csv")
    checked = update_line(play, "checkout SAW-03 BORROWER-BOB")
    reset_try = update_line(play, "reset")
    plain_glance = update_line(m0, "glance")
    plain_csv = stdio_update(m0, "csv")
    snapshot(m0) == "{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[]}"
    and !Str.contains(view(m0), "CHALLENGE HUD")
    and Str.contains(stdio_view(m0), "Buttons: [Challenge] [Help] [List] [Example] [Glance] [Reset]")
    and Str.contains(view(m0), "Buttons: [Challenge]")
    and !Str.contains(records(m0), "\"challenge\"")
    and restore(legacy).challenge.status == 0
    and snapshot(restore(legacy)) == legacy
    and !glanced.preview
    and !csv.csv_preview
    and Str.contains(glanced.message, "NOTICE: desk locked")
    and Str.contains(csv.message, "NOTICE: desk locked")
    and Str.contains(checked.message, "NOTICE: desk locked")
    and Str.contains(reset_try.message, "NOTICE: desk locked")
    and available(checked, "SAW-03")
    and active_loan_count(reset_try, "DRILL-01") == 1
    and reset_try.challenge.status == 1
    and !Str.contains(stdio_view(play), "BORROWER")
    and !Str.contains(view(play), "BORROWER")
    and !Str.contains(records(play), "BORROWER")
    and Str.contains(stdio_view(plain_glance), "Buttons: [Desk]")
    and update_line(plain_glance, "challenge").challenge.status == 0
    and Str.contains(update_line(plain_glance, "challenge").message, "NOTICE: preview is read-only")
    and !Str.contains(stdio_view(plain_csv), "BORROWER")
    and !Str.contains(stdio_view(plain_csv), "Buttons:")
}

## Form/deck actions drive the same commands as typed lines. Desk
## commands are locked mid-run without moving the round or the loans;
## restart preserves the setup but advances the question order (variant
## 1 opens with the wrong-borrower return, answer 3). Idle quit, next,
## restart and bare digits answer NOTICE instead of silence, and a
## malformed or unreachable challenge block never blocks loan restore.
expect {
    ready = update_line(init(0), "checkout DRILL-01 BORROWER-ALICE")
    play = update(ready, 1, challenge_form_event("challenge", ""))
    round2 = update(play, 1, "2")
    hinted = update(round2, 1, form_event("hint", "", ""))
    locked = update(hinted, 1, form_event("checkout", "SAW-03", "BORROWER-ALICE"))
    reminded = update_line(locked, "next")
    restarted = update_line(reminded, "restart")
    answered = update(restarted, 1, form_event("answer-3", "", ""))
    form_answered = update(restarted, 1, challenge_form_event("answer", "3"))
    quit = update(answered, 1, form_event("quit", "", ""))
    bad_challenge = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-ALICE\"}],\"challenge\":{\"status\":9,\"round\":1,\"score\":0,\"lives\":3,\"streak\":0,\"hints\":0}}")
    forged = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[{\"equipment\":\"DRILL-01\",\"borrower\":\"BORROWER-ALICE\"}],\"challenge\":{\"status\":1,\"round\":1,\"score\":1125,\"lives\":3,\"streak\":6,\"hints\":0,\"variant\":0}}")
    forged_win = restore("{\"format\":\"id.lending-desk.loans.v1\",\"loans\":[],\"challenge\":{\"status\":2,\"round\":6,\"score\":1125,\"lives\":3,\"streak\":0,\"hints\":0,\"variant\":0}}")
    play.challenge.status == 1
    and round2.challenge.round_num == 2
    and hinted.challenge.hints == 1
    and Str.contains(hinted.message, "HINT 1/3 (-30 award)")
    and !locked.ok
    and Str.contains(locked.message, "NOTICE: desk locked")
    and available(locked, "SAW-03")
    and locked.challenge.round_num == 2
    and locked.challenge.lives == 3
    and reminded.challenge.round_num == 2
    and Str.contains(reminded.message, "finish round 2/6 first")
    and restarted.challenge.round_num == 1
    and restarted.challenge.score == 0
    and restarted.challenge.variant == 1
    and active_loan_count(restarted, "DRILL-01") == 1
    and answered.challenge.round_num == 2
    and form_answered.challenge.round_num == 2
    and quit.challenge.status == 0
    and Str.contains(update_line(init(0), "help").message, "NOTICE:")
    and Str.contains(update_line(init(0), "help").message, "Buttons: [Challenge]")
    and Str.contains(update_line(init(0), "quit").message, "NOTICE: no challenge running to quit")
    and Str.contains(update_line(init(0), "next").message, "NOTICE: no challenge to continue")
    and Str.contains(update_line(init(0), "restart").message, "NOTICE: no challenge running to restart")
    and Str.contains(update_line(init(0), "2").message, "NOTICE: no challenge running")
    and Str.contains(update_line(init(0), "").message, "NOTICE: type help")
    and bad_challenge.ok
    and bad_challenge.challenge.status == 0
    and active_loan_count(bad_challenge, "DRILL-01") == 1
    and forged.ok
    and forged.challenge.status == 0
    and active_loan_count(forged, "DRILL-01") == 1
    and forged_win.challenge.status == 0
    and !Str.contains(snapshot(bad_challenge), "\"challenge\"")
}

## Declared buttons work typed verbatim, brackets and any case, on the
## text surface; aliases and lower-case codes work too. The seed picks
## the question order: seed 1 opens with the wrong-borrower return
## (answer 3), seed 0 with the double checkout (answer 2).
expect {
    lower = update_line(init(0), "checkout drill-01 borrower-alice")
    play = update_line(lower, "[CHALLENGE]")
    hinted = update_line(play, "[Hint]")
    round2 = update_line(hinted, "[Answer 2]")
    helped = update_line(round2, "HELP")
    quit = update_line(helped, "[Quit]")
    seeded = update_line(init(1), "Play")
    seeded_round2 = update_line(seeded, "ANSWER 3")
    seeded_wrong_order = update_line(seeded, "answer 2")
    !available(lower, "DRILL-01")
    and play.challenge.status == 1
    and hinted.challenge.hints == 1
    and round2.challenge.round_num == 2
    and round2.challenge.score == 80
    and Str.contains(helped.message, "Buttons: [Answer 1]")
    and quit.challenge.status == 0
    and active_loan_count(quit, "DRILL-01") == 1
    and seeded.challenge.variant == 1
    and Str.contains(stdio_view(seeded), "Bob tries to return LADDER-02")
    and seeded_round2.challenge.round_num == 2
    and seeded_wrong_order.challenge.lives == 2
    and init(5).challenge.variant == 1
    and Str.contains(update_line(init(0), "[List]").message, "NOTICE: availability")
    and update_line(init(0), "[Glance]").preview
    and Str.contains(update_line(init(0), "[Reset]").message, "NOTICE: sample desk reset")
    and !available(update_line(init(0), "[Example]"), "DRILL-01")
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("lending", "loan", id)

expect {
    u = canonical_item_uri("l-1")
    u == "id.lending/v1:loan:l-1"
        and Primitives.normalize_slug_or("lending item", "fallback") == "lending-item"
}
