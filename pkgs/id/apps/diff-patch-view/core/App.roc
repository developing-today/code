import kit.Commands
import kit.Panel
import graph.Graph
import hash.Blake3
import lib.Line
import lib.RocJson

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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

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
## side, and `focus` the hunk shown, counted from 1.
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
}

title = "Diff & Patch Hunk Viewer"
app_id = "diff-patch-view"
help = "Enter paste, then each line of a unified diff, then end. Then stats, hunk <n>, side <n>, next, prev, pin and unpin work. Try example."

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
init = |_seed| { diff: [], files: [], hunks: [], pasting: Bool.False, pending: [], mode: "summary", focus: 0, rev: 0, pinned: Bool.False, message: help, ok: Bool.True }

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    if model.pasting {
        paste_input(model, raw)
    } else {
        match Commands.read(raw, 160) {
            TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes for a command. Enter paste to send a diff line by line." }
            Multiline => { ..model, ok: Bool.False, message: "Enter paste first, then send the diff one line at a time and finish with end." }
            Help => { ..model, ok: Bool.True, message: "A unified diff has --- and +++ file lines, then hunks that start @@ -a,b +c,d @@ and lines marked with a space, + or -. ${help}" }
            Reset => init(0)
            Example => example(model)
            Submit(words) => apply(model, words)
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = arg(words, 0)
    count = List.len(words)
    if verb == "paste" and count == 1 {
        { ..model, pasting: Bool.True, pending: [], ok: Bool.True, message: "Pasting. Send each line of the diff, then end. cancel keeps the previous diff." }
    } else if verb == "clear" and count == 1 {
        init(0)
    } else if verb == "pin" and count == 1 {
        { ..model, pinned: Bool.True, rev: model.rev + 1, ok: Bool.True, message: "Workspace pinned (persistence_hint: pinned_permanent)." }
    } else if verb == "unpin" and count == 1 {
        { ..model, pinned: Bool.False, rev: model.rev + 1, ok: Bool.True, message: "Workspace unpinned (persistence_hint: auto_saved)." }
    } else if List.is_empty(model.hunks) {
        fail(model, "Paste a diff first: enter paste, the diff lines, then end. Or try example.")
    } else if (verb == "stats" or verb == "summary") and count == 1 {
        shown(model, "summary", 0)
    } else if (verb == "hunk" or verb == "side") and count <= 2 {
        n = if count == 1 { if model.focus == 0 { 1 } else { model.focus } } else { number(Str.to_utf8(arg(words, 1))) }
        if n == 0 or n > List.len(model.hunks) {
            fail(model, "Choose a hunk from 1 to ${List.len(model.hunks).to_str()}.")
        } else {
            shown(model, verb, n)
        }
    } else if (verb == "next" or verb == "prev") and count == 1 {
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
    } else {
        fail(model, help)
    }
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

bytes_to_str : List(U8) -> Str
bytes_to_str = |bs| match Str.from_utf8(bs) {
    Ok(s) => s
    Err(_) => ""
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
    if line == "end" {
        if List.is_empty(model.pending) {
            fail(model, "Nothing was pasted, so the previous diff is kept.")
        } else {
            load(model, model.pending)
        }
    } else if line == "cancel" {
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
            next_pending = List.append(model.pending, bytes_to_str(bytes))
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
    old = range(arg(words, 1), 45)
    new = range(arg(words, 2), 43)
    if arg(words, 0) != "@@" or arg(words, 3) != "@@" or !(old.ok) or !(new.ok) {
        { ..s, error: "Line ${s.line_no.to_str()} is not a hunk header of the form @@ -a,b +c,d @@." }
    } else if old.len == 0 and new.len == 0 {
        { ..s, error: "Line ${s.line_no.to_str()} starts a hunk with no lines." }
    } else {
        files = if List.is_empty(s.files) { ["(unnamed)"] } else { s.files }
        hunk = {
            file: List.len(files) - 1,
            header: "@@ ${arg(words, 1)} ${arg(words, 2)} @@",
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
    start = number(Str.to_utf8(arg(parts, 0)))
    len = if List.len(parts) == 1 { 1 } else { number(Str.to_utf8(arg(parts, 1))) }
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
lines = |model| {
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

jq : Str -> Str
jq = |s| Line.json_quote(s)

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"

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

snapshot : Model -> Str
snapshot = |m| {
    if List.is_empty(m.hunks) and !m.pinned and m.rev == 0 {
        ""
    } else {
        workspace_snapshot_json(m)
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
                        Ok(List.append(out, bytes_to_str(bs)))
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

u64_le : U64 -> List(U8)
u64_le = |v| List.map([0, 8, 16, 24, 32, 40, 48, 56], |s| U64.shr_zf_wrap(v, s).to_u8_wrap())

len_prefixed_str : Str -> List(U8)
len_prefixed_str = |s| {
    bs = Str.to_utf8(s)
    List.concat(u64_le(List.len(bs)), bs)
}

str_slice_bytes : List(Str) -> List(U8)
str_slice_bytes = |items|
    List.fold(items, u64_le(List.len(items)), |acc, item| List.concat(acc, len_prefixed_str(item)))

build_backup_manifest_json : Model, Str, Str -> Str
build_backup_manifest_json = |model, gp_str, ws_str| {
    gp_bs = Str.to_utf8(gp_str)
    ws_bs = Str.to_utf8(ws_str)
    e0 = {
        name: "instances/${app_id}/graph-proposal.json",
        media_type: "application/json",
        length: List.len(gp_bs),
        blake3: Blake3.hash_bytes(gp_bs),
        kind: "instance_artifact",
    }
    e1 = {
        name: "instances/${app_id}/workspace.json",
        media_type: "application/json",
        length: List.len(ws_bs),
        blake3: Blake3.hash_bytes(ws_bs),
        kind: "instance_artifact",
    }
    entries = [e0, e1]
    schema = "id.backup/v2"
    node_id = "local-node"
    backup_id = "${app_id}-rev-${U64.to_str(model.rev)}"
    domain = List.append(Str.to_utf8("developing-today/id/node-backup-manifest/v2"), 0)
    hdr_chunks = [
        domain,
        len_prefixed_str(schema),
        len_prefixed_str(node_id),
        len_prefixed_str(backup_id),
        u64_le(0),
        str_slice_bytes([]),
        str_slice_bytes([]),
        str_slice_bytes([app_id]),
        u64_le(List.len(entries)),
    ]
    ent_chunks = List.fold(entries, [], |acc, ent|
        List.concat(acc, [
            len_prefixed_str(ent.name),
            len_prefixed_str(ent.media_type),
            u64_le(ent.length),
            len_prefixed_str(ent.blake3),
            len_prefixed_str(ent.kind),
        ])
    )
    digest_input = List.fold(List.concat(hdr_chunks, ent_chunks), [], |acc, c| List.concat(acc, c))
    manifest_digest = Blake3.hash_bytes(digest_input)
    entries_json = jarr(List.map(entries, |ent| jobj([
        "\"name\":${jq(ent.name)}",
        "\"media_type\":${jq(ent.media_type)}",
        "\"length\":${U64.to_str(ent.length)}",
        "\"blake3\":${jq(ent.blake3)}",
        "\"kind\":${jq(ent.kind)}",
    ])))
    jobj([
        "\"schema\":${jq(schema)}",
        "\"node_id\":${jq(node_id)}",
        "\"backup_id\":${jq(backup_id)}",
        "\"created_at_ms\":0",
        "\"stores\":[]",
        "\"worlds\":[]",
        "\"instances\":[${jq(app_id)}]",
        "\"entries\":${entries_json}",
        "\"manifest_digest\":${jq(manifest_digest)}",
    ])
}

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
expect run(example(init(0)), ["clear"]) == init(0) and run(example(init(0)), ["reset"]) == init(0)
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
