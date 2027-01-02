import lib.RocJson
import lib.Screen
import lib.Line
import sprites.Sprites
import primitives.OptionalCap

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
    chal_level : U64,
    chal_moves : U64,
    chal_hints : U64,
    chal_score : U64,
    chal_state : U64,
    chal_variant : U64,
    refused_caps : List(Str),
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
start = |s| { sheet: s, back: [], ahead: [], playing: Bool.False, phase: 0, notice: "Ready", theme: 0, chal_level: 0, chal_moves: 0, chal_hints: 0, chal_score: 0, chal_state: 0, chal_variant: 0, refused_caps: [] }

init : U64 -> Model
init = |seed| {
    base = Sprites.lookup("hero/scout") ?? {
        name: "blank", slot: "blank", hash: "", width: 24, height: 24,
        frames: [{ ms: 100, pixels: List.repeat(0, 576) }],
    }
    # Seed picks the challenge ink variant; seed 0 is the legacy pattern.
    { ..start(from_base(base)), chal_variant: seed % 4 }
}

current : Sheet -> Cel
current = |s| List.get(s.cels, s.frame) ?? { source: 0, ms: 100, pixels: [] }

color_at : Sheet -> U64
color_at = |s| List.get(current(s).pixels, s.y * s.base.width + s.x) ?? 0

pause : Model, Sheet -> Model
pause = |m, s| { ..m, sheet: s, playing: Bool.False, phase: 0, notice: if m.chal_state == 1 { chal_status(m) } else { "Ready" } }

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
            drawn = change(m, moved, { ..cell, pixels })
            if m.chal_state == 1 {
                bumped = { ..drawn, chal_moves: m.chal_moves + 1 }
                if bumped.chal_moves > chal_limit(m.chal_level) {
                    { ..bumped, chal_state: 3, notice: "CHALLENGE LOST: move budget exceeded at level ${m.chal_level.to_str()}, score ${m.chal_score.to_str()} kept. [restart] retry this level" }
                } else {
                    { ..bumped, notice: chal_status(bumped) }
                }
            } else {
                drawn
            }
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
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.playing {
    "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}"
} else {
    "{}"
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

# Advertised keys are uppercase (WASD/X/E) and typed words may arrive
# capitalised, so commands match case-insensitively. Arguments (sprite
# names) keep their case: only a spaceless command or the parsed verb
# is lowered, never the whole line.
lower_word : Str -> Str
lower_word = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

move : Model, U64, U64 -> Model
move = |m, x, y| {
    s = m.sheet
    if x < s.base.width and y < s.base.height { pause(m, { ..s, x, y }) }
    else { { ..m, notice: "Cursor outside canvas" } }
}

command : Model, Str -> Model
command = |m, raw_cmd| {
    cmd = if Str.contains(raw_cmd, " ") { raw_cmd } else { lower_word(raw_cmd) }
    locked = m.chal_state == 1
    refuse = |what| { ..m, notice: "DANGER: ${what} is locked during a challenge; [check] [hint] [restart] [quit]" }
    s = m.sheet
    cell = current(s)
    w = s.base.width
    h = s.base.height
    count = List.len(s.cels)
    if cmd == "undo" or cmd == "u" { if locked { refuse("undo") } else { history(m, Bool.False) } }
    else if cmd == "redo" or cmd == "r" { if locked { refuse("redo") } else { history(m, Bool.True) } }
    else if cmd == "a" or cmd == "\u(001B)[D" { move(m, (s.x + w - 1) % w, s.y) }
    else if cmd == "d" or cmd == "\u(001B)[C" { move(m, (s.x + 1) % w, s.y) }
    else if cmd == "w" or cmd == "\u(001B)[A" { move(m, s.x, (s.y + h - 1) % h) }
    else if cmd == "s" or cmd == "\u(001B)[B" { move(m, s.x, (s.y + 1) % h) }
    else if cmd == "paint" or cmd == " " or cmd == "x" { draw(m, s.x, s.y, s.ink) }
    else if cmd == "erase" or cmd == "e" { draw(m, s.x, s.y, 0) }
    else if cmd == "pick" or cmd == "i" { pause(m, { ..s, ink: color_at(s) }) }
    else if cmd == "+" { pause(m, { ..s, ink: (s.ink + 1) % 33 }) }
    else if cmd == "-" { pause(m, { ..s, ink: (s.ink + 32) % 33 }) }
    else if cmd == "challenge" { challenge_command(m) }
    else if cmd == "restart" { restart_challenge(m) }
    else if cmd == "quit" { quit_challenge(m) }
    else if cmd == "check" { check_challenge(m) }
    else if cmd == "hint" { hint_challenge(m) }
    else if cmd == "next" and m.chal_state == 2 { if m.chal_level >= 5 { start_challenge(m, 1, 0) } else { start_challenge(m, m.chal_level + 1, m.chal_score) } }
    else if cmd == "next" and m.chal_state == 3 { start_challenge(m, m.chal_level, m.chal_score) }
    else if cmd == "next" and locked { { ..m, notice: "Finish this level first: [check] banks a win, then [next] unlocks. ${chal_status(m)}" } }
    else if cmd == "prev" or cmd == "[" { if locked { refuse("frame switching") } else { pause(m, { ..s, frame: (s.frame + count - 1) % count }) } }
    else if cmd == "next" or cmd == "]" { if locked { refuse("frame switching") } else { pause(m, { ..s, frame: (s.frame + 1) % count }) } }
    else if cmd == "dupe" or cmd == "c" { if locked { refuse("dupe") } else { insert(m, Bool.False) } }
    else if cmd == "add" or cmd == "b" { if locked { refuse("add") } else { insert(m, Bool.True) } }
    else if cmd == "delete" { if locked { refuse("delete") } else { remove(m) } }
    else if cmd == "blank" { if locked { refuse("blank") } else { blank_sheet(m) } }
    else if cmd == "clear" { if locked { refuse("clear") } else { change(m, s, { ..cell, pixels: List.repeat(0, w * h) }) } }
    else if cmd == "flip" or cmd == "f" {
        if locked { refuse("flip") } else {
        mirrored = List.map_with_index(cell.pixels, |_, j| {
            column = j % w
            List.get(cell.pixels, j - column + (w - 1 - column)) ?? 0
        })
        change(m, s, { ..cell, pixels: mirrored })
        }
    }
    else if cmd == "play" or cmd == "p" { if locked { refuse("play") } else { { ..m, playing: !m.playing, phase: 0, notice: if m.chal_state == 0 { "Ready" } else { goal_line(m) } } } }
    else if cmd == "stop" { pause(m, s) }
    else if cmd == "tick" { if m.playing { tick(m) } else if locked { { ..m, notice: "Preview is stopped during a challenge. ${chal_status(m)}" } } else { { ..m, notice: "Preview is stopped; [play] starts it." } } }
    else if cmd == "theme" or cmd == "t" {
        next_theme = (m.theme + 1) % List.len(Sprites.themes)
        themed = { ..m, theme: next_theme }
        { ..themed, notice: if locked { chal_status(themed) } else { "Theme ${theme_name(themed)}" } }
    }
    else if cmd == "export" or cmd == "list" or cmd == "help" { { ..m, notice: cmd } }
    else if cmd == "o" {
        if locked { refuse("open") } else {
            index = List.fold_with_index(Sprites.names, 0, |acc, name, j| if name == s.base.name { j + 1 } else { acc })
            open_asset(m, List.get(Sprites.names, index) ?? "hero/scout")
        }
    } else {
        parsed = Line.parse_line(cmd)
        parts = List.concat([parsed.command], parsed.args)
        op = lower_word(List.first(parts) ?? "")
        arg = List.get(parts, 1) ?? ""
        n = number(arg)
        size = if List.is_empty(parsed.params) { List.len(parts) } else { 0 }
        if op == "open" and size == 2 { if locked { refuse("open") } else { open_asset(m, arg) } }
        else if op == "delay" and size == 2 and n >= 20 and n <= 10000 { if locked { refuse("delay") } else { change(m, s, { ..cell, ms: n }) } }
        else if op == "frame" and size == 2 and n < count { if locked { refuse("frame switching") } else { pause(m, { ..s, frame: n }) } }
        else if op == "ink" and size == 2 and n <= 32 { pause(m, { ..s, ink: n }) }
        else if op == "move" and size == 3 { move(m, n, number(List.get(parts, 2) ?? "")) }
        else if op == "dot" and size == 4 { draw(m, n, number(List.get(parts, 2) ?? ""), number(List.get(parts, 3) ?? "")) }
        else if op == "open" { { ..m, notice: "Use open NAME (see list)." } }
        else if op == "delay" { { ..m, notice: "Use delay 20-10000." } }
        else if op == "frame" { { ..m, notice: "Use frame 0-${(count - 1).to_str()}." } }
        else if op == "ink" { { ..m, notice: "Use ink 0-32." } }
        else if op == "move" { { ..m, notice: "Use move X Y inside ${w.to_str()}x${h.to_str()}." } }
        else if op == "dot" { { ..m, notice: "Use dot X Y INK (ink 0-32)." } }
        else if op == "check" or op == "hint" or op == "challenge" or op == "next" or op == "restart" or op == "quit" or op == "paint" or op == "erase" { { ..m, notice: "Use ${op} with no arguments." } }
        else { { ..m, notice: "Invalid command. Use help." } }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        if pid == 0 {
            match RocJson.decode(raw) {
                Ok(doc) => if text_field(doc, "cap") == "time.tick" { tick(m_cap) } else { m_cap }
                Err(_) => m_cap
            }
        } else if Str.count_utf8_bytes(raw) > 65543 {
            { ..m_cap, notice: "Input too long" }
        } else if m_cap.chal_state == 1 and Str.starts_with(raw, "import ") {
            { ..m_cap, notice: "DANGER: import is locked during a challenge; [check] [hint] [restart] [quit]" }
        } else if Str.starts_with(raw, "import ") {
            payload = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(raw), 7))
            match decode_patch(payload) {
                Ok(loaded) => {
                    edited = commit(m_cap, loaded.sheet)
                    { ..edited, theme: loaded.theme }
            }
                Err(_) => { ..m_cap, notice: "Invalid IDSP1 or wrong base hash" }
            }
        } else if Str.count_utf8_bytes(raw) > 256 {
            { ..m_cap, notice: "Use import for patches" }
        } else if raw == " " {
            { ..command(m_cap, raw), refused_caps: m_cap.refused_caps }
        } else {
            { ..command(m_cap, Str.trim(raw)), refused_caps: m_cap.refused_caps }
        }
    }
}


# --- Copy-the-target challenge ---------------------------------------------
# [challenge] blanks the canvas and shows a target pattern (top-left).
# Paint it exactly, then [check]. Levels grow 3x3 to 7x7, move budget is
# 3x the painted cells, [hint] parks the cursor on the first wrong cell
# and costs 25 from the level bonus (max 3 per level; the debt survives
# restart/quit-resume, and every retry advances the ink variant so a
# memorised or hinted pattern cannot be replayed for free). The seed
# picks the first variant (seed 0 = legacy). Win all 5 for the campaign.
chal_size : U64 -> U64
chal_size = |level| level + 2

chal_ink : U64, U64, U64, U64 -> U64
chal_ink = |level, variant, x, y| {
    size = chal_size(level)
    on = x == y or x + y + 1 == size or x == size / 2 or y == size / 2
    if on { ((x * 7 + y * 13 + level * 5 + variant * 3) % 4) + 1 } else { 0 }
}

chal_cells : U64 -> U64
chal_cells = |level| {
    size = chal_size(level)
    List.fold_with_index(List.repeat(0, size * size), 0, |acc, _z, i| if chal_ink(level, 0, i % size, i / size) > 0 { acc + 1 } else { acc })
}

chal_limit : U64 -> U64
chal_limit = |level| chal_cells(level) * 3

# Wrong counts the whole canvas: ink outside the target square is a
# mistake too, so a pre-existing or stray drawing cannot pass [check].
chal_wrong : Model -> U64
chal_wrong = |m| {
    size = chal_size(m.chal_level)
    w = m.sheet.base.width
    pixels = current(m.sheet).pixels
    List.fold_with_index(List.repeat(0, w * m.sheet.base.height), 0, |acc, _z, i| {
        x = i % w
        y = i / w
        want = if x < size and y < size { chal_ink(m.chal_level, m.chal_variant, x, y) } else { 0 }
        got = List.get(pixels, i) ?? 0
        if got == want { acc } else { acc + 1 }
    })
}

chal_status : Model -> Str
chal_status = |m| {
    wrong = chal_wrong(m)
    limit = chal_limit(m.chal_level)
    left = if limit > m.chal_moves { limit - m.chal_moves } else { 0 }
    danger = if wrong > left { " DANGER: ${wrong.to_str()} wrong but only ${left.to_str()} moves left; [restart]." }
        else if m.chal_moves + 3 >= limit { " DANGER: moves nearly out." } else { "" }
    "Challenge level ${m.chal_level.to_str()}/5 variant ${(m.chal_variant + 1).to_str()}/4 score ${m.chal_score.to_str()} moves ${m.chal_moves.to_str()}/${limit.to_str()} wrong ${wrong.to_str()} hints ${m.chal_hints.to_str()}/3 (debt kept).${danger} [check] [hint]"
}

chal_target_lines : U64, U64 -> List(Str)
chal_target_lines = |level, variant| {
    size = chal_size(level)
    glyphs = Str.to_utf8(".123456789")
    List.map_with_index(List.repeat(0, size), |_empty, y| {
        pixels = List.map(List.repeat(0, size), |_c| 0)
        Str.from_utf8_lossy(List.map_with_index(pixels, |_z, x| List.get(glyphs, chal_ink(level, variant, x, y)) ?? 46))
    })
}

start_challenge : Model, U64, U64 -> Model
start_challenge = |m, level, score| {
    size = chal_size(level)
    if m.sheet.base.width < size or m.sheet.base.height < size {
        # A target bigger than the canvas could be "won" on the visible
        # intersection alone; refuse with no state change instead. The
        # editor is unlocked outside a live level, so opening a bigger
        # sprite and re-issuing [challenge]/[next] is the way through.
        { ..m, notice: "DANGER: canvas ${m.sheet.base.width.to_str()}x${m.sheet.base.height.to_str()} is too small for the ${size.to_str()}x${size.to_str()} level ${level.to_str()} target; open a sprite at least ${size.to_str()}x${size.to_str()}, then [challenge]." }
    } else {
        # Setup (base, theme) is preserved; only the canvas blanks.
        # Retrying/resuming the same level keeps the hint debt and
        # advances the variant; a fresh campaign keeps the seed variant.
        hints = if level == m.chal_level and m.chal_state != 2 { m.chal_hints } else { 0 }
        variant = if m.chal_state == 0 and m.chal_level == 0 { m.chal_variant } else { (m.chal_variant + 1) % 4 }
        blanked = blank_sheet(m)
        ready = { ..blanked, sheet: { ..blanked.sheet, x: 0, y: 0, ink: 1 }, chal_level: level, chal_moves: 0, chal_hints: hints, chal_score: score, chal_state: 1, chal_variant: variant, playing: Bool.False }
        { ..ready, notice: "Challenge level ${level.to_str()}: copy the ${size.to_str()}x${size.to_str()} target into the top-left (clear outside it), then [check]. ${chal_status(ready)}" }
    }
}

# Campaign score range: perfect play pays 4160, the slowest hinted
# clear (budget spent, 3 hints/level) pays 2125, so every grade band
# below is reachable and none is a formality.
chal_grade : U64 -> Str
chal_grade = |score|
    if score >= 3900 { "S" }
    else if score >= 3400 { "A" }
    else if score >= 3000 { "B" }
    else if score >= 2600 { "C" }
    else if score >= 2300 { "D" }
    else { "F" }

# Best banked total after clearing that many levels (perfect play).
chal_banked_max : U64 -> U64
chal_banked_max = |banked|
    if banked == 0 { 0 }
    else if banked == 1 { 680 }
    else if banked == 2 { 1420 }
    else if banked == 3 { 2260 }
    else if banked == 4 { 3160 }
    else { 4160 }

# [challenge] never silently resets a campaign: mid-level or after a
# loss it retries that level with the score kept, after a win it banks
# forward like [next], and after [quit] it resumes the paused level.
challenge_command : Model -> Model
challenge_command = |m|
    if m.chal_state == 1 or m.chal_state == 3 { start_challenge(m, m.chal_level, m.chal_score) }
    else if m.chal_state == 2 { if m.chal_level >= 5 { start_challenge(m, 1, 0) } else { start_challenge(m, m.chal_level + 1, m.chal_score) } }
    else if m.chal_level >= 1 { start_challenge(m, m.chal_level, m.chal_score) }
    else { start_challenge(m, 1, 0) }

restart_challenge : Model -> Model
restart_challenge = |m|
    if m.chal_state == 0 and m.chal_level == 0 { { ..m, notice: "No challenge to restart; [challenge] starts the copy-the-target game." } }
    else if m.chal_state == 2 { { ..m, notice: "Level ${m.chal_level.to_str()} already banked (score ${m.chal_score.to_str()}); [next] for the harder target." } }
    else { challenge_command(m) }

quit_challenge : Model -> Model
quit_challenge = |m|
    if m.chal_state == 1 or m.chal_state == 3 {
        { ..m, chal_state: 0, notice: "Challenge paused at level ${m.chal_level.to_str()} (score ${m.chal_score.to_str()} kept); editor unlocked, [challenge] resumes it." }
    } else if m.chal_state == 2 {
        { ..m, notice: "Level ${m.chal_level.to_str()} already banked (score ${m.chal_score.to_str()}); [next] for the harder target." }
    } else {
        { ..m, notice: "No challenge running; [challenge] starts the copy-the-target game." }
    }

check_challenge : Model -> Model
check_challenge = |m| {
    if m.chal_state == 2 {
        { ..m, notice: "Level ${m.chal_level.to_str()} already won (score ${m.chal_score.to_str()}); [next] for the harder target." }
    } else if m.chal_state == 3 {
        { ..m, notice: "Level ${m.chal_level.to_str()} was lost (score ${m.chal_score.to_str()} kept); [restart] retries it." }
    } else if m.chal_state != 1 {
        { ..m, notice: "Enter [challenge] to start the copy-the-target game." }
    } else {
        wrong = chal_wrong(m)
        if wrong == 0 {
            bonus = 500 + (if chal_limit(m.chal_level) > m.chal_moves { (chal_limit(m.chal_level) - m.chal_moves) * 10 } else { 0 })
            paid = if bonus > m.chal_hints * 25 { bonus - m.chal_hints * 25 } else { 100 }
            score = m.chal_score + paid
            done = { ..m, chal_state: 2, chal_score: score }
            if m.chal_level >= 5 {
                { ..done, notice: "CAMPAIGN WON: all 5 levels copied, final score ${score.to_str()} grade ${chal_grade(score)}. [next] play again" }
            } else {
                { ..done, notice: "LEVEL ${m.chal_level.to_str()} WON (+${paid.to_str()}): score ${score.to_str()}. [next] level ${(m.chal_level + 1).to_str()}" }
            }
        } else {
            { ..m, notice: "Not yet: ${wrong.to_str()} cell(s) wrong (outside the target must stay clear). ${chal_status(m)}" }
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |m| {
    if m.chal_state == 2 {
        { ..m, notice: "Level ${m.chal_level.to_str()} already won; [next] for the harder target." }
    } else if m.chal_state == 3 {
        { ..m, notice: "Level ${m.chal_level.to_str()} was lost; [restart] retries it." }
    } else if m.chal_state != 1 {
        { ..m, notice: "Enter [challenge] first, then [hint] finds the first wrong cell." }
    } else if m.chal_hints >= 3 {
        { ..m, notice: "Hint limit reached: 3 per level, already used. ${chal_status(m)}" }
    } else {
        size = chal_size(m.chal_level)
        w = m.sheet.base.width
        total = w * m.sheet.base.height
        pixels = current(m.sheet).pixels
        first = List.fold_with_index(List.repeat(0, total), total, |acc, _z, i| {
            x = i % w
            y = i / w
            want = if x < size and y < size { chal_ink(m.chal_level, m.chal_variant, x, y) } else { 0 }
            got = List.get(pixels, i) ?? 0
            if acc == total and got != want { i } else { acc }
        })
        if first == total {
            { ..m, notice: "Target already exact: [check] to bank it." }
        } else {
            x = first % w
            y = first / w
            want = if x < size and y < size { chal_ink(m.chal_level, m.chal_variant, x, y) } else { 0 }
            moved = { ..m, sheet: { ..m.sheet, x, y, ink: want }, chal_hints: m.chal_hints + 1 }
            { ..moved, notice: "Hint: cell ${x.to_str()},${y.to_str()} wants ink ${want.to_str()} (cursor parked, ink set). ${chal_status(moved)}" }
        }
    }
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
    "{\"v\":\"IDSP1\",\"base\":${name},\"hash\":\"${s.base.hash}\",\"frame\":${s.frame.to_str()},\"ink\":${s.ink.to_str()},\"x\":${s.x.to_str()},\"y\":${s.y.to_str()},\"previewTheme\":${m.theme.to_str()},\"playing\":${flag(m.playing)},\"phase\":${m.phase.to_str()},\"chalLevel\":${m.chal_level.to_str()},\"chalMoves\":${m.chal_moves.to_str()},\"chalHints\":${m.chal_hints.to_str()},\"chalScore\":${m.chal_score.to_str()},\"chalState\":${m.chal_state.to_str()},\"chalVariant\":${m.chal_variant.to_str()},\"frames\":[${frames}]}"
}

records : Model -> Str
records = |m| {
    s = m.sheet
    name = Line.json_quote(s.base.name)
    "{\"app_id\":\"sprite-studio\",\"base\":${name},\"hash\":\"${s.base.hash}\",\"frame\":${s.frame.to_str()},\"count\":${List.len(s.cels).to_str()},\"ms\":${current(s).ms.to_str()},\"ink\":${s.ink.to_str()},\"x\":${s.x.to_str()},\"y\":${s.y.to_str()},\"pixel\":${color_at(s).to_str()},\"playing\":${flag(m.playing)},\"phase\":${m.phase.to_str()},\"previewTheme\":${m.theme.to_str()},\"chal_level\":${m.chal_level.to_str()},\"chal_moves\":${m.chal_moves.to_str()},\"chal_hints\":${m.chal_hints.to_str()},\"chal_variant\":${m.chal_variant.to_str()},\"chal_score\":${m.chal_score.to_str()},\"chal_state\":${m.chal_state.to_str()}}"
}

text_field : RocJson, Str -> Str
text_field = |doc, name| match RocJson.as_string(RocJson.get_or_null(doc, name)) {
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
    source = integer(RocJson.get_or_null(data, "source"))
    ms = integer(RocJson.get_or_null(data, "ms"))
    match List.get(asset.frames, source) {
        Err(_) => Err({})
        Ok(original) => match RocJson.as_array(RocJson.get_or_null(data, "edits")) {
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
    playing = match RocJson.as_bool(RocJson.get_or_null(doc, "playing")) {
        Ok(b) => b
        Err(_) => Bool.False
    }
    chal_level = optional(doc, "chalLevel", 0)
    chal_moves = optional(doc, "chalMoves", 0)
    chal_hints = optional(doc, "chalHints", 0)
    chal_score = optional(doc, "chalScore", 0)
    chal_state = optional(doc, "chalState", 0)
    chal_variant = optional(doc, "chalVariant", 0)
    # Legacy patches carry no challenge fields and default to off (and
    # variant 0, the legacy pattern). A present challenge must be a
    # reachable state, not just in range: hints cap at 3, a loss sits
    # exactly one move past the budget, the banked score matches what
    # the cleared levels could have paid (for a win, score minus this
    # level's exact payout must be a reachable earlier total), and a
    # live level has one frame, no playback, a canvas that fits the
    # target, and no more painted cells than moves spent. Anything
    # else is rejected whole instead of restoring a forged campaign.
    limit = if chal_level >= 1 and chal_level <= 5 { chal_limit(chal_level) } else { 0 }
    paid = if chal_state == 2 {
        500 + (if limit > chal_moves { limit - chal_moves } else { 0 }) * 10
            - (if chal_hints <= 3 { chal_hints } else { 3 }) * 25
    } else { 0 }
    prev_banked = if chal_level >= 1 { chal_level - 1 } else { 0 }
    prev_score = if chal_score >= paid { chal_score - paid } else { 999999 }
    moves_ok = if chal_state == 3 { chal_moves == limit + 1 }
        else if chal_state == 0 and chal_level >= 1 { chal_moves <= limit + 1 }
        else { chal_moves <= limit }
    chal_ok = chal_level <= 5 and chal_state <= 3 and chal_hints <= 3 and chal_variant <= 3
        and (chal_state == 0 or chal_level >= 1)
        and (chal_level >= 1 or chal_hints == 0)
        and moves_ok
        and prev_score >= prev_banked * 425 and prev_score <= chal_banked_max(prev_banked)
        and (chal_state != 1 or (asset.width >= chal_size(chal_level) and asset.height >= chal_size(chal_level)
            and List.len(frames) == 1 and frame == 0 and !playing))
    if text_field(doc, "v") != "IDSP1" or text_field(doc, "hash") != asset.hash
        or !fits(asset) or frame >= List.len(frames) or List.len(frames) > max_frames
        or x >= asset.width or y >= asset.height or ink > 32 or theme >= List.len(Sprites.themes)
        or !chal_ok {
        Err({})
    } else {
        cels = List.fold(frames, [], |acc, data| match decode_cel(asset, data) {
            Err(_) => acc
            Ok(cell) => List.append(acc, cell)
        })
        s = { base: asset, cels, frame, x, y, ink }
        painted_cells = List.fold(current(s).pixels, 0, |acc, pixel| if pixel > 0 { acc + 1 } else { acc })
        if List.len(cels) != List.len(frames) or phase >= current(s).ms
            or (chal_state == 1 and painted_cells > chal_moves) {
            Err({})
        } else {
            loaded = start(s)
            restored = { ..loaded, playing, theme, phase, chal_level, chal_moves, chal_hints, chal_score, chal_state, chal_variant }
            notice = if chal_state == 1 { chal_status(restored) }
                else if chal_state == 2 { "Challenge level ${chal_level.to_str()} won, score ${chal_score.to_str()}; [next] for the harder target." }
                else if chal_state == 3 { "CHALLENGE LOST at level ${chal_level.to_str()}, score ${chal_score.to_str()} kept; [restart] retries it." }
                else if chal_level >= 1 { "Challenge paused at level ${chal_level.to_str()} (score ${chal_score.to_str()} kept); [challenge] resumes it." }
                else { "Ready" }
            Ok({ ..restored, notice })
        }
    }
}

decode_patch : Str -> Try(Model, {})
decode_patch = |raw| match RocJson.decode(raw) {
    Err(_) => Err({})
    Ok(doc) => match Sprites.lookup(text_field(doc, "base")) {
        Err(_) => Err({})
        Ok(asset) => match RocJson.as_array(RocJson.get_or_null(doc, "frames")) {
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
    "[challenge] [check] [hint] [next] [restart] [quit]",
]

goal_line : Model -> Str
goal_line = |m|
    if m.chal_state == 1 { "GOAL: copy the target exactly, then [check]." }
    else if m.chal_state == 2 { "GOAL: level banked; [next] for a harder target." }
    else if m.chal_state == 3 { "GOAL: [restart] retries level ${m.chal_level.to_str()}; score kept." }
    else if m.chal_level >= 1 { "GOAL: [challenge] resumes level ${m.chal_level.to_str()}." }
    else { "GOAL: [challenge] copy-the-target, 5 levels." }

# Every label is a verbatim typed command, chosen for the current
# state: the editor offers [challenge] to start, a live level offers
# the full move/ink/paint set so it can be won button-only, a banked
# level offers [next], and a lost level offers [restart]/[quit].
button_lines : Model -> List(Str)
button_lines = |m|
    if m.chal_state == 1 {
        ["Buttons: [w] [a] [s] [d] [+] [-] [paint] [check]",
         "Buttons: [erase] [hint] [restart] [quit]"]
    } else if m.chal_state == 2 {
        ["Buttons: [next] [paint] ${if m.playing { "[stop]" } else { "[play]" }} [theme] [help]"]
    } else if m.chal_state == 3 {
        ["Buttons: [restart] [quit] [paint] [help]"]
    } else {
        ["Buttons: [challenge] [paint] ${if m.playing { "[stop]" } else { "[play]" }} [theme] [help]"]
    }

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
    labels = if m.notice == "help" { help_lines } else if m.chal_state == 1 { [] } else { List.take_first(help_lines, 2) }
    top = [row(heading(m)), row(status(m)), row(goal_line(m))]
    bottom = List.concat(List.concat([row(m.notice)], List.map(button_lines(m), row)), List.map(labels, row))
    painted = if !small and !m.playing and m.chal_state != 1 and height >= s.base.height + 7 {
        List.concat(marked, swatches(m))
    } else { marked }
    # The screen host must show the target too, not just stdio.
    target = if m.chal_state == 0 { [] }
        else { List.map(List.prepend(chal_target_lines(m.chal_level, m.chal_variant), "Target (ink digits, top-left):"), row) }
    rows = List.concat(List.concat(List.concat(top, painted), target), bottom)
    Screen.render_rows_json(54, List.len(rows), rows)
}

view : Model -> Str
view = |m| layout(m, 54, 32)

stdio_view : Model -> Str
stdio_view = |m| {
    s = m.sheet
    if m.notice == "export" { snapshot(m) }
    else if m.notice == "list" { Str.join_with(Sprites.names, "\n") }
    else if m.notice == "help" { Str.join_with(List.concat(help_lines, button_lines(m)), "\n") }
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
        top = [heading(m), status(m), goal_line(m)]
        keyboard = "WASD move @ | X paint | E erase | [ ] frame | P play | help"
        target = if m.chal_state == 0 { [] } else { List.concat(["Target (copy into top-left, ink digits):"], chal_target_lines(m.chal_level, m.chal_variant)) }
        tail = List.concat(List.concat([m.notice], button_lines(m)), if m.chal_state == 1 { [] } else { [keyboard] })
        Line.format_lines(List.concat(List.concat(List.concat(top, lines), target), tail))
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

expect {
    m1 = command(init(0), "challenge")
    m1.chal_state == 1 and m1.chal_level == 1
    and chal_wrong(m1) > 0
    and Str.contains(m1.notice, "Challenge level 1")
    and Str.contains(stdio_view(m1), "Target")
    and Str.contains(command(m1, "check").notice, "Not yet")
    and Str.contains(command(init(0), "check").notice, "challenge")
}
expect {
    # Paint the level-1 target exactly via dot commands, then check wins.
    begun = command(init(0), "challenge")
    size = chal_size(1)
    painted = List.fold_with_index(List.repeat(0, size * size), begun, |m, _z, i| {
        x = i % size
        y = i / size
        ink = chal_ink(1, 0, x, y)
        if ink == 0 { m } else { command(m, "dot ${x.to_str()} ${y.to_str()} ${ink.to_str()}") }
    })
    won = command(painted, "check")
    chal_wrong(painted) == 0
    and won.chal_state == 2
    and won.chal_score > 500
    and Str.contains(won.notice, "LEVEL 1 WON")
    and command(won, "next").chal_level == 2
    and restore(snapshot(won)).chal_score == won.chal_score
}
expect {
    m1 = command(init(0), "challenge")
    hinted = command(m1, "hint")
    # Burning the move budget on one cell loses the level.
    burned = List.fold_with_index(List.repeat(0, chal_limit(1) + 1), m1, |m, _z, i| command(m, "dot 0 0 ${(i % 2 + 1).to_str()}"))
    hinted.chal_hints == 1
    and Str.contains(hinted.notice, "Hint:")
    and burned.chal_state == 3
    and Str.contains(burned.notice, "CHALLENGE LOST")
    and command(burned, "next").chal_state == 1
}

expect {
    # Full campaign: paint each level's target exactly, bank with
    # [check], advance with [next], clear level 5, then play again.
    begun = command(init(0), "challenge")
    done = List.fold([1, 2, 3, 4, 5], begun, |m, level| {
        size = chal_size(level)
        painted = List.fold_with_index(List.repeat(0, size * size), m, |acc, _z, i| {
            x = i % size
            y = i / size
            ink = chal_ink(level, m.chal_variant, x, y)
            if ink == 0 { acc } else { command(acc, "dot ${x.to_str()} ${y.to_str()} ${ink.to_str()}") }
        })
        won = command(painted, "check")
        if level < 5 { command(won, "next") } else { won }
    })
    done.chal_state == 2
    and done.chal_level == 5
    and done.chal_score > 3000
    and Str.contains(done.notice, "CAMPAIGN WON")
    and command(done, "next").chal_level == 1
    and command(done, "next").chal_score == 0
    and Str.contains(command(done, "check").notice, "already won")
    and Str.contains(command(done, "restart").notice, "already banked")
}
expect {
    # Lose level 2 after banking level 1: [restart] and [challenge]
    # retry level 2 with the banked score, never reset the campaign.
    begun = command(init(0), "challenge")
    size = chal_size(1)
    painted = List.fold_with_index(List.repeat(0, size * size), begun, |m, _z, i| {
        x = i % size
        y = i / size
        ink = chal_ink(1, 0, x, y)
        if ink == 0 { m } else { command(m, "dot ${x.to_str()} ${y.to_str()} ${ink.to_str()}") }
    })
    won = command(painted, "check")
    level2 = command(won, "next")
    burned = List.fold_with_index(List.repeat(0, chal_limit(2) + 1), level2, |m, _z, i| command(m, "dot 0 0 ${(i % 2 + 1).to_str()}"))
    retried = command(burned, "restart")
    burned.chal_state == 3
    and Str.contains(burned.notice, "CHALLENGE LOST")
    and retried.chal_state == 1
    and retried.chal_level == 2
    and retried.chal_score == won.chal_score
    and retried.chal_moves == 0
    and command(burned, "challenge").chal_level == 2
    and command(burned, "challenge").chal_score == won.chal_score
    and command(won, "challenge").chal_level == 2
    and command(won, "challenge").chal_score == won.chal_score
    and Str.contains(command(burned, "check").notice, "was lost")
}
expect {
    # Structural/editor escapes are locked mid-challenge and refused
    # with feedback, leaving the sheet untouched; [quit] unlocks the
    # editor and [challenge] resumes the same level and score.
    m1 = command(init(0), "challenge")
    dotted = command(m1, "dot 0 0 1")
    quit = command(dotted, "quit")
    command(dotted, "undo").sheet == dotted.sheet
    and command(dotted, "clear").sheet == dotted.sheet
    and command(dotted, "blank").sheet == dotted.sheet
    and command(dotted, "flip").sheet == dotted.sheet
    and command(dotted, "dupe").sheet == dotted.sheet
    and command(dotted, "delete").sheet == dotted.sheet
    and command(dotted, "open hero/scout").sheet == dotted.sheet
    and command(dotted, "o").sheet == dotted.sheet
    and command(dotted, "play").sheet == dotted.sheet
    and update(dotted, 1, "import {}").sheet == dotted.sheet
    and Str.contains(command(dotted, "clear").notice, "locked")
    and Str.contains(command(dotted, "next").notice, "Finish this level")
    and quit.chal_state == 0
    and command(quit, "clear").sheet != quit.sheet
    and command(quit, "challenge").chal_level == 1
    and Str.contains(command(init(0), "quit").notice, "No challenge")
}
expect {
    # Ink outside the target counts as wrong, hints cap at 3, and the
    # DANGER line fires when the budget can no longer cover the cells.
    m1 = command(init(0), "challenge")
    stray = command(m1, "dot 10 10 5")
    hinted = command(command(command(m1, "hint"), "hint"), "hint")
    fourth = command(hinted, "hint")
    chal_wrong(stray) == chal_wrong(m1) + 1
    and Str.contains(command(stray, "check").notice, "outside the target")
    and hinted.chal_hints == 3
    and fourth.chal_hints == 3
    and Str.contains(fourth.notice, "Hint limit")
    and Str.contains(chal_status({ ..m1, chal_moves: chal_limit(1) }), "DANGER")
}
expect {
    # Advertised uppercase keys and capitalised words drive the same
    # commands; sprite-name arguments keep their case. Bad arguments
    # get specific feedback instead of a generic refusal.
    fresh = init(0)
    command(fresh, "W").sheet.y == fresh.sheet.base.height - 1
    and command(fresh, "X").sheet == command(fresh, "x").sheet
    and Str.contains(command(fresh, "CHECK").notice, "challenge")
    and command(fresh, "DOT 0 0 5").sheet == command(fresh, "dot 0 0 5").sheet
    and Str.contains(command(fresh, "open HERO/SCOUT").notice, "Unknown sprite")
    and Str.contains(command(fresh, "ink 99").notice, "ink 0-32")
    and Str.contains(command(fresh, "delay 5").notice, "delay 20-10000")
    and Str.contains(command(fresh, "dot 1 2").notice, "dot X Y INK")
    and Str.contains(command(fresh, "frame 99").notice, "frame 0-")
    and Str.contains(command(fresh, "check now").notice, "no arguments")
}
expect {
    # Goal, verbatim button row, and target render on both surfaces;
    # an active challenge snapshot restores its status line, and an
    # impossible challenge in a snapshot is rejected whole.
    m1 = command(init(0), "challenge")
    restored = restore(snapshot(m1))
    bad = restore(snapshot({ ..m1, chal_level: 99 }))
    Str.contains(stdio_view(m1), "GOAL:")
    and Str.contains(stdio_view(m1), "Buttons: [w] [a] [s] [d] [+] [-] [paint] [check]")
    and Str.contains(stdio_view(m1), "Buttons: [erase] [hint] [restart] [quit]")
    and Str.contains(layout(m1, 54, 32), "Target")
    and Str.contains(layout(m1, 54, 32), "[restart]")
    and Str.contains(layout(m1, 54, 32), "GOAL:")
    and restored.chal_state == 1
    and restored.chal_level == 1
    and Str.contains(restored.notice, "Challenge level 1")
    and snapshot(restored) == snapshot(m1)
    and bad.chal_state == 0
    and bad.sheet == init(0).sheet
}
expect {
    # Button-only path: [challenge] starts from the editor row, then
    # level 1 is won with nothing but the live row's labels (move,
    # cycle ink with [+], [paint], [check]); the banked row then
    # offers [next] instead of the live controls.
    begun = command(init(0), "challenge")
    painted = List.fold_with_index(List.repeat(0, 9), begun, |m, _z, i| {
        x = i % 3
        want = chal_ink(1, m.chal_variant, x, i / 3)
        moved = if i == 0 { m } else if x > 0 { command(m, "d") } else { command(command(command(m, "s"), "a"), "a") }
        inked = List.fold(List.repeat(0, (want + 33 - moved.sheet.ink) % 33), moved, |acc, _p| command(acc, "+"))
        command(inked, "paint")
    })
    won = command(painted, "check")
    Str.contains(stdio_view(init(0)), "Buttons: [challenge] [paint] [play] [theme] [help]")
    and chal_wrong(painted) == 0
    and painted.chal_moves == 9
    and won.chal_state == 2
    and Str.contains(stdio_view(won), "Buttons: [next] [paint] [play] [theme] [help]")
}
expect {
    # Seed picks the variant (0 = legacy), hint debt survives restart
    # and quit/resume while the variant advances, junk and the locked
    # delay change nothing but the notice, a too-small canvas refuses
    # the challenge, and a stopped tick explains itself.
    legacy = command(init(0), "challenge")
    seeded = command(init(1), "challenge")
    hinted = command(legacy, "hint")
    retried = command(hinted, "restart")
    three = command(command(command(legacy, "hint"), "hint"), "hint")
    capped = command(command(three, "restart"), "hint")
    junk = command(legacy, "frobnicate")
    fresh = init(0)
    small = { ..fresh, sheet: { ..fresh.sheet, base: { ..fresh.sheet.base, width: 2, height: 2 } } }
    refused = command(small, "challenge")
    legacy.chal_variant == 0
    and chal_ink(1, 0, 0, 0) == 2
    and seeded.chal_variant == 1
    and chal_target_lines(1, 1) != chal_target_lines(1, 0)
    and retried.chal_hints == 1
    and retried.chal_variant == 1
    and retried.chal_moves == 0
    and command(command(hinted, "quit"), "challenge").chal_hints == 1
    and capped.chal_hints == 3
    and Str.contains(capped.notice, "Hint limit")
    and junk.sheet == legacy.sheet
    and junk.chal_moves == legacy.chal_moves
    and Str.contains(junk.notice, "Invalid command")
    and command(legacy, "delay 500").sheet == legacy.sheet
    and Str.contains(command(legacy, "delay 500").notice, "locked")
    and refused.chal_state == 0
    and Str.contains(refused.notice, "too small")
    and Str.contains(command(fresh, "tick").notice, "stopped")
    and Str.contains(command(fresh, "restart").notice, "No challenge")
}
expect {
    # Forged snapshots are rejected whole (restore falls back to a
    # fresh editor): pre-painted cells without the moves, banked
    # score before any level, a win whose score cannot be its payout,
    # over-cap hints, an unknown variant, and a loss that is not one
    # move past the budget. The honest snapshot round-trips, and
    # every S-F grade band is reachable in the 2125-4160 score range.
    m1 = command(init(0), "challenge")
    dotted = command(m1, "dot 0 0 1")
    legit = restore(snapshot(dotted))
    legit.chal_state == 1
    and legit.chal_moves == 1
    and Str.contains(snapshot(m1), "chalVariant")
    and restore(snapshot({ ..dotted, chal_moves: 0 })).chal_state == 0
    and restore(snapshot({ ..m1, chal_score: 500 })).chal_state == 0
    and restore(snapshot({ ..m1, chal_state: 2, chal_score: 500 })).chal_state == 0
    and restore(snapshot({ ..m1, chal_hints: 4 })).chal_state == 0
    and restore(snapshot({ ..m1, chal_variant: 9 })).chal_state == 0
    and restore(snapshot({ ..m1, chal_state: 3 })).chal_state == 0
    and chal_grade(4160) == "S"
    and chal_grade(3400) == "A"
    and chal_grade(3000) == "B"
    and chal_grade(2600) == "C"
    and chal_grade(2300) == "D"
    and chal_grade(2125) == "F"
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    playing = update(init(0), 1, "play")
    refused = update(playing, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:50\",\"ok\":true}")
    Str.contains(wants(playing), "time.tick:50")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(refused.notice, "Step mode")
        and Str.contains(wants(granted), "time.tick:50")
}
