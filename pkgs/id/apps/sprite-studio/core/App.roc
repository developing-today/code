import lib.RocJson
import lib.Screen
import lib.Line
import sprites.Sprites

## Each cel retains the index of its original frame. Inserting a duplicate
## or changing frame order never changes the reference for its pixel edits.
Cel : { source : U64, ms : U64, pixels : List(U64) }
Sheet : {
    base : Sprites.Asset,
    cels : List(Cel),
    frame : U64,
    ink : U64,
    x : U64,
    y : U64,
}
Model : {
    sheet : Sheet,
    back : List(Sheet),
    ahead : List(Sheet),
    playing : Bool,
    phase : U64,
    notice : Str,
    theme : U64,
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
        init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }

    ## Materialize a host-provided patch for a second Roc app. The source
    ## digest identifies the original and must not transfer to derived art.
    import_asset : Str -> Try(Sprites.Asset, [InvalidPatch])
    import_asset = |raw| match decode_patch(raw) {
        Err(_) => Err(InvalidPatch)
        Ok(m) => {
            base = m.sheet.base
            frames = List.map(m.sheet.cels, |cell| { pixels: cell.pixels, ms: cell.ms })
            Ok({ ..base, name: Str.concat("custom/", base.name), hash: "", frames })
        }
    }
}

# At 24 x 24, ten fully replaced cels of [index, ink] pairs still
# fit the portable RocJson 64 KiB input limit.
max_frames : U64
max_frames = 10

fits : Sprites.Asset -> Bool
fits = |asset|
    asset.width > 0 and asset.width <= 24 and asset.height > 0 and asset.height <= 24
    and List.len(asset.frames) > 0 and List.len(asset.frames) <= max_frames
    and List.all(asset.frames, |f| f.ms >= 20 and f.ms <= 10000 and List.len(f.pixels) == asset.width * asset.height)

from_base : Sprites.Asset -> Sheet
from_base = |asset| {
    base: asset,
    cels: List.map_with_index(asset.frames, |f, i| { source: i, ms: f.ms, pixels: f.pixels }),
    x: 0, y: 0, ink: 1, frame: 0,
}

start : Sheet -> Model
start = |s| { sheet: s, back: [], ahead: [], playing: Bool.False, phase: 0, notice: "Ready", theme: 0 }

init : U64 -> Model
init = |_seed| {
    base = Sprites.lookup("hero/scout") ?? {
        name: "blank", slot: "blank", hash: "", width: 24, height: 24,
        frames: [{ ms: 100, pixels: List.repeat(0, 576) }],
    }
    start(from_base(base))
}

current : Sheet -> Cel
current = |s| List.get(s.cels, s.frame) ?? { source: 0, ms: 100, pixels: [] }

color_at : Sheet -> U64
color_at = |s| List.get(current(s).pixels, s.y * s.base.width + s.x) ?? 0

pause : Model, Sheet -> Model
pause = |m, s| { ..m, sheet: s, playing: Bool.False, phase: 0, notice: "Ready" }

commit : Model, Sheet -> Model
commit = |m, s| {
    paused = pause(m, s)
    { ..paused, back: List.take_first(List.prepend(m.back, m.sheet), 24), ahead: [] }
}

history : Model, Bool -> Model
history = |m, redo| {
    stack = if redo { m.ahead } else { m.back }
    match List.first(stack) {
        Err(_) => { ..m, notice: "History is empty" }
        Ok(prior) => {
            paused = pause(m, prior)
            rest = List.drop_first(stack, 1)
            if redo {
                { ..paused, ahead: rest, back: List.prepend(m.back, m.sheet) }
            } else {
                { ..paused, back: rest, ahead: List.prepend(m.ahead, m.sheet) }
            }
        }
    }
}

change : Model, Sheet, Cel -> Model
change = |m, s, c| {
    next = List.set(s.cels, s.frame, c) ?? s.cels
    commit(m, { ..s, cels: next })
}

draw : Model, U64, U64, U64 -> Model
draw = |m, x, y, ink| {
    s = m.sheet
    if x >= s.base.width or y >= s.base.height or ink > 32 {
        { ..m, notice: "Check coordinates and ink (0-32)" }
    } else {
        cell = current(s)
        moved = { ..s, x, y }
        if color_at(moved) == ink {
            pause(m, moved)
        } else {
            pixels = List.set(cell.pixels, y * s.base.width + x, ink) ?? cell.pixels
            change(m, moved, { ..cell, pixels })
        }
    }
}

# A duplicate and a transparent cel both inherit timing and source.
insert : Model, Bool -> Model
insert = |m, blank| {
    s = m.sheet
    if List.len(s.cels) >= max_frames {
        { ..m, notice: "Maximum 10 frames" }
    } else {
        cell = current(s)
        copy = if blank { { ..cell, pixels: List.repeat(0, s.base.width * s.base.height) } } else { cell }
        pos = s.frame + 1
        cels = List.concat(List.append(List.take_first(s.cels, pos), copy), List.drop_first(s.cels, pos))
        commit(m, { ..s, cels, frame: pos })
    }
}

remove : Model -> Model
remove = |m| {
    s = m.sheet
    if List.len(s.cels) == 1 {
        { ..m, notice: "Keep at least one frame" }
    } else {
        cels = List.concat(List.take_first(s.cels, s.frame), List.drop_first(s.cels, s.frame + 1))
        frame = if s.frame == List.len(cels) { s.frame - 1 } else { s.frame }
        commit(m, { ..s, cels, frame })
    }
}

blank_sheet : Model -> Model
blank_sheet = |m| {
    s = m.sheet
    empty = { source: 0, ms: 100, pixels: List.repeat(0, s.base.width * s.base.height) }
    commit(m, { ..s, cels: [empty], frame: 0, x: 0, y: 0 })
}

# Step with carried milliseconds so a 110 ms frame stays 110 ms on
# average even though the host supplies time in 50 ms quanta.
advance : Sheet, U64 -> { sheet : Sheet, phase : U64 }
advance = |s, phase| {
    duration = current(s).ms
    if phase < duration { { sheet: s, phase } }
    else {
        next = { ..s, frame: (s.frame + 1) % List.len(s.cels) }
        advance(next, phase - duration)
    }
}

tick : Model -> Model
tick = |m| if m.playing {
    after = advance(m.sheet, m.phase + 50)
    { ..m, sheet: after.sheet, phase: after.phase }
} else { m }

wants : Model -> Str
wants = |m| if m.playing {
    "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}"
} else {
    "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
}

open_asset : Model, Str -> Model
open_asset = |m, name| match Sprites.lookup(name) {
    Err(_) => { ..m, notice: "Unknown sprite. Use list." }
    Ok(asset) => if fits(asset) {
        commit(m, from_base(asset))
    } else {
        { ..m, notice: "Use a sprite up to 24x24 and 10 frames" }
    }
}

number : Str -> U64
number = |text| if Str.count_utf8_bytes(text) > 6 { 999999 } else { U64.from_str(text) ?? 999999 }

move : Model, U64, U64 -> Model
move = |m, x, y| {
    s = m.sheet
    if x < s.base.width and y < s.base.height { pause(m, { ..s, x, y }) }
    else { { ..m, notice: "Cursor outside canvas" } }
}

command : Model, Str -> Model
command = |m, cmd| {
    s = m.sheet
    cell = current(s)
    w = s.base.width
    h = s.base.height
    count = List.len(s.cels)
    if cmd == "undo" or cmd == "u" { history(m, Bool.False) }
    else if cmd == "redo" or cmd == "r" { history(m, Bool.True) }
    else if cmd == "a" or cmd == "\u(001B)[D" { move(m, (s.x + w - 1) % w, s.y) }
    else if cmd == "d" or cmd == "\u(001B)[C" { move(m, (s.x + 1) % w, s.y) }
    else if cmd == "w" or cmd == "\u(001B)[A" { move(m, s.x, (s.y + h - 1) % h) }
    else if cmd == "s" or cmd == "\u(001B)[B" { move(m, s.x, (s.y + 1) % h) }
    else if cmd == "paint" or cmd == " " or cmd == "x" { draw(m, s.x, s.y, s.ink) }
    else if cmd == "erase" or cmd == "e" { draw(m, s.x, s.y, 0) }
    else if cmd == "pick" or cmd == "i" { pause(m, { ..s, ink: color_at(s) }) }
    else if cmd == "+" { pause(m, { ..s, ink: (s.ink + 1) % 33 }) }
    else if cmd == "-" { pause(m, { ..s, ink: (s.ink + 32) % 33 }) }
    else if cmd == "prev" or cmd == "[" { pause(m, { ..s, frame: (s.frame + count - 1) % count }) }
    else if cmd == "next" or cmd == "]" { pause(m, { ..s, frame: (s.frame + 1) % count }) }
    else if cmd == "dupe" or cmd == "c" { insert(m, Bool.False) }
    else if cmd == "add" or cmd == "b" { insert(m, Bool.True) }
    else if cmd == "delete" { remove(m) }
    else if cmd == "blank" { blank_sheet(m) }
    else if cmd == "clear" { change(m, s, { ..cell, pixels: List.repeat(0, w * h) }) }
    else if cmd == "flip" or cmd == "f" {
        mirrored = List.map_with_index(cell.pixels, |_, j| {
            column = j % w
            List.get(cell.pixels, j - column + (w - 1 - column)) ?? 0
        })
        change(m, s, { ..cell, pixels: mirrored })
    }
    else if cmd == "play" or cmd == "p" { { ..m, playing: !m.playing, phase: 0, notice: "Ready" } }
    else if cmd == "stop" { pause(m, s) }
    else if cmd == "tick" { tick(m) }
    else if cmd == "theme" or cmd == "t" { { ..m, theme: (m.theme + 1) % List.len(Sprites.themes) } }
    else if cmd == "export" or cmd == "list" or cmd == "help" { { ..m, notice: cmd } }
    else if cmd == "o" {
        index = List.fold_with_index(Sprites.names, 0, |acc, name, j| if name == s.base.name { j + 1 } else { acc })
        open_asset(m, List.get(Sprites.names, index) ?? "hero/scout")
    } else {
        parsed = Line.parse_line(cmd)
        parts = List.concat([parsed.command], parsed.args)
        op = List.first(parts) ?? ""
        arg = List.get(parts, 1) ?? ""
        n = number(arg)
        size = if List.is_empty(parsed.params) { List.len(parts) } else { 0 }
        if op == "open" and size == 2 { open_asset(m, arg) }
        else if op == "delay" and size == 2 and n >= 20 and n <= 10000 { change(m, s, { ..cell, ms: n }) }
        else if op == "frame" and size == 2 and n < count { pause(m, { ..s, frame: n }) }
        else if op == "ink" and size == 2 and n <= 32 { pause(m, { ..s, ink: n }) }
        else if op == "move" and size == 3 { move(m, n, number(List.get(parts, 2) ?? "")) }
        else if op == "dot" and size == 4 { draw(m, n, number(List.get(parts, 2) ?? ""), number(List.get(parts, 3) ?? "")) }
        else { { ..m, notice: "Invalid command. Use help." } }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    if pid == 0 {
        match RocJson.decode(raw) {
            Ok(doc) => if text_field(doc, "cap") == "time.tick" { tick(m) } else { m }
            Err(_) => m
        }
    } else if Str.count_utf8_bytes(raw) > 65543 {
        { ..m, notice: "Input too long" }
    } else if Str.starts_with(raw, "import ") {
        payload = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(raw), 7))
        match decode_patch(payload) {
            Ok(loaded) => {
                edited = commit(m, loaded.sheet)
                { ..edited, theme: loaded.theme }
            }
            Err(_) => { ..m, notice: "Invalid IDSP1 or wrong base hash" }
        }
    } else if Str.count_utf8_bytes(raw) > 256 {
        { ..m, notice: "Use import for patches" }
    } else if raw == " " { command(m, raw) }
    else { command(m, Str.trim(raw)) }
}

# IDSP1 is a sparse diff against a hash-pinned catalog item. Comparing
# final pixels also drops edits that were later painted back to the base.
encode_cel : Sprites.Asset, Cel -> Str
encode_cel = |asset, cell| {
    source = List.get(asset.frames, cell.source) ?? { ms: 0, pixels: [] }
    pairs = List.fold_with_index(cell.pixels, [], |acc, ink, i| {
        original = List.get(source.pixels, i) ?? 0
        if ink == original { acc } else { List.append(acc, "[${i.to_str()},${ink.to_str()}]") }
    })
    edits = Str.join_with(pairs, ",")
    "{\"source\":${cell.source.to_str()},\"ms\":${cell.ms.to_str()},\"edits\":[${edits}]}"
}

flag : Bool -> Str
flag = |b| if b { "true" } else { "false" }

snapshot : Model -> Str
snapshot = |m| {
    s = m.sheet
    frames = Str.join_with(List.map(s.cels, |cell| encode_cel(s.base, cell)), ",")
    name = Line.json_quote(s.base.name)
    "{\"v\":\"IDSP1\",\"base\":${name},\"hash\":\"${s.base.hash}\",\"frame\":${s.frame.to_str()},\"ink\":${s.ink.to_str()},\"x\":${s.x.to_str()},\"y\":${s.y.to_str()},\"previewTheme\":${m.theme.to_str()},\"playing\":${flag(m.playing)},\"phase\":${m.phase.to_str()},\"frames\":[${frames}]}"
}

records : Model -> Str
records = |m| {
    s = m.sheet
    name = Line.json_quote(s.base.name)
    "{\"app_id\":\"sprite-studio\",\"base\":${name},\"hash\":\"${s.base.hash}\",\"frame\":${s.frame.to_str()},\"count\":${List.len(s.cels).to_str()},\"ms\":${current(s).ms.to_str()},\"ink\":${s.ink.to_str()},\"x\":${s.x.to_str()},\"y\":${s.y.to_str()},\"pixel\":${color_at(s).to_str()},\"playing\":${flag(m.playing)},\"phase\":${m.phase.to_str()},\"previewTheme\":${m.theme.to_str()}}"
}

field : RocJson, Str -> RocJson
field = |doc, name| match RocJson.get(doc, name) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

text_field : RocJson, Str -> Str
text_field = |doc, name| match RocJson.as_string(field(doc, name)) {
    Ok(value) => value
    Err(_) => ""
}

integer : RocJson -> U64
integer = |value| match RocJson.as_number(value) {
    Ok(raw) => number(raw)
    Err(_) => 999999
}

optional : RocJson, Str, U64 -> U64
optional = |doc, name, fallback| match RocJson.get(doc, name) {
    Ok(value) => integer(value)
    Err(_) => fallback
}

# Reject duplicate edits and unknown palette entries, without committing
# partial changes. The editable model uses a 1-based palette plus clear.
Patched : { valid : Bool, seen : List(Bool), pixels : List(U64) }

apply_edit : Patched, RocJson -> Patched
apply_edit = |acc, item| match RocJson.as_array(item) {
    Err(_) => { ..acc, valid: Bool.False }
    Ok(pair) => {
        i = integer(List.get(pair, 0) ?? RocJson.Null)
        ink = integer(List.get(pair, 1) ?? RocJson.Null)
        if List.len(pair) != 2 or ink > 32 or (List.get(acc.seen, i) ?? Bool.True) {
            { ..acc, valid: Bool.False }
        } else {
            {
                valid: acc.valid,
                seen: List.set(acc.seen, i, Bool.True) ?? acc.seen,
                pixels: List.set(acc.pixels, i, ink) ?? acc.pixels,
            }
        }
    }
}

decode_cel : Sprites.Asset, RocJson -> Try(Cel, {})
decode_cel = |asset, data| {
    source = integer(field(data, "source"))
    ms = integer(field(data, "ms"))
    match List.get(asset.frames, source) {
        Err(_) => Err({})
        Ok(original) => match RocJson.as_array(field(data, "edits")) {
            Err(_) => Err({})
            Ok(edits) => {
                size = List.len(original.pixels)
                if ms < 20 or ms > 10000 or List.len(edits) > size {
                    Err({})
                } else {
                    acc = { valid: Bool.True, seen: List.repeat(Bool.False, size), pixels: original.pixels }
                    painted = List.fold(edits, acc, apply_edit)
                    if painted.valid { Ok({ source, ms, pixels: painted.pixels }) } else { Err({}) }
                }
            }
        }
    }
}

decode_sheet : Sprites.Asset, RocJson, List(RocJson) -> Try(Model, {})
decode_sheet = |asset, doc, frames| {
    frame = optional(doc, "frame", 0)
    ink = optional(doc, "ink", 1)
    x = optional(doc, "x", 0)
    y = optional(doc, "y", 0)
    theme = optional(doc, "previewTheme", 0)
    phase = optional(doc, "phase", 0)
    playing = match RocJson.as_bool(field(doc, "playing")) {
        Ok(b) => b
        Err(_) => Bool.False
    }
    if text_field(doc, "v") != "IDSP1" or text_field(doc, "hash") != asset.hash
        or !fits(asset) or frame >= List.len(frames) or List.len(frames) > max_frames
        or x >= asset.width or y >= asset.height or ink > 32 or theme >= List.len(Sprites.themes) {
        Err({})
    } else {
        cels = List.fold(frames, [], |acc, data| match decode_cel(asset, data) {
            Err(_) => acc
            Ok(cell) => List.append(acc, cell)
        })
        s = { base: asset, cels, frame, x, y, ink }
        if List.len(cels) != List.len(frames) or phase >= current(s).ms {
            Err({})
        } else {
            loaded = start(s)
            Ok({ ..loaded, playing, theme, phase })
        }
    }
}

decode_patch : Str -> Try(Model, {})
decode_patch = |raw| match RocJson.decode(raw) {
    Err(_) => Err({})
    Ok(doc) => match Sprites.lookup(text_field(doc, "base")) {
        Err(_) => Err({})
        Ok(asset) => match RocJson.as_array(field(doc, "frames")) {
            Err(_) => Err({})
            Ok(frames) => decode_sheet(asset, doc, frames)
        }
    }
}

restore : Str -> Model
restore = |raw| match decode_patch(raw) {
    Ok(m) => m
    Err(_) => init(0)
}

# Screen hosts render the shared gallery's ANSI approximation. Stdio and
# small text clients use a control-free, indexed grid that preserves ink IDs.
theme_name : Model -> Str
theme_name = |m| List.get(Sprites.themes, m.theme) ?? "grove"

heading : Model -> Str
heading = |m| {
    s = m.sheet
    state = if m.playing { "PLAY" } else { "EDIT" }
    "${state}  ${s.base.name}  ${s.frame.to_str()}/${List.len(s.cels).to_str()}  ${current(s).ms.to_str()}ms  ${theme_name(m)}"
}

status : Model -> Str
status = |m| {
    s = m.sheet
    shade = List.get(Sprites.palette(theme_name(m)), s.ink) ?? ""
    label = if s.ink == 0 { "clear" } else { shade }
    "x${s.x.to_str()} y${s.y.to_str()}  ink ${s.ink.to_str()} ${label}  pixel ${color_at(s).to_str()}"
}

help_lines : List(Str)
help_lines = [
    "WASD move | X draw | E erase | I pick | +/- ink",
    "[ ] frame | C copy | B add | P play | U/R undo/redo",
    "F flip | O next asset | T theme | list | open NAME",
    "dot X Y INK | ink 0-32 | move X Y | blank | clear",
    "delay 20-10000 | frame N | delete | stop | tick",
    "export | import JSON | All coordinates start at 0",
]

Piece : { text : Str, style : { fg : U8, bg : U8, bold : Bool } }

row : Str -> List(Piece)
row = |text| [{ text, style: { fg: 0, bg: 0, bold: Bool.False } }]

swatches : Model -> List(List(Piece))
swatches = |m| {
    strip = { ms: 100, pixels: Screen.range(1, 33) }
    List.map_with_index(Sprites.tint_rows(theme_name(m), 16, strip), |parts, line| {
        legend = if line == 0 { " 1-16  " } else { "17-32  " }
        chips = List.map_with_index(parts, |piece, column| {
            if m.sheet.ink == line * 16 + column + 1 { { ..piece, text: "◆ " } }
            else { piece }
        })
        List.concat(row(legend), chips)
    })
}

layout : Model, U64, U64 -> Str
layout = |m, width, height| if m.notice == "list" or m.notice == "export" {
    stdio_view(m)
} else {
    s = m.sheet
    cell = current(s)
    pose = { pixels: cell.pixels, ms: cell.ms }
    small = width < s.base.width * 2 or height < s.base.height + 5
    grid = if small { Sprites.icon_rows(theme_name(m), s.base.width, pose) }
        else { Sprites.tint_rows(theme_name(m), s.base.width, pose) }
    marked = List.map_with_index(grid, |pieces, y| {
        cursor_y = if small { s.y / 2 } else { s.y }
        cursor = if small {
            if s.y % 2 == 0 { "^" } else { "v" }
        } else { "[]" }
        if !m.playing and y == cursor_y {
            List.set(pieces, s.x, { text: cursor, style: { fg: 16, bg: 229, bold: Bool.True } }) ?? pieces
        } else { pieces }
    })
    labels = if m.notice == "help" { help_lines } else { List.take_first(help_lines, 2) }
    top = [row(heading(m)), row(status(m))]
    bottom = List.prepend(List.map(labels, row), row(m.notice))
    painted = if !small and !m.playing and height >= s.base.height + 7 {
        List.concat(marked, swatches(m))
    } else { marked }
    rows = List.concat(List.concat(top, painted), bottom)
    Screen.render_rows_json(54, List.len(rows), rows)
}

view : Model -> Str
view = |m| layout(m, 54, 32)

stdio_view : Model -> Str
stdio_view = |m| {
    s = m.sheet
    if m.notice == "export" { snapshot(m) }
    else if m.notice == "list" { Str.join_with(Sprites.names, "\n") }
    else if m.notice == "help" { Str.join_with(help_lines, "\n") }
    else {
        glyphs = Str.to_utf8(".123456789ABCDEFGHIJKLMNOPQRSTUVW")
        pixels = current(s).pixels
        lines = List.map(Screen.range(0, s.base.height), |y| {
            indices = List.sublist(pixels, { start: y * s.base.width, len: s.base.width })
            glyph_row = List.map_with_index(indices, |ink, x| {
                if x == s.x and y == s.y and !m.playing { 64 } else { List.get(glyphs, ink) ?? 46 }
            })
            Str.from_utf8_lossy(glyph_row)
        })
        top = [heading(m), status(m)]
        keyboard = "WASD move @ | X paint | [ ] frame | P play | help"
        Line.format_lines(List.concat(List.concat(top, lines), [m.notice, keyboard]))
    }
}

# Oracles: sparse diff round trip, source identity, invalid import atomicity,
# inverse edits and exact elapsed-time carry in the preview loop.
expect {
    fresh = init(0)
    painted = command(fresh, "dot 0 0 17")
    duped = command(painted, "dupe")
    mirrored = command(duped, "flip")
    restored = restore(snapshot(mirrored))
    restored.sheet == mirrored.sheet
    and snapshot(restored) == snapshot(mirrored)
    and current(duped.sheet).source == 0
    and color_at(painted.sheet) == 17
    and command(command(painted, "undo"), "redo").sheet == painted.sheet
    and update(painted, 1, "import {}").sheet == painted.sheet
}

expect {
    one = command(command(init(0), "blank"), "delay 70")
    two = command(command(one, "dupe"), "delay 40")
    running = command(command(two, "frame 0"), "play")
    result = tick(tick(running))
    result.phase == 30 and result.sheet.frame == 1
    and tick(result).phase == 40 and tick(result).sheet.frame == 0
    and records(restore(snapshot(result))) == records(result)
}

expect {
    scout = init(0)
    edited = command(scout, "dot 0 0 21")
    match App.import_asset(snapshot(edited)) {
        Err(_) => Bool.False
        Ok(art) => art.hash == "" and Sprites.compatible(scout.sheet.base, art)
            and (List.first(Sprites.pose(art, 0).pixels) ?? 0) == 21
    }
}
