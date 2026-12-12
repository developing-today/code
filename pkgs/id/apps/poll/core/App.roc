import lib.Ui
import lib.Line
import lib.RocJson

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
## - `reset`                  start a new, empty poll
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
}

max_options : U64
max_options = 12

max_text : U64
max_text = 80

max_ballots : U64
max_ballots = 256

help_text : Str
help_text = "HELP ask <question> | option <text> | drop <n> | method plurality|approval|ranked | vote <n ...> | unvote | close | reopen | reset"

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
init = |_seed| {
    question: "",
    options: [],
    method: "plurality",
    is_open: Bool.True,
    has_owner: Bool.False,
    owner: 0,
    ballots: [],
    steps: 0,
    last_msg: "READY poll",
}

update : Model, U64, Str -> Model
update = |model, pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    cmd = Line.parse_line(line)
    next = match cmd.command {
        "" => model
        "help" => { ..model, last_msg: help_text }
        "ask" => setup(model, pid, |m| set_question(m, Str.trim(rest_after_command(line))))
        "option" => setup(model, pid, |m| add_option(m, Str.trim(rest_after_command(line))))
        "drop" => setup(model, pid, |m| drop_option(m, first_number(rest_after_command(line))))
        "method" => setup(model, pid, |m| set_method(m, cmd.args))
        "vote" => cast(model, pid, parse_numbers(rest_after_command(line)))
        "unvote" => withdraw(model, pid)
        "close" => owner_only(model, pid, |m| if m.is_open { { ..m, is_open: Bool.False, last_msg: "CLOSED" } } else { fail(m, "already closed") })
        "reopen" => owner_only(model, pid, |m| if m.is_open { fail(m, "already open") } else { { ..m, is_open: Bool.True, last_msg: "REOPENED" } })
        "reset" => owner_only(model, pid, |m| reset_poll(m))
        _ => fail(model, "unknown command; try help")
    }
    if cmd.command == "" { next } else { bump(next) }
}

reset_poll : Model -> Model
reset_poll = |model| {
    fresh = init(0)
    { ..fresh, steps: model.steps, last_msg: "RESET" }
}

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
    if stop >= len { "" } else { Str.from_utf8_lossy(List.sublist(bytes, { start: stop + 1, len: len - stop - 1 })) }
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
    root = Ui.document([
        Ui.page("Poll", [
            Ui.heading(1, question_or_placeholder(model)),
            Ui.text("Method: ${method_label(model.method)}"),
            Ui.text("Voting is ${status_label(model)}; ${U64.to_str(ballots)} ballots"),
            Ui.list("ordered", items),
            Ui.text("Result: ${count.summary}"),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Poll", root, [
            Ui.action("vote", "vote 1", "Vote for option 1 (ranked: vote 2 1 3)"),
            Ui.action("unvote", "unvote", "Withdraw your ballot"),
            Ui.action("close", "close", "Close voting (owner)"),
            Ui.action("reopen", "reopen", "Reopen voting (owner)"),
            Ui.action("help", "help", "List the commands"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    count = count_votes(model)
    header = "POLL ${status_label(model)} method=${model.method} ballots=${U64.to_str(List.len(model.ballots))}"
    lines = List.concat(List.concat([header, question_or_placeholder(model)], count.lines), [count.summary, model.last_msg])
    Line.format_lines(lines)
}

## Counts only: who voted for what stays out of the shared records.
records : Model -> Str
records = |model| {
    count = count_votes(model)
    encode_or_empty(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("poll") },
            { key: "question", value: RocJson.String(model.question) },
            { key: "method", value: RocJson.String(model.method) },
            { key: "open", value: RocJson.Bool(model.is_open) },
            { key: "options", value: RocJson.Array(List.map(model.options, |o| RocJson.String(o))) },
            { key: "ballots", value: RocJson.Number(U64.to_str(List.len(model.ballots))) },
            { key: "count", value: RocJson.Array(List.map(count.lines, |l| RocJson.String(l))) },
            { key: "outcome", value: RocJson.String(count.outcome) },
            { key: "summary", value: RocJson.String(count.summary) },
        ]),
    )
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "question", value: RocJson.String(model.question) },
        { key: "options", value: RocJson.Array(List.map(model.options, |o| RocJson.String(o))) },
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
    ]),
)

## A snapshot is taken back field by field and re-checked against the same
## limits `update` enforces; a ballot that names a missing option, repeats an
## option, or breaks the plurality rule is dropped.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        options = List.take_first(List.keep_if(List.map(array_field(doc, "options"), as_text), |o| o != "" and Str.count_utf8_bytes(o) <= max_text), max_options)
        method = match str_field(doc, "method") {
            "approval" => "approval"
            "ranked" => "ranked"
            _ => "plurality"
        }
        count = List.len(options)
        raw = List.map(array_field(doc, "ballots"), |v| { voter: num_field(v, "voter"), picks: List.map(array_field(v, "picks"), as_num) })
        ballots = List.fold(raw, [], |acc, b| {
            valid = !List.is_empty(b.picks)
                and !List.any(b.picks, |p| p >= count)
                and !has_duplicate(b.picks)
                and (method != "plurality" or List.len(b.picks) == 1)
                and !List.any(acc, |a| a.voter == b.voter)
            if valid and List.len(acc) < max_ballots { List.append(acc, b) } else { acc }
        })
        question = str_field(doc, "question")
        {
            question: if Str.count_utf8_bytes(question) > max_text { "" } else { question },
            options,
            method,
            is_open: bool_field(doc, "open", Bool.True),
            has_owner: bool_field(doc, "has_owner", Bool.False),
            owner: num_field(doc, "owner"),
            ballots,
            steps: num_field(doc, "steps"),
            last_msg: "RESTORED",
        }
    }
}

array_field : RocJson, Str -> List(RocJson)
array_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

as_text : RocJson -> Str
as_text = |v| match RocJson.as_string(v) {
    Ok(text) => Str.trim(Line.format_line(text))
    Err(_) => ""
}

as_num : RocJson -> U64
as_num = |v| match RocJson.as_number(v) {
    Ok(t) => U64.from_str(t) ?? 999
    Err(_) => 999
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => as_text(v)
    Err(_) => ""
}

num_field : RocJson, Str -> U64
num_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(t) => U64.from_str(t) ?? 0
        Err(_) => 0
    }
    Err(_) => 0
}

bool_field : RocJson, Str, Bool -> Bool
bool_field = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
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
    m = with_votes("plurality", [ev(2, "vote 1"), ev(1, "reset")])
    m.question == "" and List.is_empty(m.ballots) and !m.has_owner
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
