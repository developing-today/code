import lib.RocText
import kit.Commands
import kit.Panel
import graph.Graph
import lib.Line
import lib.RocJson
import graph.Backup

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
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.append(lines(model), buttons_line(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons:", challenge_actions(model))

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

## One hunk of a unified diff: its header ranges, what it adds and removes,
## and its lines as pasted, each with its leading mark.
Hunk : {
    file : U64,
    header : Str,
    old_start : U64,
    old_len : U64,
    new_start : U64,
    new_len : U64,
    adds : U64,
    dels : U64,
    body : List(Str),
}

## `diff` is the pasted text, one entry per line. `mode` is summary, hunk or
## side, and `focus` the hunk shown, counted from 1. The `game_` fields are
## the arcade challenge: status 0 idle, 1 playing, 2 won, 3 lost, plus the
## campaign variant (from the host seed, advancing each campaign), the
## campaign count, and the seed itself for snapshot restore.
Model : {
    diff : List(Str),
    files : List(Str),
    hunks : List(Hunk),
    pasting : Bool,
    pending : List(Str),
    mode : Str,
    focus : U64,
    rev : U64,
    pinned : Bool,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_status : U64,
    game_hints : U64,
    game_streak : U64,
    game_pick : U64,
    game_variant : U64,
    game_campaigns : U64,
    game_seed : U64,
    game_debt : U64,
    game_heat : U64,
}

title = "Diff & Patch Hunk Viewer"
app_id = "diff-patch-view"
help = "Enter paste, then each line of a unified diff, then end. Then stats, hunk <n>, side <n>, next, prev, pin and unpin work. Try example. Or type play for the 8-round challenge: guess <n> or a bare number, + / - moves the pick (up/down = 10), one hint per round (-15 award and +1 debt, which caps your grade), score, next, again, quit. Winning raises the heat (fewer tries/lives, bigger awards) and losing eases it; quitting or resetting mid-campaign adds debt, so cycling samples is not free. Commands ignore case and brackets, so [Play] and PLAY work; reset restarts the campaign and keeps your diff and pin."

## Bounds: lines per diff, bytes per pasted line, lines shown in one view.
max_lines : U64
max_lines = 2000

max_line_bytes : U64
max_line_bytes = 400

max_shown : U64
max_shown = 40

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

init : U64 -> Model
init = |seed| { diff: [], files: [], hunks: [], pasting: Bool.False, pending: [], mode: "summary", focus: 0, rev: 0, pinned: Bool.False, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: digit_mod(seed, 4), game_campaigns: 0, game_seed: digit_mod(seed, 1000), game_debt: 0, game_heat: 1 }

## `seed` modulo a small `m`, folded over its decimal digits so a huge
## host seed still picks a campaign variant instead of being ignored.
digit_mod : U64, U64 -> U64
digit_mod = |seed, m| List.fold(Str.to_utf8(seed.to_str()), 0, |acc, b| small_mod(acc * 10 + (b - 48).to_u64(), m))

small_mod : U64, U64 -> U64
small_mod = |n, m| if n < m { n } else { small_mod(n - m, m) }

## One file, two hunks, five lines added and three removed, worked by hand.
example_diff : List(Str)
example_diff = [
    "diff --git a/greet.txt b/greet.txt",
    "--- a/greet.txt",
    "+++ b/greet.txt",
    "@@ -1,3 +1,4 @@",
    " hello",
    "-world",
    "+there",
    "+friend",
    " bye",
    "@@ -10,4 +11,5 @@ footer",
    " one",
    "-two",
    "-three",
    "+2",
    "+3",
    "+4",
    " four",
]

example : Model -> Model
example = |model| load(model, example_diff)

fail : Model, Str -> Model
fail = |model, why| { ..model, pasting: Bool.False, pending: [], ok: Bool.False, message: why }

## Commands are canonicalised before dispatch: case is folded and
## brackets or trailing punctuation are stripped, so the declared
## `Buttons:` row ([Play], [Hint], [+], ...) works verbatim from a text
## box or terminal, as do PLAY and play. Pasted diff lines are never
## canonicalised. A known verb with stray extra words is refused with a
## notice and changes nothing.
canon_word : Str -> Str
canon_word = |word| Str.from_utf8_lossy(strip_edges(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })))

is_edge : U8 -> Bool
is_edge = |b| b == 91 or b == 93 or b == 40 or b == 41 or b == 123 or b == 125 or b == 60 or b == 62 or b == 33 or b == 46 or b == 44 or b == 58 or b == 59 or b == 34 or b == 39

strip_edges : List(U8) -> List(U8)
strip_edges = |bytes|
    if List.is_empty(bytes) {
        bytes
    } else if is_edge(List.first(bytes) ?? 0) {
        strip_edges(List.drop_first(bytes, 1))
    } else if is_edge(List.last(bytes) ?? 0) {
        strip_edges(List.drop_last(bytes, 1))
    } else {
        bytes
    }

canon_words : List(Str) -> List(Str)
canon_words = |words| List.map(words, canon_word)

raw_words : Str -> List(Str)
raw_words = |raw| List.keep_if(List.join(List.map(Str.split_on(raw, " "), |w| Str.split_on(w, "\t"))), |w| w != "")

## Junk input is loud and changes nothing but the message: no rev,
## game, diff, focus or snapshot movement.
junk : Model, Str -> Model
junk = |model, why| { ..model, ok: Bool.False, message: "ERROR: ${why} That changed nothing." }

stray : Model, Str -> Model
stray = |model, verb| junk(model, "\"${verb}\" takes no extra words here.")

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if model.pasting {
        paste_input(model, raw)
    } else {
        words = canon_words(raw_words(raw))
        verb = Commands.arg(words, 0)
        if Str.count_utf8_bytes(raw) <= 160 and !(Str.contains(raw, "\n")) and (verb == "" or verb == "help" or verb == "?" or verb == "example" or verb == "demo" or verb == "reset" or verb == "restart") {
            apply(model, words)
        } else {
            match Commands.read(raw, 160) {
                TooLong => junk(model, "Use at most 160 UTF-8 bytes for a command. Enter paste to send a diff line by line.")
                Multiline => junk(model, "Enter paste first, then send the diff one line at a time and finish with end.")
                Help => apply(model, ["help"])
                Reset => apply(model, ["reset"])
                Example => apply(model, ["example"])
                Submit(submitted) => apply(model, canon_words(submitted))
            }
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = Commands.arg(words, 0)
    count = List.len(words)
    if verb == "" {
        junk(model, "Empty command. Type play for the challenge, paste for a diff, example, or help.")
    } else if verb == "help" or verb == "?" {
        if count == 1 {
            { ..model, ok: Bool.True, message: "A unified diff has --- and +++ file lines, then hunks that start @@ -a,b +c,d @@ and lines marked with a space, + or -. ${help}" }
        } else {
            stray(model, verb)
        }
    } else if verb == "example" or verb == "demo" {
        if count != 1 {
            stray(model, verb)
        } else if model.game_status == 1 {
            challenge_paused(model)
        } else {
            example(model)
        }
    } else if verb == "reset" or verb == "restart" {
        if count != 1 { stray(model, verb) } else { challenge_reset(model) }
    } else if verb == "play" or verb == "start" or verb == "challenge" or verb == "again" or verb == "retry" {
        if count != 1 { stray(model, verb) } else { challenge_start_cmd(model) }
    } else if verb == "next" or verb == "forward" {
        if count != 1 {
            stray(model, verb)
        } else if model.game_status != 0 {
            challenge_next_cmd(model)
        } else {
            tool_nav(model, "next")
        }
    } else if verb == "prev" or verb == "previous" or verb == "back" {
        if count != 1 {
            stray(model, verb)
        } else if model.game_status == 1 {
            challenge_paused(model)
        } else {
            tool_nav(model, "prev")
        }
    } else if verb == "guess" or verb == "answer" or verb == "commit" or verb == "enter" or verb == "go" {
        challenge_guess_cmd(model, words)
    } else if verb == "hint" or verb == "clue" {
        if count != 1 { stray(model, verb) } else { challenge_hint_cmd(model) }
    } else if verb == "score" or verb == "hud" or verb == "status" {
        if count != 1 { stray(model, verb) } else { { ..model, ok: Bool.True, message: challenge_score_text(model) } }
    } else if verb == "quit" or verb == "stop" or verb == "leave" or verb == "exit" {
        if count != 1 { stray(model, verb) } else { challenge_quit(model) }
    } else if verb == "+" or verb == "plus" or verb == "more" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 1, Bool.True) }
    } else if verb == "up" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 10, Bool.True) }
    } else if verb == "-" or verb == "minus" or verb == "less" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 1, Bool.False) }
    } else if verb == "down" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 10, Bool.False) }
    } else if model.game_status == 1 and count == 1 and number(Str.to_utf8(verb)) != bad {
        challenge_guess_text(model, verb)
    } else if model.game_status == 1 and is_viewer_verb(verb) and (((verb == "hunk" or verb == "side") and count > 2) or (verb != "hunk" and verb != "side" and count != 1)) {
        stray(model, verb)
    } else if model.game_status == 1 and is_viewer_verb(verb) {
        challenge_paused(model)
    } else if model.game_status == 1 {
        junk(model, "Unknown command \"${verb}\" during round ${model.game_level.to_str()}/8. Guess, hint, score, or quit.")
    } else if verb == "paste" or verb == "load" {
        if count != 1 {
            stray(model, verb)
        } else {
            { ..model, pasting: Bool.True, pending: [], ok: Bool.True, message: "Pasting. Send each line of the diff, then end. cancel keeps the previous diff." }
        }
    } else if verb == "clear" or verb == "wipe" {
        if count != 1 { stray(model, verb) } else { clear_cmd(model) }
    } else if verb == "pin" {
        if count != 1 {
            stray(model, verb)
        } else {
            { ..model, pinned: Bool.True, rev: model.rev + 1, ok: Bool.True, message: "Workspace pinned (persistence_hint: pinned_permanent)." }
        }
    } else if verb == "unpin" {
        if count != 1 {
            stray(model, verb)
        } else {
            { ..model, pinned: Bool.False, rev: model.rev + 1, ok: Bool.True, message: "Workspace unpinned (persistence_hint: auto_saved)." }
        }
    } else if List.is_empty(model.hunks) {
        fail(model, "Paste a diff first: enter paste, the diff lines, then end. Or try example.")
    } else if verb == "stats" or verb == "summary" {
        if count != 1 { stray(model, verb) } else { shown(model, "summary", 0) }
    } else if verb == "hunk" or verb == "side" {
        if count > 2 {
            stray(model, verb)
        } else {
            n = if count == 1 { if model.focus == 0 { 1 } else { model.focus } } else { number(Str.to_utf8(Commands.arg(words, 1))) }
            if n == 0 or n > List.len(model.hunks) {
                fail(model, "Choose a hunk from 1 to ${List.len(model.hunks).to_str()}.")
            } else {
                shown(model, verb, n)
            }
        }
    } else {
        junk(model, "Unknown command \"${verb}\". ${help}")
    }
}

is_viewer_verb : Str -> Bool
is_viewer_verb = |verb|
    verb == "paste" or verb == "load" or verb == "clear" or verb == "wipe" or verb == "pin" or verb == "unpin" or verb == "stats" or verb == "summary" or verb == "hunk" or verb == "side"

## Hunk navigation while no campaign is live (next/prev in the viewer).
tool_nav : Model, Str -> Model
tool_nav = |model, verb| {
    if List.is_empty(model.hunks) {
        fail(model, "Paste a diff first: enter paste, the diff lines, then end. Or try example.")
    } else {
        mode = if model.mode == "summary" { "hunk" } else { model.mode }
        if verb == "next" and model.focus >= List.len(model.hunks) {
            fail(model, "That was the last hunk. Enter prev, hunk <n> or stats.")
        } else if verb == "prev" and model.focus <= 1 {
            fail(model, "That was the first hunk. Enter next, hunk <n> or stats.")
        } else if verb == "next" {
            shown(model, mode, model.focus + 1)
        } else {
            shown(model, mode, model.focus - 1)
        }
    }
}

## Clear drops only the diff: the pin and any finished campaign score
## are setup, not clutter, and survive it.
clear_cmd : Model -> Model
clear_cmd = |model| if List.is_empty(model.hunks) and List.is_empty(model.diff) {
    { ..model, ok: Bool.False, message: "Already clear: no diff is loaded. Your pin and challenge score are kept." }
} else {
    { ..model, diff: [], files: [], hunks: [], mode: "summary", focus: 0, pasting: Bool.False, pending: [], rev: model.rev + 1, ok: Bool.True, message: "Diff cleared. Your pin and challenge score are kept; paste a diff, try example, or play." }
}

## A successful view: its message depends only on what is shown, so a
## snapshot can restore the same state.
shown : Model, Str, U64 -> Model
shown = |model, mode, focus| {
    moved = { ..model, mode: mode, focus: focus, pasting: Bool.False, pending: [], ok: Bool.True }
    { ..moved, message: nav_message(moved) }
}

nav_message : Model -> Str
nav_message = |model| {
    total = List.len(model.hunks)
    if model.mode == "summary" {
        "Loaded ${plural(List.len(model.files), "file")} and ${plural(total, "hunk")}. Enter hunk 1, side 1, next or prev to read them."
    } else if model.mode == "side" {
        "Side by side: old lines on the left, new on the right. Enter next, prev, hunk ${model.focus.to_str()} or stats."
    } else {
        "Enter next, prev, side ${model.focus.to_str()} or stats."
    }
}

# --- Pasting -------------------------------------------------------------------

## While pasting, each input is a diff line taken as it is, until `end`.
## A host that sends several lines at once has them split here.
paste_input : Model, Str -> Model
paste_input = |model, raw| {
    parts = Str.split_on(raw, "\n")
    trimmed = if List.len(parts) > 1 and (List.last(parts) ?? "x") == "" { List.drop_last(parts, 1) } else { parts }
    List.fold(trimmed, model, |m, part| if m.pasting { paste_line(m, without_cr(part)) } else { m })
}

without_cr : Str -> Str
without_cr = |text| {
    bytes = Str.to_utf8(text)
    if (List.last(bytes) ?? 0) == 13 { Str.from_utf8_lossy(List.drop_last(bytes, 1)) } else { text }
}

escaped_byte_len : U8 -> U64
escaped_byte_len = |b|
    if b == 34 or b == 92 or b == 10 or b == 13 or b == 9 or b == 8 or b == 12 { 2 }
    else if b < 32 { 6 }
    else { 1 }

double_escaped_byte_len : U8 -> U64
double_escaped_byte_len = |b|
    if b == 34 or b == 92 { 4 }
    else if b == 10 or b == 13 or b == 9 or b == 8 or b == 12 { 3 }
    else if b < 32 { 7 }
    else { 1 }

lines_fit_snapshot_and_graph : List(Str) -> Bool
lines_fit_snapshot_and_graph = |items| {
    # Conservative fixed overhead for schema/v/app_id/rev/pinned/mode/focus JSON
    # and for the 7 Graph.plan_with_limits operations wrapping ws_json.
    totals = List.fold(items, { ws: 200, gp: 800, idx: 0 }, |acc, item| {
        bs = Str.to_utf8(item)
        sep : U64
        sep = if acc.idx == 0 { 0 } else { 1 }
        ws_item = List.fold(bs, 2 + sep, |s, b| s + escaped_byte_len(b))
        gp_item = List.fold(bs, 4 + sep, |s, b| s + double_escaped_byte_len(b))
        { ws: acc.ws + ws_item, gp: acc.gp + gp_item, idx: acc.idx + 1 }
    })
    totals.ws <= max_snapshot_bytes and totals.gp <= max_snapshot_bytes
}

paste_line : Model, Str -> Model
paste_line = |model, line| {
    count = List.len(model.pending)
    words = raw_words(line)
    word = if List.len(words) == 1 and (List.first(Str.to_utf8(line)) ?? 32) != 32 { canon_word(Commands.arg(words, 0)) } else { "" }
    if word == "end" {
        if List.is_empty(model.pending) {
            fail(model, "Nothing was pasted, so the previous diff is kept.")
        } else {
            load(model, model.pending)
        }
    } else if word == "cancel" {
        { ..model, pasting: Bool.False, pending: [], ok: Bool.True, message: "Paste cancelled. The previous diff is kept." }
    } else {
        bytes = Str.to_utf8(line)
        if List.len(bytes) > max_line_bytes {
            fail(model, "Line ${(count + 1).to_str()} is over ${max_line_bytes.to_str()} bytes. The paste was dropped and the previous diff is kept.")
        } else if List.any(bytes, |b| b < 32 and b != 9) {
            fail(model, "Line ${(count + 1).to_str()} has a control character, which a diff line cannot hold. The paste was dropped.")
        } else if count >= max_lines {
            fail(model, "A diff can have up to ${max_lines.to_str()} lines here. The paste was dropped and the previous diff is kept.")
        } else {
            next_pending = List.append(model.pending, RocText.text_of(bytes))
            if !(lines_fit_snapshot_and_graph(next_pending)) {
                fail(model, "Line ${(count + 1).to_str()} exceeds the ${max_snapshot_bytes.to_str()}-byte snapshot limit (after JSON escaping). The paste was dropped and the previous diff is kept.")
            } else {
                { ..model, pending: next_pending, ok: Bool.True, message: "Pasting: ${plural(count + 1, "line")} so far. Send end when done, or cancel." }
            }
        }
    }
}

## Parse `diff` and show its summary, or keep the previous diff and say what
## is wrong.
load : Model, List(Str) -> Model
load = |model, diff| match parse(diff) {
    Bad(why) => fail(model, "${why} The previous diff is kept.")
    Parsed(found) => shown({ ..model, diff: diff, files: found.files, hunks: found.hunks, rev: model.rev + 1 }, "summary", 0)
}

# --- Parsing -------------------------------------------------------------------

Scan : {
    files : List(Str),
    hunks : List(Hunk),
    old_left : U64,
    new_left : U64,
    fresh : Bool,
    old_name : Str,
    error : Str,
    line_no : U64,
}

parse : List(Str) -> [Parsed({ files : List(Str), hunks : List(Hunk) }), Bad(Str)]
parse = |diff| {
    start = { files: [], hunks: [], old_left: 0, new_left: 0, fresh: Bool.False, old_name: "", error: "", line_no: 0 }
    done = List.fold(diff, start, |s, line| if s.error != "" { s } else { scan({ ..s, line_no: s.line_no + 1 }, line) })
    if done.error != "" {
        Bad(done.error)
    } else if in_hunk(done) {
        Bad("The diff ends inside hunk ${List.len(done.hunks).to_str()}: ${promise(done)}")
    } else if List.is_empty(done.hunks) {
        Bad("No hunks found. A unified diff has hunks that start @@ -a,b +c,d @@.")
    } else {
        Parsed({ files: done.files, hunks: done.hunks })
    }
}

in_hunk : Scan -> Bool
in_hunk = |s| s.old_left > 0 or s.new_left > 0

promise : Scan -> Str
promise = |s| {
    h = List.last(s.hunks) ?? blank_hunk
    "its header ${h.header} promises ${plural(h.old_len, "old line")} and ${plural(h.new_len, "new line")}."
}

blank_hunk : Hunk
blank_hunk = { file: 0, header: "", old_start: 0, old_len: 0, new_start: 0, new_len: 0, adds: 0, dels: 0, body: [] }

misfit : Scan -> Scan
misfit = |s| { ..s, error: "Line ${s.line_no.to_str()} does not fit hunk ${List.len(s.hunks).to_str()}: ${promise(s)}" }

## Change the hunk being read.
with_last : Scan, (Hunk -> Hunk) -> Scan
with_last = |s, change| match List.last(s.hunks) {
    Ok(h) => { ..s, hunks: List.append(List.drop_last(s.hunks, 1), change(h)) }
    Err(_) => s
}

scan : Scan, Str -> Scan
scan = |s, line| {
    first = List.first(Str.to_utf8(line)) ?? 32
    if in_hunk(s) {
        if first == 92 {
            with_last(s, |h| { ..h, body: List.append(h.body, line) })
        } else if first == 32 {
            if s.old_left == 0 or s.new_left == 0 {
                misfit(s)
            } else {
                text = if line == "" { " " } else { line }
                kept = with_last(s, |h| { ..h, body: List.append(h.body, text) })
                { ..kept, old_left: s.old_left - 1, new_left: s.new_left - 1 }
            }
        } else if first == 45 {
            if s.old_left == 0 {
                misfit(s)
            } else {
                kept = with_last(s, |h| { ..h, dels: h.dels + 1, body: List.append(h.body, line) })
                { ..kept, old_left: s.old_left - 1 }
            }
        } else if first == 43 {
            if s.new_left == 0 {
                misfit(s)
            } else {
                kept = with_last(s, |h| { ..h, adds: h.adds + 1, body: List.append(h.body, line) })
                { ..kept, new_left: s.new_left - 1 }
            }
        } else {
            misfit(s)
        }
    } else if Str.starts_with(line, "@@") {
        header(s, line)
    } else if Str.starts_with(line, "diff ") {
        words = List.keep_if(Str.split_on(line, " "), |w| w != "")
        { ..s, files: List.append(s.files, path_of(List.last(words) ?? "")), fresh: Bool.True, old_name: "" }
    } else if Str.starts_with(line, "--- ") {
        { ..s, old_name: path_of(drop_bytes(line, 4)) }
    } else if Str.starts_with(line, "+++ ") {
        path = path_of(drop_bytes(line, 4))
        name = if path == "/dev/null" { "${s.old_name} (deleted)" } else if s.old_name == "/dev/null" { "${path} (new)" } else { path }
        files = if s.fresh and !(List.is_empty(s.files)) { List.append(List.drop_last(s.files, 1), name) } else { List.append(s.files, name) }
        { ..s, files: files, fresh: Bool.False }
    } else if (first == 43 or first == 45) and line != "--" and line != "-- " {
        { ..s, error: "Line ${s.line_no.to_str()} adds or removes a line outside any hunk. Each hunk starts @@ -a,b +c,d @@." }
    } else {
        s
    }
}

## `@@ -a,b +c,d @@`, where a missing length means one line.
header : Scan, Str -> Scan
header = |s, line| {
    words = List.keep_if(Str.split_on(line, " "), |w| w != "")
    old = range(Commands.arg(words, 1), 45)
    new = range(Commands.arg(words, 2), 43)
    if Commands.arg(words, 0) != "@@" or Commands.arg(words, 3) != "@@" or !(old.ok) or !(new.ok) {
        { ..s, error: "Line ${s.line_no.to_str()} is not a hunk header of the form @@ -a,b +c,d @@." }
    } else if old.len == 0 and new.len == 0 {
        { ..s, error: "Line ${s.line_no.to_str()} starts a hunk with no lines." }
    } else {
        files = if List.is_empty(s.files) { ["(unnamed)"] } else { s.files }
        hunk = {
            file: List.len(files) - 1,
            header: "@@ ${Commands.arg(words, 1)} ${Commands.arg(words, 2)} @@",
            old_start: old.start,
            old_len: old.len,
            new_start: new.start,
            new_len: new.len,
            adds: 0,
            dels: 0,
            body: [],
        }
        { ..s, files: files, hunks: List.append(s.hunks, hunk), old_left: old.len, new_left: new.len, fresh: Bool.False }
    }
}

range : Str, U8 -> { ok : Bool, start : U64, len : U64 }
range = |word, sign| {
    bytes = Str.to_utf8(word)
    parts = Str.split_on(Str.from_utf8_lossy(List.drop_first(bytes, 1)), ",")
    start = number(Str.to_utf8(Commands.arg(parts, 0)))
    len = if List.len(parts) == 1 { 1 } else { number(Str.to_utf8(Commands.arg(parts, 1))) }
    ok = (List.first(bytes) ?? 0) == sign and List.len(parts) <= 2 and start != bad and len != bad and len <= max_lines
    { ok: ok, start: start, len: len }
}

bad : U64
bad = 1000000000000

## Up to nine decimal digits, or `bad`.
number : List(U8) -> U64
number = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 9 {
        bad
    } else {
        List.fold(bytes, 0, |acc, b| if acc == bad or b < 48 or b > 57 { bad } else { acc * 10 + (b - 48).to_u64() })
    }
}

drop_bytes : Str, U64 -> Str
drop_bytes = |text, n| Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), n))

## A file name from a ---, +++ or diff line: before any tab, without a/ or b/.
path_of : Str -> Str
path_of = |text| {
    name = List.first(Str.split_on(text, "\t")) ?? text
    if Str.starts_with(name, "a/") or Str.starts_with(name, "b/") { drop_bytes(name, 2) } else { name }
}

# --- Views ---------------------------------------------------------------------

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

## At most `width` bytes, padded with spaces to `width`.
fit : Str, U64 -> Str
fit = |text, width| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) >= width {
        Str.from_utf8_lossy(List.take_first(bytes, width))
    } else {
        Str.concat(text, Str.from_utf8_lossy(List.repeat(32, width - List.len(bytes))))
    }
}

clip : Str, U64 -> Str
clip = |text, width| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) > width { "${Str.from_utf8_lossy(List.take_first(bytes, width - 3))}..." } else { text }
}

pad_left : Str, U64 -> Str
pad_left = |text, width| {
    n = List.len(Str.to_utf8(text))
    if n >= width { text } else { Str.concat(Str.from_utf8_lossy(List.repeat(32, width - n)), text) }
}

tally : List(Hunk) -> Str
tally = |hunks| "+${List.fold(hunks, 0.U64, |a, h| a + h.adds).to_str()} -${List.fold(hunks, 0.U64, |a, h| a + h.dels).to_str()}"

## The first `max_shown` lines, and how many more there are.
capped : List(Str) -> List(Str)
capped = |rows| {
    n = List.len(rows)
    if n > max_shown { List.append(List.take_first(rows, max_shown - 1), "... and ${plural(n - max_shown + 1, "more line")}") } else { rows }
}

lines : Model -> List(Str)
lines = |model| if model.pasting {
    List.prepend(tool_lines(model), "Pasting a diff: send each line, then end, or cancel to keep the previous diff.")
} else if model.game_status == 1 {
    challenge_lines(model)
} else if model.game_status == 2 or model.game_status == 3 {
    List.concat(challenge_lines(model), tool_lines(model))
} else {
    tool_lines(model)
}

tool_lines : Model -> List(Str)
tool_lines = |model| {
    if List.is_empty(model.hunks) {
        []
    } else if model.mode == "summary" {
        capped(summary(model))
    } else {
        h = List.get(model.hunks, model.focus - 1) ?? blank_hunk
        name = List.get(model.files, h.file) ?? "(unnamed)"
        top = "Hunk ${model.focus.to_str()} of ${List.len(model.hunks).to_str()} in ${name}: ${tally([h])}"
        rest = if model.mode == "side" { side_rows(h) } else { List.prepend(List.map(h.body, |l| clip(l, 76)), h.header) }
        capped(List.prepend(rest, top))
    }
}

summary : Model -> List(Str)
summary = |model| {
    total = "${plural(List.len(model.files), "file")}, ${plural(List.len(model.hunks), "hunk")}, ${tally(model.hunks)}"
    numbered = List.map_with_index(model.hunks, |h, i| { h: h, k: i + 1 })
    per_file = List.map_with_index(model.files, |name, f| {
        mine = List.keep_if(numbered, |e| e.h.file == f)
        head = if List.is_empty(mine) { "${name}: no hunks" } else { "${name}: ${plural(List.len(mine), "hunk")}, ${tally(List.map(mine, |e| e.h))}" }
        List.prepend(List.map(mine, |e| "  hunk ${e.k.to_str()} ${e.h.header} +${e.h.adds.to_str()} -${e.h.dels.to_str()}"), head)
    })
    List.prepend(List.join(per_file), total)
}

## Old lines on the left and new on the right. Removed lines pair with the
## added lines that follow them; context lines sit on both sides.
Side : { old_no : U64, new_no : U64, rows : List(Str), gone : List(Str), came : List(Str) }

side_rows : Hunk -> List(Str)
side_rows = |h| {
    start = { old_no: h.old_start, new_no: h.new_start, rows: [], gone: [], came: [] }
    done = List.fold(h.body, start, |s, line| {
        first = List.first(Str.to_utf8(line)) ?? 32
        text = drop_bytes(line, 1)
        if first == 45 {
            { ..s, gone: List.append(s.gone, cell(s.old_no, "-", text)), old_no: s.old_no + 1 }
        } else if first == 43 {
            { ..s, came: List.append(s.came, cell(s.new_no, "+", text)), new_no: s.new_no + 1 }
        } else if first == 92 {
            s
        } else {
            flushed = flush(s)
            { ..flushed, rows: List.append(flushed.rows, row(cell(s.old_no, " ", text), cell(s.new_no, " ", text))), old_no: s.old_no + 1, new_no: s.new_no + 1 }
        }
    })
    flush(done).rows
}

flush : Side -> Side
flush = |s| {
    n = if List.len(s.gone) > List.len(s.came) { List.len(s.gone) } else { List.len(s.came) }
    paired = List.map_with_index(List.repeat(0, n), |_, i| row(List.get(s.gone, i) ?? "", List.get(s.came, i) ?? ""))
    { ..s, rows: List.concat(s.rows, paired), gone: [], came: [] }
}

cell_width : U64
cell_width = 36

cell : U64, Str, Str -> Str
cell = |no, sign, text| "${pad_left(no.to_str(), 4)} ${sign}${text}"

row : Str, Str -> Str
row = |left, right| "${fit(left, cell_width)} | ${clip(right, cell_width)}"

# --- Challenge mode --------------------------------------------------------------
## Arcade challenge: eight escalating rounds over built-in sample
## diffs. Guess the exact whole-number answer: tries and lives depend
## on heat (mercy 4 tries after a loss, normal 3/3, hotter campaigns
## fewer tries/lives for bigger awards), one hint a round shaving 15
## off the award and adding debt, streaks raising it, and a grade at
## the end. Status: 0 idle, 1 playing, 2 won, 3 lost. The viewer
## pauses while a round is live; quit leaves, reset restarts the
## campaign keeping the loaded diff and pin. Rounds 1-4 show their
## sample diff in the view and ask for a count in it; rounds 5-8
## summarise bigger samples by their hunk headers, so the count is
## worked out from the header arithmetic (old = context + removed,
## new = context + added). Every answer is derived by running the
## sample through this app's own `parse`, never written down separately.
##
## Anti-oracle / anti-farming rules: the campaign variant comes from
## the host seed and advances on every new campaign, and the campaign
## count shifts the deal on a second cycle, so a memorised answer list
## (or the `example` diff, which is deliberately not round 1's sample)
## does not carry over. Failing a round costs a life, does NOT reveal
## the answer, and reshuffles the variant, so too-high/too-low probing
## cannot be farmed into the next attempt. Debt from hints and from
## abandoning a campaign (reset/quit mid-round) caps the grade,
## survives reset, quit and snapshot restore, and only completing a
## campaign clears it, so cycling samples or hinting every round
## cannot earn a top grade. Winning raises the heat for the next
## campaign; losing eases it. Junk input is a loud ERROR that changes
## nothing but the message.
##
## How much a variant shifts each round's counts. Variant 0 is the base
## campaign; every other variant moves every answer. The campaign
## count shifts it further on a 5-cycle, so the combined deal only
## repeats after 20 campaigns and a memorised answer list (or cycling
## reset/quit back to a known variant) does not replay the same deal.
challenge_delta : U64, U64, U64 -> U64
challenge_delta = |level, variant, campaigns| {
    base = if variant == 0 {
        0
    } else if variant == 1 {
        level
    } else if variant == 2 {
        9 - level
    } else {
        level + 2
    }
    extra = if campaigns <= 1 { 0 } else { small_mod(campaigns - 1, 5) * 2 }
    base + extra
}

## Heat is the difficulty dial: 0 mercy (after a loss), 1 normal,
## 2-4 hotter after wins. Winning raises it for the next campaign,
## losing lowers it; abandoning a campaign leaves it where it was.
challenge_tries_max : U64 -> U64
challenge_tries_max = |heat| if heat == 0 { 4 } else if heat == 1 { 3 } else if heat <= 3 { 2 } else { 1 }

challenge_lives_max : U64 -> U64
challenge_lives_max = |heat| if heat >= 3 { 2 } else { 3 }

challenge_bonus : U64 -> U64
challenge_bonus = |heat| if heat > 1 { (heat - 1) * 20 } else { 0 }

## Debt (hints and mid-campaign abandonment) caps the grade. It
## survives reset, quit and snapshot restore, and only completing a
## campaign clears it for the next one.
debt_cap : U64 -> Str
debt_cap = |debt| if debt == 0 { "S" } else if debt <= 2 { "A" } else if debt <= 5 { "B" } else { "C" }

grade_rank : Str -> U64
grade_rank = |g| if g == "S" { 5 } else if g == "A" { 4 } else if g == "B" { 3 } else if g == "C" { 2 } else if g == "D" { 1 } else { 0 }

rank_grade : U64 -> Str
rank_grade = |r| if r >= 5 { "S" } else if r == 4 { "A" } else if r == 3 { "B" } else if r == 2 { "C" } else if r == 1 { "D" } else { "F" }

capped_grade : Str, U64 -> Str
capped_grade = |g, debt| {
    cap = grade_rank(debt_cap(debt))
    rank_grade(if grade_rank(g) > cap { cap } else { grade_rank(g) })
}

add_debt : U64, U64 -> U64
add_debt = |debt, n| if debt + n > 99 { 99 } else { debt + n }

next_variant : U64 -> U64
next_variant = |variant| if variant >= 3 { 0 } else { variant + 1 }

## A hunk body of `ctx` context, `dels` removed and `adds` added lines.
sample_hunk : Str, U64, U64, U64 -> List(Str)
sample_hunk = |hdr, ctx, dels, adds|
    List.concat([hdr], List.concat(List.repeat(" context", ctx), List.concat(List.repeat("-old", dels), List.repeat("+new", adds))))

challenge_sample : U64, U64, U64 -> List(Str)
challenge_sample = |level, variant, campaigns| {
    d = challenge_delta(level, variant, campaigns)
    if level == 1 {
        List.concat(
            ["diff --git a/greet.txt b/greet.txt", "--- a/greet.txt", "+++ b/greet.txt"],
            List.concat(sample_hunk("@@ -1,3 +1,4 @@", 2, 1, 2), sample_hunk("@@ -10,4 +11,${(6 + d).to_str()} @@", 2, 2, 4 + d))
        )
    } else if level == 2 {
        List.concat(
            List.concat(
                ["diff --git a/notes.txt b/notes.txt", "--- a/notes.txt", "+++ b/notes.txt"],
                List.concat(sample_hunk("@@ -1,${(4 + d).to_str()} +1,3 @@", 2, 2 + d, 1), sample_hunk("@@ -8,3 +7,4 @@", 2, 1, 2))
            ),
            List.concat(["diff --git a/todo.txt b/todo.txt", "--- a/todo.txt", "+++ b/todo.txt"], sample_hunk("@@ -1,5 +1,3 @@", 2, 3, 1))
        )
    } else if level == 3 {
        List.concat(
            ["diff --git a/poem.txt b/poem.txt", "--- a/poem.txt", "+++ b/poem.txt"],
            List.concat(sample_hunk("@@ -1,6 +1,7 @@", 5, 1, 2), sample_hunk("@@ -20,${(6 + d).to_str()} +21,${(5 + d).to_str()} @@", 4 + d, 2, 1))
        )
    } else if level == 4 {
        extras = List.map_with_index(List.repeat(0, d), |_, i| "diff --git a/extra${(i + 1).to_str()}.txt b/extra${(i + 1).to_str()}.txt")
        List.concat(
            [
                "diff --git a/run.sh b/run.sh",
                "old mode 100644",
                "new mode 100755",
                "diff --git a/new.txt b/new.txt",
                "--- /dev/null",
                "+++ b/new.txt",
                "@@ -0,0 +1,2 @@",
                "+a",
                "+b",
                "diff --git a/old.txt b/old.txt",
                "--- a/old.txt",
                "+++ /dev/null",
                "@@ -1,2 +0,0 @@",
                "-gone",
                "-away",
                "diff --git a/main.txt b/main.txt",
                "--- a/main.txt",
                "+++ b/main.txt",
                "@@ -1,3 +1,3 @@",
                " head",
                "-mid",
                "+middle",
                " tail",
            ],
            extras
        )
    } else if level == 5 {
        sample_hunk("@@ -20,18 +20,${(25 + d).to_str()} @@", 12, 6, 13 + d)
    } else if level == 6 {
        List.concat(sample_hunk("@@ -1,${(22 + d).to_str()} +1,14 @@", 9, 13 + d, 5), sample_hunk("@@ -40,26 +32,29 @@", 11, 15, 18))
    } else if level == 7 {
        List.concat(
            List.concat(["diff --git a/a.txt b/a.txt", "--- a/a.txt", "+++ b/a.txt"], sample_hunk("@@ -1,${(30 + d).to_str()} +1,${(33 + d).to_str()} @@", 18 + d, 12, 15)),
            List.concat(
                List.concat(["diff --git a/b.txt b/b.txt", "--- a/b.txt", "+++ b/b.txt"], sample_hunk("@@ -1,25 +1,27 @@", 16, 9, 11)),
                List.concat(["diff --git a/c.txt b/c.txt", "--- a/c.txt", "+++ b/c.txt"], sample_hunk("@@ -1,20 +1,22 @@", 13, 7, 9))
            )
        )
    } else if level == 8 {
        List.concat(
            sample_hunk("@@ -1,34 +1,${(39 + d).to_str()} @@", 20, 14, 19 + d),
            List.concat(sample_hunk("@@ -50,29 +55,34 @@", 18, 11, 16), sample_hunk("@@ -90,24 +95,28 @@", 15, 9, 13))
        )
    } else {
        []
    }
}

challenge_prompt : U64, U64, U64 -> Str
challenge_prompt = |level, variant, campaigns| {
    d = challenge_delta(level, variant, campaigns)
    if level == 1 {
        "The greet.txt sample below: how many lines are added (+) in all?"
    } else if level == 2 {
        "The two-file sample below: how many lines are removed (-) in all?"
    } else if level == 3 {
        "The poem.txt sample below: how many context lines (leading space) are there in all?"
    } else if level == 4 {
        "The sample below: how many files changed in all?"
    } else if level == 5 {
        "A hunk @@ -20,18 +20,${(25 + d).to_str()} @@ removes 6 lines. How many lines does it add?"
    } else if level == 6 {
        "Two hunks, @@ -1,${(22 + d).to_str()} +1,14 @@ with 9 context lines and @@ -40,26 +32,29 @@ with 11 context lines: how many lines are removed in all?"
    } else if level == 7 {
        "Three files have hunks @@ -1,${(30 + d).to_str()} +1,${(33 + d).to_str()} @@ removing 12 lines, @@ -1,25 +1,27 @@ removing 9 and @@ -1,20 +1,22 @@ removing 7: how many context lines in all?"
    } else if level == 8 {
        "Three hunks, @@ -1,34 +1,${(39 + d).to_str()} @@ with 20 context lines, @@ -50,29 +55,34 @@ with 18 context and @@ -90,24 +95,28 @@ with 15 context: how many lines changed in all (added + removed)?"
    } else {
        "No round."
    }
}

total_adds : List(Hunk) -> U64
total_adds = |hunks| List.fold(hunks, 0, |a, h| a + h.adds)

total_dels : List(Hunk) -> U64
total_dels = |hunks| List.fold(hunks, 0, |a, h| a + h.dels)

total_context : List(Hunk) -> U64
total_context = |hunks|
    List.fold(hunks, 0, |a, h| a + List.fold(h.body, 0, |n, line| if (List.first(Str.to_utf8(line)) ?? 0) == 32 { n + 1 } else { n }))

## The round's answer, counted by this app's own parser over the sample.
challenge_answer : U64, U64, U64 -> U64
challenge_answer = |level, variant, campaigns| match parse(challenge_sample(level, variant, campaigns)) {
    Parsed(found) =>
        if level == 1 or level == 5 {
            total_adds(found.hunks)
        } else if level == 2 or level == 6 {
            total_dels(found.hunks)
        } else if level == 3 or level == 7 {
            total_context(found.hunks)
        } else if level == 4 {
            List.len(found.files)
        } else if level == 8 {
            total_adds(found.hunks) + total_dels(found.hunks)
        } else {
            0
        }
    Bad(_) => 0
}

## Method hints only: no partial counts, so a hint never hands over a
## piece of the answer that probing could complete for free.
challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 {
    "The +++ line is a file header, not an addition. Count + lines inside the two hunks only."
} else if level == 2 {
    "The --- lines are file headers, not removals. Count - lines inside the hunks of both files."
} else if level == 3 {
    "Context lines start with a space and sit in both versions. Count them in both hunks."
} else if level == 4 {
    "A mode-only change still counts as a changed file, and so do a new file and a deleted file."
} else if level == 5 {
    "Context = old length - removed; added = new length - context."
} else if level == 6 {
    "Removed = old length - context, worked out per hunk and added together."
} else if level == 7 {
    "Context = old length - removed, per file, then added together."
} else if level == 8 {
    "Per hunk, removed = old - context and added = new - context; add all three hunks."
} else {
    "No hint."
}

challenge_grade : Model -> Str
challenge_grade = |m| if m.game_status == 2 {
    perfect = perfect_before(9, m.game_heat)
    raw = if m.game_score + 120 >= perfect and m.game_lives == challenge_lives_max(m.game_heat) {
        "S"
    } else if m.game_score + 420 >= perfect {
        "A"
    } else if m.game_score + 820 >= perfect {
        "B"
    } else {
        "C"
    }
    capped_grade(raw, m.game_debt)
} else if m.game_status == 3 {
    if m.game_level >= 7 { "D" } else { "F" }
} else {
    "-"
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Debt: ${m.game_debt.to_str()} (grade cap ${debt_cap(m.game_debt)})  Heat: ${m.game_heat.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Grade ${challenge_grade(m)}. Final score: ${m.game_score.to_str()} with ${m.game_lives.to_str()} ${if m.game_lives == 1 { "life" } else { "lives" }} left. Type next for a fresh campaign."
} else if m.game_status == 3 {
    "GAME OVER. Grade ${challenge_grade(m)} (reached round ${m.game_level.to_str()}/8). Final score: ${m.game_score.to_str()}. Type next to retry with a fresh sample."
} else {
    "No game running. Type play to start the 8-round challenge."
}

## The declared, state-aware button row. Every label works verbatim as
## a command in the state where it is shown.
buttons_line : Model -> Str
buttons_line = |m| if m.pasting {
    "Buttons: [End] [Cancel]"
} else if m.game_status == 1 {
    hint_btn = if m.game_hints >= 1 { "" } else { " [Hint]" }
    plus_btn = if m.game_pick >= 1000000 { "" } else { " [+]" }
    minus_btn = if m.game_pick <= 1 { "" } else { " [-]" }
    "Buttons:${hint_btn} [Guess]${plus_btn}${minus_btn} [Score] [Quit]"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [Next] [Again] [Score] [Quit]"
} else if List.is_empty(m.hunks) {
    "Buttons: [Play] [Example] [Help]"
} else {
    nav = if m.focus < List.len(m.hunks) { " [Next]" } else { "" }
    back = if m.focus > 1 { " [Prev]" } else { "" }
    "Buttons: [Play] [Stats]${nav}${back} [Example] [Help]"
}

challenge_actions : Model -> List({ id : Str, action : Str, label : Str })
challenge_actions = |m| if m.pasting {
    [
        { id: "end", action: "end", label: "End" },
        { id: "cancel", action: "cancel", label: "Cancel" },
    ]
} else if m.game_status == 1 {
    hint_btn = if m.game_hints >= 1 { [] } else { [{ id: "hint", action: "hint", label: "Hint" }] }
    plus_btn = if m.game_pick >= 1000000 { [] } else { [{ id: "plus", action: "+", label: "+" }] }
    minus_btn = if m.game_pick <= 1 { [] } else { [{ id: "minus", action: "-", label: "-" }] }
    List.concat(
        List.concat(hint_btn, [{ id: "guess", action: "guess", label: "Guess" }]),
        List.concat(plus_btn, List.concat(minus_btn, [{ id: "score", action: "score", label: "Score" }, { id: "quit", action: "quit", label: "Quit" }]))
    )
} else if m.game_status == 2 or m.game_status == 3 {
    [
        { id: "next", action: "next", label: "Next" },
        { id: "again", action: "again", label: "Again" },
        { id: "score", action: "score", label: "Score" },
        { id: "quit", action: "quit", label: "Quit" },
    ]
} else if List.is_empty(m.hunks) {
    [
        { id: "play", action: "play", label: "Play" },
        { id: "example", action: "example", label: "Example" },
        { id: "help", action: "help", label: "Help" },
    ]
} else {
    nav = if m.focus < List.len(m.hunks) { [{ id: "next", action: "next", label: "Next" }] } else { [] }
    back = if m.focus > 1 { [{ id: "prev", action: "prev", label: "Prev" }] } else { [] }
    List.concat(
        List.concat([{ id: "play", action: "play", label: "Play" }, { id: "stats", action: "stats", label: "Stats" }], nav),
        List.concat(back, [{ id: "example", action: "example", label: "Example" }, { id: "help", action: "help", label: "Help" }])
    )
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["Challenge: type play for 8 rounds, guess the exact answer, hint helps, next restarts."]
} else if m.game_status == 1 {
    last = if m.game_lives == 1 or m.game_tries == 1 { ["DANGER: last ${if m.game_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if m.game_tries == 1 { "a life and reshuffles the sample" } else { "a try" }}!"] } else { [] }
    sample = if m.game_level <= 4 { List.map(challenge_sample(m.game_level, m.game_variant, m.game_campaigns), |line| "  ${line}") } else { [] }
    tries_word = if challenge_tries_max(m.game_heat) == 1 { "One" } else if challenge_tries_max(m.game_heat) == 2 { "Two" } else if challenge_tries_max(m.game_heat) == 4 { "Four" } else { "Three" }
    base = [
        "GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level, m.game_variant, m.game_campaigns)}",
        challenge_score_text(m),
        "DANGER: ${tries_word} wrong guesses lose a life and reshuffle the sample without revealing the answer; zero lives ends the campaign. Awards grow each round, with your streak, and with heat. Hints and abandoning the campaign add debt that caps your grade.",
        "Guess with guess <n> or a bare number; + / - moves the pick by 1 (up/down = 10), guess commits it. One hint per round (-15 award, +1 debt).",
    ]
    List.concat(List.concat(base, sample), last)
} else {
    [challenge_score_text(m)]
}

challenge_paused : Model -> Model
challenge_paused = |model| { ..model, ok: Bool.False, message: "The diff viewer is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first. Your loaded diff is untouched." }

## A fresh campaign: score, lives and tries reset, the variant advances
## past the last campaign's (the first comes from the host seed), and
## the loaded diff, focus, mode and pin are setup that survives.
challenge_start : Model -> Model
challenge_start = |m| {
    variant = if m.game_campaigns == 0 { m.game_variant } else { next_variant(m.game_variant) }
    campaigns = m.game_campaigns + 1
    heat = if m.game_status == 2 {
        if m.game_heat >= 4 { 4 } else { m.game_heat + 1 }
    } else if m.game_status == 3 {
        if m.game_heat == 0 { 0 } else { m.game_heat - 1 }
    } else {
        m.game_heat
    }
    debt = if m.game_status == 2 or m.game_status == 3 { 0 } else { m.game_debt }
    heat_note = if heat > m.game_heat {
        " Heat rises to ${heat.to_str()}: fewer tries, bigger awards."
    } else if heat < m.game_heat {
        " Heat eases to ${heat.to_str()}."
    } else if debt > 0 {
        " Debt ${debt.to_str()} carries over and caps your grade at ${debt_cap(debt)}."
    } else {
        ""
    }
    { ..m, rev: m.rev + 1, game_level: 1, game_score: 0, game_lives: challenge_lives_max(heat), game_tries: challenge_tries_max(heat), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: variant, game_campaigns: campaigns, game_debt: debt, game_heat: heat, ok: Bool.True, message: "Round 1/8: ${challenge_prompt(1, variant, campaigns)} Guess the exact whole number. Fresh sample every campaign; the example diff is not the answer.${heat_note}" }
}

challenge_start_cmd : Model -> Model
challenge_start_cmd = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Reset restarts the campaign and keeps your diff." }
} else {
    challenge_start(model)
}

challenge_next_cmd : Model -> Model
challenge_next_cmd = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next starts a fresh campaign after a win or loss." }
} else {
    challenge_start(model)
}

## Reset restarts the campaign (fresh variant, score wiped) while
## keeping the diff and pin; while idle it changes nothing and says so,
## instead of wiping the workspace.
challenge_reset : Model -> Model
challenge_reset = |model| if model.game_status == 0 {
    { ..model, ok: Bool.True, message: "Nothing to reset: your diff, pin${if model.game_debt > 0 { ", debt ${model.game_debt.to_str()}" } else { "" }} and place are kept. Type play to start the challenge, or clear to drop the diff." }
} else if model.game_status == 1 {
    started = challenge_start({ ..model, game_debt: add_debt(model.game_debt, 2) })
    { ..started, message: "Campaign abandoned and restarted with a fresh sample (+2 debt, grade cap ${debt_cap(started.game_debt)}); your diff and pin are kept. ${started.message}" }
} else {
    started = challenge_start(model)
    { ..started, message: "Campaign restarted with a fresh sample; your diff and pin are kept. ${started.message}" }
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    debt = if m.game_status == 1 { add_debt(m.game_debt, 2) } else { 0 }
    heat = if m.game_status == 2 {
        if m.game_heat >= 4 { 4 } else { m.game_heat + 1 }
    } else if m.game_status == 3 {
        if m.game_heat == 0 { 0 } else { m.game_heat - 1 }
    } else {
        m.game_heat
    }
    { ..m, rev: m.rev + 1, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_debt: debt, game_heat: heat, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}.${if m.game_status == 1 { " Abandoning adds +2 debt (now ${debt.to_str()}, grade cap ${debt_cap(debt)}), which survives until you complete a campaign." } else { "" }} Type play for a fresh sample, or use the viewer; your diff is kept." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 1 {
    { ..m, ok: Bool.False, message: "Hint already used this round, so no extra charge: ${challenge_hint(m.game_level)}" }
} else {
    { ..m, rev: m.rev + 1, game_hints: 1, game_debt: add_debt(m.game_debt, 1), ok: Bool.True, message: "Hint (-15 award, +1 debt, once per round): ${challenge_hint(m.game_level)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if up and m.game_pick >= 1000000 {
    { ..m, ok: Bool.False, message: "Pick is already at the 1000000 cap. Type guess to commit it, or - to move it down." }
} else if !(up) and m.game_pick <= 1 {
    { ..m, ok: Bool.False, message: "Pick is already 1, the smallest guess. Type guess to commit it, or + to move it up." }
} else {
    moved = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    pick = if moved > 1000000 { 1000000 } else { moved }
    { ..m, rev: m.rev + 1, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level, m.game_variant, m.game_campaigns) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + challenge_bonus(m.game_heat)
        paid = if award > 15 * m.game_hints { award - 15 * m.game_hints } else { 10 }
        score = m.game_score + paid
        if m.game_level >= 8 {
            won = { ..m, rev: m.rev + 1, game_score: score, game_status: 2, game_streak: m.game_streak + 1, ok: Bool.True }
            { ..won, message: "Correct! +${paid.to_str()} points. YOU WIN! Grade ${challenge_grade(won)}. Final score: ${score.to_str()}. Type next for a fresh campaign." }
        } else {
            next_level = m.game_level + 1
            { ..m, rev: m.rev + 1, game_level: next_level, game_score: score, game_tries: challenge_tries_max(m.game_heat), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level, m.game_variant, m.game_campaigns)}" }
        }
    } else {
        answer = challenge_answer(m.game_level, m.game_variant, m.game_campaigns)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap <= 2 or gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, rev: m.rev + 1, game_tries: tries, game_pick: if guess > 1000000 { 1000000 } else { guess }, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            variant = next_variant(m.game_variant)
            { ..m, rev: m.rev + 1, game_lives: lives, game_tries: challenge_tries_max(m.game_heat), game_hints: 0, game_streak: 0, game_pick: 1, game_variant: variant, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed and a life is lost. The answer is not revealed and the sample is reshuffled, so those guesses do not carry over. ${lives.to_str()} lives left; same round, fresh sample: ${challenge_prompt(m.game_level, variant, m.game_campaigns)}" }
        } else {
            lost = { ..m, rev: m.rev + 1, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True }
            { ..lost, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Grade ${challenge_grade(lost)}. Final score: ${m.game_score.to_str()}. Type next to retry with a fresh sample." }
        }
    }
}

## A typed guess must be a whole number from 1; a bad one costs no try.
challenge_guess_text : Model, Str -> Model
challenge_guess_text = |model, text| {
    n = number(Str.to_utf8(text))
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if n == bad or n == 0 {
        junk(model, "Guess a whole number from 1, like guess 5. That costs no try.")
    } else {
        challenge_guess(model, n)
    }
}

challenge_guess_cmd : Model, List(Str) -> Model
challenge_guess_cmd = |model, words| if List.len(words) == 1 {
    challenge_guess(model, model.game_pick)
} else if List.len(words) == 2 {
    challenge_guess_text(model, Commands.arg(words, 1))
} else {
    junk(model, "Try guess <n> with a whole number, like guess 5. That costs no try.")
}

## Tamper-evident checksum over the suffix fields: editing the score,
## level or lives in a snapshot without recomputing it drops the
## campaign on restore (the diff still restores). Debt/heat ride as
## additive fields after the checksum, folded into it; a clean
## campaign (debt 0, heat 1) emits the previous 12-field suffix
## byte-for-byte, and a clean idle snapshot stays plain workspace JSON.
challenge_check : U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64, U64 -> U64
challenge_check = |level, score, lives, tries, status, hints, streak, pick, variant, campaigns, seed, debt, heat|
    17 + level * 1009 + score * 97 + lives * 101 + tries * 103 + status * 107 + hints * 109 + streak * 113 + pick * 127 + variant * 131 + campaigns * 137 + seed * 139 + debt * 149 + (if heat == 1 { 0 } else { (heat + 2) * 151 })

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 and m.game_debt == 0 and m.game_heat == 1 {
    ""
} else {
    check = challenge_check(m.game_level, m.game_score, m.game_lives, m.game_tries, m.game_status, m.game_hints, m.game_streak, m.game_pick, m.game_variant, m.game_campaigns, m.game_seed, m.game_debt, m.game_heat)
    base = "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.game_variant.to_str()} ${m.game_campaigns.to_str()} ${m.game_seed.to_str()} ${check.to_str()}"
    if m.game_debt == 0 and m.game_heat == 1 {
        base
    } else {
        "${base} ${m.game_debt.to_str()} ${m.game_heat.to_str()}"
    }
}

## The most score a campaign can legitimately hold before `level`
## (level 9 = a completed campaign): perfect-play awards at this heat.
perfect_before : U64, U64 -> U64
perfect_before = |level, heat| if level <= 1 {
    0
} else {
    perfect_before(level - 1, heat) + 60 + 20 * challenge_tries_max(heat) + 10 * (level - 1) + 25 * (level - 2) + challenge_bonus(heat)
}

## The least score reaching this point can hold: every completed round
## paid at least its last-try, hinted, streakless award.
score_floor : U64, U64, U64 -> U64
score_floor = |level, status, heat| {
    done = if status == 2 { 8 } else if level == 0 { 0 } else { level - 1 }
    floor_rounds(done, heat)
}

floor_rounds : U64, U64 -> U64
floor_rounds = |done, heat| if done == 0 {
    0
} else {
    floor_rounds(done - 1, heat) + 65 + 10 * done + challenge_bonus(heat)
}

## Apply a validated "; game ..." snapshot suffix to a restored model.
## The legacy 8-field suffix (no variant/checksum) still restores, as
## variant 0, but with debt 3 so a forged legacy win cannot claim a
## top grade; the 12-field suffix must carry its checksum, and the
## additive 14-field form carries debt/heat (including idle debt left
## by quitting). Every field is bounds-checked before any arithmetic
## on it, and score/streak/lives must be attainable at that heat.
## Anything else leaves the model idle, with its diff intact.
challenge_apply_suffix : Model, List(Str) -> Model
challenge_apply_suffix = |m, words| {
    legacy = List.len(words) == 8
    extended = List.len(words) == 14
    level = number(Str.to_utf8(Commands.arg(words, 0)))
    score = number(Str.to_utf8(Commands.arg(words, 1)))
    lives = number(Str.to_utf8(Commands.arg(words, 2)))
    tries = number(Str.to_utf8(Commands.arg(words, 3)))
    status = number(Str.to_utf8(Commands.arg(words, 4)))
    hints = number(Str.to_utf8(Commands.arg(words, 5)))
    streak = number(Str.to_utf8(Commands.arg(words, 6)))
    pick = number(Str.to_utf8(Commands.arg(words, 7)))
    variant = if legacy { 0 } else { number(Str.to_utf8(Commands.arg(words, 8))) }
    campaigns = if legacy { 1 } else { number(Str.to_utf8(Commands.arg(words, 9))) }
    seed = if legacy { 0 } else { number(Str.to_utf8(Commands.arg(words, 10))) }
    check = if legacy { 0 } else { number(Str.to_utf8(Commands.arg(words, 11))) }
    debt = if legacy { 3 } else if extended { number(Str.to_utf8(Commands.arg(words, 12))) } else { 0 }
    heat = if extended { number(Str.to_utf8(Commands.arg(words, 13))) } else { 1 }
    bounded =
        (legacy or List.len(words) == 12 or extended)
        and level <= 8 and score <= 100000 and lives <= 3 and tries <= 4
        and status <= 3 and streak <= 8 and pick >= 1 and pick <= 1000000
        and variant <= 3 and campaigns >= 1 and campaigns <= 9999 and seed <= 999
        and debt <= 99 and heat <= 4
        and (if legacy { hints <= 99 } else { hints <= 1 })
    if !(bounded) {
        m
    } else {
        deficit = if status == 2 {
            8 - streak
        } else if status == 1 and level > 1 and streak < level {
            (level - 1) - streak
        } else {
            0
        }
        score_cap = if status == 2 {
            perfect_before(9, heat)
        } else {
            perfect_before(level, heat)
        }
        attainable = legacy or (
            score >= score_floor(level, status, heat)
            and score + 25 * deficit <= score_cap
            and (status != 0 or (extended and level == 0 and score == 0 and lives == 3 and tries == 3 and hints == 0 and streak == 0 and pick == 1 and (debt > 0 or heat != 1)))
            and (status != 1 or (level >= 1 and lives >= 1 and lives <= challenge_lives_max(heat) and tries >= 1 and tries <= challenge_tries_max(heat) and (if level == 1 { streak == 0 } else { streak >= 1 and streak <= level - 1 }) and (lives < challenge_lives_max(heat) or streak == level - 1)))
            and (status != 2 or (level == 8 and lives >= 1 and lives <= challenge_lives_max(heat) and tries >= 1 and tries <= challenge_tries_max(heat) and streak >= 1))
            and (status != 3 or (level >= 1 and lives == 0 and tries == 0 and streak == 0))
        )
        legacy_ok = !(legacy) or (
            level >= 1 and status >= 1 and score <= score_cap
            and (status != 1 or (lives >= 1 and tries >= 1 and tries <= 3 and streak < level))
            and (status != 2 or (level == 8 and lives >= 1 and tries >= 1 and tries <= 3))
            and (status != 3 or (lives == 0 and tries == 0 and streak == 0))
        )
        if attainable and legacy_ok and (legacy or check == challenge_check(level, score, lives, tries, status, hints, streak, pick, variant, campaigns, seed, debt, heat)) {
            applied = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, game_variant: variant, game_campaigns: campaigns, game_seed: seed, game_debt: debt, game_heat: heat, ok: Bool.True }
            { ..applied, message: challenge_score_text(applied) }
        } else {
            m
        }
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

# --- Snapshots -----------------------------------------------------------------

## `dpv1 <mode> <focus> <lines>`: the lines joined by \n, with \ written \\.
persistence_hint : Model -> Str
persistence_hint = |model|
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or !List.is_empty(model.hunks) {
        "auto_saved"
    } else {
        "ephemeral"
    }

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jobj : List(Str) -> Str
jobj = |pairs| "{${Str.join_with(pairs, ",")}}"

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"mode\":${jq(model.mode)}",
    "\"focus\":${U64.to_str(model.focus)}",
    "\"diff\":${jarr(List.map(model.diff, jq))}",
])

## Challenge state rides as a checksummed "; game ..." suffix line, only while a
## campaign exists (playing, won or lost), so an idle snapshot is
## byte-for-byte the workspace JSON and legacy snapshots restore idle. If
## the suffix would push a cliff-edge diff past the snapshot bound, the
## diff alone is kept and the campaign is dropped rather than the diff.
snapshot : Model -> Str
snapshot = |m| {
    base = if List.is_empty(m.hunks) and !m.pinned and m.rev == 0 {
        ""
    } else {
        workspace_snapshot_json(m)
    }
    suffix = challenge_suffix(m)
    if suffix == "" {
        base
    } else {
        combined = "${base}\n${suffix}"
        if Str.count_utf8_bytes(combined) <= max_snapshot_bytes { combined } else { base }
    }
}

parse_u64_str : Str -> Try(U64, [Bad])
parse_u64_str = |s| {
    bs = Str.to_utf8(s)
    n = List.len(bs)
    if n == 0 or n > 18 {
        Err(Bad)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(_) => Err(Bad)
            Ok(v) =>
                if b >= 48 and b <= 57 {
                    Ok(v * 10 + U8.to_u64(b - 48))
                } else {
                    Err(Bad)
                }
        })
    }
}

j_str : RocJson, Str -> Try(Str, [Bad])
j_str = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_u64 : RocJson, Str -> Try(U64, [Bad])
j_u64 = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => parse_u64_str(ns)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_bool : RocJson, Str -> Try(Bool, [Bad])
j_bool = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_arr : RocJson, Str -> Try(List(RocJson), [Bad])
j_arr = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(arr) => Ok(arr)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

decode_diff_lines : List(RocJson) -> Try(List(Str), [Bad])
decode_diff_lines = |arr|
    if List.len(arr) > max_lines {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(out) => match RocJson.as_string(item) {
                Ok(s) => {
                    bs = Str.to_utf8(s)
                    if List.len(bs) <= max_line_bytes and !List.any(bs, |b| b < 32 and b != 9) {
                        Ok(List.append(out, RocText.text_of(bs)))
                    } else {
                        Err(Bad)
                    }
                }
                _ => Err(Bad)
            }
        })
    }

restore_workspace_json : RocJson -> Model
restore_workspace_json = |root|
    match (j_str(root, "schema"), j_u64(root, "v"), j_str(root, "app_id"), j_u64(root, "rev"), j_bool(root, "pinned"), j_str(root, "mode"), j_u64(root, "focus"), j_arr(root, "diff")) {
        (Ok(sc), Ok(ver), Ok(aid), Ok(rev), Ok(pinned), Ok(mode), Ok(focus), Ok(diff_arr)) if sc == "id.workspace/v1" and ver == 1 and aid == app_id =>
            match decode_diff_lines(diff_arr) {
                Err(_) => init(0)
                Ok(diff_lines) =>
                    if List.is_empty(diff_lines) {
                        if mode == "summary" and focus == 0 {
                            { ..init(0), rev, pinned, message: if pinned { "Workspace pinned (persistence_hint: pinned_permanent)." } else { help } }
                        } else {
                            init(0)
                        }
                    } else {
                        loaded = load(init(0), diff_lines)
                        pinned_msg = if pinned { "Workspace pinned (persistence_hint: pinned_permanent)." } else { loaded.message }
                        if !(loaded.ok) or List.is_empty(loaded.hunks) {
                            init(0)
                        } else if mode == "summary" and focus == 0 {
                            { ..loaded, rev, pinned, message: pinned_msg }
                        } else if (mode == "hunk" or mode == "side") and focus >= 1 and focus <= List.len(loaded.hunks) {
                            sh = shown(loaded, mode, focus)
                            { ..sh, rev, pinned, message: if pinned { pinned_msg } else { sh.message } }
                        } else {
                            init(0)
                        }
                    }
            }
        _ => init(0)
    }

restore_legacy_dpv1 : Str -> Model
restore_legacy_dpv1 = |text| {
    if !(Str.starts_with(text, "dpv1 ")) {
        init(0)
    } else {
        bytes = Str.to_utf8(text)
        rest = List.drop_first(bytes, 5)
        mode_end = first_space(rest)
        mode = Str.from_utf8_lossy(List.take_first(rest, mode_end))
        after = List.drop_first(rest, mode_end + 1)
        focus_end = first_space(after)
        focus = number(List.take_first(after, focus_end))
        decoded = unescape(List.drop_first(after, focus_end + 1))
        loaded = load(init(0), decoded.lines)
        if !(decoded.ok) or !(loaded.ok) or List.is_empty(loaded.hunks) {
            init(0)
        } else if mode == "summary" and focus == 0 {
            loaded
        } else if (mode == "hunk" or mode == "side") and focus >= 1 and focus <= List.len(loaded.hunks) {
            shown(loaded, mode, focus)
        } else {
            init(0)
        }
    }
}

restore : Str -> Model
restore = |raw| {
    if raw == "" or Str.count_utf8_bytes(raw) > max_snapshot_bytes {
        init(0)
    } else {
        parts = Str.split_on(raw, "\n; game ")
        if List.len(parts) == 2 {
            base = restore_base(Commands.arg(parts, 0))
            if base == init(0) {
                base
            } else {
                challenge_apply_suffix(base, Str.split_on(Commands.arg(parts, 1), " "))
            }
        } else {
            restore_base(raw)
        }
    }
}

restore_base : Str -> Model
restore_base = |raw| {
    if raw == "" or Str.count_utf8_bytes(raw) > max_snapshot_bytes {
        init(0)
    } else if Str.starts_with(raw, "{") {
        match RocJson.decode_bounded(raw, max_snapshot_bytes) {
            Ok(root) => restore_workspace_json(root)
            Err(_) => init(0)
        }
    } else {
        restore_legacy_dpv1(raw)
    }
}

build_graph_proposal : Model, Str -> Str
build_graph_proposal = |model, ws_json| {
    hint = persistence_hint(model)
    ops = [
        Document("id.workspace/v1:${app_id}:workspace", ws_json),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", app_id),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", U64.to_i64_wrap(model.rev)),
        BoolProperty("$0", "pinned", model.pinned),
        IntProperty("$0", "hunk_count", U64.to_i64_wrap(List.len(model.hunks))),
    ]
    match Graph.plan_with_limits(ops, { operations: 64, bytes: 65536 }) {
        Ok(plan_json) => plan_json
        Err(_) => "{\"operations\":[]}"
    }
}

build_backup_manifest_json : Model, Str, Str -> Str
build_backup_manifest_json = |model, gp_str, ws_str|
    Backup.manifest_json(app_id, "${app_id}-rev-${U64.to_str(model.rev)}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp_str),
        Backup.artifact("instances/${app_id}/workspace.json", "application/json", ws_str),
    ])

records : Model -> Str
records = |model| {
    ws_json = workspace_snapshot_json(model)
    gp_str = build_graph_proposal(model, ws_json)
    hint = persistence_hint(model)
    ws_export = jobj([
        "\"schema\":\"id.workspace/v1\"",
        "\"app_id\":${jq(app_id)}",
        "\"rev\":${U64.to_str(model.rev)}",
        "\"pinned\":${jbool(model.pinned)}",
        "\"mode\":${jq(model.mode)}",
        "\"focus\":${U64.to_str(model.focus)}",
        "\"file_count\":${U64.to_str(List.len(model.files))}",
        "\"hunk_count\":${U64.to_str(List.len(model.hunks))}",
    ])
    backup_obj = build_backup_manifest_json(model, gp_str, ws_json)
    jobj([
        "\"app_id\":${jq(app_id)}",
        "\"message\":${jq(model.message)}",
        "\"ok\":${jbool(model.ok)}",
        "\"game\":${jq(challenge_suffix(model))}",
        "\"buttons\":${jq(buttons_line(model))}",
        "\"lines\":${jarr(List.map(lines(model), jq))}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${jq(hint)}",
        "\"workspace_export\":${ws_export}",
        "\"graph_proposal\":${jq(gp_str)}",
        "\"backup_manifest\":${backup_obj}",
    ])
}

first_space : List(U8) -> U64
first_space = |bytes| List.fold(bytes, { i: 0, found: List.len(bytes) }, |acc, b| if acc.found == List.len(bytes) and b == 32 { { i: acc.i + 1, found: acc.i } } else { { ..acc, i: acc.i + 1 } }).found

## Undo the snapshot's escapes: \n ends a line and \\ is one backslash.
unescape : List(U8) -> { ok : Bool, lines : List(Str) }
unescape = |bytes| {
    start = { ok: Bool.True, slash: Bool.False, cur: [], lines: [] }
    done = List.fold(bytes, start, |s, b| {
        if !(s.ok) {
            s
        } else if s.slash {
            if b == 110 {
                { ..s, slash: Bool.False, cur: [], lines: List.append(s.lines, Str.from_utf8_lossy(s.cur)) }
            } else if b == 92 {
                { ..s, slash: Bool.False, cur: List.append(s.cur, 92) }
            } else {
                { ..s, ok: Bool.False }
            }
        } else if b == 92 {
            { ..s, slash: Bool.True }
        } else if b < 32 and b != 9 {
            { ..s, ok: Bool.False }
        } else {
            { ..s, cur: List.append(s.cur, b) }
        }
    })
    { ok: done.ok and !(done.slash), lines: List.append(done.lines, Str.from_utf8_lossy(done.cur)) }
}

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, inputs| List.fold(inputs, model, |m, line| update(m, 1, line))

pasted : List(Str) -> Model
pasted = |diff| run(init(0), List.concat(List.prepend(diff, "paste"), ["end"]))

# The worked example: one file, two hunks, five lines added and three removed.
expect lines(example(init(0))) == [
    "1 file, 2 hunks, +5 -3",
    "greet.txt: 2 hunks, +5 -3",
    "  hunk 1 @@ -1,3 +1,4 @@ +2 -1",
    "  hunk 2 @@ -10,4 +11,5 @@ +3 -2",
]
expect example(init(0)).ok and example(init(0)).message == "Loaded 1 file and 2 hunks. Enter hunk 1, side 1, next or prev to read them."
expect pasted(example_diff) == example(init(0))

# Pasting a line at a time, and the whole diff at once, give the same result.
expect run(init(0), ["paste", Str.join_with(example_diff, "\n"), "end"]) == example(init(0))
expect run(init(0), ["paste", Str.join_with(List.append(example_diff, "end"), "\r\n")]) == example(init(0))
expect run(init(0), ["paste", " hello"]).pending == [" hello"]
expect run(init(0), ["paste", "-world", "+there"]).message == "Pasting: 2 lines so far. Send end when done, or cancel."

# Reading one hunk, and the same hunk side by side.
expect lines(run(example(init(0)), ["hunk 1"])) == [
    "Hunk 1 of 2 in greet.txt: +2 -1",
    "@@ -1,3 +1,4 @@",
    " hello",
    "-world",
    "+there",
    "+friend",
    " bye",
]
expect lines(run(example(init(0)), ["side 1"])) == [
    "Hunk 1 of 2 in greet.txt: +2 -1",
    "   1  hello                          |    1  hello",
    "   2 -world                          |    2 +there",
    "                                     |    3 +friend",
    "   3  bye                            |    4  bye",
]
expect lines(run(example(init(0)), ["side 2"])) == [
    "Hunk 2 of 2 in greet.txt: +3 -2",
    "  10  one                            |   11  one",
    "  11 -two                            |   12 +2",
    "  12 -three                          |   13 +3",
    "                                     |   14 +4",
    "  13  four                           |   15  four",
]
expect run(example(init(0)), ["next"]).focus == 1 and run(example(init(0)), ["next"]).mode == "hunk"
expect run(example(init(0)), ["next", "next"]).focus == 2
expect run(example(init(0)), ["side 1", "next"]).mode == "side" and run(example(init(0)), ["side 1", "next"]).focus == 2
expect run(example(init(0)), ["next", "next", "prev"]).focus == 1
expect run(example(init(0)), ["hunk 2", "stats"]).mode == "summary"
expect run(example(init(0)), ["hunk 2", "side"]).focus == 2 and run(example(init(0)), ["side"]).focus == 1

# Navigation errors keep the view and say what to do.
expect {
    m = run(example(init(0)), ["hunk 2"])
    last = run(m, ["next"])
    !(last.ok) and last.focus == 2 and lines(last) == lines(m) and last.message == "That was the last hunk. Enter prev, hunk <n> or stats."
}
expect !(run(example(init(0)), ["hunk 1", "prev"]).ok)
expect !(run(example(init(0)), ["hunk 3"]).ok) and !(run(example(init(0)), ["hunk 0"]).ok) and !(run(example(init(0)), ["hunk x"]).ok)
expect run(example(init(0)), ["hunk 3"]).message == "Choose a hunk from 1 to 2."
expect !(run(init(0), ["stats"]).ok) and !(run(init(0), ["hunk 1"]).ok)

# A new file, a deleted file, timestamps after a tab, and a missing length.
expect {
    m = pasted([
        "--- /dev/null",
        "+++ b/new.txt\t2026-12-17 10:00:00",
        "@@ -0,0 +1,2 @@",
        "+a",
        "+b",
        "--- a/old.txt",
        "+++ /dev/null",
        "@@ -1 +0,0 @@",
        "-gone",
    ])
    lines(m) == [
        "2 files, 2 hunks, +2 -1",
        "new.txt (new): 1 hunk, +2 -0",
        "  hunk 1 @@ -0,0 +1,2 @@ +2 -0",
        "old.txt (deleted): 1 hunk, +0 -1",
        "  hunk 2 @@ -1 +0,0 @@ +0 -1",
    ]
}

# Lines that look like file headers count as changes inside a hunk, and a
# blank line inside a hunk is context.
expect {
    m = pasted(["@@ -1,3 +1,3 @@", "--- x", "", "+++ y", " last"])
    lines(m) == ["1 file, 1 hunk, +1 -1", "(unnamed): 1 hunk, +1 -1", "  hunk 1 @@ -1,3 +1,3 @@ +1 -1"]
}

# A mode change with no hunks, a no-newline marker, and text around the diff.
expect {
    m = pasted([
        "From abc Mon Sep 17 00:00:00 2001",
        "Subject: tidy",
        "    indented message",
        "diff --git a/run.sh b/run.sh",
        "old mode 100644",
        "new mode 100755",
        "diff --git a/x.c b/x.c",
        "index 111..222 100644",
        "--- a/x.c",
        "+++ b/x.c",
        "@@ -5,2 +5,2 @@ int main()",
        "-a",
        "\\ No newline at end of file",
        "+b",
        " c",
        "-- ",
        "2.40.0",
    ])
    lines(m) == ["2 files, 1 hunk, +1 -1", "run.sh: no hunks", "x.c: 1 hunk, +1 -1", "  hunk 1 @@ -5,2 +5,2 @@ +1 -1"]
    and lines(run(m, ["side 1"])) == [
        "Hunk 1 of 1 in x.c: +1 -1",
        "   5 -a                              |    5 +b",
        "   6  c                              |    6  c",
    ]
}

# Malformed and empty input: a typed error, and the previous diff is kept.
expect {
    m = example(init(0))
    short = run(m, ["paste", "@@ -1,3 +1,3 @@", " a", "end"])
    long = run(m, ["paste", "@@ -1 +1 @@", "-a", "-b", "+c", "end"])
    loose = run(m, ["paste", "+stray", "end"])
    bad_head = run(m, ["paste", "@@ -1,x +1 @@", "end"])
    empty_hunk = run(m, ["paste", "@@ -0,0 +0,0 @@", "end"])
    none = run(m, ["paste", "just text", "end"])
    nothing = run(m, ["paste", "end"])
    kept = |r| !(r.ok) and !(r.pasting) and r.hunks == m.hunks and lines(r) == lines(m)
    kept(short) and kept(long) and kept(loose) and kept(bad_head) and kept(empty_hunk) and kept(none) and kept(nothing)
    and short.message == "The diff ends inside hunk 1: its header @@ -1,3 +1,3 @@ promises 3 old lines and 3 new lines. The previous diff is kept."
    and long.message == "Line 3 does not fit hunk 1: its header @@ -1 +1 @@ promises 1 old line and 1 new line. The previous diff is kept."
    and loose.message == "Line 1 adds or removes a line outside any hunk. Each hunk starts @@ -a,b +c,d @@. The previous diff is kept."
    and bad_head.message == "Line 1 is not a hunk header of the form @@ -a,b +c,d @@. The previous diff is kept."
    and empty_hunk.message == "Line 1 starts a hunk with no lines. The previous diff is kept."
    and none.message == "No hunks found. A unified diff has hunks that start @@ -a,b +c,d @@. The previous diff is kept."
    and nothing.message == "Nothing was pasted, so the previous diff is kept."
}
expect {
    m = example(init(0))
    cancelled = run(m, ["paste", " a", "cancel"])
    cancelled.ok and !(cancelled.pasting) and cancelled.hunks == m.hunks and cancelled.diff == m.diff
}
expect !(run(init(0), ["paste", Str.concat(" ", Str.from_utf8_lossy(List.repeat(97, 400)))]).ok)
expect run(init(0), ["paste", Str.from_utf8_lossy(List.repeat(97, 400))]).pasting
expect !(run(init(0), ["paste", Str.from_utf8_lossy([97, 7, 98])]).ok)
expect run(init(0), ["paste", "+\tx"]).pasting
expect !(update(init(0), 1, "paste extra").ok) and !(update(init(0), 1, "frobnicate").ok)
expect !(update(init(0), 1, Str.from_utf8_lossy(List.repeat(97, 161))).ok)
expect {
    cleared = run(run(example(init(0)), ["pin"]), ["clear"])
    reset_idle = run(example(init(0)), ["reset"])
    List.is_empty(cleared.hunks) and cleared.pinned and cleared.game_status == 0
    and reset_idle.hunks == example(init(0)).hunks and reset_idle.diff == example_diff and reset_idle.ok
    and Str.contains(reset_idle.message, "kept")
}
expect lines(init(0)) == [] and init(0).ok

# Long views stop at forty lines.
expect {
    many = List.concat(["@@ -1,60 +1,60 @@"], List.repeat(" same", 60))
    shown_lines = lines(run(pasted(many), ["hunk 1"]))
    List.len(shown_lines) == 40 and List.last(shown_lines) == Ok("... and 23 more lines")
}

# Snapshots restore the same state and view.
expect snapshot(init(0)) == "" and restore("") == init(0) and restore("junk") == init(0)
expect Str.contains(snapshot(example(init(0))), "\"schema\":\"id.workspace/v1\"") and Str.contains(snapshot(example(init(0))), "\"app_id\":\"diff-patch-view\"")
expect restore(snapshot(example(init(0)))) == example(init(0))
expect {
    states = [run(example(init(0)), ["hunk 2"]), run(example(init(0)), ["side 1"]), run(example(init(0)), ["next", "next", "side"])]
    List.all(states, |s| restore(snapshot(s)) == s and view(restore(snapshot(s))) == view(s))
}
expect {
    slashes = pasted(["@@ -1 +1 @@", "-a\\nb", "+c\\\\d"])
    restore(snapshot(slashes)) == slashes and slashes.diff == ["@@ -1 +1 @@", "-a\\nb", "+c\\\\d"]
}
expect restore("dpv1 hunk 9 @@ -1 +1 @@\\n-a\\n+b") == init(0)
expect restore("dpv1 summary 0 @@ -1 +1 @@\\n-a\\x") == init(0)
expect restore("dpv1 side 1 @@ -1 +1 @@\\n-a\\n+b").mode == "side"
expect Str.contains(view(example(init(0))), "Diff & Patch Hunk Viewer") and Str.contains(records(example(init(0))), "greet.txt: 2 hunks, +5 -3")
expect Str.contains(stdio_view(run(example(init(0)), ["hunk 1"])), "+friend")

# R24-M4 persistence parity: wants, persistence_hint, id.workspace/v1, id.backup/v2 BLAKE3 digest, bounded tamper-reject restore
expect wants(init(0)) == "{}"
expect {
    m0 = init(0)
    m_edit = example(m0)
    m1 = run(m_edit, ["pin"])
    m2 = run(m1, ["unpin"])
    persistence_hint(m0) == "ephemeral"
    and persistence_hint(m_edit) == "auto_saved"
    and persistence_hint(m1) == "pinned_permanent"
    and persistence_hint(m2) == "auto_saved"
    and restore(snapshot(m1)) == m1
}
expect {
    restore("{corrupt") == init(0)
    and restore("{\"schema\":\"id.workspace/v99\",\"v\":1,\"app_id\":\"diff-patch-view\",\"rev\":0,\"pinned\":false,\"mode\":\"summary\",\"focus\":0,\"diff\":[]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"other-app\",\"rev\":0,\"pinned\":false,\"mode\":\"summary\",\"focus\":0,\"diff\":[]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"diff-patch-view\",\"rev\":1,\"pinned\":false,\"mode\":\"summary\",\"focus\":0,\"diff\":[\"@@ -1 +1 @@\",\"+a\\u0000b\"]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"diff-patch-view\",\"rev\":1,\"pinned\":false,\"mode\":\"summary\",\"focus\":0,\"diff\":[\"@@ -1 +1 @@\",\"+a\\u001bb\"]}") == init(0)
    and restore(Str.from_utf8_lossy(List.repeat(120, 65537))) == init(0)
}
expect {
    # 220-line legal diff (~71 KB) is refused cleanly during paste without silently wiping restore(snapshot(m))
    base = example(init(0))
    big_line = Str.concat("+line_", Str.from_utf8_lossy(List.repeat(65, 310)))
    big_diff = List.concat(["--- /dev/null", "+++ b/big.txt", "@@ -0,0 +1,220 @@"], List.repeat(big_line, 220))
    m = run(base, List.concat(["paste"], List.append(big_diff, "end")))
    !m.ok and m.diff == base.diff and m.hunks == base.hunks and m.rev == base.rev and restore(snapshot(m)) == base
}
expect {
    # 100-line backslash diff (~70.5 KB JSON-escaped) is refused cleanly during paste without silently wiping restore(snapshot(m))
    base = example(init(0))
    bs_line = Str.concat("+", Str.from_utf8_lossy(List.repeat(92, 350)))
    bs_diff = List.concat(["--- /dev/null", "+++ b/bs.txt", "@@ -0,0 +1,100 @@"], List.repeat(bs_line, 100))
    m = run(base, List.concat(["paste"], List.append(bs_diff, "end")))
    !m.ok and m.diff == base.diff and m.hunks == base.hunks and m.rev == base.rev and restore(snapshot(m)) == base
}
expect {
    m = run(example(init(0)), ["pin"])
    r = records(m)
    Str.contains(r, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(r, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(r, "\"graph_proposal\":")
    and (match RocJson.decode(r) {
        Err(_) => Bool.False
        Ok(obj) => {
            gp_ok = match j_str(obj, "graph_proposal") {
                Ok(gp) => Str.contains(gp, "\"operations\"")
                Err(_) => Bool.False
            }
            bm_ok = match RocJson.get(obj, "backup_manifest") {
                Err(_) => Bool.False
                Ok(bm) => match (j_str(bm, "schema"), j_str(bm, "manifest_digest"), j_arr(bm, "entries")) {
                    (Ok(sc), Ok(dg), Ok(ents)) => sc == "id.backup/v2" and List.len(Str.to_utf8(dg)) == 64 and List.len(ents) == 2
                    _ => Bool.False
                }
            }
            gp_ok and bm_ok
        }
    })
}

# Iter 3 regressions: accepted boundary diff (162-line & pinned cliff + 18-digit rev) emits non-empty graph_proposal; legacy dpv1 rejects \x00 and \x1b
expect {
    hdr = ["--- /dev/null", "+++ b/a.txt", "@@ -0,0 +1,162 @@"]
    body = List.append(List.repeat(Str.concat("+", Str.from_utf8_lossy(List.repeat(65, 395))), 161), Str.concat("+", Str.from_utf8_lossy(List.repeat(65, 313))))
    diff162 = List.concat(hdr, body)
    m = pasted(diff162)
    !m.ok and m.hunks == [] and snapshot(m) == "" and restore(snapshot(m)) == init(0)
}
expect {
    # Largest accepted 162-line diff with gp: 800 stays inside Graph.plan_with_limits even when pinned and with 18-digit rev
    hdr = ["--- /dev/null", "+++ b/a.txt", "@@ -0,0 +1,162 @@"]
    body = List.append(List.repeat(Str.concat("+", Str.from_utf8_lossy(List.repeat(65, 395))), 161), Str.concat("+", Str.from_utf8_lossy(List.repeat(65, 100))))
    diff162_ok = List.concat(hdr, body)
    m0 = pasted(diff162_ok)
    m_pin = { ..update(m0, 1, "pin"), rev: 100000000000000000 }
    ws = snapshot(m_pin)
    gp = build_graph_proposal(m_pin, ws)
    r = records(m_pin)
    m0.ok
    and gp != "{\"operations\":[]}"
    and Str.contains(gp, "\"op\":\"document\"")
    and Str.count_utf8_bytes(gp) <= max_snapshot_bytes
    and Str.contains(r, "\"graph_proposal\":")
    and !Str.contains(r, "\"graph_proposal\":\"{\\\"operations\\\":[]}\"")
    and restore(ws) == m_pin
}
expect {
    nul_dpv1 = Str.from_utf8_lossy(List.concat(Str.to_utf8("dpv1 summary 0 @@ -1 +1 @@\\n+a"), List.concat([0], Str.to_utf8("b"))))
    esc_dpv1 = Str.from_utf8_lossy(List.concat(Str.to_utf8("dpv1 summary 0 @@ -1 +1 @@\\n+a"), List.concat([27], Str.to_utf8("b"))))
    restore(nul_dpv1) == init(0) and restore(esc_dpv1) == init(0)
}

# Challenge: answers are counted by the app's own parser over the
# samples, and every variant moves every answer, so a memorised list
# (or the example diff's +5) does not carry into the next campaign.
expect [challenge_answer(1, 0, 1), challenge_answer(2, 0, 1), challenge_answer(3, 0, 1), challenge_answer(4, 0, 1), challenge_answer(5, 0, 1), challenge_answer(6, 0, 1), challenge_answer(7, 0, 1), challenge_answer(8, 0, 1)] == [6, 6, 9, 4, 13, 28, 47, 82]
expect [challenge_answer(1, 1, 1), challenge_answer(2, 1, 1), challenge_answer(3, 1, 1), challenge_answer(4, 1, 1), challenge_answer(5, 1, 1), challenge_answer(6, 1, 1), challenge_answer(7, 1, 1), challenge_answer(8, 1, 1)] == [7, 8, 12, 8, 18, 34, 54, 90]
expect List.all([0, 1, 2, 3], |v| List.all([1, 2, 3, 4, 5, 6, 7, 8], |level| challenge_answer(level, v, 1) >= 1))

# Challenge: GOAL view, live HUD, sample diff shown, declared buttons.
expect {
    c1 = update(init(0), 1, "play")
    c1.game_status == 1
    and c1.game_level == 1
    and c1.game_lives == 3
    and c1.game_tries == 3
    and Str.contains(view(c1), "GOAL round 1/8")
    and Str.contains(view(c1), "Score: 0")
    and Str.contains(view(c1), "Lives: 3")
    and Str.contains(view(c1), "Tries: 3")
    and Str.contains(view(c1), "greet.txt")
    and Str.contains(view(c1), "DANGER: Three wrong guesses lose a life")
    and Str.contains(view(c1), "Buttons: [Hint] [Guess] [+] [Score] [Quit]")
    and Str.contains(stdio_view(c1), "Buttons: [Hint] [Guess] [+] [Score] [Quit]")
    and Str.contains(view(init(0)), "Buttons: [Play] [Example] [Help]")
    and Str.contains(view(example(init(0))), "Buttons: [Play] [Stats] [Next] [Example] [Help]")
    and Str.contains(stdio_view(c1), "GOAL round 1/8")
    and Str.contains(records(c1), "; game 1 0 3 3 1 0 0 1")
}

# Challenge: a full winning campaign (streak bonus included), then next
# restarts. Perfect awards: 130+165+200+235+270+305+340+375 = 2020.
expect {
    won = challenge_play(init(0), ["play", "guess 6", "guess 6", "guess 9", "guess 4", "guess 13", "guess 28", "guess 47", "guess 82"])
    again = update(won, 1, "next")
    won.game_status == 2
    and won.game_score == 2020
    and won.game_streak == 8
    and won.game_lives == 3
    and Str.contains(view(won), "YOU WIN!")
    and Str.contains(view(won), "Grade S")
    and Str.contains(view(won), "Buttons: [Next] [Again] [Score] [Quit]")
    and Str.contains(challenge_score_text(won), "YOU WIN")
    and again.game_status == 1
    and again.game_level == 1
    and again.game_score == 0
    and again.game_variant == 1
    and again.game_heat == 2
    and again.game_tries == 2
    and update(again, 1, "guess 6").game_tries == 1
    and update(again, 1, "guess 9").game_level == 2
    and restore(snapshot(won)).game_status == 2
    and restore(snapshot(won)).game_score == 2020
    and snapshot(restore(snapshot(won))) == snapshot(won)
}

# Challenge: three wrong guesses fail the round for a life and retry it;
# nine lose the campaign, and again restarts after the loss.
expect {
    failed = challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = update(lost, 1, "again")
    failed.game_lives == 2
    and failed.game_tries == 3
    and failed.game_level == 1
    and failed.game_streak == 0
    and !(Str.contains(failed.message, "the answer was"))
    and Str.contains(failed.message, "reshuffled")
    and failed.game_variant == 1
    and update(failed, 1, "guess 6").game_tries == 2
    and update(failed, 1, "guess 7").game_level == 2
    and lost.game_status == 3
    and lost.game_lives == 0
    and lost.game_tries == 0
    and Str.contains(view(lost), "GAME OVER")
    and Str.contains(view(lost), "Grade F")
    and Str.contains(view(lost), "Buttons: [Next] [Again] [Score] [Quit]")
    and retry.game_status == 1
    and retry.game_level == 1
    and retry.game_lives == 3
    and retry.game_heat == 0
    and retry.game_tries == 4
}

# Challenge: hint shaves 15 off the award, quit leaves and the viewer works
# again, challenge state round-trips through snapshots alongside a loaded
# diff (snapshot-string equality; the message is not stored), and legacy
# snapshots (workspace JSON and dpv1, no suffix) restore idle.
expect {
    hinted = challenge_play(init(0), ["play", "hint", "guess 6"])
    mid = challenge_play(example(init(0)), ["play", "guess 6", "hint"])
    restored = restore(snapshot(mid))
    quit_then_view = challenge_play(example(init(0)), ["play", "quit", "hunk 1"])
    hinted.game_hints == 0
    and hinted.game_score == 115
    and Str.contains(challenge_play(init(0), ["play", "hint"]).message, "Hint (-15 award, +1 debt, once per round):")
    and !(challenge_play(init(0), ["play", "hint", "hint"]).ok)
    and challenge_play(init(0), ["play", "hint", "hint", "guess 6"]).game_score == 115
    and mid.game_hints == 1
    and mid.game_score == 130
    and Str.contains(snapshot(mid), "; game 2 130 3 3 1 1 1 1")
    and snapshot(restored) == snapshot(mid)
    and restored.game_status == 1
    and restored.game_level == 2
    and restored.game_score == 130
    and restored.game_hints == 1
    and restored.diff == example_diff
    and restored.hunks == example(init(0)).hunks
    and quit_then_view.game_status == 0
    and quit_then_view.focus == 1
    and restore(snapshot(example(init(0)))).game_status == 0
    and restore("dpv1 side 1 @@ -1 +1 @@\\n-a\\n+b").game_status == 0
    and restore("dpv1 side 1 @@ -1 +1 @@\\n-a\\n+b").mode == "side"
    and restore("").game_status == 0
    and !update(init(0), 1, "quit").ok
    and !update(init(0), 1, "hint").ok
    and !update(init(0), 1, "guess 5").ok
}

# Challenge: +/- pick with up/down, guess commits the pick, bare numbers
# answer, too-low/too-high plus close feedback, DANGER on the last try,
# and the viewer (paste, stats, hunk, example, next) paused mid-round with
# the loaded diff and focus untouched.
expect {
    s0 = challenge_play(example(init(0)), ["hunk 2", "play"])
    p1 = update(s0, 1, "+")
    p2 = update(p1, 1, "up")
    p3 = update(p2, 1, "-")
    p4 = update(p3, 1, "down")
    w1 = update(p4, 1, "guess")
    w2 = update(w1, 1, "4")
    low_pick = update(s0, 1, "-")
    high = update(s0, 1, "guess 9")
    a1 = update(w2, 1, "6")
    paused_stats = update(s0, 1, "stats")
    paused_paste = update(s0, 1, "paste")
    paused_example = update(s0, 1, "example")
    next_mid = update(s0, 1, "next")
    p1.game_pick == 2
    and p2.game_pick == 12
    and p3.game_pick == 11
    and p4.game_pick == 1
    and !(low_pick.ok) and low_pick.game_pick == 1
    and w1.game_tries == 2
    and Str.contains(w1.message, "too low")
    and w2.game_tries == 1
    and Str.contains(w2.message, "Close!")
    and Str.contains(w2.message, "too low")
    and Str.contains(view(w2), "DANGER: last try")
    and Str.contains(high.message, "too high")
    and a1.game_level == 2
    and a1.game_streak == 1
    and a1.game_score == 90
    and !paused_stats.ok
    and !paused_paste.ok
    and !paused_paste.pasting
    and !paused_example.ok
    and Str.contains(paused_stats.message, "paused during round 1/8")
    and paused_stats.diff == example_diff
    and paused_stats.focus == 2
    and !next_mid.ok
    and next_mid.focus == 2
    and next_mid.game_level == 1
    and next_mid.game_status == 1
    and Str.contains(update(s0, 1, "score").message, "Score: 0")
    and !update(s0, 1, "guess xyz").ok
    and update(s0, 1, "guess xyz").game_tries == 3
}


# Challenge second pass: canonical commands (case, brackets, aliases),
# stray words refused without acting, seed picks the first variant,
# reset restarts keeping diff/pin, and snapshot suffixes are
# checksummed while the legacy 8-field suffix still restores.
expect {
    canon = challenge_play(init(0), ["[PLAY]", "GUESS [6]"])
    stray_hint = challenge_play(init(0), ["play", "hint extra"])
    stray_play = update(example(init(0)), 1, "play extra")
    stray_reset = update(example(init(0)), 1, "reset extra")
    seeded = challenge_play(init(1), ["play", "guess 7"])
    seeded5 = challenge_play(init(5), ["play", "guess 7"])
    canon.game_level == 2
    and !(stray_hint.ok) and stray_hint.game_hints == 0 and stray_hint.game_tries == 3
    and !(stray_play.ok) and stray_play.game_status == 0
    and !(stray_reset.ok) and stray_reset.diff == example_diff
    and update(init(0), 1, "[Help]").ok
    and update(init(0), 1, "EXAMPLE").diff == example_diff
    and seeded.game_level == 2 and seeded5.game_level == 2
    and challenge_play(init(0), ["play", "[Hint]"]).game_hints == 1
}
expect {
    mid = challenge_play(run(example(init(0)), ["pin"]), ["play", "guess 6"])
    restarted = update(mid, 1, "reset")
    cleared_mid = update(mid, 1, "clear")
    restarted.game_status == 1 and restarted.game_level == 1 and restarted.game_score == 0
    and restarted.game_variant == 1 and restarted.diff == example_diff and restarted.pinned
    and Str.contains(restarted.message, "kept")
    and !(cleared_mid.ok) and cleared_mid.diff == example_diff
    and run(restarted, ["quit", "hunk 1"]).focus == 1
}
expect {
    base = snapshot(example(init(0)))
    checked = restore("${base}\n; game 8 2020 3 3 2 0 8 1 0 1 0 206023")
    forged = restore("${base}\n; game 8 2021 3 3 2 0 8 1 0 1 0 206023")
    inflated = restore("${base}\n; game 8 100000 3 3 2 0 8 1 0 1 0 206023")
    legacy = restore("${base}\n; game 8 2020 3 3 2 0 8 1")
    checked.game_status == 2 and checked.game_score == 2020
    and forged.game_status == 0 and forged.diff == example_diff
    and inflated.game_status == 0 and inflated.diff == example_diff
    and legacy.game_status == 2 and legacy.game_variant == 0 and legacy.game_debt == 3 and challenge_grade(legacy) == "B"
    and snapshot(restore(snapshot(checked))) == snapshot(checked)
}

# Challenge third pass: hint debt caps the grade (hinting every round
# no longer earns S), abandonment debt survives reset/quit/restore and
# only completing a campaign clears it, wins raise heat and losses
# ease it, junk input is a loud ERROR changing nothing, paste-state
# buttons are verbatim, and forged suffixes must be attainable.
expect {
    hint_once = challenge_play(init(0), ["play", "hint", "guess 6", "guess 6", "guess 9", "guess 4", "guess 13", "guess 28", "guess 47", "guess 82"])
    hint_all = challenge_play(init(0), ["play", "hint", "guess 6", "hint", "guess 6", "hint", "guess 9", "hint", "guess 4", "hint", "guess 13", "hint", "guess 28", "hint", "guess 47", "hint", "guess 82"])
    hint_once.game_status == 2 and hint_once.game_score == 2005 and hint_once.game_debt == 1 and challenge_grade(hint_once) == "A"
    and hint_all.game_status == 2 and hint_all.game_score == 1900 and hint_all.game_debt == 8 and challenge_grade(hint_all) == "C"
    and update(hint_all, 1, "next").game_debt == 0
}
expect {
    abandoned = challenge_play(example(init(0)), ["play", "hint", "reset"])
    quit = update(abandoned, 1, "quit")
    restored_quit = restore(snapshot(quit))
    replay = update(restored_quit, 1, "play")
    lost = challenge_play(replay, List.repeat("guess 999999", 9))
    eased = update(lost, 1, "next")
    abandoned.game_debt == 3 and abandoned.game_campaigns == 2
    and restore(snapshot(abandoned)).game_debt == 3
    and snapshot(restore(snapshot(abandoned))) == snapshot(abandoned)
    and quit.game_status == 0 and quit.game_debt == 5
    and Str.contains(snapshot(quit), "; game 0 0 3 3 0 0 0 1")
    and restored_quit.game_debt == 5 and restored_quit.diff == example_diff
    and snapshot(restored_quit) == snapshot(quit)
    and replay.game_debt == 5 and replay.game_status == 1
    and lost.game_status == 3 and challenge_grade(lost) == "F"
    and eased.game_debt == 0 and eased.game_heat == 0 and eased.game_tries == 4
    and Str.contains(view(eased), "DANGER: Four wrong guesses")
}
expect {
    won = challenge_play(init(0), ["play", "guess 6", "guess 6", "guess 9", "guess 4", "guess 13", "guess 28", "guess 47", "guess 82"])
    hotter = update(won, 1, "next")
    scored = update(hotter, 1, "guess 9")
    hotter.game_heat == 2 and hotter.game_tries == 2 and hotter.game_lives == 3
    and Str.contains(view(hotter), "DANGER: Two wrong guesses")
    and Str.contains(view(hotter), "Debt: 0 (grade cap S)  Heat: 2")
    and scored.game_level == 2 and scored.game_score == 130
    and challenge_answer(1, 1, 2) == 9 and challenge_answer(1, 1, 1) == 7
    and challenge_delta(3, 2, 7) == challenge_delta(3, 2, 27)
    and perfect_before(9, 1) == 2020 and perfect_before(8, 1) == 1645
}
expect {
    m = challenge_play(example(init(0)), ["play", "guess 6"])
    junked = List.map(["frobnicate", "hint extra", "guess xyz", "guess 1 2", "", "stats extra"], |cmd| update(m, 1, cmd))
    idle_junk = update(example(init(0)), 1, "frobnicate")
    List.all(junked, |r| !(r.ok) and Str.starts_with(r.message, "ERROR:") and snapshot(r) == snapshot(m) and r.rev == m.rev and r.game_level == m.game_level and r.game_score == m.game_score and r.game_tries == m.game_tries and r.game_debt == m.game_debt and r.diff == m.diff and r.focus == m.focus)
    and !(idle_junk.ok) and Str.starts_with(idle_junk.message, "ERROR:") and snapshot(idle_junk) == snapshot(example(init(0)))
}
expect {
    pasting = update(example(init(0)), 1, "paste")
    ended = challenge_play(init(0), ["paste", "@@ -1 +1 @@", "-a", "+b", "[End]"])
    cancelled = challenge_play(example(init(0)), ["paste", " a", "[Cancel]"])
    context_end = challenge_play(init(0), ["paste", "@@ -1,2 +1,2 @@", " end", "-a", "+b", "END"])
    Str.contains(view(pasting), "Buttons: [End] [Cancel]")
    and Str.contains(stdio_view(pasting), "Buttons: [End] [Cancel]")
    and ended.ok and !(ended.pasting) and List.len(ended.hunks) == 1
    and cancelled.ok and cancelled.diff == example_diff
    and context_end.ok and List.len(context_end.hunks) == 1
}
expect {
    base = snapshot(example(init(0)))
    impossible_streak = restore("${base}\n; game 8 1645 3 3 1 0 0 1 0 1 0 ${challenge_check(8, 1645, 3, 3, 1, 0, 0, 1, 0, 1, 0, 0, 1).to_str()}")
    below_floor = restore("${base}\n; game 8 0 3 3 1 0 7 1 0 1 0 ${challenge_check(8, 0, 3, 3, 1, 0, 7, 1, 0, 1, 0, 0, 1).to_str()}")
    over_lives = restore("${base}\n; game 1 0 3 2 1 0 0 1 0 2 0 ${challenge_check(1, 0, 3, 2, 1, 0, 0, 1, 0, 2, 0, 5, 3).to_str()} 5 3")
    forged_debt = restore("${base}\n; game 1 0 3 3 1 0 0 1 0 1 0 ${challenge_check(1, 0, 3, 3, 1, 0, 0, 1, 0, 1, 0, 0, 1).to_str()} 99 1")
    impossible_streak.game_status == 0 and impossible_streak.diff == example_diff
    and below_floor.game_status == 0 and below_floor.diff == example_diff
    and over_lives.game_status == 0 and over_lives.diff == example_diff
    and forged_debt.game_status == 0 and forged_debt.diff == example_diff
    and !(Str.contains(snapshot(example(init(0))), "; game"))
}


jq : Str -> Str
jq = |s| Line.json_quote(s)

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"
