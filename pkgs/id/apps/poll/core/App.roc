import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## poll: a standalone poll with plurality, approval and ranked-choice
## (instant runoff) counting, from the everyday utility gap suite (#21554).
##
## The app is pure (L1): it asks the host for nothing, and the same `update`
## drives every platform. Each participant has at most one ballot; voting
## again replaces it.
##
## Line protocol (identical on every surface):
## - `ask <question>`         set the question
## - `option <text>`          add an option (up to 12)
## - `drop <n>`               remove option n
## - `method <m>`             `plurality`, `approval` or `ranked`
## - `vote <n ...>`           plurality: one option; approval: every option
##                            you approve of; ranked: options in order of
##                            preference (`vote 3 1 2`, `vote 3>1>2`)
## - `unvote`                 withdraw your ballot
## - `close` / `reopen`       stop or resume voting
## - `reset`                  clear the ballots and reopen, keeping the
##                            question, options, method and owner
## - `challenge`              arcade mode: 5 escalating rounds of
##                            questions about a built-in poll described in
##                            each prompt (the seed rotates which question
##                            set a given round draws from); `answer <n>`
##                            (or a bare number) guesses, 3 tries per
##                            round, 100/60/30 points plus a streak bonus,
##                            `hint` costs 25, reach the set goal (300 in
##                            set 1, +50 per set up to 500) to win, and
##                            `next` banks a finished set and starts a
##                            harder one. `challenge` never restarts a set
##                            in play; after a set finishes it retries that
##                            set, keeping the banked total.
##
## Every view carries a state-aware `Buttons: [...]` row whose labels are
## verbatim commands, so button-only play (answer/hint/next/help and
## vote/method/close/reopen/reset) drives the same protocol as typing.
## - `help`                   list the commands
##
## The first participant to configure the poll owns it. Only the owner may
## change the setup, close, reopen or reset, and the setup is locked once the
## first ballot is cast, so no ballot can come to mean something else.
##
## Ranked counting is instant runoff: each round counts every ballot for its
## highest-ranked option still in the race, and an option with more than half
## of the ballots still counting wins. Otherwise every option tied for the
## fewest votes is eliminated together, so no arbitrary tie-break is needed;
## if all remaining options are tied, the result is a tie.

Ballot : { voter : U64, picks : List(U64) }

Count : { lines : List(Str), outcome : Str, summary : Str }

Model : {
    question : Str,
    options : List(Str),
    method : Str,
    is_open : Bool,
    has_owner : Bool,
    owner : U64,
    ballots : List(Ballot),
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

max_options : U64
max_options = 12

max_text : U64
max_text = 80

max_ballots : U64
max_ballots = 256

help_text : Str
help_text = "HELP ask <question> | option <text> | drop <n> | method plurality|approval|ranked | vote <n ...> | unvote | close | reopen | reset (keeps setup) | challenge | answer <n> | hint | next | the Buttons row shows tappable commands for the current state"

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

init : U64 -> Model
init = |seed| {
    question: "",
    options: [],
    method: "plurality",
    is_open: Bool.True,
    has_owner: Bool.False,
    owner: 0,
    ballots: [],
    steps: 0,
    last_msg: "READY poll",
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
    seed: seed,
}

update : Model, U64, Str -> Model
update = |model, pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    next = match cmd.command {
        "" => fail(model, "empty command; try help")
        "help" => no_args(model, cmd.args, "help", |m| { ..m, last_msg: help_text })
        "ask" => setup(model, pid, |m| set_question(m, Str.trim(rest_after_command(line))))
        "option" => setup(model, pid, |m| add_option(m, Str.trim(rest_after_command(line))))
        "drop" => setup(model, pid, |m| if is_number_arg(cmd.args) { drop_option(m, first_number(rest_after_command(line))) } else { fail(m, "drop takes one option number") })
        "method" => setup(model, pid, |m| set_method(m, cmd.args))
        "vote" => if valid_numbers_text(rest_after_command(line)) { cast(model, pid, parse_numbers(rest_after_command(line))) } else { fail(model, "vote with option numbers only, like vote 1 2") }
        "unvote" => no_args(model, cmd.args, "unvote", |m| withdraw(m, pid))
        "close" => no_args(model, cmd.args, "close", |m| owner_only(m, pid, |x| if x.is_open { { ..x, is_open: Bool.False, last_msg: "CLOSED" } } else { fail(x, "already closed") }))
        "reopen" => no_args(model, cmd.args, "reopen", |m| owner_only(m, pid, |x| if x.is_open { fail(x, "already open") } else { { ..x, is_open: Bool.True, last_msg: "REOPENED" } }))
        "reset" => no_args(model, cmd.args, "reset", |m| owner_only(m, pid, reset_poll))
        "challenge" => no_args(model, cmd.args, "challenge", start_challenge)
        "answer" => handle_answer(model, cmd.args)
        "hint" => no_args(model, cmd.args, "hint", handle_hint)
        "next" => no_args(model, cmd.args, "next", handle_next)
        _ =>
            if model.challenge_active and List.is_empty(cmd.args) and cmd.command != "" and List.all(Str.to_utf8(cmd.command), is_digit) {
                handle_answer(model, [cmd.command])
            } else {
                fail(model, "unknown command; try help")
            }
    }
    if cmd.command == "" { next } else { bump(next) }
}

## Reset clears the ballots and reopens voting but keeps the whole
## setup (question, options, method, owner) and any challenge state,
## so a restart never wipes what was configured.
reset_poll : Model -> Model
reset_poll = |model| { ..model, ballots: [], is_open: Bool.True, last_msg: "RESET ballots cleared; setup kept" }

no_args : Model, List(Str), Str, (Model -> Model) -> Model
no_args = |model, args, name, action| if List.is_empty(args) { action(model) } else { fail(model, "${name} takes no arguments") }

is_number_arg : List(Str) -> Bool
is_number_arg = |args| List.len(args) == 1 and (List.first(args) ?? "") != "" and List.all(Str.to_utf8(List.first(args) ?? ""), is_digit)

## A ballot may contain only digits and the separators parse_numbers
## understands; anything else is rejected instead of silently ignored.
valid_numbers_text : Str -> Bool
valid_numbers_text = |text| List.all(Str.to_utf8(text), |b| is_digit(b) or b == 32 or b == 44 or b == 62 or b == 43)

bump : Model -> Model
bump = |model| { ..model, steps: model.steps + 1 }

fail : Model, Str -> Model
fail = |model, reason| { ..model, last_msg: "ERROR ${reason}" }

is_owner : Model, U64 -> Bool
is_owner = |model, pid| !model.has_owner or model.owner == pid

## Setup is open to the owner (or whoever configures first) until the first
## ballot is cast.
setup : Model, U64, (Model -> Model) -> Model
setup = |model, pid, change| {
    if !is_owner(model, pid) {
        fail(model, "only the poll owner can change the setup")
    } else if !List.is_empty(model.ballots) {
        fail(model, "the setup is locked once voting starts")
    } else {
        changed = change(model)
        if Str.starts_with(changed.last_msg, "ERROR") {
            changed
        } else {
            { ..changed, has_owner: Bool.True, owner: if model.has_owner { model.owner } else { pid } }
        }
    }
}

owner_only : Model, U64, (Model -> Model) -> Model
owner_only = |model, pid, change| if is_owner(model, pid) { change(model) } else { fail(model, "only the poll owner can do that") }

set_question : Model, Str -> Model
set_question = |model, text| {
    if text == "" {
        fail(model, "the question is empty")
    } else if Str.count_utf8_bytes(text) > max_text {
        fail(model, "the question is longer than 80 bytes")
    } else {
        { ..model, question: text, last_msg: "QUESTION ${text}" }
    }
}

add_option : Model, Str -> Model
add_option = |model, text| {
    if text == "" {
        fail(model, "the option is empty")
    } else if Str.count_utf8_bytes(text) > max_text {
        fail(model, "the option is longer than 80 bytes")
    } else if List.len(model.options) >= max_options {
        fail(model, "a poll has at most 12 options")
    } else if List.any(model.options, |o| o == text) {
        fail(model, "that option already exists")
    } else {
        options = List.append(model.options, text)
        { ..model, options, last_msg: "OPTION ${U64.to_str(List.len(options))} ${text}" }
    }
}

drop_option : Model, U64 -> Model
drop_option = |model, number| {
    count = List.len(model.options)
    if number < 1 or number > count {
        fail(model, "no option ${U64.to_str(number)}")
    } else {
        kept = List.concat(List.take_first(model.options, number - 1), List.drop_first(model.options, number))
        { ..model, options: kept, last_msg: "DROPPED ${U64.to_str(number)}" }
    }
}

set_method : Model, List(Str) -> Model
set_method = |model, args| {
    chosen = if List.len(args) == 1 { List.first(args) ?? "" } else { "" }
    if chosen == "plurality" or chosen == "approval" or chosen == "ranked" {
        { ..model, method: chosen, last_msg: "METHOD ${chosen}" }
    } else {
        fail(model, "method must be plurality, approval or ranked")
    }
}

## Record (or replace) this participant's ballot. Numbers are 1-based option
## numbers as shown; they are stored 0-based.
cast : Model, U64, List(U64) -> Model
cast = |model, pid, numbers| {
    count = List.len(model.options)
    already = List.any(model.ballots, |b| b.voter == pid)
    if !model.is_open {
        fail(model, "voting is closed")
    } else if count < 2 {
        fail(model, "add at least two options first")
    } else if List.is_empty(numbers) {
        fail(model, "name at least one option number")
    } else if List.any(numbers, |n| n < 1 or n > count) {
        fail(model, "options are numbered 1 to ${U64.to_str(count)}")
    } else if has_duplicate(numbers) {
        fail(model, "an option can appear only once on a ballot")
    } else if model.method == "plurality" and List.len(numbers) != 1 {
        fail(model, "plurality takes exactly one option")
    } else if !already and List.len(model.ballots) >= max_ballots {
        fail(model, "the poll is full (256 ballots)")
    } else {
        ballot = { voter: pid, picks: List.map(numbers, |n| n - 1) }
        others = List.keep_if(model.ballots, |b| b.voter != pid)
        verb = if already "CHANGED" else "VOTED"
        shown = Str.join_with(List.map(numbers, U64.to_str), " ")
        { ..model, ballots: List.append(others, ballot), last_msg: "${verb} ${shown}" }
    }
}

withdraw : Model, U64 -> Model
withdraw = |model, pid| {
    if !model.is_open {
        fail(model, "voting is closed")
    } else if List.any(model.ballots, |b| b.voter == pid) {
        { ..model, ballots: List.keep_if(model.ballots, |b| b.voter != pid), last_msg: "WITHDRAWN" }
    } else {
        fail(model, "you have no ballot to withdraw")
    }
}

has_duplicate : List(U64) -> Bool
has_duplicate = |numbers| List.any(
    List.map_with_index(numbers, |n, i| List.count_if(List.take_first(numbers, i), |m| m == n)),
    |seen| seen > 0,
)

## Every run of digits in the text, in order: `3 1 2`, `3>1>2` and `1,3`
## all work. A run longer than three digits reads as 0, which no option has.
parse_numbers : Str -> List(U64)
parse_numbers = |text| {
    bytes = Str.to_utf8(text)
    numbers_loop(bytes, 0, List.len(bytes), [])
}

numbers_loop : List(U8), U64, U64, List(U64) -> List(U64)
numbers_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else if is_digit(List.get(bytes, idx) ?? 0) {
        stop = scan_while(bytes, idx, len, is_digit)
        value = if stop - idx > 3 { 0 } else { digits_value(List.sublist(bytes, { start: idx, len: stop - idx })) }
        numbers_loop(bytes, stop, len, List.append(acc, value))
    } else {
        numbers_loop(bytes, idx + 1, len, acc)
    }
}

digits_value : List(U8) -> U64
digits_value = |digits| List.fold(digits, 0, |acc, b| acc * 10 + U8.to_u64(b - 48))

first_number : Str -> U64
first_number = |text| List.first(parse_numbers(text)) ?? 0

is_digit : U8 -> Bool
is_digit = |b| b >= 48 and b <= 57

scan_while : List(U8), U64, U64, (U8 -> Bool) -> U64
scan_while = |bytes, idx, len, pred| {
    if idx >= len {
        idx
    } else if pred(List.get(bytes, idx) ?? 0) {
        scan_while(bytes, idx + 1, len, pred)
    } else {
        idx
    }
}

## Text after the first space of the raw line (the command word removed).
rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    stop = scan_while(bytes, 0, len, |b| b != 32)
    if stop >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
}

## ---- counting ----

option_name : Model, U64 -> Str
option_name = |model, index| List.get(model.options, index) ?? "?"

count_votes : Model -> Count
count_votes = |model| {
    if List.is_empty(model.ballots) {
        { lines: List.map_with_index(model.options, |o, i| "${U64.to_str(i + 1)}. ${o}: 0"), outcome: "no_ballots", summary: "No ballots yet" }
    } else if model.method == "ranked" {
        runoff(model, List.repeat(Bool.False, List.len(model.options)), 1, [])
    } else {
        tally = List.map_with_index(model.options, |_o, i| List.count_if(model.ballots, |b| counts_for(model.method, b, i)))
        lines = List.map_with_index(model.options, |o, i| "${U64.to_str(i + 1)}. ${o}: ${U64.to_str(List.get(tally, i) ?? 0)}")
        top = List.fold(tally, 0, |acc, n| if n > acc { n } else { acc })
        leaders = indices_with(tally, |n| n == top)
        { lines, outcome: outcome_of(model, leaders), summary: summary_of(model, leaders, top, "") }
    }
}

counts_for : Str, Ballot, U64 -> Bool
counts_for = |method, ballot, index| {
    if method == "approval" {
        List.any(ballot.picks, |p| p == index)
    } else {
        (List.first(ballot.picks) ?? 999) == index
    }
}

indices_with : List(U64), (U64 -> Bool) -> List(U64)
indices_with = |values, pred| List.keep_if(List.map_with_index(values, |_v, i| i), |i| pred(List.get(values, i) ?? 0))

outcome_of : Model, List(U64) -> Str
outcome_of = |model, leaders| {
    if List.len(leaders) == 1 {
        "winner:${option_name(model, List.first(leaders) ?? 0)}"
    } else {
        "tie"
    }
}

summary_of : Model, List(U64), U64, Str -> Str
summary_of = |model, leaders, votes, suffix| {
    verb = if model.is_open "leads" else "wins"
    unit = if votes == 1 "vote" else "votes"
    if List.len(leaders) == 1 {
        "${option_name(model, List.first(leaders) ?? 0)} ${verb}${suffix} with ${U64.to_str(votes)} ${unit}"
    } else {
        names = Str.join_with(List.map(leaders, |i| option_name(model, i)), ", ")
        "Tie${suffix} between ${names} with ${U64.to_str(votes)} ${unit} each"
    }
}

## Whether a ballot's highest-ranked option still in the race is `index`.
counts_in_round : Ballot, List(Bool), U64 -> Bool
counts_in_round = |ballot, out, index| match List.find_first(ballot.picks, |p| !(List.get(out, p) ?? Bool.True)) {
    Ok(pick) => pick == index
    Err(_) => Bool.False
}

runoff : Model, List(Bool), U64, List(Str) -> Count
runoff = |model, out, round, lines| {
    tally = List.map_with_index(model.options, |_o, i| List.count_if(model.ballots, |b| counts_in_round(b, out, i)))
    live = List.fold(tally, 0, |acc, n| acc + n)
    remaining = indices_with(List.map(out, |gone| if gone 1 else 0), |flag| flag == 0)
    standings = Str.join_with(List.map(remaining, |i| "${option_name(model, i)} ${U64.to_str(List.get(tally, i) ?? 0)}"), ", ")
    label = "Round ${U64.to_str(round)}: ${standings}"
    suffix = " in round ${U64.to_str(round)}"
    in_race = List.map(remaining, |i| List.get(tally, i) ?? 0)
    top = List.fold(in_race, 0, |acc, n| if n > acc { n } else { acc })
    low = List.fold(in_race, top, |acc, n| if n < acc { n } else { acc })
    leaders = List.keep_if(remaining, |i| (List.get(tally, i) ?? 0) == top)
    losers = List.keep_if(remaining, |i| (List.get(tally, i) ?? 0) == low)
    if live == 0 {
        { lines: List.append(lines, "${label}; every ballot is exhausted"), outcome: "tie", summary: "No ballot ranks a remaining option" }
    } else if top * 2 > live or List.len(remaining) == 1 {
        { lines: List.append(lines, label), outcome: outcome_of(model, leaders), summary: summary_of(model, leaders, top, suffix) }
    } else if List.len(losers) == List.len(remaining) {
        { lines: List.append(lines, label), outcome: "tie", summary: summary_of(model, leaders, top, suffix) }
    } else {
        gone = Str.join_with(List.map(losers, |i| option_name(model, i)), ", ")
        next_out = List.map_with_index(out, |flag, i| flag or List.any(losers, |l| l == i))
        runoff(model, next_out, round + 1, List.append(lines, "${label}; out: ${gone}"))
    }
}

## ---- arcade challenge ----
##
## 5 escalating rounds per set. Each round describes a built-in poll in
## the prompt (method, options and every ballot, numbered from 1 as in
## the poll view); the answer is computed from those ballots with the
## same counts_for/counts_in_round counting above, never stored as a
## bare literal. Scoring is 100/60/30 by try plus a streak bonus of 10
## per consecutive correct round already in the streak; hint costs 25
## (once per round). The goal escalates with the set (300, then +50 per
## set up to 500) and the seed rotates which of the three question sets
## a round draws from, so later sets stay harder even once the question
## sets cycle. Challenge state is presenter state only: it casts no
## ballot and leaves the poll itself untouched.

## State-aware verbatim command buttons: every label, lower-cased, is a
## command `update` accepts, and only currently meaningful buttons are
## shown (no dead Next/Hint/Vote buttons). While a round is active the
## answer buttons cover every reachable count (answers run 0 to 23), so
## the whole challenge loop is playable by buttons alone; otherwise the
## poll buttons (vote per option, method, close/reopen, reset) show.
buttons_line : Model -> Str
buttons_line = |model| {
    buttons = if model.challenge_active {
        answers = List.map_with_index(List.repeat(0, 25), |_x, i| "[Answer ${U64.to_str(i)}]")
        hint = if model.challenge_hint_used { [] } else { ["[Hint]"] }
        List.concat(answers, List.concat(hint, ["[Help]"]))
    } else {
        challenge = if model.challenge_set == 0 { ["[Challenge]"] } else { ["[Next]", "[Challenge]"] }
        votes = if model.is_open and List.len(model.options) >= 2 {
            List.map_with_index(model.options, |_o, i| "[Vote ${U64.to_str(i + 1)}]")
        } else {
            []
        }
        unvote = if model.is_open and !List.is_empty(model.ballots) { ["[Unvote]"] } else { [] }
        methods = if List.is_empty(model.ballots) { ["[Method plurality]", "[Method approval]", "[Method ranked]"] } else { [] }
        toggle = if model.is_open { ["[Close]"] } else { ["[Reopen]"] }
        reset = if model.question != "" or !List.is_empty(model.options) or !List.is_empty(model.ballots) { ["[Reset]"] } else { [] }
        List.concat(challenge, List.concat(votes, List.concat(unvote, List.concat(methods, List.concat(toggle, List.concat(reset, ["[Help]"]))))))
    }
    "Buttons: ${Str.join_with(buttons, " ")}"
}

goal_for : U64 -> I64
goal_for = |set| if set <= 1 { 300 } else if set == 2 { 350 } else if set == 3 { 400 } else if set == 4 { 450 } else { 500 }

challenge_help : Str
challenge_help = "Arcade: challenge starts 5 rounds about a built-in poll, answer <n> (or a bare number, or the Answer buttons) guesses a count (3 tries per round, 100/60/30 points plus streak bonus), hint costs 25 points, next banks a finished set and starts a harder one with a higher goal (300 in set 1, +50 per set up to 500). Reach the goal to win."

hud_line : Model -> Str
hud_line = |model| "Goal: ${I64.to_str(goal_for(model.challenge_set))} | Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

mod3 : U64 -> U64
mod3 = |n| n - (n / 3) * 3

## Which of the three question sets this round draws from: the set number
## cycles through them and the seed rotates the starting point, so the
## same set number is not the same questions on every seed.
challenge_variant : Model -> U64
challenge_variant = |model| {
    sum = mod3(if model.challenge_set == 0 { 0 } else { model.challenge_set - 1 }) + mod3(model.seed)
    (if sum >= 3 { sum - 3 } else { sum }) + 1
}

current_question : Model -> { prompt : Str, answer : U64, step : Str }
current_question = |model| challenge_question(challenge_variant(model), model.challenge_round)

## Ballots in a challenge prompt are 0-based pick lists here, exactly as
## `cast` stores them; the prompt shows them 1-based.
challenge_tally : Str, List(List(U64)), U64 -> U64
challenge_tally = |method, all_picks, index| List.count_if(
    List.map_with_index(all_picks, |picks, i| { voter: i + 1, picks }),
    |b| counts_for(method, b, index),
)

challenge_runoff_tally : List(List(U64)), List(Bool), U64 -> U64
challenge_runoff_tally = |all_picks, out, index| List.count_if(
    List.map_with_index(all_picks, |picks, i| { voter: i + 1, picks }),
    |b| counts_in_round(b, out, index),
)

challenge_live : List(List(U64)), List(Bool) -> U64
challenge_live = |all_picks, out| List.count_if(
    List.map_with_index(all_picks, |picks, i| { voter: i + 1, picks }),
    |b| List.any(b.picks, |p| !(List.get(out, p) ?? Bool.True)),
)

challenge_approvals : List(List(U64)) -> U64
challenge_approvals = |all_picks| List.fold(all_picks, 0, |acc, picks| acc + List.len(picks))

challenge_question : U64, U64 -> { prompt : Str, answer : U64, step : Str }
challenge_question = |set, round| {
    if set == 1 and round == 1 {
        { prompt: "Plurality poll, options 1 Apple, 2 Pear, 3 Plum. Ballots: 1, 2, 1, 3, 1, 2, 1. How many votes does option 1 (Apple) have?", answer: challenge_tally("plurality", [[0], [1], [0], [2], [0], [1], [0]], 0), step: "count only the ballots naming option 1" }
    } else if set == 1 and round == 2 {
        { prompt: "Approval poll, options 1 Tacos, 2 Soup, 3 Salad. Ballots: 1+3, 2+3, 1, 3. How many approvals does option 3 (Salad) have?", answer: challenge_tally("approval", [[0, 2], [1, 2], [0], [2]], 2), step: "count every ballot that includes option 3, wherever it appears" }
    } else if set == 1 and round == 3 {
        { prompt: "Ranked poll, options 1 Apple, 2 Pear, 3 Plum. Ballots: 1>2, 1>3, 2>1, 2>3, 3>2. Plum has the fewest first choices and is eliminated. How many votes does Pear have in round 2?", answer: challenge_runoff_tally([[0, 1], [0, 2], [1, 0], [1, 2], [2, 1]], [Bool.False, Bool.False, Bool.True], 1), step: "move the Plum ballot to its next choice, then recount Pear" }
    } else if set == 1 and round == 4 {
        { prompt: "Approval poll with 3 options. Ballots: 1+2, 1+3, 2+3, 1+2+3, 3. How many approvals are there in total, across all options?", answer: challenge_approvals([[0, 1], [0, 2], [1, 2], [0, 1, 2], [2]]), step: "add up how many options each ballot approves" }
    } else if set == 1 {
        { prompt: "Ranked poll with 4 options. Ballots: 1>2, 1>3, 2>1, 2>4, 3>2, 4>2, 3>1. Option 4 has the fewest first choices and is eliminated. How many ballots still count in round 2?", answer: challenge_live([[0, 1], [0, 2], [1, 0], [1, 3], [2, 1], [3, 1], [2, 0]], [Bool.False, Bool.False, Bool.False, Bool.True]), step: "a ballot still counts while any option it ranks is in the race" }
    } else if set == 2 and round == 1 {
        { prompt: "Plurality poll with 4 options. Ballots: 2, 1, 3, 2, 4, 2, 1, 3, 2, 1, 4, 2. How many votes does option 2 have?", answer: challenge_tally("plurality", [[1], [0], [2], [1], [3], [1], [0], [2], [1], [0], [3], [1]], 1), step: "count only the ballots naming option 2" }
    } else if set == 2 and round == 2 {
        { prompt: "Approval poll with 4 options. Ballots: 1+2+4, 2+3, 1+4, 3+4, 2+4, 1+2. How many approvals does option 4 have?", answer: challenge_tally("approval", [[0, 1, 3], [1, 2], [0, 3], [2, 3], [1, 3], [0, 1]], 3), step: "count every ballot that includes option 4" }
    } else if set == 2 and round == 3 {
        { prompt: "Ranked poll with 4 options. Ballots: 3>1, 1>2, 2>3, 3>2, 1>3, 2>1, 4>3, 4>2, 1>4. Options 2, 3 and 4 tie for fewest first choices and are eliminated together. How many votes does option 1 have in round 2?", answer: challenge_runoff_tally([[2, 0], [0, 1], [1, 2], [2, 1], [0, 2], [1, 0], [3, 2], [3, 1], [0, 3]], [Bool.False, Bool.True, Bool.True, Bool.True], 0), step: "only ballots ranking option 1 somewhere still count, and they count for option 1; the rest are exhausted" }
    } else if set == 2 and round == 4 {
        { prompt: "Approval poll with 5 options. Ballots: 1+2+3, 2+4, 1+4+5, 3+5, 1+2+4+5, 5. How many approvals are there in total, across all options?", answer: challenge_approvals([[0, 1, 2], [1, 3], [0, 3, 4], [2, 4], [0, 1, 3, 4], [4]]), step: "add up how many options each ballot approves" }
    } else if set == 2 {
        { prompt: "Ranked poll with 5 options. Ballots: 1>2, 1>3, 1>4, 2>1, 2>3, 2>5, 3>2, 3>1, 4>3, 4>2, 5>4. Simulate the instant runoff to the final round. How many votes does option 2 have in that final round?", answer: challenge_runoff_tally([[0, 1], [0, 2], [0, 3], [1, 0], [1, 2], [1, 4], [2, 1], [2, 0], [3, 2], [3, 1], [4, 3]], [Bool.False, Bool.False, Bool.True, Bool.True, Bool.True], 1), step: "eliminate the fewest-voted option each round (5, then 3, then 4) and move each ballot to its next live choice" }
    } else if round == 1 {
        { prompt: "Plurality poll with 5 options. Ballots: 3, 1, 2, 3, 5, 4, 3, 2, 1, 3, 4, 5, 2, 3, 1. How many votes does option 3 have?", answer: challenge_tally("plurality", [[2], [0], [1], [2], [4], [3], [2], [1], [0], [2], [3], [4], [1], [2], [0]], 2), step: "count only the ballots naming option 3" }
    } else if round == 2 {
        { prompt: "Approval poll with 5 options. Ballots: 1+5, 2+3+5, 4+5, 1+2, 3+5, 5, 2+4+5, 1+3. How many approvals does option 5 have?", answer: challenge_tally("approval", [[0, 4], [1, 2, 4], [3, 4], [0, 1], [2, 4], [4], [1, 3, 4], [0, 2]], 4), step: "count every ballot that includes option 5" }
    } else if round == 3 {
        { prompt: "Ranked poll with 4 options. Ballots: 1>2, 1>3, 2>1, 2>4, 3>2, 3>1, 4>3, 4>2, 1>4, 2>3. Options 3 and 4 tie for fewest first choices and are eliminated together. How many votes does option 2 have in round 2?", answer: challenge_runoff_tally([[0, 1], [0, 2], [1, 0], [1, 3], [2, 1], [2, 0], [3, 2], [3, 1], [0, 3], [1, 2]], [Bool.False, Bool.False, Bool.True, Bool.True], 1), step: "move each ballot to its highest-ranked option still in the race, then recount option 2" }
    } else if round == 4 {
        { prompt: "Approval poll with 6 options. Ballots: 1+2+3+4, 2+5, 1+3+5, 4+5+6, 1+6, 2+3+4+5+6, 3+6, 1+4. How many approvals are there in total, across all options?", answer: challenge_approvals([[0, 1, 2, 3], [1, 4], [0, 2, 4], [3, 4, 5], [0, 5], [1, 2, 3, 4, 5], [2, 5], [0, 3]]), step: "add up how many options each ballot approves" }
    } else {
        { prompt: "Ranked poll with 5 options. Ballots: 1>2, 1>3, 1>4, 1>5, 2>1, 2>3, 2>4, 3>1, 3>2, 3>5, 4>3, 4>2, 5>4, 5>3. Simulate the instant runoff to the final round. How many votes does option 3 have in that final round?", answer: challenge_runoff_tally([[0, 1], [0, 2], [0, 3], [0, 4], [1, 0], [1, 2], [1, 3], [2, 0], [2, 1], [2, 4], [3, 2], [3, 1], [4, 3], [4, 2]], [Bool.True, Bool.True, Bool.False, Bool.True, Bool.True], 2), step: "options 4 and 5 tie for fewest and go out together, then options 1 and 2 tie and go out together; count the ballots that still rank option 3" }
    }
}

challenge_answer : Model -> U64
challenge_answer = |model| (current_question(model)).answer

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = current_question(model)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(high)}; first step: ${question.step}."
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

finish_banner : I64, U64 -> Str
finish_banner = |score, set| if score >= goal_for(set) { "WIN! You reached the ${I64.to_str(goal_for(set))}-point goal!" } else { "LOSE - round 5 finished below the ${I64.to_str(goal_for(set))}-point goal." }

## Most points still earnable from this round on, assuming every
## remaining round is answered correctly from here.
max_remaining : Model -> I64
max_remaining = |model| try_points(model.challenge_tries) + streak_bonus(model.challenge_streak) + max_future(model.challenge_round, model.challenge_streak + 1)

max_future : U64, U64 -> I64
max_future = |round, streak| if round >= 5 { 0 } else { 100 + streak_bonus(streak) + max_future(round + 1, streak + 1) }

## Starting never wipes progress: a set in play cannot be restarted
## (that would refund hints and bad rounds), and retrying a finished
## set keeps the banked total and the set's difficulty, discarding
## only the unbanked score (`next` banks it instead).
start_challenge : Model -> Model
start_challenge = |model| {
    if model.challenge_active {
        fail(model, "a challenge set is already in play (round ${U64.to_str(model.challenge_round)}/5); finish it first")
    } else if model.challenge_set == 0 {
        { ..model, challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Challenge started! Reach ${I64.to_str(goal_for(1))} points in 5 rounds about a built-in poll. Round 1/5 is below; answer with answer <n>, a bare number, or the Answer buttons. ${challenge_help}" }
    } else {
        { ..model, challenge_active: Bool.True, challenge_round: 1, challenge_score: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Retrying set ${U64.to_str(model.challenge_set)} (goal ${I64.to_str(goal_for(model.challenge_set))}); banked ${I64.to_str(model.challenge_banked)} kept, unbanked ${I64.to_str(model.challenge_score)} discarded. Round 1/5 is below." }
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        { ..model, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False, last_msg: "Correct! +${I64.to_str(points)} points (score ${I64.to_str(score)}). Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, last_msg: "Correct! +${I64.to_str(points)} points. ${finish_banner(score, model.challenge_set)} Final score ${I64.to_str(score)}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = if model.challenge_tries > 0 { model.challenge_tries - 1 } else { 0 }
    answer = challenge_answer(model)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        { ..model, challenge_tries: tries, last_msg: message }
    } else if model.challenge_round < 5 {
        { ..model, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. Round ${U64.to_str(model.challenge_round + 1)}/5 is below." }
    } else {
        { ..model, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, last_msg: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. ${finish_banner(model.challenge_score, model.challenge_set)} Final score ${I64.to_str(model.challenge_score)}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set." }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, args| {
    text = List.first(args) ?? ""
    bytes = Str.to_utf8(text)
    parsed_ok = List.len(args) == 1 and !List.is_empty(bytes) and List.all(bytes, is_digit)
    value = RocText.digits_u64_or(text, 9, 999999999)
    if !model.challenge_active {
        { ..model, last_msg: "No challenge round is active. Type challenge to start." }
    } else if !parsed_ok {
        { ..model, last_msg: "Answer with a whole number, like answer 7. No try used." }
    } else if value == challenge_answer(model) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, last_msg: "No hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, last_msg: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25
        { ..model, challenge_score: score, challenge_hint_used: Bool.True, last_msg: "Hint (-25 points, score ${I64.to_str(score)}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, last_msg: "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play." }
    } else if model.challenge_set == 0 {
        { ..model, last_msg: "No finished challenge to bank. Type challenge to start." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, last_msg: "Banked ${I64.to_str(model.challenge_score)} points (banked total ${I64.to_str(banked)}). Harder set ${U64.to_str(set)}: round 1/5, goal ${I64.to_str(goal_for(set))}." }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = current_question(model)
        base = [
            "Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - goal ${I64.to_str(goal_for(model.challenge_set))}",
            question.prompt,
            "Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        goal = goal_for(model.challenge_set)
        with_final = if model.challenge_score >= goal {
            List.append(with_danger, "Goal secured: ${I64.to_str(model.challenge_score)} points already reaches the ${I64.to_str(goal)}-point goal - play on for grade.")
        } else if model.challenge_score + max_remaining(model) < goal {
            List.append(with_danger, "DANGER: the ${I64.to_str(goal)}-point goal is out of reach - play on for grade.")
        } else if model.challenge_round == 5 {
            List.append(with_danger, "DANGER: final round - you need ${I64.to_str(goal - model.challenge_score)} more points to win!")
        } else {
            with_danger
        }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score, model.challenge_set),
            "Final score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank ${I64.to_str(model.challenge_score)} points and start a harder set, or challenge to retry this set (banked total kept).",
        ]
    }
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

## ---- presentation ----

method_label : Str -> Str
method_label = |method| match method {
    "approval" => "approval (vote for every option you accept)"
    "ranked" => "ranked choice (instant runoff)"
    _ => "plurality (one vote each)"
}

status_label : Model -> Str
status_label = |model| if model.is_open "open" else "closed"

question_or_placeholder : Model -> Str
question_or_placeholder = |model| if model.question == "" "(no question yet: ask <question>)" else model.question

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    count = count_votes(model)
    items = if List.is_empty(count.lines) {
        [Ui.item_text("(no options yet: option <text>)")]
    } else {
        List.map(count.lines, |l| Ui.item_text(l))
    }
    ballots = List.len(model.ballots)
    page = List.concat(
        [
            Ui.heading(1, question_or_placeholder(model)),
            Ui.text(buttons_line(model)),
            Ui.text(hud_line(model)),
            Ui.text("Method: ${method_label(model.method)}"),
            Ui.text("Voting is ${status_label(model)}; ${U64.to_str(ballots)} ballots"),
            Ui.list("ordered", items),
            Ui.text("Result: ${count.summary}"),
        ],
        List.concat(List.map(challenge_lines(model), Ui.text), [Ui.text("Status: ${model.last_msg}")]),
    )
    root = Ui.document([
        Ui.page("Poll", page),
    ])
    ## Semantic actions mirror the Buttons row: only actions that are
    ## meaningful in the current state are offered.
    actions = if model.challenge_active {
        answers = List.map_with_index(List.repeat(0, 25), |_x, i| Ui.action("answer-${U64.to_str(i)}", "answer ${U64.to_str(i)}", "Answer ${U64.to_str(i)}"))
        hint = if model.challenge_hint_used { [] } else { [Ui.action("hint", "hint", "Hint")] }
        List.concat(answers, List.concat(hint, [Ui.action("help", "help", "Help")]))
    } else {
        challenge = if model.challenge_set == 0 {
            [Ui.action("challenge", "challenge", "Challenge")]
        } else {
            [Ui.action("next", "next", "Next"), Ui.action("challenge", "challenge", "Challenge")]
        }
        votes = if model.is_open and List.len(model.options) >= 2 {
            List.map_with_index(model.options, |_o, i| Ui.action("vote-${U64.to_str(i + 1)}", "vote ${U64.to_str(i + 1)}", "Vote ${U64.to_str(i + 1)}"))
        } else {
            []
        }
        unvote = if model.is_open and !List.is_empty(model.ballots) { [Ui.action("unvote", "unvote", "Unvote")] } else { [] }
        methods = if List.is_empty(model.ballots) {
            [
                Ui.action("method-plurality", "method plurality", "Method plurality"),
                Ui.action("method-approval", "method approval", "Method approval"),
                Ui.action("method-ranked", "method ranked", "Method ranked"),
            ]
        } else {
            []
        }
        toggle = if model.is_open { [Ui.action("close", "close", "Close")] } else { [Ui.action("reopen", "reopen", "Reopen")] }
        reset = if model.question != "" or !List.is_empty(model.options) or !List.is_empty(model.ballots) { [Ui.action("reset", "reset", "Reset")] } else { [] }
        List.concat(challenge, List.concat(votes, List.concat(unvote, List.concat(methods, List.concat(toggle, List.concat(reset, [Ui.action("help", "help", "Help")]))))))
    }
    Ui.render_json(Ui.doc("Poll", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    count = count_votes(model)
    header = "POLL ${status_label(model)} method=${model.method} ballots=${U64.to_str(List.len(model.ballots))}"
    arcade = List.concat([buttons_line(model), hud_line(model)], challenge_lines(model))
    lines = List.concat(List.concat([header, question_or_placeholder(model)], List.concat(arcade, count.lines)), [count.summary, model.last_msg])
    Line.format_lines(lines)
}

## Counts only: who voted for what stays out of the shared records.
records : Model -> Str
records = |model| {
    count = count_votes(model)
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("poll") },
            { key: "question", value: RocJson.String(model.question) },
            { key: "method", value: RocJson.String(model.method) },
            { key: "open", value: RocJson.Bool(model.is_open) },
            { key: "options", value: RocJson.from_strings(model.options) },
            { key: "ballots", value: RocJson.Number(U64.to_str(List.len(model.ballots))) },
            { key: "count", value: RocJson.from_strings(count.lines) },
            { key: "outcome", value: RocJson.String(count.outcome) },
            { key: "summary", value: RocJson.String(count.summary) },
        ]),
        "{}",
    )
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## Snapshots are byte-identical to the legacy form for a seed-0 poll
## with no challenge started; after that, additive seed and challenge_*
## keys ride along (signed scores as strings so negative hint scores
## round-trip through the digits-only JSON reader). Legacy snapshots
## without those keys restore with seed 0 and the challenge defaults.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "question", value: RocJson.String(model.question) },
        { key: "options", value: RocJson.from_strings(model.options) },
        { key: "method", value: RocJson.String(model.method) },
        { key: "open", value: RocJson.Bool(model.is_open) },
        { key: "has_owner", value: RocJson.Bool(model.has_owner) },
        { key: "owner", value: RocJson.Number(U64.to_str(model.owner)) },
        {
            key: "ballots",
            value: RocJson.Array(
                List.map(model.ballots, |b| RocJson.Object([
                    { key: "voter", value: RocJson.Number(U64.to_str(b.voter)) },
                    { key: "picks", value: RocJson.Array(List.map(b.picks, |p| RocJson.Number(U64.to_str(p)))) },
                ])),
            ),
        },
    ]
    seeded = if model.seed == 0 and model.challenge_set == 0 {
        base
    } else {
        List.append(base, { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) })
    }
    fields = if model.challenge_set == 0 {
        seeded
    } else {
        List.concat(seeded, [
            { key: "challenge_active", value: RocJson.Bool(model.challenge_active) },
            { key: "challenge_set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.String(I64.to_str(model.challenge_score)) },
            { key: "challenge_banked", value: RocJson.String(I64.to_str(model.challenge_banked)) },
            { key: "challenge_tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.challenge_hint_used) },
        ])
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

## A snapshot is taken back field by field and re-checked against the same
## limits `update` enforces; a ballot that names a missing option, repeats an
## option, or breaks the plurality rule is dropped.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        raw_options = List.keep_if(List.map(RocJson.get_array_or(doc, "options", []), as_text), |o| o != "" and Str.count_utf8_bytes(o) <= max_text)
        options = List.take_first(List.fold(raw_options, [], |acc, o| if List.any(acc, |kept| kept == o) { acc } else { List.append(acc, o) }), max_options)
        method = match Str.trim(Line.format_line(RocJson.get_string_or(doc, "method", ""))) {
            "approval" => "approval"
            "ranked" => "ranked"
            _ => "plurality"
        }
        count = List.len(options)
        raw = List.map(RocJson.get_array_or(doc, "ballots", []), |v| { voter: RocJson.get_digits_u64_or(v, "voter", 19, 0), picks: List.map(RocJson.get_array_or(v, "picks", []), as_num) })
        ballots = List.fold(raw, [], |acc, b| {
            valid = !List.is_empty(b.picks)
                and !List.any(b.picks, |p| p >= count)
                and !has_duplicate(b.picks)
                and (method != "plurality" or List.len(b.picks) == 1)
                and !List.any(acc, |a| a.voter == b.voter)
            if valid and List.len(acc) < max_ballots { List.append(acc, b) } else { acc }
        })
        raw_question = Str.trim(Line.format_line(RocJson.get_string_or(doc, "question", "")))
        question = if Str.count_utf8_bytes(raw_question) > max_text { "" } else { raw_question }
        challenge = restored_challenge(doc)
        ## A configured poll always has an owner (`setup` claims it), so a
        ## snapshot with setup but no owner is locked to its stated owner
        ## rather than left claimable; an unconfigured poll has no owner.
        configured = question != "" or !List.is_empty(options) or !List.is_empty(ballots)
        has_owner = RocJson.get_bool_or(doc, "has_owner", Bool.False) or configured
        {
            question,
            options,
            method,
            is_open: RocJson.get_bool_or(doc, "open", Bool.True),
            has_owner,
            owner: if has_owner { RocJson.get_digits_u64_or(doc, "owner", 19, 0) } else { 0 },
            ballots,
            steps: RocJson.get_digits_u64_or(doc, "steps", 19, 0),
            last_msg: "RESTORED",
            challenge_active: challenge.active,
            challenge_set: challenge.set,
            challenge_round: challenge.round,
            challenge_score: challenge.score,
            challenge_banked: challenge.banked,
            challenge_tries: challenge.tries,
            challenge_streak: challenge.streak,
            challenge_hint_used: challenge.hint_used,
            seed: RocJson.get_digits_u64_or(doc, "seed", 19, 0),
        }
    }
}

as_text : RocJson -> Str
as_text = |v| match RocJson.as_string(v) {
    Ok(text) => Str.trim(Line.format_line(text))
    Err(_) => ""
}

as_num : RocJson -> U64
as_num = |v| match RocJson.as_number(v) {
    Ok(t) => RocText.digits_u64_or(t, 19, 999)
    Err(_) => 999
}

## Most points the first `completed` rounds of a set can have scored
## (100/110/120/130/140 with the streak bonus).
max_completed_score : U64 -> I64
max_completed_score = |completed| match completed {
    0 => 0
    1 => 100
    2 => 210
    3 => 330
    4 => 460
    _ => 600
}

banked_bound : U64 -> I64
banked_bound = |sets| if sets == 0 { 0 } else { 600 + banked_bound(sets - 1) }

## Challenge state from a snapshot's challenge_* keys. Legacy snapshots
## have no such keys and restore to the inactive defaults; an invalid
## set of keys also falls back to defaults rather than rejecting the
## poll. Validation is reachable-state, not just ranges: a finished set
## is always at round 5, the streak cannot exceed the rounds completed,
## the score cannot exceed what those rounds could have earned (less a
## hint already bought this round) nor fall below a hint per round, and
## the banked total cannot exceed 600 (or below -125) per earlier set -
## so a forged snapshot cannot bank points that were never earned.
restored_challenge : RocJson -> { active : Bool, set : U64, round : U64, score : I64, banked : I64, tries : U64, streak : U64, hint_used : Bool }
restored_challenge = |doc| {
    set = RocJson.get_digits_u64_or(doc, "challenge_set", 19, 0)
    round = RocJson.get_digits_u64_or(doc, "challenge_round", 19, 0)
    score = parse_i64(RocJson.get_string_or(doc, "challenge_score", ""))
    banked = parse_i64(RocJson.get_string_or(doc, "challenge_banked", ""))
    tries = RocJson.get_digits_u64_or(doc, "challenge_tries", 19, 3)
    streak = RocJson.get_digits_u64_or(doc, "challenge_streak", 19, 0)
    active = RocJson.get_bool_or(doc, "challenge_active", Bool.False)
    hint_used = RocJson.get_bool_or(doc, "challenge_hint_used", Bool.False)
    completed = if active and round >= 1 { round - 1 } else { 5 }
    score_cap = max_completed_score(completed) - (if hint_used { 25 } else { 0 })
    score_floor = match (if active { round } else { 5 }) {
        1 => 0 - 25
        2 => 0 - 50
        3 => 0 - 75
        4 => 0 - 100
        _ => 0 - 125
    }
    valid = set >= 1 and set <= 1000 and round >= 1 and round <= 5 and tries <= 3
        and streak <= completed and score.ok and banked.ok
        and (if active { tries >= 1 } else { round == 5 and (tries == 0 or streak >= 1) and (tries > 0 or streak == 0) })
        and score.value <= score_cap and score.value >= score_floor
        and banked.value <= banked_bound(set - 1) and banked.value >= 0 - banked_bound(set - 1) / 600 * 125
    if valid {
        { active, set, round, score: score.value, banked: banked.value, tries, streak, hint_used }
    } else {
        { active: Bool.False, set: 0, round: 0, score: 0, banked: 0, tries: 3, streak: 0, hint_used: Bool.False }
    }
}

## ---- tests ----

## Participant 1 sets up a fruit poll with the given method.
fruit : Str -> List(Str)
fruit = |method| ["ask Favourite fruit?", "option Apple", "option Pear", "option Plum", "method ${method}"]

run : List({ pid : U64, line : Str }) -> Model
run = |events| List.fold(events, init(0), |acc, e| update(acc, e.pid, e.line))

as_owner : List(Str) -> List({ pid : U64, line : Str })
as_owner = |lines| List.map(lines, |l| { pid: 1, line: l })

with_votes : Str, List({ pid : U64, line : Str }) -> Model
with_votes = |method, votes| run(List.concat(as_owner(fruit(method)), votes))

ev : U64, Str -> { pid : U64, line : Str }
ev = |pid, line| { pid, line }

expect init(0).last_msg == "READY poll"
expect with_votes("plurality", []).question == "Favourite fruit?"
expect List.len(with_votes("plurality", []).options) == 3
expect count_votes(with_votes("plurality", [])).summary == "No ballots yet"

# Plurality: one vote each; a second vote replaces the first.
expect {
    m = with_votes("plurality", [ev(1, "vote 1"), ev(2, "vote 2"), ev(3, "vote 1")])
    c = count_votes(m)
    c.outcome == "winner:Apple" and c.summary == "Apple leads with 2 votes"
}
expect {
    m = with_votes("plurality", [ev(1, "vote 1"), ev(2, "vote 2"), ev(1, "vote 2")])
    List.len(m.ballots) == 2 and m.last_msg == "CHANGED 2" and count_votes(m).outcome == "winner:Pear"
}
expect with_votes("plurality", [ev(2, "vote 1 2")]).last_msg == "ERROR plurality takes exactly one option"
expect with_votes("plurality", [ev(2, "vote 4")]).last_msg == "ERROR options are numbered 1 to 3"
expect with_votes("plurality", [ev(2, "vote 0")]).last_msg == "ERROR options are numbered 1 to 3"
expect with_votes("plurality", [ev(2, "vote")]).last_msg == "ERROR name at least one option number"
expect {
    c = count_votes(with_votes("plurality", [ev(1, "vote 1"), ev(2, "vote 2")]))
    c.outcome == "tie" and c.summary == "Tie between Apple, Pear with 1 vote each"
}

# Approval: every approved option gets a vote.
expect {
    m = with_votes("approval", [ev(1, "vote 1,3"), ev(2, "vote 2 3"), ev(3, "vote 1")])
    c = count_votes(m)
    c.lines == ["1. Apple: 2", "2. Pear: 1", "3. Plum: 2"] and c.outcome == "tie"
}
expect with_votes("approval", [ev(2, "vote 1 1")]).last_msg == "ERROR an option can appear only once on a ballot"

# Ranked: Plum is eliminated in round 1 and its ballot moves to Pear.
expect {
    m = with_votes(
        "ranked",
        [ev(1, "vote 1 2 3"), ev(2, "vote 1 3 2"), ev(3, "vote 2 1 3"), ev(4, "vote 2 3 1"), ev(5, "vote 3>2>1")],
    )
    c = count_votes(m)
    c.outcome == "winner:Pear"
    and c.summary == "Pear leads in round 2 with 3 votes"
    and c.lines == ["Round 1: Apple 2, Pear 2, Plum 1; out: Plum", "Round 2: Apple 2, Pear 3"]
}
# A first-round majority ends the count at once.
expect {
    c = count_votes(with_votes("ranked", [ev(1, "vote 3"), ev(2, "vote 3 1"), ev(3, "vote 1")]))
    c.outcome == "winner:Plum" and List.len(c.lines) == 1
}
# Everyone tied for last with others still ahead: all are eliminated together.
expect {
    m = run(
        List.concat(
            as_owner(["ask Lunch?", "option A", "option B", "option C", "option D", "method ranked"]),
            [ev(1, "vote 1 2"), ev(2, "vote 1 2"), ev(3, "vote 2 1"), ev(4, "vote 2 1"), ev(5, "vote 3 1"), ev(6, "vote 4 2")],
        ),
    )
    c = count_votes(m)
    c.lines == ["Round 1: A 2, B 2, C 1, D 1; out: C, D", "Round 2: A 3, B 3"] and c.outcome == "tie"
}
# Partial rankings exhaust: a ballot whose options are all out stops counting.
expect {
    c = count_votes(with_votes("ranked", [ev(1, "vote 1"), ev(2, "vote 1"), ev(3, "vote 2"), ev(4, "vote 2"), ev(5, "vote 3")]))
    c.lines == ["Round 1: Apple 2, Pear 2, Plum 1; out: Plum", "Round 2: Apple 2, Pear 2"] and c.outcome == "tie"
}

# Ownership and the setup lock.
expect with_votes("plurality", [ev(2, "option Kiwi")]).last_msg == "ERROR only the poll owner can change the setup"
expect with_votes("plurality", [ev(2, "vote 1"), ev(1, "option Kiwi")]).last_msg == "ERROR the setup is locked once voting starts"
expect with_votes("plurality", [ev(2, "close")]).last_msg == "ERROR only the poll owner can do that"
expect {
    m = with_votes("plurality", [ev(2, "vote 1"), ev(1, "close"), ev(3, "vote 2")])
    m.last_msg == "ERROR voting is closed" and List.len(m.ballots) == 1 and count_votes(m).summary == "Apple wins with 1 vote"
}
expect with_votes("plurality", [ev(1, "close"), ev(1, "reopen"), ev(3, "vote 2")]).last_msg == "VOTED 2"
expect {
    m = with_votes("plurality", [ev(2, "vote 1"), ev(1, "close"), ev(1, "reset")])
    m.question == "Favourite fruit?" and m.options == ["Apple", "Pear", "Plum"]
        and List.is_empty(m.ballots) and m.has_owner and m.is_open
}
expect with_votes("plurality", [ev(2, "vote 1"), ev(2, "unvote")]).ballots == []
expect with_votes("plurality", [ev(2, "unvote")]).last_msg == "ERROR you have no ballot to withdraw"
expect run(as_owner(["option A", "vote 1"])).last_msg == "ERROR add at least two options first"
expect run(as_owner(["option A", "option A"])).last_msg == "ERROR that option already exists"
expect run(as_owner(["option A", "option B", "drop 1"])).options == ["B"]
expect run(as_owner(["method borda"])).last_msg == "ERROR method must be plurality, approval or ranked"
expect run(as_owner(["frobnicate"])).last_msg == "ERROR unknown command; try help"
expect {
    m = List.fold(List.map_with_index(List.repeat(0, 13), |_x, i| i), init(0), |acc, i| update(acc, 1, "option o${U64.to_str(i)}"))
    List.len(m.options) == 12 and m.last_msg == "ERROR a poll has at most 12 options"
}

# Snapshot round trip, and a tampered snapshot is cleaned on restore.
expect {
    m = with_votes("ranked", [ev(1, "vote 1 2 3"), ev(2, "vote 3 1"), ev(1, "close")])
    r = restore(snapshot(m))
    r.question == m.question and r.options == m.options and r.method == m.method and r.ballots == m.ballots and r.is_open == m.is_open and r.owner == m.owner and r.steps == m.steps
}
expect {
    tampered = "{\"options\":[\"A\",\"B\"],\"method\":\"plurality\",\"ballots\":[{\"voter\":1,\"picks\":[0]},{\"voter\":1,\"picks\":[1]},{\"voter\":2,\"picks\":[5]},{\"voter\":3,\"picks\":[0,1]}]}"
    r = restore(tampered)
    r.ballots == [{ voter: 1, picks: [0] }]
}
expect restore("{{bad").options == []
expect Str.contains(view(with_votes("plurality", [ev(2, "vote 2")])), "Pear leads with 1 vote")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect !Str.contains(records(with_votes("plurality", [ev(7, "vote 2")])), "voter")
expect Str.contains(records(with_votes("plurality", [ev(7, "vote 2")])), "\"outcome\":\"winner:Pear\"")
expect !Line.has_escape(stdio_view(run(as_owner(["ask hi \u(001b)[31mthere"]))))
expect Str.contains(stdio_view(with_votes("approval", [])), "POLL open method=approval ballots=0")

## Challenge oracle: the state-aware Buttons row and goal/score/round
## HUD are in both the view and the stdio view, with no dead Hint/Next
## buttons before a challenge starts.
expect Str.contains(view(init(0)), "Buttons: [Challenge]")
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(stdio_view(init(0)), "Buttons: [Challenge]")
    and !Str.contains(stdio_view(init(0)), "[Hint]")
    and !Str.contains(stdio_view(init(0)), "[Next]")
    and Str.contains(stdio_view(init(0)), "Goal: 300")

## Challenge oracle: set 1 played all first-try, so scoring is
## 100+110+120+130+140 with the streak bonus = 600, WIN,
## grade S in stdio, and next banks the 600 and starts the harder
## set 2. One answer is a bare number; the poll itself is untouched.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 4")
    c3 = update(c2, 1, "3")
    c4 = update(c3, 1, "answer 3")
    c5 = update(c4, 1, "answer 10")
    c6 = update(c5, 1, "answer 7")
    n1 = update(c6, 1, "next")
    c1.challenge_active and c1.challenge_round == 1
        and c2.challenge_score == 100 and c3.challenge_score == 210
        and c4.challenge_score == 330 and c5.challenge_score == 460
        and c6.challenge_score == 600 and !c6.challenge_active
        and Str.contains(stdio_view(c6), "WIN")
        and Str.contains(stdio_view(c6), "Grade: S")
        and List.is_empty(c6.ballots) and c6.question == ""
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
        and n1.challenge_score == 0 and n1.challenge_banked == 600
}

## Challenge oracle: second-try scores 60, third-try scores 30 plus the
## 10-point streak bonus, and the last try raises DANGER.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    a1 = update(w1, 1, "answer 4")
    w2 = update(a1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 3")
    w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
        and w3.challenge_tries == 1
        and Str.contains(stdio_view(w3), "DANGER")
        and Str.contains(w3.last_msg, "DANGER")
        and a2.challenge_score == 100 and a2.challenge_round == 3
}

## Challenge oracle: hint costs 25 once per round (even from zero),
## gives a range and a first step rather than the answer, and uses
## no try.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "hint")
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 4")
    h1 = update(c2, 1, "hint")
    h2 = update(h1, 1, "hint")
    a1 = update(h2, 1, "answer 3")
    s2.challenge_score == -25 and s2.challenge_hint_used
        and h1.challenge_score == 75 and h1.challenge_tries == 3
        and Str.contains(h1.last_msg, "between 0 and 6")
        and h2.challenge_score == 75
        and a1.challenge_score == 185 and a1.challenge_round == 3
}

## Challenge oracle: losing every round (3 wrong answers each) ends
## below the goal after round 5 with the LOSE banner and grade D in
## stdio; next still banks the score and starts set 2.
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
    Str.contains(stdio_view(w2), "DANGER")
        and w3.challenge_round == 2 and w3.challenge_tries == 3
        and !w15.challenge_active and w15.challenge_round == 5 and w15.challenge_score == 0
        and Str.contains(stdio_view(w15), "LOSE")
        and Str.contains(stdio_view(w15), "Grade: D")
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

## Challenge oracle: a mid-challenge snapshot encodes the challenge
## state alongside the poll and restores it; snapshots taken before a
## challenge starts carry no challenge keys, and a legacy snapshot
## restores with the challenge defaults.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 4")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 999")
    r = restore(snapshot(c4))
    legacy = restore("{\"steps\":5,\"question\":\"Lunch?\",\"options\":[\"Tacos\",\"Soup\"],\"method\":\"plurality\",\"open\":true,\"has_owner\":true,\"owner\":1,\"ballots\":[{\"voter\":2,\"picks\":[0]}]}")
    Str.contains(snapshot(c4), "\"challenge_set\":1")
        and r.challenge_active == c4.challenge_active
        and r.challenge_set == c4.challenge_set
        and r.challenge_round == c4.challenge_round
        and r.challenge_score == c4.challenge_score
        and r.challenge_banked == c4.challenge_banked
        and r.challenge_tries == c4.challenge_tries
        and r.challenge_streak == c4.challenge_streak
        and r.challenge_hint_used == c4.challenge_hint_used
        and r.steps == c4.steps
        and !Str.contains(snapshot(init(0)), "challenge_")
        and legacy.question == "Lunch?" and legacy.ballots == [{ voter: 2, picks: [0] }]
        and legacy.challenge_set == 0 and !legacy.challenge_active
}

## Button-only win: every step is a verbatim Buttons label (challenge,
## hint, answer <n>, next), the row is state-aware throughout, and the
## harder set 2 raises the goal to 350.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    a1 = update(h1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    Str.contains(stdio_view(c1), "Buttons: [Answer 0]")
        and Str.contains(stdio_view(c1), "[Answer 24] [Hint] [Help]")
        and !Str.contains(stdio_view(c1), "[Next]")
        and !Str.contains(stdio_view(h1), "[Hint]")
        and a5.challenge_score == 575 and !a5.challenge_active
        and Str.contains(stdio_view(a5), "WIN")
        and Str.contains(stdio_view(a5), "[Next] [Challenge]")
        and n1.challenge_set == 2 and n1.challenge_banked == 575
        and Str.contains(stdio_view(n1), "Goal: 350")
}

## Button-only lose: a wrong Answer button every try ends in LOSE with
## grade D, and the goal is flagged out of reach before the last round.
expect {
    c1 = update(init(0), 1, "challenge")
    w9 = List.fold(List.repeat(0, 9), c1, |acc, _x| update(acc, 1, "answer 24"))
    w15 = List.fold(List.repeat(0, 6), w9, |acc, _x| update(acc, 1, "answer 24"))
    w9.challenge_round == 4
        and Str.contains(stdio_view(w9), "out of reach")
        and !w15.challenge_active and w15.challenge_score == 0
        and Str.contains(stdio_view(w15), "LOSE")
        and Str.contains(stdio_view(w15), "Grade: D")
}

## Goal-secured feedback once the score already reaches the goal.
expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a3.challenge_score == 330 and Str.contains(stdio_view(a3), "Goal secured")
}

## No restart farming: challenge mid-set is refused with the hint debt
## intact, reset keeps the poll setup and the challenge, and retrying a
## finished set keeps the banked total and difficulty.
expect {
    m1 = with_votes("plurality", [ev(2, "vote 1"), ev(1, "challenge"), ev(1, "hint")])
    m2 = update(m1, 1, "challenge")
    m3 = update(m2, 1, "reset")
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    b1 = update(n1, 1, "answer 5")
    b2 = update(b1, 1, "answer 4")
    b3 = update(b2, 1, "answer 5")
    b4 = update(b3, 1, "answer 15")
    b5 = update(b4, 1, "answer 6")
    r1 = update(b5, 1, "challenge")
    Str.starts_with(m2.last_msg, "ERROR") and m2.challenge_score == -25 and m2.challenge_hint_used
        and List.is_empty(m3.ballots) and m3.question == "Favourite fruit?"
        and m3.options == ["Apple", "Pear", "Plum"] and m3.challenge_active and m3.challenge_score == -25
        and b5.challenge_score == 600 and !b5.challenge_active
        and r1.challenge_active and r1.challenge_set == 2 and r1.challenge_round == 1
        and r1.challenge_score == 0 and r1.challenge_banked == 600
}

## Forged snapshots cannot bank unearned points: unreachable score,
## banked, round/streak combinations fall back to challenge defaults,
## while a genuinely reachable finished set is kept. Duplicate options
## are dropped and a configured poll without an owner is locked.
expect {
    forged_score = restore("{\"challenge_active\":false,\"challenge_set\":1,\"challenge_round\":5,\"challenge_score\":\"999999\",\"challenge_banked\":\"0\",\"challenge_tries\":3,\"challenge_streak\":5,\"challenge_hint_used\":false}")
    forged_round = restore("{\"challenge_active\":false,\"challenge_set\":1,\"challenge_round\":1,\"challenge_score\":\"0\",\"challenge_banked\":\"0\",\"challenge_tries\":3,\"challenge_streak\":0,\"challenge_hint_used\":false}")
    forged_active = restore("{\"challenge_active\":true,\"challenge_set\":1,\"challenge_round\":5,\"challenge_score\":\"600\",\"challenge_banked\":\"0\",\"challenge_tries\":3,\"challenge_streak\":4,\"challenge_hint_used\":false}")
    forged_banked = restore("{\"challenge_active\":true,\"challenge_set\":2,\"challenge_round\":1,\"challenge_score\":\"0\",\"challenge_banked\":\"9999\",\"challenge_tries\":3,\"challenge_streak\":0,\"challenge_hint_used\":false}")
    legit = restore("{\"challenge_active\":false,\"challenge_set\":1,\"challenge_round\":5,\"challenge_score\":\"600\",\"challenge_banked\":\"0\",\"challenge_tries\":3,\"challenge_streak\":5,\"challenge_hint_used\":false}")
    dup = restore("{\"question\":\"Lunch?\",\"options\":[\"A\",\"A\",\"B\"],\"method\":\"plurality\",\"has_owner\":false,\"owner\":7,\"ballots\":[{\"voter\":2,\"picks\":[1]}]}")
    forged_score.challenge_set == 0 and forged_round.challenge_set == 0
        and forged_active.challenge_set == 0 and forged_banked.challenge_set == 0
        and legit.challenge_set == 1 and legit.challenge_score == 600
        and dup.options == ["A", "B"] and dup.has_owner and dup.owner == 7
}

## The seed rotates the question set and round-trips through snapshots;
## seed 3 lands back on the seed-0 questions.
expect {
    s1 = update(init(1), 1, "challenge")
    a1 = update(s1, 1, "answer 5")
    r1 = restore(snapshot(a1))
    s3 = update(init(3), 1, "challenge")
    a3 = update(s3, 1, "answer 4")
    Str.contains(stdio_view(s1), "Plurality poll with 4 options")
        and a1.challenge_score == 100
        and r1.seed == 1 and r1.challenge_round == 2 and r1.challenge_score == 100
        and Str.contains(snapshot(init(1)), "\"seed\":1")
        and !Str.contains(snapshot(init(0)), "\"seed\"")
        and a3.challenge_score == 100
}

## No silent invalid input: empty commands, stray arguments and junk in
## a ballot are all refused with a notice and change nothing.
expect {
    m1 = with_votes("plurality", [])
    e1 = update(m1, 1, "")
    e2 = update(m1, 1, "close now")
    e3 = update(m1, 2, "vote 1x")
    e4 = update(m1, 1, "drop 1 2")
    c1 = update(init(0), 1, "challenge")
    e5 = update(c1, 1, "hint now")
    e6 = update(init(0), 1, "challenge now")
    Str.starts_with(e1.last_msg, "ERROR")
        and Str.starts_with(e2.last_msg, "ERROR") and e2.is_open
        and Str.starts_with(e3.last_msg, "ERROR") and List.is_empty(e3.ballots)
        and Str.starts_with(e4.last_msg, "ERROR") and List.len(e4.options) == 3
        and Str.starts_with(e5.last_msg, "ERROR") and e5.challenge_score == 0 and !e5.challenge_hint_used
        and Str.starts_with(e6.last_msg, "ERROR") and !e6.challenge_active
}

## Poll buttons are state-aware and drive the same commands: method and
## vote buttons before ballots, unvote after, reopen once closed.
expect {
    m1 = with_votes("plurality", [])
    m2 = update(m1, 1, "method ranked")
    m3 = update(m2, 2, "vote 2")
    m4 = update(m3, 1, "close")
    Str.contains(stdio_view(m1), "[Vote 1]")
        and Str.contains(stdio_view(m1), "[Vote 3]")
        and Str.contains(stdio_view(m1), "[Method ranked]")
        and Str.contains(stdio_view(m1), "[Close]")
        and !Str.contains(stdio_view(m1), "[Unvote]")
        and !Str.contains(stdio_view(m1), "[Reopen]")
        and m2.method == "ranked" and List.len(m3.ballots) == 1
        and !Str.contains(stdio_view(m3), "[Method ranked]")
        and Str.contains(stdio_view(m3), "[Unvote]")
        and Str.contains(stdio_view(m4), "[Reopen]")
        and !Str.contains(stdio_view(m4), "[Vote 1]")
}

expect {
    m1 = with_votes("plurality", [ev(2, "vote 1"), ev(1, "challenge"), ev(1, "hint")])
    m2 = update(m1, 1, "challenge")
    Str.starts_with(m2.last_msg, "ERROR")
}

expect {
    m1 = with_votes("plurality", [ev(2, "vote 1"), ev(1, "challenge"), ev(1, "hint")])
    m2 = update(m1, 1, "challenge")
    m2.challenge_score == -25 and m2.challenge_hint_used
}

expect {
    m1 = with_votes("plurality", [ev(2, "vote 1"), ev(1, "challenge"), ev(1, "hint")])
    m2 = update(m1, 1, "challenge")
    m3 = update(m2, 1, "reset")
    List.is_empty(m3.ballots) and m3.question == "Favourite fruit?" and m3.options == ["Apple", "Pear", "Plum"]
}

expect {
    m1 = with_votes("plurality", [ev(2, "vote 1"), ev(1, "challenge"), ev(1, "hint")])
    m2 = update(m1, 1, "challenge")
    m3 = update(m2, 1, "reset")
    m3.challenge_active and m3.challenge_score == -25
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    b1 = update(n1, 1, "answer 5")
    b2 = update(b1, 1, "answer 4")
    b3 = update(b2, 1, "answer 5")
    b4 = update(b3, 1, "answer 15")
    b5 = update(b4, 1, "answer 6")
    b5.challenge_score == 600 and !b5.challenge_active
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    b1 = update(n1, 1, "answer 5")
    b2 = update(b1, 1, "answer 4")
    b3 = update(b2, 1, "answer 5")
    b4 = update(b3, 1, "answer 15")
    b5 = update(b4, 1, "answer 6")
    r1 = update(b5, 1, "challenge")
    r1.challenge_active and r1.challenge_set == 2 and r1.challenge_round == 1 and r1.challenge_score == 0 and r1.challenge_banked == 600
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    a5.challenge_score == 550
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    a5.challenge_score == 500
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    !a5.challenge_active
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    n1.challenge_set == 2 and n1.challenge_banked == 550
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    b1 = update(n1, 1, "answer 5")
    b2 = update(b1, 1, "answer 4")
    b3 = update(b2, 1, "answer 5")
    b4 = update(b3, 1, "answer 15")
    b5 = update(b4, 1, "answer 6")
    b5.challenge_score == 550
}

expect {
    c1 = update(init(0), 1, "challenge")
    a1 = update(c1, 1, "answer 4")
    a2 = update(a1, 1, "answer 3")
    a3 = update(a2, 1, "answer 3")
    a4 = update(a3, 1, "answer 10")
    a5 = update(a4, 1, "answer 7")
    n1 = update(a5, 1, "next")
    b1 = update(n1, 1, "answer 5")
    b2 = update(b1, 1, "answer 4")
    b3 = update(b2, 1, "answer 5")
    b4 = update(b3, 1, "answer 15")
    b5 = update(b4, 1, "answer 6")
    b5.challenge_active
}
