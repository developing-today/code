import primitives.Primitives
import transclude.Transclude
import lib.Ui
import lib.Line
import lib.RocJson
import graph.Graph
import lib.RocList
import hash.Blake3

## paste-vault: a content-addressed paste vault (everyday utility suite, #21554).
##
## A paste is named by the BLAKE3 of its text, so the same text always
## gets the same id, on every device, and a stored paste can be checked
## against its own name. Titles are labels beside the text and are not
## part of the name. Pasting text that is already stored adds nothing and
## answers with the existing id.
##
## Several participants can share one board. Each has their own draft
## while typing, and only the author of a paste can retitle or delete it.
##
## The app is pure (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface):
## - `paste [title]` starts a paste. Every following line is text until a
##   line holding only `.`, which saves it; `.cancel` throws the draft
##   away. To store a line that is only a dot, type `..` (a leading dot is
##   removed from any line that starts with two).
## - `show <id>`, `raw <id>`: an id is at least 4 leading hex digits of the
##   hash, with or without `blake3:` in front, as long as it is unique
## - `list`, `find <text>`
## - `verify <id>`: hash the stored text again and compare with its name
## - `title <id> <text>`, `delete <id>`: the author's own pastes only
## - `challenge`: arcade mode, 6 rounds of exact maths from the limits
##   above; `answer <n>` or a bare number, `hint` (score cost), `next`
##   after a cleared round / a win (replay) / a loss (retry),
##   `challenge off` (or `quit`) leaves. The board is locked mid-run
##   and preserved untouched.

Paste : {
    hash : Str,
    title : Str,
    author : U64,
    text : Str,
    lines : U64,
    bytes : U64,
}

Draft : { pid : U64, title : Str, lines : List(Str), bytes : U64 }

TtlEntry : { hash : Str, secs : U64 }

Model : {
    pastes : List(Paste),
    drafts : List(Draft),
    selected : Str,
    steps : U64,
    last_msg : Str,
    pins : List(Str),
    ttls : List(TtlEntry),
    ch_phase : U64,
    ch_round : U64,
    ch_tries : U64,
    ch_lives : U64,
    ch_score : U64,
    ch_streak : U64,
    ch_level : U64,
    ch_hints : U64,
    ch_hint_used : Bool,
}

max_pastes : U64
max_pastes = 200

max_paste_lines : U64
max_paste_lines = 400

max_paste_bytes : U64
max_paste_bytes = 32768

max_total_bytes : U64
max_total_bytes = 262144

max_title : U64
max_title = 80

min_id : U64
min_id = 4

short_len : U64
short_len = 12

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
init = |_seed| { pastes: [], drafts: [], selected: "", steps: 0, last_msg: "READY paste-vault", pins: [], ttls: [], ch_phase: 0, ch_round: 0, ch_tries: 0, ch_lives: 0, ch_score: 0, ch_streak: 0, ch_level: 1, ch_hints: 0, ch_hint_used: Bool.False }

## ---- update ----------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, raw_ev| {
    line = Line.format_line(raw_ev)
    if ch_locked(model) {
        command(model, pid, Str.trim(line))
    } else {
        match draft_of(model.drafts, pid) {
            Ok(d) => draft_line(model, pid, d, line)
            Err(_) => command(model, pid, Str.trim(line))
        }
    }
}

help_text : Str
help_text = "Commands: paste [title] (end with ., cancel with .cancel) | show <id> | raw <id> | list | find <text> | verify <id> | title <id> <text> | delete <id> | diff <id1> <id2> | pin <id> | unpin <id> | ttl <id> <secs> | reset | clear | help"

command : Model, U64, Str -> Model
command = |model, pid, line| {
    cmd = Line.parse_line(line)
    arg0 = List.get(cmd.args, 0) ?? ""
    arg1 = List.get(cmd.args, 1) ?? ""
    if ch_locked(model) and !(ch_allowed(cmd.command)) {
        say(model, "LOCKED challenge in progress; answer, hint, next, help or challenge off")
    } else {
        match cmd.command {
            "" => model
            "paste" => start(model, pid, clip_bytes(rest_after(line, 1), max_title))
            "show" => show(model, arg0)
            "raw" => raw(model, arg0)
            "list" => say(model, list_text(model.pastes))
            "find" => find(model, rest_after(line, 1))
            "verify" => verify(model, arg0)
            "title" => retitle(model, pid, arg0, clip_bytes(rest_after(line, 2), max_title))
            "delete" => delete(model, pid, arg0)
            "diff" => diff_pastes(model, arg0, arg1)
            "pin" => pin_paste(model, arg0, Bool.True)
            "unpin" => pin_paste(model, arg0, Bool.False)
            "ttl" => set_ttl(model, pid, arg0, arg1)
            "help" | "usage" => say(model, if model.ch_phase == 0 { help_text } else { ch_help_text })
            "challenge" => ch_command(model, arg0)
            "answer" => ch_answer(model, arg0)
            "hint" => ch_hint(model)
            "next" => ch_next(model)
            "quit" => ch_command(model, "off")
            "reset" | "clear" => init(0)
            _ => match U64.from_str(line) {
                Ok(_) if model.ch_phase != 0 => ch_answer(model, line)
                _ => say(model, "ERROR unknown command ${cmd.command}")
            }
        }
    }
}

next_step : U64 -> U64
next_step = |n| if n < 18446744073709551615 { n + 1 } else { n }

say : Model, Str -> Model
say = |model, msg| {
    ..model,
    steps: next_step(model.steps),
    last_msg: msg,
}

with_drafts : Model, List(Draft), Str -> Model
with_drafts = |model, drafts, msg| {
    ..model,
    drafts,
    steps: next_step(model.steps),
    last_msg: msg,
}

with_pastes : Model, List(Paste), List(Draft), Str, Str -> Model
with_pastes = |model, pastes, drafts, selected, msg| {
    ..model,
    pastes,
    drafts,
    selected,
    steps: next_step(model.steps),
    last_msg: msg,
}

start : Model, U64, Str -> Model
start = |model, pid, title| {
    draft = { pid, title, lines: [], bytes: 0 }
    with_drafts(model, List.append(model.drafts, draft), "PASTE type the text; a line with only . saves it, .cancel stops")
}

draft_line : Model, U64, Draft, Str -> Model
draft_line = |model, pid, d, line| {
    others = List.keep_if(model.drafts, |x| x.pid != pid)
    if line == "." {
        commit(model, pid, d, others)
    } else if Str.trim(line) == ".cancel" {
        with_drafts(model, others, "CANCELLED the paste")
    } else {
        text = if starts_with(line, "..") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(line), 1)) } else { line }
        size = List.len(Str.to_utf8(text)) + 1
        if List.len(d.lines) >= max_paste_lines or d.bytes + size > max_paste_bytes + 1 {
            with_drafts(model, others, "ERROR the paste is too long (400 lines or 32768 bytes); nothing saved")
        } else {
            next = { pid, title: d.title, lines: List.append(d.lines, text), bytes: d.bytes + size }
            with_drafts(model, List.append(others, next), "PASTE ${List.len(next.lines).to_str()} lines")
        }
    }
}

commit : Model, U64, Draft, List(Draft) -> Model
commit = |model, pid, d, others| {
    if List.is_empty(d.lines) {
        with_drafts(model, others, "ERROR an empty paste is not saved")
    } else {
        text = Str.join_with(d.lines, "\n")
        hash = Blake3.hash_bytes(Str.to_utf8(text))
        match by_hash(model.pastes, hash) {
            Ok(p) => with_pastes(model, model.pastes, others, p.hash, "EXISTS ${short(p.hash)} has the same text; nothing new stored")
            Err(_) => {
                bytes = List.len(Str.to_utf8(text))
                if List.len(model.pastes) >= max_pastes {
                    with_drafts(model, others, "ERROR the board is full (200 pastes)")
                } else if total_bytes(model.pastes) + bytes > max_total_bytes {
                    with_drafts(model, others, "ERROR the board is full (256 KiB of text)")
                } else {
                    paste = { hash, title: d.title, author: pid, text, lines: List.len(d.lines), bytes }
                    with_pastes(model, List.append(model.pastes, paste), others, hash, "SAVED ${short(hash)} ${paste.lines.to_str()} lines ${bytes.to_str()} bytes")
                }
            }
        }
    }
}

show : Model, Str -> Model
show = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => with_pastes(model, model.pastes, model.drafts, p.hash, Str.join_with(detail_lines(p), "\n"))
}

detail_lines : Paste -> List(Str)
detail_lines = |p| List.concat(
    [
        "PASTE ${short(p.hash)} ${title_or_untitled(p.title)}",
        "blake3:${p.hash}",
        "${p.lines.to_str()} lines, ${p.bytes.to_str()} bytes, by participant ${p.author.to_str()}",
        "---",
    ],
    Str.split_on(p.text, "\n"),
)

raw : Model, Str -> Model
raw = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => with_pastes(model, model.pastes, model.drafts, p.hash, p.text)
}

list_text : List(Paste) -> Str
list_text = |pastes| {
    if List.is_empty(pastes) {
        "LIST (empty)"
    } else {
        header = "LIST ${List.len(pastes).to_str()} pastes"
        Str.join_with(List.concat([header], List.map(pastes, summary)), "\n")
    }
}

summary : Paste -> Str
summary = |p| "${short(p.hash)} ${p.lines.to_str()}L ${title_or_untitled(p.title)}"

find : Model, Str -> Model
find = |model, text| {
    needle = lower(Str.trim(text))
    if needle == "" {
        say(model, "ERROR usage: find <text>")
    } else {
        hits = List.keep_if(model.pastes, |p| Str.contains(lower(p.title), needle) or Str.contains(lower(p.text), needle))
        if List.is_empty(hits) {
            say(model, "FOUND nothing for ${needle}")
        } else {
            say(model, Str.join_with(List.concat(["FOUND ${List.len(hits).to_str()}"], List.map(hits, summary)), "\n"))
        }
    }
}

verify : Model, Str -> Model
verify = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if Blake3.hash_bytes(Str.to_utf8(p.text)) == p.hash {
            say(model, "VERIFIED ${short(p.hash)} matches its blake3")
        } else {
            say(model, "MISMATCH ${short(p.hash)} no longer matches its blake3")
        }
    }
}

retitle : Model, U64, Str, Str -> Model
retitle = |model, pid, raw_id, title| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can retitle ${short(p.hash)}")
        } else {
            changed = { hash: p.hash, title, author: p.author, text: p.text, lines: p.lines, bytes: p.bytes }
            pastes = List.map(model.pastes, |x| if x.hash == p.hash { changed } else { x })
            msg = if title == "" { "UNTITLED ${short(p.hash)}" } else { "TITLED ${short(p.hash)} ${title}" }
            with_pastes(model, pastes, model.drafts, p.hash, msg)
        }
    }
}

delete : Model, U64, Str -> Model
delete = |model, pid, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can delete ${short(p.hash)}")
        } else {
            selected = if model.selected == p.hash { "" } else { model.selected }
            next = {
                ..model,
                pins: List.keep_if(model.pins, |h| h != p.hash),
                ttls: List.keep_if(model.ttls, |t| t.hash != p.hash),
            }
            with_pastes(next, List.keep_if(model.pastes, |x| x.hash != p.hash), model.drafts, selected, "DELETED ${short(p.hash)}")
        }
    }
}

pin_paste : Model, Str, Bool -> Model
pin_paste = |model, raw_id, should_pin| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if should_pin {
            pins = if List.any(model.pins, |h| h == p.hash) { model.pins } else { List.append(model.pins, p.hash) }
            { ..model, pins, selected: p.hash, steps: next_step(model.steps), last_msg: "PINNED ${short(p.hash)}" }
        } else {
            pins = List.keep_if(model.pins, |h| h != p.hash)
            { ..model, pins, selected: p.hash, steps: next_step(model.steps), last_msg: "UNPINNED ${short(p.hash)}" }
        }
    }
}

set_ttl : Model, U64, Str, Str -> Model
set_ttl = |model, pid, raw_id, secs_str| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can set ttl on ${short(p.hash)}")
        } else {
            match U64.from_str(secs_str) {
                Err(_) => say(model, "ERROR usage: ttl <id> <seconds> (0 clears, max 31536000)")
                Ok(secs) if secs > 31536000 => say(model, "ERROR ttl must be between 0 and 31536000 seconds")
                Ok(0) => {
                    ttls = List.keep_if(model.ttls, |t| t.hash != p.hash)
                    { ..model, ttls, selected: p.hash, steps: next_step(model.steps), last_msg: "TTL cleared for ${short(p.hash)}" }
                }
                Ok(secs) => {
                    others = List.keep_if(model.ttls, |t| t.hash != p.hash)
                    ttls = List.append(others, { hash: p.hash, secs })
                    { ..model, ttls, selected: p.hash, steps: next_step(model.steps), last_msg: "TTL ${short(p.hash)} ${secs.to_str()}s" }
                }
            }
        }
    }
}

diff_pastes : Model, Str, Str -> Model
diff_pastes = |model, raw_a, raw_b| {
    if raw_a == "" or raw_b == "" {
        say(model, "ERROR usage: diff <id1> <id2>")
    } else {
        match resolve(model.pastes, raw_a) {
            Err(msg) => say(model, msg)
            Ok(pa) => match resolve(model.pastes, raw_b) {
                Err(msg) => say(model, msg)
                Ok(pb) => {
                    la = Str.split_on(pa.text, "\n")
                    lb = Str.split_on(pb.text, "\n")
                    res = diff_lines_loop(la, lb, 0, 0, { out: [], same: 0, del: 0, add: 0 })
                    hdr = "DIFF ${short(pa.hash)} ${short(pb.hash)} (${res.same.to_str()} same, -${res.del.to_str()}, +${res.add.to_str()})"
                    say(model, Str.join_with(List.prepend(List.take_first(res.out, 200), hdr), "\n"))
                }
            }
        }
    }
}

diff_lines_loop : List(Str), List(Str), U64, U64, { out : List(Str), same : U64, del : U64, add : U64 } -> { out : List(Str), same : U64, del : U64, add : U64 }
diff_lines_loop = |la, lb, ia, ib, acc| {
    if List.len(acc.out) >= 200 {
        acc
    } else {
        match (List.get(la, ia), List.get(lb, ib)) {
            (Err(_), Err(_)) => acc
            (Ok(a), Err(_)) => diff_lines_loop(la, lb, ia + 1, ib, { ..acc, out: List.append(acc.out, "- ${a}"), del: acc.del + 1 })
            (Err(_), Ok(b)) => diff_lines_loop(la, lb, ia, ib + 1, { ..acc, out: List.append(acc.out, "+ ${b}"), add: acc.add + 1 })
            (Ok(a), Ok(b)) if a == b => diff_lines_loop(la, lb, ia + 1, ib + 1, { ..acc, out: List.append(acc.out, "  ${a}"), same: acc.same + 1 })
            (Ok(a), Ok(b)) => {
                next_a_matches_b = List.get(la, ia + 1) == Ok(b)
                next_b_matches_a = List.get(lb, ib + 1) == Ok(a)
                if next_a_matches_b and !next_b_matches_a {
                    diff_lines_loop(la, lb, ia + 1, ib, { ..acc, out: List.append(acc.out, "- ${a}"), del: acc.del + 1 })
                } else if next_b_matches_a and !next_a_matches_b {
                    diff_lines_loop(la, lb, ia, ib + 1, { ..acc, out: List.append(acc.out, "+ ${b}"), add: acc.add + 1 })
                } else {
                    both = List.append(List.append(acc.out, "- ${a}"), "+ ${b}")
                    diff_lines_loop(la, lb, ia + 1, ib + 1, { ..acc, out: both, del: acc.del + 1, add: acc.add + 1 })
                }
            }
        }
    }
}

## ---- arcade challenge -------------------------------------------------------
## Phases: 0 off, 1 playing a round, 2 round cleared (awaiting next),
## 3 run won, 4 run lost. 6 rounds, 3 tries per round, 3 lives: running
## out of tries costs a life and retries the round; out of lives loses.
## Every answer is computed here from the app's own limits, and each
## prompt states its inputs, so the exact answer is always derivable.

ch_rounds : U64
ch_rounds = 6

ch_help_text : Str
ch_help_text = "Challenge: answer <n> (or a bare number) | hint (costs score) |\nnext | challenge off | help. Board locked mid-run."

ch_locked : Model -> Bool
ch_locked = |model| model.ch_phase == 1 or model.ch_phase == 2

ch_allowed : Str -> Bool
ch_allowed = |cmd| match cmd {
    "challenge" | "answer" | "hint" | "next" | "help" | "usage" | "quit" | "" => Bool.True
    _ => match U64.from_str(cmd) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

## Exact division by repeated subtraction (quotients here are tiny).
ch_div : U64, U64 -> U64
ch_div = |n, d| if d == 0 or n < d { 0 } else { 1 + ch_div(n - d, d) }

ch_pow : U64, U64 -> U64
ch_pow = |base, exp| if exp == 0 { 1 } else { base * ch_pow(base, exp - 1) }

ch_answer_of : U64 -> U64
ch_answer_of = |round| match round {
    1 => min_id * 4
    2 => ch_div(256, 4)
    3 => ch_div(max_total_bytes, max_paste_bytes)
    4 => max_pastes * max_paste_lines
    5 => ch_pow(16, min_id)
    _ => ch_pow(16, short_len - min_id)
}

ch_prompt : U64 -> Str
ch_prompt = |round| match round {
    1 => "Round 1/6: a paste id needs at least ${min_id.to_str()} hex digits and each hex\ndigit holds 4 bits. How many bits is that?"
    2 => "Round 2/6: a blake3 name is 256 bits and each hex digit holds 4 bits.\nHow many hex digits in the full name?"
    3 => "Round 3/6: the board holds ${max_total_bytes.to_str()} bytes of text and one paste\nmay use ${max_paste_bytes.to_str()} bytes. How many full-size pastes fit?"
    4 => "Round 4/6: ignoring the byte cap, ${max_pastes.to_str()} pastes of ${max_paste_lines.to_str()} lines each\nhold how many lines in all?"
    5 => "Round 5/6: each hex digit has 16 values. How many different\n${min_id.to_str()}-digit id prefixes are there?"
    _ => "Round 6/6: how many times larger is the ${short_len.to_str()}-digit short-id space\nthan the ${min_id.to_str()}-digit prefix space?"
}

ch_hint_text : U64 -> Str
ch_hint_text = |round| match round {
    1 => "HINT multiply the digit count by 4"
    2 => "HINT divide 256 by 4"
    3 => "HINT divide the board byte cap by the per-paste byte cap"
    4 => "HINT multiply pastes by lines per paste"
    5 => "HINT 16 to the power of the prefix length"
    _ => "HINT 16^(short length - prefix length), i.e. 2^32"
}

ch_hud : Model -> Str
ch_hud = |model| {
    danger = if model.ch_phase == 1 and (model.ch_lives <= 1 or model.ch_tries <= 1) { " DANGER" } else { "" }
    "CHALLENGE Lv${model.ch_level.to_str()} R${model.ch_round.to_str()}/6 Score ${model.ch_score.to_str()} Lives ${model.ch_lives.to_str()} Tries ${model.ch_tries.to_str()} Streak ${model.ch_streak.to_str()}${danger}"
}

ch_start : Model, U64 -> Model
ch_start = |model, level| {
    next = { ..model, ch_phase: 1, ch_round: 1, ch_tries: 3, ch_lives: 3, ch_score: 0, ch_streak: 0, ch_level: level, ch_hints: 0, ch_hint_used: Bool.False }
    say(next, "CHALLENGE START level ${level.to_str()}: 6 rounds, 3 tries each, 3 lives\n${ch_prompt(1)}")
}

ch_command : Model, Str -> Model
ch_command = |model, arg| {
    if arg == "off" or arg == "quit" {
        if model.ch_phase == 0 {
            say(model, "CHALLENGE already off")
        } else {
            off = { ..model, ch_phase: 0, ch_round: 0, ch_tries: 0, ch_lives: 0, ch_score: 0, ch_streak: 0, ch_level: 1, ch_hints: 0, ch_hint_used: Bool.False }
            say(off, "CHALLENGE OFF board preserved (${List.len(model.pastes).to_str()} pastes)")
        }
    } else if arg != "" {
        say(model, "ERROR usage: challenge, or challenge off")
    } else if ch_locked(model) {
        say(model, "CHALLENGE already running; challenge off to leave")
    } else {
        ch_start(model, 1)
    }
}

ch_grade : Model -> Str
ch_grade = |model| {
    if model.ch_score >= 2450 * model.ch_level { "S" }
    else if model.ch_score >= 1900 * model.ch_level { "A" }
    else if model.ch_score >= 1300 * model.ch_level { "B" }
    else { "C" }
}

ch_answer : Model, Str -> Model
ch_answer = |model, answer_text| {
    if model.ch_phase == 0 {
        say(model, "ERROR no challenge running; type challenge")
    } else if model.ch_phase != 1 {
        say(model, "ERROR no round in play; type next, or challenge off")
    } else {
        match U64.from_str(Str.trim(answer_text)) {
        Err(_) => say(model, "ERROR usage: answer <number> (no try used)")
        Ok(guess) => {
            want = ch_answer_of(model.ch_round)
            if guess == want {
                gained = (100 * model.ch_round + 25 * (model.ch_tries - 1) + 10 * model.ch_streak) * model.ch_level
                scored = { ..model, ch_score: model.ch_score + gained, ch_streak: model.ch_streak + 1 }
                if model.ch_round >= ch_rounds {
                    won = { ..scored, ch_phase: 3 }
                    say(won, "WINNER! +${gained.to_str()} points\nCHALLENGE WON score ${won.ch_score.to_str()} grade ${ch_grade(won)} lives ${won.ch_lives.to_str()} hints ${won.ch_hints.to_str()}\nType next for a replay, challenge to restart,\nchallenge off to leave")
                } else {
                    cleared = { ..scored, ch_phase: 2 }
                    say(cleared, "CORRECT ${want.to_str()}! +${gained.to_str()} points, streak ${cleared.ch_streak.to_str()}\nRound ${model.ch_round.to_str()}/6 cleared; type next for round ${(model.ch_round + 1).to_str()}")
                }
            } else {
                dir = if guess > want { "TOO HIGH" } else { "TOO LOW" }
                if model.ch_tries > 1 {
                    left = { ..model, ch_tries: model.ch_tries - 1, ch_streak: 0 }
                    danger = if left.ch_tries <= 1 or left.ch_lives <= 1 { " DANGER" } else { "" }
                    say(left, "${dir} ${guess.to_str()}; ${left.ch_tries.to_str()} tries left${danger}")
                } else if model.ch_lives > 1 {
                    retry = { ..model, ch_lives: model.ch_lives - 1, ch_tries: 3, ch_streak: 0 }
                    danger = if retry.ch_lives <= 1 { " DANGER last life" } else { "" }
                    say(retry, "${dir} ${guess.to_str()}; out of tries, LIFE LOST, ${retry.ch_lives.to_str()} lives left${danger}\n${ch_prompt(model.ch_round)}")
                } else {
                    lost = { ..model, ch_phase: 4, ch_lives: 0, ch_tries: 0, ch_streak: 0 }
                    say(lost, "${dir} ${guess.to_str()}; out of tries and lives\nGAME OVER round ${model.ch_round.to_str()}/6, the answer was ${want.to_str()}, score ${model.ch_score.to_str()}\nType next to retry, challenge off to leave")
                }
            }
        }
        }
    }
}

ch_hint : Model -> Model
ch_hint = |model| {
    if model.ch_phase != 1 {
        say(model, "ERROR hint needs a round in play")
    } else if model.ch_hint_used {
        say(model, "${ch_hint_text(model.ch_round)} (already paid for)")
    } else {
        cost = 25 * model.ch_level
        score = if model.ch_score >= cost { model.ch_score - cost } else { 0 }
        next = { ..model, ch_score: score, ch_hints: model.ch_hints + 1, ch_hint_used: Bool.True }
        say(next, "${ch_hint_text(model.ch_round)} (-${cost.to_str()} score, now ${score.to_str()})")
    }
}

ch_next : Model -> Model
ch_next = |model| match model.ch_phase {
    2 => {
        round = model.ch_round + 1
        next = { ..model, ch_phase: 1, ch_round: round, ch_tries: 3, ch_hint_used: Bool.False }
        say(next, ch_prompt(round))
    }
    3 => ch_start(model, if model.ch_level < 99 { model.ch_level + 1 } else { 99 })
    4 => ch_start(model, model.ch_level)
    1 => say(model, "ERROR finish this round first (answer, hint, or challenge off)")
    _ => say(model, "ERROR no challenge running; type challenge")
}

## ---- lookup ----------------------------------------------------------------

## A paste by a unique prefix of its hash, `blake3:` optional.
resolve : List(Paste), Str -> Try(Paste, Str)
resolve = |pastes, raw_id| {
    typed = lower(Str.trim(raw_id))
    want = if starts_with(typed, "blake3:") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(typed), 7)) } else { typed }
    n = List.len(Str.to_utf8(want))
    if n < min_id {
        Err("ERROR give at least 4 characters of the paste id")
    } else if !(List.all(Str.to_utf8(want), is_hex)) {
        Err("ERROR a paste id is hex digits")
    } else {
        hits = List.keep_if(pastes, |p| starts_with(p.hash, want))
        count = List.len(hits)
        if count == 0 {
            Err("ERROR no paste ${want}")
        } else if count > 1 {
            Err("ERROR ${want} matches ${count.to_str()} pastes; give more characters")
        } else {
            match List.first(hits) {
                Ok(p) => Ok(p)
                Err(_) => Err("ERROR no paste ${want}")
            }
        }
    }
}

by_hash : List(Paste), Str -> Try(Paste, Str)
by_hash = |pastes, hash| match List.first(List.keep_if(pastes, |p| p.hash == hash)) {
    Ok(p) => Ok(p)
    Err(_) => Err("NONE")
}

draft_of : List(Draft), U64 -> Try(Draft, Str)
draft_of = |drafts, pid| match List.first(List.keep_if(drafts, |d| d.pid == pid)) {
    Ok(d) => Ok(d)
    Err(_) => Err("NONE")
}

total_bytes : List(Paste) -> U64
total_bytes = |pastes| List.fold(pastes, 0, |acc, p| acc + p.bytes)

short : Str -> Str
short = |hash| Str.from_utf8_lossy(List.take_first(Str.to_utf8(hash), short_len))

title_or_untitled : Str -> Str
title_or_untitled = |title| if title == "" { "(untitled)" } else { title }

is_hex : U8 -> Bool
is_hex = |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102)

## ---- text helpers ----------------------------------------------------------

starts_with : Str, Str -> Bool
starts_with = |s, prefix| {
    p = Str.to_utf8(prefix)
    List.take_first(Str.to_utf8(s), List.len(p)) == p
}

lower : Str -> Str
lower = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## At most `n` bytes, never splitting a UTF-8 character.
clip_bytes : Str, U64 -> Str
clip_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= n { s } else { Str.from_utf8_lossy(List.take_first(bytes, char_boundary(bytes, n))) }
}

char_boundary : List(U8), U64 -> U64
char_boundary = |bytes, n| {
    b = List.get(bytes, n) ?? 0
    if n == 0 or b < 128 or b >= 192 { n } else { char_boundary(bytes, n - 1) }
}

scan_until : List(U8), U64, (U8 -> Bool) -> U64
scan_until = |bytes, idx, stop| match List.get(bytes, idx) {
    Ok(b) => if stop(b) { idx } else { scan_until(bytes, idx + 1, stop) }
    Err(_) => idx
}

## The text after the first `n` space-separated words, with its own spacing.
rest_after : Str, U64 -> Str
rest_after = |line, n| Str.trim(Str.from_utf8_lossy(skip_words(Str.to_utf8(Str.trim(line)), 0, n)))

skip_words : List(U8), U64, U64 -> List(U8)
skip_words = |bytes, idx, n| {
    if n == 0 {
        List.drop_first(bytes, idx)
    } else {
        word_end = scan_until(bytes, idx, |b| b == 32)
        after = scan_until(bytes, word_end, |b| b != 32)
        skip_words(bytes, after, n - 1)
    }
}

## ---- SHA-256 (FIPS 180-4) ---------------------------------------------------
## 32-bit words held in U64 and masked after every step.

mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.

## One 64-byte block, read in place at `base` so long texts are not copied.

## ---- views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.pastes) {
        [Ui.item_text("(no pastes yet)")]
    } else {
        List.map(model.pastes, |p| Ui.item_text(summary(p)))
    }
    detail = match by_hash(model.pastes, model.selected) {
        Ok(p) => [Ui.card(title_or_untitled(p.title), List.map(List.take_first(detail_lines(p), 64), Ui.text))]
        Err(_) => []
    }
    drafting = List.len(model.drafts)
    question = if model.ch_phase == 1 {
        [
            Ui.heading(3, "Current question"),
            Ui.text(Str.join_with(Str.split_on(ch_prompt(model.ch_round), "\n"), " ")),
        ]
    } else {
        []
    }
    challenge_card = if model.ch_phase == 0 {
        []
    } else {
        [Ui.card("Challenge", List.concat([Ui.text(ch_hud(model))], List.append(question, Ui.text("[Challenge] [Hint] [Next] [Help]"))))]
    }
    root = Ui.document([
        Ui.page("Paste Vault", List.concat(
            [
                Ui.heading(1, "Paste Vault"),
                Ui.text("Each paste is named by the BLAKE3 of its text, so the same text always has the same id."),
                Ui.card("Pastes", [Ui.list("unordered", items)]),
            ],
            List.concat(
                List.concat(challenge_card, detail),
                [
                    Ui.text(if drafting == 0 { "Nobody is typing a paste." } else { "${drafting.to_str()} paste(s) being typed." }),
                    Ui.text("Status: ${model.last_msg}"),
                    Ui.text(help_text),
                ],
            ),
        )),
    ])
    Ui.render_json(
        Ui.doc("Paste Vault", root, [
            Ui.action("list", "list", "List pastes"),
            Ui.action("paste", "paste", "Start a paste"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("reset", "reset", "Reset board"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    mode = if is_found_draft(draft_of(model.drafts, 1)) { " typing" } else { "" }
    header = "PASTE-VAULT ${List.len(model.pastes).to_str()}${mode}"
    hud = if model.ch_phase == 0 { [] } else { [ch_hud(model)] }
    Line.format_lines(List.concat(List.concat([header], hud), Str.split_on(model.last_msg, "\n")))
}

is_found_draft : Try(Draft, Str) -> Bool
is_found_draft = |r| match r {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## ---- records, snapshot, restore ----------------------------------------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

persistence_hint : Model -> Str
persistence_hint = |model| if !List.is_empty(model.pins) { "pinned_permanent" } else { "auto_saved" }

graph_proposal_str : Model -> Str
graph_proposal_str = |model| {
    hint = persistence_hint(model)
    any_pinned = !List.is_empty(model.pins)
    base_ops = [
        Document("id.workspace/v1:paste-vault:board", snapshot(model)),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", "paste-vault"),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", model.steps.to_i64_wrap()),
        BoolProperty("$0", "pinned", any_pinned),
    ]
    paste_ops = List.fold(List.take_first(model.pastes, 16), [], |acc, p| {
        label = "id.blob/v1:paste-vault:${p.hash}"
        List.concat(acc, [
            Document(label, p.text),
            Link("$0", "contains_paste", label, title_or_untitled(p.title), Bool.False),
        ])
    })
    match Graph.plan_with_limits(List.concat(base_ops, paste_ops), { operations: 64, bytes: 65536 }) {
        Ok(text) => text
        Err(_) => "{\"operations\":[]}"
    }
}

records : Model -> Str
records = |model| {
    pastes_json = "[${Str.join_with(List.map(model.pastes, |p| "{\"id\":${Line.json_quote("blake3:${p.hash}")},\"title\":${Line.json_quote(p.title)},\"lines\":${p.lines.to_str()},\"bytes\":${p.bytes.to_str()}}"), ",")}]"
    pins_json = "[${Str.join_with(List.map(model.pins, |h| Line.json_quote("blake3:${h}")), ",")}]"
    ttls_json = "[${Str.join_with(List.map(model.ttls, |t| "{\"id\":${Line.json_quote("blake3:${t.hash}")},\"secs\":${t.secs.to_str()}}"), ",")}]"
    presets_json = "[${Str.join_with(List.map(model.pins, |h| "{\"name\":${Line.json_quote(short(h))},\"command\":${Line.json_quote("show ${short(h)}")}}"), ",")}]"
    history_json = "[${Str.join_with(List.map(List.take_first(model.pastes, 16), |p| Line.json_quote("blake3:${p.hash}")), ",")}]"
    any_pinned = !List.is_empty(model.pins)
    ws_export = "{\"schema\":\"id.workspace/v1\",\"app_id\":\"paste-vault\",\"rev\":${model.steps.to_str()},\"pinned\":${json_bool_str(any_pinned)},\"preset_count\":${List.len(model.pins).to_str()},\"history_count\":${List.len(model.pastes).to_str()},\"presets\":${presets_json},\"history\":${history_json}}"
    ch_json = if model.ch_phase == 0 { "" } else { ",\"challenge\":{\"phase\":${model.ch_phase.to_str()},\"round\":${model.ch_round.to_str()},\"score\":${model.ch_score.to_str()},\"lives\":${model.ch_lives.to_str()},\"tries\":${model.ch_tries.to_str()},\"streak\":${model.ch_streak.to_str()},\"level\":${model.ch_level.to_str()},\"hints\":${model.ch_hints.to_str()}}" }
    trefs_json = "[${Str.join_with(List.map(paste_transclude_refs(model), Line.json_quote), ",")}]"
    "{\"app_id\":\"paste-vault\",\"pastes\":${pastes_json},\"pins\":${pins_json},\"ttls\":${ttls_json},\"transclude_refs\":${trefs_json},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${ws_export},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}${ch_json}}"
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    pastes_json = "[${Str.join_with(List.map(model.pastes, |p| "{\"hash\":${Line.json_quote(p.hash)},\"title\":${Line.json_quote(p.title)},\"author\":${p.author.to_str()},\"text\":${Line.json_quote(p.text)}}"), ",")}]"
    drafts_json = "[${Str.join_with(List.map(model.drafts, |d| "{\"pid\":${d.pid.to_str()},\"title\":${Line.json_quote(d.title)},\"lines\":[${Str.join_with(List.map(d.lines, Line.json_quote), ",")}]}"), ",")}]"
    pins_json = "[${Str.join_with(List.map(model.pins, Line.json_quote), ",")}]"
    ttls_json = "[${Str.join_with(List.map(model.ttls, |t| "{\"hash\":${Line.json_quote(t.hash)},\"secs\":${t.secs.to_str()}}"), ",")}]"
    ch_json = if model.ch_phase == 0 { "" } else { ",\"challenge\":{\"phase\":${model.ch_phase.to_str()},\"round\":${model.ch_round.to_str()},\"tries\":${model.ch_tries.to_str()},\"lives\":${model.ch_lives.to_str()},\"score\":${model.ch_score.to_str()},\"streak\":${model.ch_streak.to_str()},\"level\":${model.ch_level.to_str()},\"hints\":${model.ch_hints.to_str()},\"hint_used\":${if model.ch_hint_used { "1" } else { "0" }}}" }
    "{\"schema\":\"id.workspace/v1\",\"steps\":${model.steps.to_str()},\"selected\":${Line.json_quote(model.selected)},\"pastes\":${pastes_json},\"drafts\":${drafts_json},\"pins\":${pins_json},\"ttls\":${ttls_json}${ch_json}}"
}

## Restore hashes every paste again and keeps only those whose text still
## matches their name, within the same limits as a fresh paste, so a
## damaged or edited snapshot cannot bring in a paste under a false id.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        pastes = List.fold(RocJson.get_array_or(doc, "pastes", []), [], |acc, v| {
            body = clean_text(raw_str_field(v, "text"))
            hash = lower(raw_str_field(v, "hash"))
            bytes = List.len(Str.to_utf8(body))
            lines = List.len(Str.split_on(body, "\n"))
            ok = body != ""
            and bytes <= max_paste_bytes
            and lines <= max_paste_lines
            and List.len(acc) < max_pastes
            and total_bytes(acc) + bytes <= max_total_bytes
            and !(is_found_paste(by_hash(acc, hash)))
            and Blake3.hash_bytes(Str.to_utf8(body)) == hash
            if ok {
                List.append(acc, { hash, title: clip_bytes(str_field(v, "title"), max_title), author: num_field(v, "author"), text: body, lines, bytes })
            } else {
                acc
            }
        })
        drafts = List.fold(RocJson.get_array_or(doc, "drafts", []), [], |acc, v| {
            pid = num_field(v, "pid")
            lines = List.take_first(List.map(RocJson.get_array_or(v, "lines", []), |l| match RocJson.as_string(l) {
                Ok(t) => Line.format_line(t)
                Err(_) => ""
            }), max_paste_lines)
            size = List.fold(lines, 0, |n, l| n + List.len(Str.to_utf8(l)) + 1)
            if is_found_draft(draft_of(acc, pid)) or size > max_paste_bytes + 1 {
                acc
            } else {
                List.append(acc, { pid, title: clip_bytes(str_field(v, "title"), max_title), lines, bytes: size })
            }
        })
        pins = List.fold(RocJson.get_array_or(doc, "pins", []), [], |acc, v| match RocJson.as_string(v) {
            Ok(raw_h) => {
                h = lower(raw_h)
                if is_found_paste(by_hash(pastes, h)) and !List.any(acc, |x| x == h) { List.append(acc, h) } else { acc }
            }
            Err(_) => acc
        })
        ttls = List.fold(RocJson.get_array_or(doc, "ttls", []), [], |acc, v| {
            h = lower(raw_str_field(v, "hash"))
            s = num_field(v, "secs")
            if s >= 1 and s <= 31536000 and is_found_paste(by_hash(pastes, h)) and !List.any(acc, |x| x.hash == h) {
                List.append(acc, { hash: h, secs: s })
            } else {
                acc
            }
        })
        selected = raw_str_field(doc, "selected")
        ch = match RocJson.get(doc, "challenge") {
            Ok(v) => v
            Err(_) => doc
        }
        ch_phase_raw = num_field(ch, "phase")
        ch_phase = if ch_phase_raw <= 4 { ch_phase_raw } else { 0 }
        ch_round_raw = num_field(ch, "round")
        ch_level_raw = num_field(ch, "level")
        {
            pastes,
            drafts,
            selected: if is_found_paste(by_hash(pastes, selected)) { selected } else { "" },
            steps: num_field(doc, "steps"),
            last_msg: "RESTORED ${List.len(pastes).to_str()} pastes",
            pins,
            ttls,
            ch_phase,
            ch_round: if ch_phase == 0 { 0 } else if ch_round_raw >= 1 and ch_round_raw <= ch_rounds { ch_round_raw } else { 1 },
            ch_tries: if ch_phase == 1 and num_field(ch, "tries") == 0 { 1 } else if num_field(ch, "tries") <= 3 { num_field(ch, "tries") } else { 3 },
            ch_lives: if num_field(ch, "lives") <= 3 { num_field(ch, "lives") } else { 3 },
            ch_score: if num_field(ch, "score") <= 1000000 { num_field(ch, "score") } else { 1000000 },
            ch_streak: if num_field(ch, "streak") <= ch_rounds { num_field(ch, "streak") } else { ch_rounds },
            ch_level: if ch_level_raw >= 1 and ch_level_raw <= 99 { ch_level_raw } else { 1 },
            ch_hints: if num_field(ch, "hints") <= 1000 { num_field(ch, "hints") } else { 1000 },
            ch_hint_used: num_field(ch, "hint_used") == 1,
        }
    }
}

is_found_paste : Try(Paste, Str) -> Bool
is_found_paste = |r| match r {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## Paste text keeps its line breaks; each line is made escape-free.
clean_text : Str -> Str
clean_text = |t| Str.join_with(List.map(Str.split_on(t, "\n"), Line.format_line), "\n")

raw_str_field : RocJson, Str -> Str
raw_str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(t) => t
        Err(_) => ""
    }
    Err(_) => ""
}

str_field : RocJson, Str -> Str
str_field = |doc, key| Line.format_line(raw_str_field(doc, key))

num_field : RocJson, Str -> U64
num_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(t) => match U64.from_str(t) {
            Ok(n) if n <= 999999999999999999 => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

## ---- tests -------------------------------------------------------------------

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

msg_of : List(Str) -> Str
msg_of = |lines| run(lines).last_msg

## BLAKE3 vectors, including the empty message and a multi-word message.
expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_bytes([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect Blake3.hash_bytes(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "c19012cc2aaf0dc3d8e5c45a1b79114d2df42abb2a410bf54be09e891af06ff8"

## "hello\nworld" hashes as one text with a single line break.
hello_hash : Str
hello_hash = Blake3.hash_bytes(Str.to_utf8("hello\nworld"))

expect msg_of(["paste greeting", "hello", "world", "."]) == "SAVED ${short(hello_hash)} 2 lines 11 bytes"
expect msg_of(["paste", "hello", "world", ".", "paste again", "hello", "world", "."]) == "EXISTS ${short(hello_hash)} has the same text; nothing new stored"
expect List.len(run(["paste", "hello", "world", ".", "paste again", "hello", "world", "."]).pastes) == 1
expect msg_of(["paste", "."]) == "ERROR an empty paste is not saved"
expect msg_of(["paste", "hello", ".cancel"]) == "CANCELLED the paste"
expect run(["paste", "hello", ".cancel"]).pastes == []
expect msg_of(["paste", "a", "b"]) == "PASTE 2 lines"
expect Str.contains(stdio_view(run(["paste", "a"])), "PASTE-VAULT 0 typing")

## A doubled leading dot stores a lone dot; leading spaces are kept.
expect {
    m = run(["paste code", "fn main() {", "    ok", "..", "}", "."])
    p = List.first(m.pastes) ?? { hash: "", title: "", author: 0, text: "", lines: 0, bytes: 0 }
    p.text == "fn main() {\n    ok\n.\n}" and p.title == "code" and p.lines == 4
}

expect Str.contains(msg_of(["paste greeting", "hello", "world", ".", "show ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(hello_hash), 6))}"]), "blake3:${hello_hash}")
expect msg_of(["paste", "hello", "world", ".", "raw blake3:${short(hello_hash)}"]) == "hello\nworld"
expect msg_of(["paste", "hello", "world", ".", "show ab"]) == "ERROR give at least 4 characters of the paste id"
expect msg_of(["paste", "hello", "world", ".", "show zzzz"]) == "ERROR a paste id is hex digits"
expect msg_of(["show 0000"]) == "ERROR no paste 0000"
expect msg_of(["paste", "hello", "world", ".", "verify ${short(hello_hash)}"]) == "VERIFIED ${short(hello_hash)} matches its blake3"
expect msg_of(["paste notes", "hello", "world", ".", "find WORLD"]) == "FOUND 1\n${short(hello_hash)} 2L notes"
expect msg_of(["paste", "hello", ".", "find zebra"]) == "FOUND nothing for zebra"
expect msg_of(["list"]) == "LIST (empty)"
expect msg_of(["paste", "hello", "world", ".", "list"]) == "LIST 1 pastes\n${short(hello_hash)} 2L (untitled)"
expect msg_of(["paste", "hello", "world", ".", "title ${short(hello_hash)} greeting", "list"]) == "LIST 1 pastes\n${short(hello_hash)} 2L greeting"
expect msg_of(["paste", "hello", "world", ".", "delete ${short(hello_hash)}", "list"]) == "LIST (empty)"
expect msg_of(["frob"]) == "ERROR unknown command frob"

## Only the author may retitle or delete; drafts are per participant.
expect {
    m1 = update(init(0), 1, "paste mine")
    m2 = update(m1, 2, "paste theirs")
    m3 = update(m2, 1, "hello")
    m4 = update(m3, 2, "other")
    m5 = update(m4, 1, "world")
    m6 = update(update(m5, 1, "."), 2, ".")
    m7 = update(m6, 2, "delete ${short(hello_hash)}")
    List.len(m6.pastes) == 2 and m7.last_msg == "ERROR only the author can delete ${short(hello_hash)}" and List.len(m7.pastes) == 2
}

## A paste over the size limit is refused whole.
expect {
    long_line = Str.from_utf8_lossy(List.repeat(120, 1000))
    lines = List.concat(["paste big"], List.repeat(long_line, 33))
    m = run(lines)
    m.last_msg == "ERROR the paste is too long (400 lines or 32768 bytes); nothing saved" and m.drafts == [] and m.pastes == []
}

expect {
    m = run(["paste greeting", "hello", "world", ".", "paste", "  indented", "..", ".", "paste half", "typing"])
    r = restore(snapshot(m))
    r.pastes == m.pastes and r.drafts == m.drafts and r.selected == m.selected and r.steps == m.steps
}

## A snapshot whose text was edited no longer matches its name and is dropped.
expect {
    snap = snapshot(run(["paste", "hello", "world", "."]))
    edited = Str.join_with(Str.split_on(snap, "hello"), "HELLO")
    restore(edited).pastes == []
}
expect restore("{{nope").pastes == []
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect Str.contains(view(run(["paste", "hello", "world", "."])), "blake3:${hello_hash}")
expect !Line.has_escape(stdio_view(run(["paste", "red \u(001b)[31mtext", ".", "raw ${short(Blake3.hash_bytes(Str.to_utf8("red text")))}"])))
expect Str.contains(records(run(["paste", "hello", "world", "."])), "\"id\":\"blake3:${hello_hash}\"")

## M4 Hardened Oracles: diff, pin/unpin, ttl, id.workspace/v1 + Graph.plan.
expect {
    h2 = Blake3.hash_bytes(Str.to_utf8("hello\nroc"))
    m = run(["paste a", "hello", "world", ".", "paste b", "hello", "roc", ".", "diff ${short(hello_hash)} ${short(h2)}"])
    Str.contains(m.last_msg, "- world") and Str.contains(m.last_msg, "+ roc") and Str.contains(m.last_msg, "  hello")
}

expect {
    m0 = run(["paste a", "hello", "world", "."])
    m1 = update(m0, 1, "pin ${short(hello_hash)}")
    m2 = update(m1, 1, "ttl ${short(hello_hash)} 3600")
    r = restore(snapshot(m2))
    rec0 = records(m0)
    rec2 = records(m2)
    m1.last_msg == "PINNED ${short(hello_hash)}"
    and m2.last_msg == "TTL ${short(hello_hash)} 3600s"
    and r.pins == m2.pins
    and r.ttls == m2.ttls
    and Str.contains(rec0, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(rec2, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec2, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec2, "id.blob/v1:paste-vault:")
}

## Regression (M7): non-author ttl is rejected and author delete clears pins and ttls.
expect {
    m0 = run(["paste a", "hello", "world", "."])
    other = update(m0, 2, "ttl ${short(hello_hash)} 60")
    m1 = update(update(m0, 1, "pin ${short(hello_hash)}"), 1, "ttl ${short(hello_hash)} 60")
    deleted = update(m1, 1, "delete ${short(hello_hash)}")
    Str.starts_with(other.last_msg, "ERROR only the author")
    and other.ttls == []
    and deleted.pastes == []
    and deleted.pins == []
    and deleted.ttls == []
}

## Regression (F5): U64::MAX steps snapshot restores cleanly and list does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"steps\":18446744073709551615,\"selected\":\"\",\"pastes\":[],\"drafts\":[],\"pins\":[],\"ttls\":[]}")
    after = update(m, 1, "list")
    after.last_msg == "LIST (empty)"
}

## UX conformance oracle: help/usage preserve state without leaking across mutations; reset/clear restore init(0); semantic view exposes help and reset.
expect {
    m_saved = run(["paste a", "hello", "world", ".", "pin ${short(hello_hash)}", "ttl ${short(hello_hash)} 60"])
    m_help = update(m_saved, 1, "help")
    m_usage = update(m_saved, 1, "usage")
    m_after = update(m_help, 1, "list")
    m_reset = update(m_saved, 1, "reset")
    m_clear = update(m_saved, 1, "clear")
    m_draft_help = run(["paste d", "help", "."])
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.pastes == m_saved.pastes
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.pastes == []
    and m_reset.pins == []
    and m_reset.ttls == []
    and m_reset.selected == ""
    and m_reset.last_msg == "READY paste-vault"
    and m_clear.pastes == []
    and List.len(m_draft_help.pastes) == 1
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

## Arcade challenge: answers are the app's own limits worked out in code
## (4*4, 256/4, 262144/32768, 200*400, 16^4, 16^(12-4)).
expect ch_answer_of(1) == 16 and ch_answer_of(2) == 64 and ch_answer_of(3) == 8
expect ch_answer_of(4) == 80000 and ch_answer_of(5) == 65536 and ch_answer_of(6) == 4294967296

## Win run: bare numbers and answer <n>, next between rounds, grade S.
expect {
    m = run(["challenge", "16", "next", "answer 64", "next", "8", "next", "80000", "next", "65536", "next", "4294967296"])
    m.ch_phase == 3 and m.ch_score == 2550 and m.ch_streak == 6 and m.ch_lives == 3
    and Str.contains(m.last_msg, "CHALLENGE WON score 2550 grade S")
    and Str.contains(stdio_view(m), "CHALLENGE Lv1 R6/6 Score 2550")
    and Str.contains(view(m), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(records(m), "\"challenge\":{\"phase\":3")
}

## next after a win starts a replay; next after a loss retries.
expect {
    won = run(["challenge", "16", "next", "64", "next", "8", "next", "80000", "next", "65536", "next", "4294967296", "next"])
    lost = run(["challenge", "1", "1", "1", "1", "1", "1", "1", "1", "1", "next"])
    capped = ch_next({ ..won, ch_level: 99, ch_phase: 3 })
    won.ch_level == 2 and won.ch_round == 1 and won.ch_phase == 1
    and capped.ch_level == 99 and capped.ch_phase == 1
    and lost.ch_level == 1 and lost.ch_round == 1 and lost.ch_lives == 3 and lost.ch_phase == 1
}

## Lose run: 3 tries a round, 3 lives, DANGER on the last life, banner.
expect {
    m8 = run(["challenge", "1", "1", "1", "1", "1", "1", "1", "1"])
    m = update(m8, 1, "1")
    Str.contains(m8.last_msg, "DANGER")
    and m.ch_phase == 4 and m.ch_lives == 0
    and Str.contains(m.last_msg, "GAME OVER round 1/6, the answer was 16")
}

## Too high / too low, and a bad answer costs no try.
expect {
    hi = run(["challenge", "99"])
    lo = run(["challenge", "answer nope", "2"])
    Str.contains(hi.last_msg, "TOO HIGH 99") and hi.ch_tries == 2
    and Str.contains(lo.last_msg, "TOO LOW 2") and lo.ch_tries == 2
}

## Hint costs 25 score once per round; repeating it is free.
expect {
    m = run(["challenge", "16", "next", "hint"])
    again = update(m, 1, "hint")
    m.ch_score == 125 and m.ch_hints == 1 and Str.contains(m.last_msg, "HINT divide 256 by 4")
    and again.ch_score == 125 and again.ch_hints == 1
}

## Board locked mid-run and preserved; challenge off unlocks it.
expect {
    m0 = run(["paste a", "hello", "world", ".", "challenge"])
    locked = update(m0, 1, "list")
    locked2 = update(m0, 1, "delete ${short(hello_hash)}")
    off = update(m0, 1, "challenge off")
    Str.contains(locked.last_msg, "LOCKED") and List.len(locked.pastes) == 1
    and Str.contains(locked2.last_msg, "LOCKED") and List.len(locked2.pastes) == 1
    and off.ch_phase == 0 and update(off, 1, "list").last_msg == "LIST 1 pastes\n${short(hello_hash)} 2L a"
}

## Snapshot round-trip mid-run; legacy snapshot restores with challenge
## off; idle snapshot/records carry no challenge key.
expect {
    m = run(["paste a", "hello", ".", "challenge", "16", "next", "hint", "2"])
    r = restore(snapshot(m))
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"steps\":3,\"selected\":\"\",\"pastes\":[],\"drafts\":[],\"pins\":[],\"ttls\":[]}")
    r.ch_phase == 1 and r.ch_round == 2 and r.ch_tries == 2 and r.ch_score == m.ch_score
    and r.ch_hint_used and r.pastes == m.pastes
    and legacy.ch_phase == 0 and legacy.steps == 3
    and !Str.contains(snapshot(init(0)), "challenge")
    and !Str.contains(records(init(0)), "\"challenge\"")
    and Str.contains(view(init(0)), "\"id\":\"challenge\"")
}

## The question is a view of the active round, not of the last command.
expect {
    ask = run(["challenge", "hint", "help", "answer 12"])
    first = Str.join_with(Str.split_on(ch_prompt(1), "\n"), " ")
    next = run(["challenge", "answer 16", "next", "hint", "help"])
    restored = restore(snapshot(next))
    second = Str.join_with(Str.split_on(ch_prompt(2), "\n"), " ")
    answered = update(restored, 1, "answer 64")
    Str.contains(view(ask), first)
    and Str.contains(view(next), "Current question")
    and Str.contains(view(restored), second)
    and snapshot(restored) == snapshot(next)
    and answered.ch_score > restored.ch_score
    and !Str.contains(view(answered), "Current question")
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("paste-vault", "paste", id)

expect {
    u = canonical_item_uri("p-1")
    u == "id.paste-vault/v1:paste:p-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

paste_transclude_refs : Model -> List(Str)
paste_transclude_refs = |model|
    List.fold(model.pastes, [], |acc, p| {
        match Transclude.parse_directives(p.text) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect {
    m1 = run(["paste refs", "See @ref(target=\"id.vault/v1:note:arch\")", "."])
    Str.contains(records(m1), "\"transclude_refs\":[\"id.vault/v1:note:arch\"]")
}
