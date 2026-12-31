import kit.Commands
import kit.Panel
import lib.RocText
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

## Channels are 0 to 255.
Color : { r : U64, g : U64, b : U64 }
Pair : { fg : Color, bg : Color }
Parsed : { ok : Bool, color : Color }

## `mode` is the last result shown: "", "contrast", "convert" or "palette".
Model : { mode : Str, first : Color, second : Color, saved : List(Pair), message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : Str, prompt : Str, hinted : Bool, bank : U64, tier : U64, debt : U64, attempt : U64, has_undo : Bool, undo_gmode : U64, undo_round : U64, undo_score : U64, undo_lives : U64, undo_streak : U64, undo_hinted : Bool }

title = "Color Contrast & Palette Checker"
app_id = "color-contrast-palette"
help = "Colours are hex (#336699 or #369), rgb(51,102,153) or hsl(210,50%,40%), with no spaces inside. Try contrast #777777 #FFFFFF, convert #336699 or palette #336699. save keeps a checked pair and forget clears them. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600 net points, 3 lives; the colour tools lock while it runs), a bare number or answer <value> answers, hint costs 25 and undo 100 as a debt tab that survives quit, restart and reset, next skips a round (after a win it banks and hardens, after a loss it eases with 4 lives), restart deals a fresh board at the same seed and tier, and quit mid-run forfeits as a loss."

max_saved : U64
max_saved = 8

black : Color
black = { r: 0, g: 0, b: 0 }

white : Color
white = { r: 255, g: 255, b: 255 }

init : U64 -> Model
init = |_seed| { mode: "", first: black, second: white, saved: [], message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: "", prompt: "", hinted: Bool.False, bank: 0, tier: 0, debt: 0, attempt: 0, has_undo: Bool.False, undo_gmode: 0, undo_round: 0, undo_score: 0, undo_lives: 0, undo_streak: 0, undo_hinted: Bool.False }

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: view_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => fail(model, "ERROR: Use at most 160 UTF-8 bytes. Enter help for the formats.")
    Multiline => fail(model, "ERROR: ${Commands.multiline_message}")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_cmd(model)
    Example => apply(model, ["contrast", "#777777", "#FFFFFF"])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, text| { ..model, ok: Bool.False, message: text }

## Reset clears the calculator and any run, but the debt tab and board
## salt survive it; abandoning a live run by reset forfeits like quit.
reset_cmd : Model -> Model
reset_cmd = |model|
    if model.gmode == 1 {
        { ..init(0), debt: capped_debt(model.debt + 50), attempt: bump_attempt(model.attempt) }
    } else {
        { ..init(0), debt: model.debt, attempt: model.attempt }
    }

capped_debt : U64 -> U64
capped_debt = |debt| if debt > 1000000 { 1000000 } else { debt }

bump_attempt : U64 -> U64
bump_attempt = |attempt| if attempt >= 1000000 { 0 } else { attempt + 1 }

## The colour tools would compute the challenge answer, so they (and
## their last result / saved ratios) lock while a run is live or an
## undo could still take the player back into it.
calculator_locked : Model -> Bool
calculator_locked = |model| model.gmode == 1 or model.has_undo

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = lower_text(Commands.arg(words, 0))
    count = List.len(words)
    if verb == "challenge" {
        challenge_cmd(model, words)
    } else if verb == "answer" or verb == "guess" {
        answer_cmd(model, words)
    } else if verb == "hint" and count == 1 {
        hint_cmd(model)
    } else if verb == "next" and count == 1 {
        next_cmd(model)
    } else if verb == "restart" and count == 1 {
        restart_cmd(model)
    } else if verb == "undo" and count == 1 {
        undo_cmd(model)
    } else if (verb == "quit" or verb == "off") and count == 1 {
        quit_cmd(model)
    } else if model.gmode == 1 and count == 1 and parse_nat(verb) != 999999999 {
        answer_cmd(model, ["answer", verb])
    } else if verb == "challenge-state" {
        restore_challenge(model, words)
    } else if calculator_locked(model) and (verb == "contrast" or verb == "check" or verb == "convert" or verb == "palette" or verb == "save") {
        fail(model, "ERROR: The colour tools lock while a challenge run is live; answer from the prompt, or quit to forfeit.")
    } else if (verb == "contrast" or verb == "check") and count == 3 {
        fg = parse_color(Commands.arg(words, 1))
        bg = parse_color(Commands.arg(words, 2))
        if !fg.ok { fail(model, "ERROR: ${bad_color(Commands.arg(words, 1))}") }
        else if !bg.ok { fail(model, "ERROR: ${bad_color(Commands.arg(words, 2))}") }
        else { { ..model, mode: "contrast", first: fg.color, second: bg.color, ok: Bool.True, message: "Large text is 18pt, or 14pt bold. Ratios are rounded to two decimals; passes use the exact ratio." } }
    } else if (verb == "convert" or verb == "palette") and count == 2 {
        parsed = parse_color(Commands.arg(words, 1))
        if !parsed.ok { fail(model, "ERROR: ${bad_color(Commands.arg(words, 1))}") }
        else if verb == "convert" { { ..model, mode: "convert", first: parsed.color, ok: Bool.True, message: "HSL values are rounded to whole degrees and percents." } }
        else {
            grey = saturation(parsed.color) == 0
            note = if grey { "A grey has no hue, so every hue-based colour matches the base. Tints and shades still change." } else { "Hue-based colours keep the base saturation and lightness." }
            { ..model, mode: "palette", first: parsed.color, ok: Bool.True, message: note }
        }
    } else if verb == "save" and count == 1 {
        pair = { fg: model.first, bg: model.second }
        if model.mode != "contrast" { fail(model, "ERROR: Check a pair with contrast first, then save it.") }
        else if List.any(model.saved, |p| p == pair) { fail(model, "ERROR: That pair is already saved.") }
        else if List.len(model.saved) >= max_saved { fail(model, "ERROR: Up to 8 pairs can be saved. Enter forget to clear them.") }
        else { { ..model, saved: List.append(model.saved, pair), ok: Bool.True, message: "Saved ${hex(pair.fg)} on ${hex(pair.bg)}." } }
    } else if verb == "forget" and count == 1 {
        { ..model, saved: [], ok: Bool.True, message: "Cleared the saved pairs." }
    } else {
        fail(model, "ERROR: Unknown command. ${help}")
    }
}

bad_color : Str -> Str
bad_color = |word| "${word} is not a colour. Use #RRGGBB, #RGB, rgb(r,g,b) with 0 to 255, or hsl(h,s%,l%) with h 0 to 360."

## Colour parsing. Hex digits and the rgb and hsl names ignore case.
lower : List(U8) -> List(U8)
lower = |bytes| List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })

lower_text : Str -> Str
lower_text = |text| Str.from_utf8_lossy(lower(Str.to_utf8(text)))

digit : U8 -> U64
digit = |c|
    if c >= 48 and c <= 57 { U8.to_u64(c) - 48 }
    else if c >= 97 and c <= 102 { U8.to_u64(c) - 87 }
    else { 99 }

nibble : List(U8), U64 -> U64
nibble = |bytes, i| match List.get(bytes, i) {
    Ok(c) => digit(c)
    Err(_) => 99
}

starts_with_byte : List(U8), U8 -> Bool
starts_with_byte = |bytes, c| match List.first(bytes) {
    Ok(first) => first == c
    Err(_) => Bool.False
}

ends_with_byte : List(U8), U8 -> Bool
ends_with_byte = |bytes, c| match List.last(bytes) {
    Ok(final) => final == c
    Err(_) => Bool.False
}

invalid : Parsed
invalid = { ok: Bool.False, color: black }

checked : U64, U64, U64 -> Parsed
checked = |r, g, b| if r > 255 or g > 255 or b > 255 { invalid } else { { ok: Bool.True, color: { r, g, b } } }

parse_color : Str -> Parsed
parse_color = |word| {
    raw = lower(Str.to_utf8(word))
    hashed = starts_with_byte(raw, 35)
    bytes = if hashed { List.drop_first(raw, 1) } else { raw }
    n = List.len(bytes)
    if List.len(raw) > 40 { invalid }
    else if n == 6 and List.all(bytes, |c| digit(c) < 16) {
        checked(nibble(bytes, 0) * 16 + nibble(bytes, 1), nibble(bytes, 2) * 16 + nibble(bytes, 3), nibble(bytes, 4) * 16 + nibble(bytes, 5))
    } else if n == 3 and List.all(bytes, |c| digit(c) < 16) {
        checked(nibble(bytes, 0) * 17, nibble(bytes, 1) * 17, nibble(bytes, 2) * 17)
    } else if !hashed and ends_with_byte(raw, 41) and n > 5 {
        name = Str.from_utf8_lossy(List.take_first(raw, 4))
        parts = Str.split_on(Str.from_utf8_lossy(List.sublist(raw, { start: 4, len: n - 5 })), ",")
        if List.len(parts) != 3 { invalid }
        else if name == "rgb(" {
            checked(whole(parts, 0, Bool.False), whole(parts, 1, Bool.False), whole(parts, 2, Bool.False))
        } else if name == "hsl(" {
            h = whole(parts, 0, Bool.False)
            s = whole(parts, 1, Bool.True)
            l = whole(parts, 2, Bool.True)
            if h > 360 or s > 100 or l > 100 { invalid } else { { ok: Bool.True, color: from_hsl(h % 360, s, l) } }
        } else { invalid }
    } else { invalid }
}

## A whole number of at most three digits, with an optional percent sign
## where `percent` allows it. Anything else is 999, which is out of range.
whole : List(Str), U64, Bool -> U64
whole = |parts, i, percent| {
    part = List.get(parts, i) ?? ""
    bytes = Str.to_utf8(part)
    plain = if percent and ends_with_byte(bytes, 37) { List.take_first(bytes, List.len(bytes) - 1) } else { bytes }
    if List.is_empty(plain) or List.len(plain) > 3 or !List.all(plain, |c| c >= 48 and c <= 57) { 999 }
    else { U64.from_str(Str.from_utf8_lossy(plain)) ?? 999 }
}

two_hex : U64 -> Str
two_hex = |n| {
    digits = "0123456789ABCDEF"
    chars = Str.to_utf8(digits)
    Str.from_utf8_lossy([List.get(chars, n / 16) ?? 48, List.get(chars, n % 16) ?? 48])
}

hex : Color -> Str
hex = |c| "#${two_hex(c.r)}${two_hex(c.g)}${two_hex(c.b)}"

rgb_text : Color -> Str
rgb_text = |c| "rgb(${c.r.to_str()}, ${c.g.to_str()}, ${c.b.to_str()})"

## WCAG 2 relative luminance, exact to the table. `linear` holds each
## channel's linear value times 10^10, from (c/255)/12.92 at or below
## 0.04045 and ((c/255 + 0.055)/1.055)^2.4 above it. Luminance is kept
## times 10^14 so the 0.2126, 0.7152 and 0.0722 weights stay whole.
luminance : Color -> U64
luminance = |c| 2126 * channel(c.r) + 7152 * channel(c.g) + 722 * channel(c.b)

channel : U64 -> U64
channel = |v| List.get(linear, v) ?? 0

## 0.05 times 10^14.
flare : U64
flare = 5000000000000

## The lighter and darker luminance plus 0.05, so the ratio is hi / lo.
Ratio : { hi : U64, lo : U64 }

ratio : Color, Color -> Ratio
ratio = |a, b| {
    x = luminance(a) + flare
    y = luminance(b) + flare
    if x >= y { { hi: x, lo: y } } else { { hi: y, lo: x } }
}

## The ratio in hundredths, rounded half up.
hundredths : Ratio -> U64
hundredths = |q| (q.hi * 1000 / q.lo + 5) / 10

at_least : Ratio, U64, U64 -> Bool
at_least = |q, top, bottom| q.hi * bottom >= q.lo * top

two : U64 -> Str
two = |n| RocText.zero_pad(n, 2)

ratio_text : Ratio -> Str
ratio_text = |q| {
    n = hundredths(q)
    "${(n / 100).to_str()}.${two(n % 100)}:1"
}

rating : Ratio -> Str
rating = |q|
    if at_least(q, 7, 1) { "AAA" }
    else if at_least(q, 9, 2) { "AA" }
    else if at_least(q, 3, 1) { "AA large only" }
    else { "fails AA" }

verdict : Bool -> Str
verdict = |pass| if pass { "pass" } else { "fail" }

pair_summary : Color, Color -> Str
pair_summary = |fg, bg| {
    q = ratio(fg, bg)
    "${hex(fg)} on ${hex(bg)}: ${ratio_text(q)} (${rating(q)})"
}

contrast_lines : Color, Color -> List(Str)
contrast_lines = |fg, bg| {
    q = ratio(fg, bg)
    [
        pair_summary(fg, bg),
        "AA normal text, 4.5:1: ${verdict(at_least(q, 9, 2))}",
        "AA large text, 3:1: ${verdict(at_least(q, 3, 1))}",
        "AAA normal text, 7:1: ${verdict(at_least(q, 7, 1))}",
        "AAA large text, 4.5:1: ${verdict(at_least(q, 9, 2))}",
    ]
}

## HSL from RGB, rounded half up to whole degrees and percents.
Hsl : { h : U64, s : U64, l : U64 }

rounded : U64, U64 -> U64
rounded = |n, d| (2 * n + d) / (2 * d)

high3 : Color -> U64
high3 = |c| if c.r >= c.g and c.r >= c.b { c.r } else if c.g >= c.b { c.g } else { c.b }

low3 : Color -> U64
low3 = |c| if c.r <= c.g and c.r <= c.b { c.r } else if c.g <= c.b { c.g } else { c.b }

## `center` plus 60 * (plus - minus) / spread degrees, kept in 0 to 359.
turn : U64, U64, U64, U64 -> U64
turn = |center, plus, minus, spread|
    if plus >= minus { (center + rounded(60 * (plus - minus), spread)) % 360 }
    else { (center + 360 - rounded(60 * (minus - plus), spread)) % 360 }

saturation : Color -> U64
saturation = |c| to_hsl(c).s

to_hsl : Color -> Hsl
to_hsl = |c| {
    top = high3(c)
    bottom = low3(c)
    spread = top - bottom
    sum = top + bottom
    l = rounded(sum * 100, 510)
    if spread == 0 { { h: 0, s: 0, l } }
    else {
        room = if sum >= 255 { 510 - sum } else { sum }
        h =
            if top == c.r { turn(0, c.g, c.b, spread) }
            else if top == c.g { turn(120, c.b, c.r, spread) }
            else { turn(240, c.r, c.g, spread) }
        { h, s: rounded(100 * spread, room), l }
    }
}

hsl_text : Hsl -> Str
hsl_text = |x| "hsl(${x.h.to_str()}, ${x.s.to_str()}%, ${x.l.to_str()}%)"

## RGB from whole HSL in fixed point: one unit is 1/600000, so chroma,
## the second component and the lightness offset all stay whole.
from_hsl : U64, U64, U64 -> Color
from_hsl = |h, s, l| {
    scale = 600000
    edge = if l >= 50 { 2 * l - 100 } else { 100 - 2 * l }
    chroma = (100 - edge) * s * 60
    hp = h % 120
    slope = if hp >= 60 { hp - 60 } else { 60 - hp }
    second = chroma * (60 - slope) / 60
    offset = l * 6000 - chroma / 2
    sector = (h % 360) / 60
    parts =
        if sector == 0 { [chroma, second, 0] }
        else if sector == 1 { [second, chroma, 0] }
        else if sector == 2 { [0, chroma, second] }
        else if sector == 3 { [0, second, chroma] }
        else if sector == 4 { [second, 0, chroma] }
        else { [chroma, 0, second] }
    scaled = List.map(parts, |v| rounded((v + offset) * 255, scale))
    { r: List.get(scaled, 0) ?? 0, g: List.get(scaled, 1) ?? 0, b: List.get(scaled, 2) ?? 0 }
}

luminance_text : Color -> Str
luminance_text = |c| {
    n = rounded(luminance(c), 10000000000)
    "${(n / 10000).to_str()}.${four(n % 10000)}"
}

four : U64 -> Str
four = |n| if n < 10 { "000${n.to_str()}" } else if n < 100 { "00${n.to_str()}" } else if n < 1000 { "0${n.to_str()}" } else { n.to_str() }

best_text : Color -> Str
best_text = |c| {
    on_white = ratio(c, white)
    on_black = ratio(c, black)
    if hundredths(on_black) >= hundredths(on_white) {
        "Text on it: black, ${ratio_text(on_black)}"
    } else {
        "Text on it: white, ${ratio_text(on_white)}"
    }
}

convert_lines : Color -> List(Str)
convert_lines = |c| [
    "Hex: ${hex(c)}",
    "RGB: ${rgb_text(c)}",
    "HSL: ${hsl_text(to_hsl(c))}",
    "Relative luminance: ${luminance_text(c)}",
    best_text(c),
]

shifted : Hsl, U64 -> Str
shifted = |x, degrees| hex(from_hsl((x.h + degrees) % 360, x.s, x.l))

lit : Hsl, U64 -> Str
lit = |x, l| hex(from_hsl(x.h, x.s, l))

palette_lines : Color -> List(Str)
palette_lines = |c| {
    x = to_hsl(c)
    up1 = if x.l + 15 > 100 { 100 } else { x.l + 15 }
    up2 = if x.l + 30 > 100 { 100 } else { x.l + 30 }
    down1 = if x.l < 15 { 0 } else { x.l - 15 }
    down2 = if x.l < 30 { 0 } else { x.l - 30 }
    [
        "Base: ${hex(c)} ${hsl_text(x)}",
        "Complement: ${shifted(x, 180)}",
        "Analogous: ${shifted(x, 330)}, ${shifted(x, 30)}",
        "Triadic: ${shifted(x, 120)}, ${shifted(x, 240)}",
        "Split complement: ${shifted(x, 150)}, ${shifted(x, 210)}",
        "Tints: ${lit(x, up1)}, ${lit(x, up2)}",
        "Shades: ${lit(x, down1)}, ${lit(x, down2)}",
    ]
}

saved_lines : Model -> List(Str)
saved_lines = |model|
    if List.is_empty(model.saved) { [] }
    else {
        List.prepend(List.map_with_index(model.saved, |p, i| "${(i + 1).to_str()}. ${pair_summary(p.fg, p.bg)}"), "Saved pairs:")
    }

lines : Model -> List(Str)
lines = |model| {
    if calculator_locked(model) {
        []
    } else {
        result =
            if model.mode == "contrast" { contrast_lines(model.first, model.second) }
            else if model.mode == "convert" { convert_lines(model.first) }
            else if model.mode == "palette" { palette_lines(model.first) }
            else { [] }
        List.concat(result, saved_lines(model))
    }
}

## The commands that rebuild the state, joined by semicolons.
legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
    kept = List.map(m.saved, |p| "contrast ${hex(p.fg)} ${hex(p.bg)};save")
    current =
        if m.mode == "contrast" { ["contrast ${hex(m.first)} ${hex(m.second)}"] }
        else if m.mode == "convert" { ["convert ${hex(m.first)}"] }
        else if m.mode == "palette" { ["palette ${hex(m.first)}"] }
        else { [] }
    Str.join_with(List.concat(kept, current), ";")
}

legacy_restore : Str -> Model
legacy_restore = |text| {
    steps = Str.split_on(text, ";")
    if text == "" or Str.count_utf8_bytes(text) > 600 or List.len(steps) > 2 * max_saved + 1 { init(0) }
    else {
        rebuilt = List.fold(steps, init(0), |m, step| update(m, 1, step))
        if rebuilt.ok and legacy_snapshot(rebuilt) == text { rebuilt } else { init(0) }
    }
}

linear : List(U64)
linear = [
    0, 3035270, 6070540, 9105810, 12141079, 15176349, 18211619, 21246889,
    24282159, 27317429, 30352698, 33465358, 36765073, 40247170, 43914420, 47769535,
    51815167, 56053916, 60488330, 65120908, 69954102, 74990320, 80231930, 85681256,
    91340587, 97212173, 103298230, 109600940, 116122452, 122864884, 129830323, 137020830,
    144438436, 152085144, 159962934, 168073758, 176419545, 185002201, 193823610, 202885631,
    212190104, 221738848, 231533662, 241576324, 251868596, 262412219, 273208916, 284260395,
    295568344, 307134437, 318960331, 331047666, 343398068, 356013149, 368894504, 382043716,
    395462353, 409151969, 423114106, 437350293, 451862044, 466650863, 481718242, 497065660,
    512694584, 528606470, 544802764, 561284900, 578054302, 595112382, 612460542, 630100177,
    648032667, 666259386, 684781698, 703600957, 722718507, 742135684, 761853815, 781874218,
    802198203, 822827071, 843762115, 865004620, 886555863, 908417112, 930589628, 953074666,
    975873471, 998987282, 1022417331, 1046164841, 1070231030, 1094617108, 1119324278, 1144353738,
    1169706678, 1195384280, 1221387722, 1247718176, 1274376804, 1301364767, 1328683216, 1356333297,
    1384316150, 1412632911, 1441284709, 1470272665, 1499597898, 1529261520, 1559264637, 1589608351,
    1620293756, 1651321945, 1682694002, 1714411007, 1746474037, 1778884160, 1811642442, 1844749945,
    1878207723, 1912016827, 1946178304, 1980693196, 2015562538, 2050787364, 2086368701, 2122307574,
    2158605001, 2195261997, 2232279573, 2269658735, 2307400485, 2345505822, 2383975738, 2422811225,
    2462013267, 2501582847, 2541520943, 2581828529, 2622506575, 2663556048, 2704977910, 2746773121,
    2788942635, 2831487404, 2874408377, 2917706498, 2961382708, 3005437944, 3049873141, 3094689228,
    3139887134, 3185467781, 3231432091, 3277780981, 3324515363, 3371636150, 3419144249, 3467040564,
    3515325995, 3564001441, 3613067798, 3662525956, 3712376805, 3762621230, 3813260114, 3864294338,
    3915724777, 3967552307, 4019777798, 4072402119, 4125426135, 4178850708, 4232676700, 4286904966,
    4341536362, 4396571738, 4452011945, 4507857828, 4564110232, 4620769997, 4677837961, 4735314961,
    4793201831, 4851499401, 4910208498, 4969329951, 5028864580, 5088813209, 5149176654, 5209955732,
    5271151257, 5332764040, 5394794890, 5457244614, 5520114015, 5583403896, 5647115057, 5711248295,
    5775804404, 5840784179, 5906188409, 5972017884, 6038273389, 6104955708, 6172065624, 6239603917,
    6307571363, 6375968740, 6444796820, 6514056374, 6583748173, 6653872983, 6724431570, 6795424696,
    6866853124, 6938717613, 7011018919, 7083757799, 7156935005, 7230551289, 7304607401, 7379104088,
    7454042095, 7529422168, 7605245047, 7681511472, 7758222183, 7835377915, 7912979403, 7991027380,
    8069522577, 8148465722, 8227857544, 8307698768, 8387990117, 8468732315, 8549926081, 8631572135,
    8713671192, 8796223969, 8879231179, 8962693534, 9046611744, 9130986518, 9215818563, 9301108584,
    9386857285, 9473065367, 9559733532, 9646862479, 9734452904, 9822505503, 9911020971, 10000000000,
]


## Junk or inapplicable input: an ERROR with no game-state change
## (only the status message moves).
fail_msg : Model, Str -> Model
fail_msg = |model, text| fail(model, "ERROR: ${text}")

## Questions use the same luminance/ratio helpers as contrast: level 1
## pick the better text colour, level 2 judge AA normal (4.5:1), level 3
## name the rating. Target is the canonical answer word(s).
## Tier 0 channels are the original 51-steps; harder tiers draw finer
## channels (17, then 5, then any value), so ratios land nearer the
## thresholds. Tier also decorrelates the seed.
challenge_color : U64, U64, U64, U64, U64 -> Color
challenge_color = |seed, tier, attempt, round_no, salt| {
    step = if tier == 0 { 51 } else if tier == 1 { 17 } else if tier == 2 { 5 } else { 1 }
    span = if tier == 0 { 6 } else if tier == 1 { 16 } else if tier == 2 { 52 } else { 256 }
    mixed = seed + tier * 7919 + attempt * 104729
    {
        r: challenge_pick(mixed, round_no, salt, span) * step,
        g: challenge_pick(mixed, round_no, salt + 1, span) * step,
        b: challenge_pick(mixed, round_no, salt + 2, span) * step,
    }
}

challenge_question : U64, U64, U64, U64 -> { prompt : Str, target : Str }
challenge_question = |seed, tier, attempt, round_no| {
    level = challenge_level(round_no)
    first = challenge_color(seed, tier, attempt, round_no, 0)
    raw_second = challenge_color(seed, tier, attempt, round_no, 3)
    second = if raw_second == first { { ..raw_second, r: (raw_second.r + 51) % 256 } } else { raw_second }
    if level == 1 {
        target = if hundredths(ratio(first, black)) >= hundredths(ratio(first, white)) { "black" } else { "white" }
        { prompt: "Which text colour has more contrast on ${hex(first)} — answer 1=black or 2=white.", target }
    } else if level == 2 {
        target = if at_least(ratio(first, second), 9, 2) { "yes" } else { "no" }
        { prompt: "Does ${hex(first)} on ${hex(second)} pass AA normal text (4.5:1)? Answer 1=yes or 2=no.", target }
    } else {
        { prompt: "Rate ${hex(first)} on ${hex(second)} — answer 1=aaa, 2=aa, 3=aa-large or 4=fails.", target: rating(ratio(first, second)) }
    }
}

## Compare answers ignoring case, spaces and hyphens, with synonyms folded.
normalize_answer : Str -> Str
normalize_answer = |text| {
    squashed = lower_text(Str.from_utf8_lossy(List.fold(Str.to_utf8(text), [], |acc, b| {
        if b == 32 or b == 45 or b == 44 { acc } else { List.append(acc, b) }
    })))
    match squashed {
        "aalarge" => "aalargeonly"
        "fail" => "failsaa"
        "fails" => "failsaa"
        "pass" => "yes"
        "y" => "yes"
        "n" => "no"
        _ => squashed
    }
}

## Numbered choices in prompt order; "" means no such choice at this level.
choice_word : U64, U64 -> Str
choice_word = |level, choice|
    if level == 1 and choice == 1 { "black" }
    else if level == 1 and choice == 2 { "white" }
    else if level == 2 and choice == 1 { "yes" }
    else if level == 2 and choice == 2 { "no" }
    else if level == 3 and choice == 1 { "aaa" }
    else if level == 3 and choice == 2 { "aa" }
    else if level == 3 and choice == 3 { "aalargeonly" }
    else if level == 3 and choice == 4 { "failsaa" }
    else { "" }

max_choice : Model -> U64
max_choice = |model| if challenge_level(model.round_no) == 3 { 4 } else { 2 }

## The choice number naming the current target (test driver / hints).
perfect_number : Model -> Str
perfect_number = |model| {
    target = normalize_answer(model.target)
    if choice_word(challenge_level(model.round_no), 1) == target { "1" }
    else if choice_word(challenge_level(model.round_no), 2) == target { "2" }
    else if choice_word(challenge_level(model.round_no), 3) == target { "3" }
    else { "4" }
}

check_answer : Model, Str -> U64
check_answer = |model, text| {
    guess = normalize_answer(text)
    numbered = choice_word(challenge_level(model.round_no), parse_nat(guess))
    effective = if numbered == "" { guess } else { numbered }
    if guess == "" { 0 } else if effective == normalize_answer(model.target) { 1 } else { 2 }
}

answer_display : Model -> Str
answer_display = |model| model.target

perfect_answer : Model -> Str
perfect_answer = |model| model.target

hint_text : Model, Str -> Str
hint_text = |model, prefix| {
    tip = match challenge_level(model.round_no) {
        1 => "pale backgrounds want black text and dark backgrounds want white; green channels move luminance most"
        2 => "AA normal needs 4.5:1 — mid greys on white are borderline, so judge how far apart the lightnesses are"
        _ => "AAA is 7:1, AA is 4.5:1, AA large only is 3:1, and below that fails AA"
    }
    "${prefix} ${tip}. ${model.prompt}"
}

## Arcade-quarter challenge: 9 seeded rounds in 3 escalating levels,
## 3 lives, goal 600 net of the debt tab. Correct answers pay
## 50 + 50/level plus a streak bonus (plus 10/tier on harder runs) and
## pay any debt tab first; hint costs 25 once per round (unpaid part
## becomes debt), undo costs 100 debt, and abandoning a live run by
## quit/restart/challenge/reset forfeits for 50 debt. Next skips a
## round without revealing the answer; after a win it banks the net
## score into a harder run, after a loss it eases with 4 lives at the
## same tier and banks nothing. Restart deals a fresh salted board at
## the same seed/tier/bank. Answers may be the word, `answer <n>`, or a
## bare number. The colour tools lock while a run is live.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

## Harder runs (tier 1, 2, ... from `next` after the end) raise the goal
## by 150 and pay 10 extra points per correct answer, both capped at
## tier 5 so a perfect run always still wins.
difficulty : U64 -> U64
difficulty = |tier| if tier > 5 { 5 } else { tier }

goal_for : U64 -> U64
goal_for = |tier| challenge_goal + difficulty(tier) * 150

## Grade against the run goal: S at 200%, A 150%, B 125%, C 100% (a win),
## D 50%, otherwise F.
grade_for : U64, U64 -> Str
grade_for = |score, tier| {
    goal = goal_for(tier)
    if score >= goal * 2 { "S" }
    else if score * 2 >= goal * 3 { "A" }
    else if score * 4 >= goal * 5 { "B" }
    else if score >= goal { "C" }
    else if score * 2 >= goal { "D" }
    else { "F" }
}

## Score net of the unpaid debt tab; wins, grades and banking use it.
net_score : Model -> U64
net_score = |model| if model.score >= model.debt { model.score - model.debt } else { 0 }

residual_debt : Model -> U64
residual_debt = |model| if model.debt > model.score { model.debt - model.score } else { 0 }

## Most points the first `answered` rounds can have paid at this tier
## (perfect streak, before hints/debt): the snapshot forgery bound.
max_score : U64, U64 -> U64
max_score = |answered, tier| {
    prefix = [0, 100, 210, 330, 510, 700, 900, 1150, 1400, 1650]
    capped = if answered > 9 { 9 } else { answered }
    (List.get(prefix, capped) ?? 0) + capped * 10 * difficulty(tier)
}

next_seed : U64 -> U64
next_seed = |seed| if seed >= 100000000 { 1 } else { seed + 1 }

## Remember the pre-move challenge state for one-step `undo`. Seed, bank,
## tier and attempt never change mid-run, debt is deliberately not
## stored (undo adds to it, never refunds it), and prompt/target
## re-derive from seed+tier+attempt+round, so only these fields need
## storing.
mark_undo : Model -> Model
mark_undo = |model| { ..model, has_undo: Bool.True, undo_gmode: model.gmode, undo_round: model.round_no, undo_score: model.score, undo_lives: model.lives, undo_streak: model.streak, undo_hinted: model.hinted }

challenge_level : U64 -> U64
challenge_level = |round_no| if round_no <= 3 { 1 } else if round_no <= 6 { 2 } else { 3 }

## Deterministic LCG kept under 2^31 so the multiply never overflows U64.
challenge_rng_steps : U64, U64 -> U64
challenge_rng_steps = |value, steps| if steps == 0 { value } else { challenge_rng_steps((value * 1103515245 + 12345) % 2147483648, steps - 1) }

challenge_pick : U64, U64, U64, U64 -> U64
challenge_pick = |seed, round_no, salt, span| challenge_rng_steps(((seed % 1000003) * 1000003 + round_no * 97 + 12345) % 2147483648, salt + 1) % span

## Plain natural number for seeds/snapshots; 999999999 means unparseable.
parse_nat : Str -> U64
parse_nat = |text| {
    parsed = List.fold(Str.to_utf8(text), { value: 0, ok: Bool.True, count: 0 }, |acc, b| {
        if b < 48 or b > 57 or acc.value > 100000000 {
            { ..acc, ok: Bool.False }
        } else {
            { value: acc.value * 10 + (b - 48).to_u64(), ok: acc.ok, count: acc.count + 1 }
        }
    })
    if parsed.ok and parsed.count > 0 { parsed.value } else { 999999999 }
}

## Challenge status under any normal result, plus the declared button row
## hosts render as default controls / auto text box / Quake terminal keys.
## The Buttons row lists verbatim tokens that fire in the current state.
can_save : Model -> Bool
can_save = |model| model.mode == "contrast" and !List.any(model.saved, |pair| pair == { fg: model.first, bg: model.second }) and List.len(model.saved) < max_saved

buttons_for : Model -> Str
buttons_for = |model| {
    undo_part = if model.has_undo { " undo" } else { "" }
    if model.gmode == 0 {
        save_part = if can_save(model) { " save" } else { "" }
        forget_part = if List.is_empty(model.saved) { "" } else { " forget" }
        "Buttons: challenge example help reset${save_part}${forget_part}"
    } else if model.gmode == 1 {
        numbers = if challenge_level(model.round_no) == 3 { "1 2 3 4" } else { "1 2" }
        "Buttons: ${numbers} hint next${undo_part} restart quit help"
    } else {
        "Buttons: next${undo_part} restart quit help"
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    if model.gmode == 0 {
        goal_line = "GOAL: Score ${challenge_goal.to_str()}+ net points in ${challenge_rounds.to_str()} rounds (3 lives) to win the challenge; type challenge to start."
        tab = if model.debt > 0 { ["SCORE: Debt tab ${model.debt.to_str()} carried into the next run; correct answers pay it first."] } else { [] }
        List.concat([goal_line], List.append(tab, buttons_for(model)))
    } else {
        goal = goal_for(model.tier)
        status = "Score: ${model.score.to_str()} / Goal: ${goal.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}  Bank: ${model.bank.to_str()}  Run: ${(model.tier + 1).to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()}. Grade ${grade_for(net_score(model), model.tier)}. Bank: ${model.bank.to_str()}."
        } else {
            "Game over. Final score ${model.score.to_str()}. Grade ${grade_for(net_score(model), model.tier)}. Bank: ${model.bank.to_str()}."
        }
        goal_line = "GOAL: Reach ${goal.to_str()} net points by round ${challenge_rounds.to_str()} to win."
        score_line = "SCORE: ${model.score.to_str()} / ${goal.to_str()}  Debt: ${model.debt.to_str()}  Net: ${net_score(model).to_str()}  Bank: ${model.bank.to_str()}"
        grade_line = if model.gmode == 1 {
            "GRADE: ${grade_for(net_score(model), model.tier)} so far (S/A/B/C/D/F by share of the goal)."
        } else {
            "GRADE: ${grade_for(net_score(model), model.tier)} final (net ${net_score(model).to_str()} of ${goal.to_str()})."
        }
        danger = if model.gmode != 1 {
            []
        } else if model.lives == 1 {
            ["⚠ DANGER — Danger: 1 life left!"]
        } else {
            ["DANGER: A wrong answer loses a life; at 0 lives the run is lost."]
        }
        List.concat([status, headline, goal_line], List.concat(danger, [score_line, grade_line, buttons_for(model)]))
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.concat(lines(model), game_lines(model))

start_challenge : Model, U64, U64, U64, U64 -> Model
start_challenge = |model, seed, bank, tier, lives| {
    question = challenge_question(seed, tier, model.attempt, 1)
    intro = if lives > 3 {
        "Eased retry started (seed ${seed.to_str()}, goal ${goal_for(tier).to_str()}, bank ${bank.to_str()}, ${lives.to_str()} lives)! ${question.prompt}"
    } else if bank == 0 and tier == 0 {
        "Challenge started (seed ${seed.to_str()})! ${question.prompt}"
    } else {
        "Harder run ${(tier + 1).to_str()} started (seed ${seed.to_str()}, goal ${goal_for(tier).to_str()}, bank ${bank.to_str()})! ${question.prompt}"
    }
    tab = if model.debt > 0 { " Debt tab: ${model.debt.to_str()} (correct answers pay it first)." } else { "" }
    message = "${intro} Hint costs 25 points, next skips a round, undo costs 100 debt. A bare number answers too; quit mid-run forfeits as a loss.${tab}"
    { ..model, gmode: 1, score: 0, lives, streak: 0, round_no: 1, seed, bank, tier, target: question.target, prompt: question.prompt, hinted: Bool.False, has_undo: Bool.False, undo_gmode: 0, undo_round: 0, undo_score: 0, undo_lives: 0, undo_streak: 0, undo_hinted: Bool.False, ok: Bool.True, message }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    base = if model.gmode == 1 {
        { ..model, debt: capped_debt(model.debt + 50), attempt: bump_attempt(model.attempt) }
    } else {
        model
    }
    if List.len(words) == 1 {
        start_challenge(base, if model.seed == 0 { 1 } else { next_seed(model.seed) }, 0, 0, 3)
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            start_challenge(base, seed, 0, 0, 3)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    net = net_score(model)
    won = net >= goal_for(model.tier)
    gmode = if won { 2 } else { 3 }
    outcome = if won { "You win! 🏆" } else { "Game over." }
    next_step = if won {
        "Type next for a harder run banking ${net.to_str()} net points, restart for a fresh board at seed ${model.seed.to_str()}, or quit."
    } else {
        "Type next for an eased retry (4 lives, same tier, score not banked), restart for a fresh board at seed ${model.seed.to_str()}, or quit."
    }
    { ..model, gmode, target: "", prompt: "", ok: Bool.True, message: "${prefix} ${outcome} Final score ${model.score.to_str()} (net ${net.to_str()}) / goal ${goal_for(model.tier).to_str()}. Grade ${grade_for(net, model.tier)}. Bank: ${model.bank.to_str()}. ${next_step}" }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, model.tier, model.attempt, round_no)
        { ..model, round_no, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "${prefix} Round ${round_no.to_str()} of ${challenge_rounds.to_str()} (level ${challenge_level(round_no).to_str()}): ${question.prompt}" }
    }
}

answer_text_of : List(Str) -> Str
answer_text_of = |words| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index == 0 {
        { index: 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else if parse_nat(answer_text_of(words)) != 999999999 and (parse_nat(answer_text_of(words)) < 1 or parse_nat(answer_text_of(words)) > max_choice(model)) {
        fail_msg(model, "Answer 1 to ${max_choice(model).to_str()}, or the word itself. ${model.prompt}")
    } else {
        outcome = check_answer(model, answer_text_of(words))
        if outcome == 0 {
            fail_msg(model, "Answer 1 to ${max_choice(model).to_str()}, or black or white, yes or no, or a rating like aa-large, depending on the question.")
        } else if outcome == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus + difficulty(model.tier) * 10
            paid = if points >= model.debt { model.debt } else { points }
            scored = { ..mark_undo(model), score: model.score + points - paid, debt: model.debt - paid, streak: model.streak + 1 }
            tab = if paid > 0 { " (${paid.to_str()} paid the debt tab)" } else { "" }
            advance_challenge(scored, "Correct! +${points.to_str()} points${tab} (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..mark_undo(model), lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: "", prompt: "", ok: Bool.False, message: "ERROR: Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} (net ${net_score(model).to_str()}) / goal ${goal_for(model.tier).to_str()}. Grade ${grade_for(net_score(model), model.tier)}. Bank: ${model.bank.to_str()}. Type next for an eased retry (4 lives, same tier), restart for a fresh board, undo to take it back for 100 debt, or quit." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ DANGER — Danger: 1 life left!" } else { "" }
                fail_msg(hurt, "Wrong — ${lives.to_str()} ${life_word} left.${warning} ${model.prompt}")
            }
        }
    }
}

hint_cmd : Model -> Model
hint_cmd = |model| {
    if model.gmode != 1 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else if model.hinted {
        { ..model, ok: Bool.True, message: hint_text(model, "Hint already paid for:") }
    } else {
        score = if model.score >= 25 { model.score - 25 } else { 0 }
        debt = if model.score >= 25 { model.debt } else { capped_debt(model.debt + 25 - model.score) }
        charged = { ..mark_undo(model), score, debt, hinted: Bool.True }
        tab = if debt > 0 { ", debt tab ${debt.to_str()}" } else { "" }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-25 points, score ${score.to_str()}${tab}):") }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        advance_challenge({ ..mark_undo(model), streak: 0 }, "Skipped round ${model.round_no.to_str()} (answer not revealed).")
    } else if model.gmode == 2 {
        start_challenge({ ..model, debt: residual_debt(model) }, next_seed(model.seed), model.bank + net_score(model), model.tier + 1, 3)
    } else if model.gmode == 3 {
        start_challenge({ ..model, debt: residual_debt(model) }, next_seed(model.seed), model.bank, model.tier, 4)
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

## Restart deals a fresh board (attempt salt + 1) at the same seed, tier
## and bank, so a memorised board cannot be farmed. Restarting mid-run
## forfeits: +50 debt, no settlement. From the end, the tab settles
## against the finished score. Idle restart is inapplicable.
restart_cmd : Model -> Model
restart_cmd = |model| {
    if model.gmode == 0 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else {
        debt = if model.gmode == 1 { capped_debt(model.debt + 50) } else { residual_debt(model) }
        start_challenge({ ..model, debt, attempt: bump_attempt(model.attempt) }, model.seed, model.bank, model.tier, 3)
    }
}

## One-step undo of the last answer, hint or skip within a run (starting
## a run, restart and next-after-the-end clear it). Undo itself is not
## undoable and costs 100 debt, so undoing a hint, a wrong answer or a
## skip never refunds what the move revealed or charged.
undo_cmd : Model -> Model
undo_cmd = |model| {
    if !model.has_undo {
        fail_msg(model, "Nothing to undo.")
    } else {
        question = challenge_question(model.seed, model.tier, model.attempt, model.undo_round)
        prompt = if model.undo_gmode == 1 { question.prompt } else { "" }
        target = if model.undo_gmode == 1 { question.target } else { "" }
        restored = { ..model, gmode: model.undo_gmode, round_no: model.undo_round, score: model.undo_score, lives: model.undo_lives, streak: model.undo_streak, hinted: model.undo_hinted, debt: capped_debt(model.debt + 100), target, prompt, has_undo: Bool.False, ok: Bool.True }
        { ..restored, message: "Undone for 100 debt (tab ${restored.debt.to_str()}). Score ${restored.score.to_str()}, lives ${restored.lives.to_str()}, round ${restored.round_no.to_str()} of ${challenge_rounds.to_str()}. ${prompt}" }
    }
}

## quit/off mid-run forfeits: the run is recorded as a loss (grade on
## the net score, +50 debt, undo cleared so it cannot be resurrected).
## Quit again from the end screen to leave to idle; bank/tier/seed
## clear, but the debt tab and board salt survive into the next run.
quit_cmd : Model -> Model
quit_cmd = |model| {
    if model.gmode == 0 {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    } else if model.gmode == 1 {
        forfeited = { ..model, gmode: 3, debt: capped_debt(model.debt + 50), target: "", prompt: "", has_undo: Bool.False, undo_gmode: 0, undo_round: 0, undo_score: 0, undo_lives: 0, undo_streak: 0, undo_hinted: Bool.False, ok: Bool.False }
        { ..forfeited, message: "Forfeit — recorded as a loss. Final score ${model.score.to_str()} (net ${net_score(forfeited).to_str()}) / goal ${goal_for(model.tier).to_str()}. Grade ${grade_for(net_score(forfeited), model.tier)}. Debt tab ${forfeited.debt.to_str()} survives. Type next for an eased retry (4 lives), restart for a fresh board, or quit to leave." }
    } else {
        total = model.bank + model.score
        tab = if model.debt > 0 { " Debt tab ${model.debt.to_str()} carries into the next run." } else { "" }
        { ..model, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, bank: 0, tier: 0, target: "", prompt: "", hinted: Bool.False, has_undo: Bool.False, undo_gmode: 0, undo_round: 0, undo_score: 0, undo_lives: 0, undo_streak: 0, undo_hinted: Bool.False, ok: Bool.True, message: "Challenge off. Banked ${model.bank.to_str()} plus ${model.score.to_str()} this run is ${total.to_str()} points in all.${tab} Type challenge to play again." }
    }
}

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+tier+attempt+round_no, never stored. The
## original 7-field form (seed round score lives streak gmode hinted)
## still restores, with bank/tier/undo defaulting off; the extended form
## appends bank tier has_undo undo_gmode undo_round undo_score
## undo_lives undo_streak undo_hinted before the same legacy text, and
## debt attempt after that only when either is nonzero, so snapshots of
## debt-free first-attempt runs stay byte-identical to the old form. A
## numeric field where legacy text would start marks each extension,
## since legacy text always starts with a command word. Every field is
## bounds-checked against reachable play before any arithmetic on it:
## score by the rounds that can have paid it, bank by 1740 per tier
## (banking only happens with a tier rise), streak by rounds played,
## a win only at round 9 with the goal met net of debt.
join_from : List(Str), U64 -> Str
join_from = |words, start| List.fold(words, { index: 0, text: "" }, |acc, word| {
    if acc.index < start {
        { index: acc.index + 1, text: "" }
    } else if acc.text == "" {
        { index: acc.index + 1, text: word }
    } else {
        { index: acc.index + 1, text: "${acc.text} ${word}" }
    }
}).text

restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    extended = parse_nat(Commands.arg(words, 8)) != 999999999
    bank = if extended { parse_nat(Commands.arg(words, 8)) } else { 0 }
    tier = if extended { parse_nat(Commands.arg(words, 9)) } else { 0 }
    has_undo_num = if extended { parse_nat(Commands.arg(words, 10)) } else { 0 }
    undo_gmode = if extended { parse_nat(Commands.arg(words, 11)) } else { 0 }
    undo_round = if extended { parse_nat(Commands.arg(words, 12)) } else { 0 }
    undo_score = if extended { parse_nat(Commands.arg(words, 13)) } else { 0 }
    undo_lives = if extended { parse_nat(Commands.arg(words, 14)) } else { 0 }
    undo_streak = if extended { parse_nat(Commands.arg(words, 15)) } else { 0 }
    undo_hinted_num = if extended { parse_nat(Commands.arg(words, 16)) } else { 0 }
    tabbed = extended and parse_nat(Commands.arg(words, 17)) != 999999999 and parse_nat(Commands.arg(words, 18)) != 999999999
    debt = if tabbed { parse_nat(Commands.arg(words, 17)) } else { 0 }
    attempt = if tabbed { parse_nat(Commands.arg(words, 18)) } else { 0 }
    legacy_start = if tabbed { 19 } else if extended { 17 } else { 8 }
    legacy = join_from(words, legacy_start)
    net = if score >= debt { score - debt } else { 0 }
    answered_cap = if gmode == 2 or (gmode == 3 and round_no == challenge_rounds and lives >= 1) {
        challenge_rounds
    } else if round_no == 0 {
        0
    } else {
        round_no - 1
    }
    undo_cap = if undo_round == 0 { 0 } else { undo_round - 1 }
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds
        and score <= max_score(answered_cap, tier) and score % 5 == 0
        and lives <= 4 and streak <= challenge_rounds and gmode >= 1 and gmode <= 3 and hinted <= 1
        and (gmode != 1 or (lives >= 1 and streak < round_no))
        and (gmode != 2 or (round_no == challenge_rounds and lives >= 1 and net >= goal_for(tier)))
        and (gmode != 3 or lives != 0 or streak == 0)
        and (!extended or List.len(words) >= 17) and (!tabbed or List.len(words) >= 19)
        and tier <= 1000 and bank <= 1740 * tier and bank % 5 == 0
        and debt <= 1000000 and attempt <= 1000000
        and has_undo_num <= 1 and undo_hinted_num <= 1
        and (has_undo_num == 1 or (undo_gmode == 0 and undo_round == 0 and undo_score == 0 and undo_lives == 0 and undo_streak == 0 and undo_hinted_num == 0))
        and (has_undo_num == 0 or (undo_gmode == 1 and undo_round >= 1 and undo_round <= round_no and undo_round + 1 >= round_no and undo_score <= max_score(undo_cap, tier) and undo_score % 5 == 0 and undo_lives >= 1 and undo_lives <= 4 and undo_streak < undo_round))
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, tier, attempt, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { "" }
            restored = { ..base, gmode, score, lives, streak, round_no, seed, bank, tier, debt, attempt, target, prompt, hinted: hinted == 1, has_undo: has_undo_num == 1, undo_gmode, undo_round, undo_score, undo_lives, undo_streak, undo_hinted: undo_hinted_num == 1, ok: Bool.True }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Grade ${grade_for(net_score(restored), tier)}. Type next, restart or quit."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Grade ${grade_for(net_score(restored), tier)}. Type next, restart or quit."
            }
            { ..restored, message }
        }
    }
}

## Idle snapshot with a debt tab and/or board salt: `tab-state <debt>
## <attempt>` ahead of the same legacy text. Restore-only; typing it as
## a command is junk. Debt-free idle snapshots stay the plain legacy
## form, byte-identical.
restore_tab : Str -> Model
restore_tab = |text| {
    words = Str.split_on(text, " ")
    debt = parse_nat(Commands.arg(words, 1))
    attempt = parse_nat(Commands.arg(words, 2))
    legacy = join_from(words, 3)
    base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
    if debt > 1000000 or attempt > 1000000 or (debt == 0 and attempt == 0) or (legacy != "" and legacy_snapshot(base) != legacy) {
        init(0)
    } else {
        { ..base, debt, attempt }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## Same, answering only with bare choice numbers.
challenge_play_numeric : U64 -> Model
challenge_play_numeric = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, perfect_number(model)))

## Play a plan of commands; "correct" answers the current round exactly.
challenge_play_plan : List(Str) -> Model
challenge_play_plan = |plan| List.fold(plan, update(init(0), 1, "challenge 1"), |model, cmd| {
    if cmd == "correct" {
        update(model, 1, "answer ${perfect_number(model)}")
    } else {
        update(model, 1, cmd)
    }
})

## With no challenge running and no debt tab or board salt the snapshot
## is exactly the legacy form, so old snapshots restore unchanged and
## re-snapshot byte-identically; a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored),
## and debt/attempt ride along only when nonzero.
snapshot : Model -> Str
snapshot = |model| {
    legacy = legacy_snapshot(model)
    if model.gmode == 0 {
        if model.debt == 0 and model.attempt == 0 {
            legacy
        } else if legacy == "" {
            "tab-state ${model.debt.to_str()} ${model.attempt.to_str()}"
        } else {
            "tab-state ${model.debt.to_str()} ${model.attempt.to_str()} ${legacy}"
        }
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        has_undo = if model.has_undo { "1" } else { "0" }
        undo_hinted = if model.undo_hinted { "1" } else { "0" }
        tab = if model.debt == 0 and model.attempt == 0 { "" } else { " ${model.debt.to_str()} ${model.attempt.to_str()}" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted} ${model.bank.to_str()} ${model.tier.to_str()} ${has_undo} ${model.undo_gmode.to_str()} ${model.undo_round.to_str()} ${model.undo_score.to_str()} ${model.undo_lives.to_str()} ${model.undo_streak.to_str()} ${undo_hinted}${tab}"
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
    } else if Str.starts_with(text, "tab-state ") {
        restore_tab(text)
    } else {
        legacy_restore(text)
    }
}

## Oracles from published WCAG values and hand conversion: black on white
## is 21:1, #777777 on white is 4.4776:1 and #767676 is 4.54:1; #336699 is
## hsl(210, 50%, 40%) and its complement is #996633.
expect lines(update(init(0), 1, "contrast #000000 #FFFFFF")) == ["#000000 on #FFFFFF: 21.00:1 (AAA)", "AA normal text, 4.5:1: pass", "AA large text, 3:1: pass", "AAA normal text, 7:1: pass", "AAA large text, 4.5:1: pass"]
expect lines(update(init(0), 1, "example")) == ["#777777 on #FFFFFF: 4.48:1 (AA large only)", "AA normal text, 4.5:1: fail", "AA large text, 3:1: pass", "AAA normal text, 7:1: fail", "AAA large text, 4.5:1: fail"]
expect List.first(lines(update(init(0), 1, "check #FFF #767676"))) == Ok("#FFFFFF on #767676: 4.54:1 (AA)")
expect List.first(lines(update(init(0), 1, "contrast rgb(0,0,255) #ffffff"))) == Ok("#0000FF on #FFFFFF: 8.59:1 (AAA)")
expect List.first(lines(update(init(0), 1, "contrast #FF0000 #FFFFFF"))) == Ok("#FF0000 on #FFFFFF: 4.00:1 (AA large only)")
expect List.first(lines(update(init(0), 1, "contrast #595959 #FFFFFF"))) == Ok("#595959 on #FFFFFF: 7.00:1 (AAA)")
expect List.first(lines(update(init(0), 1, "contrast #EEEEEE #FFFFFF"))) == Ok("#EEEEEE on #FFFFFF: 1.16:1 (fails AA)")
expect List.first(lines(update(init(0), 1, "contrast #FFFFFF #FFFFFF"))) == Ok("#FFFFFF on #FFFFFF: 1.00:1 (fails AA)")
expect lines(update(init(0), 1, "convert #336699")) == ["Hex: #336699", "RGB: rgb(51, 102, 153)", "HSL: hsl(210, 50%, 40%)", "Relative luminance: 0.1251", "Text on it: white, 6.00:1"]
expect lines(update(init(0), 1, "palette #336699")) == ["Base: #336699 hsl(210, 50%, 40%)", "Complement: #996633", "Analogous: #339999, #333399", "Triadic: #993366, #669933", "Split complement: #993333, #999933", "Tints: #538CC6, #8CB3D9", "Shades: #204060, #0D1A26"]
expect List.get(lines(update(init(0), 1, "palette #808080")), 1) == Ok("Complement: #808080") and Str.starts_with(update(init(0), 1, "palette #808080").message, "A grey")
expect List.first(lines(update(init(0), 1, "convert hsl(300,100%,25%)"))) == Ok("Hex: #800080")
expect List.get(lines(update(init(0), 1, "convert HSL(360,100,50)")), 2) == Ok("HSL: hsl(0, 100%, 50%)")
expect to_hsl({ r: 0, g: 255, b: 0 }) == { h: 120, s: 100, l: 50 } and to_hsl({ r: 255, g: 0, b: 255 }) == { h: 300, s: 100, l: 50 }
expect to_hsl({ r: 119, g: 119, b: 119 }) == { h: 0, s: 0, l: 47 } and from_hsl(210, 50, 40) == { r: 51, g: 102, b: 153 }
expect luminance_text(white) == "1.0000" and luminance_text(black) == "0.0000"
expect best_text(white) == "Text on it: black, 21.00:1" and best_text({ r: 119, g: 119, b: 119 }) == "Text on it: black, 4.69:1"
# Malformed input is a typed error that keeps the previous result.
checked_pair = update(init(0), 1, "contrast #000000 #FFFFFF")
expect {
    bad = ["contrast #12345 #FFFFFF", "contrast #GGGGGG #FFFFFF", "contrast rgb(256,0,0) #FFFFFF", "contrast rgb(1,2) #FFFFFF",
        "contrast hsl(361,0%,0%) #000", "contrast hsl(10,101%,5%) #000", "convert rgb(-1,0,0)", "convert rgb(1,2,3,4)",
        "contrast #000000", "convert", "palette #000 #FFF", "paint #000", "contrast # #FFF", "convert #1234567"]
    List.all(bad, |cmd| {
        after = update(checked_pair, 1, cmd)
        !after.ok and lines(after) == lines(checked_pair) and after.mode == "contrast"
    })
}
expect update(init(0), 1, "convert #12345").message == "ERROR: #12345 is not a colour. Use #RRGGBB, #RGB, rgb(r,g,b) with 0 to 255, or hsl(h,s%,l%) with h 0 to 360."
expect !update(init(0), 1, Str.from_utf8_lossy(List.repeat(97, 161))).ok and !update(init(0), 1, "contrast #000\n#FFF").ok
expect update(init(0), 1, "").ok == Bool.False and lines(init(0)) == [] and init(0).ok
expect update(checked_pair, 1, "help").message == help and update(checked_pair, 1, "reset") == init(0)
# Saving pairs, refusing duplicates and the ninth pair, and forgetting.
two_saved = List.fold(["save", "contrast #777 #FFF", "save", "save"], checked_pair, |m, cmd| update(m, 1, cmd))
expect List.len(two_saved.saved) == 2 and !two_saved.ok and two_saved.message == "ERROR: That pair is already saved."
expect List.drop_first(lines(two_saved), 5) == ["Saved pairs:", "1. #000000 on #FFFFFF: 21.00:1 (AAA)", "2. #777777 on #FFFFFF: 4.48:1 (AA large only)"]
expect !update(init(0), 1, "save").ok and update(two_saved, 1, "forget").saved == []
expect {
    shades = ["#111", "#222", "#333", "#444", "#555", "#666", "#777", "#888", "#999"]
    full = List.fold(shades, init(0), |m, shade| update(update(m, 1, "contrast ${shade} #FFF"), 1, "save"))
    List.len(full.saved) == 8 and !full.ok and full.message == "ERROR: Up to 8 pairs can be saved. Enter forget to clear them."
}
# Snapshots are the commands that rebuild the state.
expect snapshot(two_saved) == "contrast #000000 #FFFFFF;save;contrast #777777 #FFFFFF;save;contrast #777777 #FFFFFF"
expect lines(restore(snapshot(two_saved))) == lines(two_saved) and restore(snapshot(two_saved)).saved == two_saved.saved
expect {
    pal = update(init(0), 1, "palette hsl(210,50%,40%)")
    restored = restore(snapshot(pal))
    snapshot(pal) == "palette #336699" and restored == pal and view(restored) == view(pal)
}
expect restore("convert #336699") == update(init(0), 1, "convert #336699")
expect restore("") == init(0) and restore("convert #369") == init(0) and restore("convert #GGGGGG") == init(0) and snapshot(init(0)) == ""
expect restore("save;contrast #000000 #FFFFFF") == init(0) and restore("contrast #000000 #FFFFFF;save;contrast #000000 #FFFFFF;save") == init(0)
expect Str.contains(view(checked_pair), "Color Contrast") and Str.contains(records(checked_pair), "21.00:1 (AAA)")
expect Str.contains(stdio_view(update(init(0), 1, "palette #336699")), "Complement: #996633")
expect List.len(linear) == 256 and channel(255) == 10000000000 and channel(119) == 1844749945

## Challenge: seeded determinism, hint/next, win/lose to completion,
## restart after the end, and snapshot restore (legacy and challenge).
expect update(init(0), 1, "challenge 1").gmode == 1 and update(init(0), 1, "challenge 1").lives == 3
expect update(init(0), 1, "challenge 1").prompt == update(init(0), 1, "challenge 1").prompt
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Buttons: 1 2 hint next restart quit help")
expect Str.contains(view(update(init(0), 1, "challenge 1")), "Score: 0 / Goal: 600  Streak: 0  Level: 1  Round: 1/9  Lives: 3")
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("guess ", update(init(0), 1, "challenge 1").target)).round_no == 2
expect update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)).score == 100
expect update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)), 1, "hint").score == 75
expect update(update(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)), 1, "hint"), 1, "hint").score == 75
expect update(update(init(0), 1, "challenge 1"), 1, "hint").score == 0
expect update(update(update(init(0), 1, "challenge 1"), 1, "next"), 1, "next").round_no == 3
expect List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge 1"), |model, _round| update(model, 1, "next")).gmode == 3
expect challenge_play_perfect(1).gmode == 2
expect challenge_play_perfect(1).score == 1650
expect challenge_play_perfect(1).streak == 9
expect update(challenge_play_perfect(1), 1, "next").seed == 2 and update(challenge_play_perfect(1), 1, "next").gmode == 1
expect update(challenge_play_perfect(1), 1, "restart").seed == 1 and update(challenge_play_perfect(1), 1, "restart").round_no == 1
expect update(update(init(0), 1, "challenge 1"), 1, "answer purple").lives == 2
expect Str.contains(view(update(update(update(init(0), 1, "challenge 1"), 1, "answer purple"), 1, "answer purple")), "Danger: 1 life left")
expect update(update(update(update(init(0), 1, "challenge 1"), 1, "answer purple"), 1, "answer purple"), 1, "answer purple").gmode == 3
expect update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer purple"), 1, "answer purple"), 1, "answer purple"), 1, "restart").lives == 3
expect challenge_play_perfect(1).seed == 1 and challenge_play_perfect(1).round_no == 9 and challenge_play_perfect(1).lives == 3 and challenge_play_perfect(1).hinted == Bool.False
expect legacy_snapshot(challenge_play_perfect(1)) == ""
expect Str.starts_with(snapshot(challenge_play_perfect(1)), "challenge-state 1 9 1650 3 9 2 0")
expect restore(snapshot(challenge_play_perfect(1))).gmode == 2 and restore(snapshot(challenge_play_perfect(1))).score == 1650
expect restore(snapshot(update(update(init(0), 1, "challenge 1"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)))).score == 100
expect !update(init(0), 1, "answer purple").ok and !update(init(0), 1, "hint").ok and !update(init(0), 1, "next").ok
expect normalize_answer("AA-large") == normalize_answer("AA large only") and normalize_answer("fails") == normalize_answer("fails AA")
expect snapshot(update(init(0), 1, "contrast #000000 #FFFFFF")) == "contrast #000000 #FFFFFF"
expect !update(update(init(0), 1, "challenge 1"), 1, "contrast #000000 #FFFFFF").ok and update(update(update(init(0), 1, "challenge 1"), 1, "contrast #000000 #FFFFFF"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)).score == 100

# Upgrade: numeric/bare answers, grades, DANGER, undo, quit/off, harder
# banked runs, and old/new snapshot forms. Win and lose played through.
challenge_one = update(init(0), 1, "challenge 1")
expect challenge_play_numeric(1).gmode == 2 and challenge_play_numeric(1).score == 1650 and challenge_play_numeric(1).streak == 9
expect update(challenge_one, 1, perfect_number(challenge_one)).round_no == 2 and update(challenge_one, 1, perfect_number(challenge_one)).score == 100
expect update(challenge_one, 1, Str.concat("answer ", perfect_number(challenge_one))).score == 100
expect !update(challenge_one, 1, "answer 9").ok and update(challenge_one, 1, "answer 9").lives == 3 and update(challenge_one, 1, "answer 0").round_no == 1
expect !update(init(0), 1, "1").ok and update(init(0), 1, "1").gmode == 0
expect Str.contains(challenge_play_perfect(1).message, "Grade S") and Str.contains(view(challenge_play_perfect(1)), "Grade S")
expect grade_for(1200, 0) == "S" and grade_for(900, 0) == "A" and grade_for(750, 0) == "B" and grade_for(600, 0) == "C" and grade_for(300, 0) == "D" and grade_for(299, 0) == "F"
expect goal_for(0) == 600 and goal_for(1) == 750 and goal_for(99) == 1350
skipped_all = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], challenge_one, |model, _round| update(model, 1, "next"))
expect skipped_all.gmode == 3 and skipped_all.score == 0 and Str.contains(skipped_all.message, "Grade F")
expect Str.contains(view(update(update(challenge_one, 1, "answer purple"), 1, "answer purple")), "DANGER")
expect update(update(update(challenge_one, 1, "answer purple"), 1, "answer purple"), 1, "answer purple").gmode == 3 and Str.contains(update(update(update(challenge_one, 1, "answer purple"), 1, "answer purple"), 1, "answer purple").message, "Grade F")
expect update(update(challenge_one, 1, Str.concat("answer ", challenge_one.target)), 1, "undo").score == 0 and update(update(challenge_one, 1, Str.concat("answer ", challenge_one.target)), 1, "undo").round_no == 1
expect update(update(challenge_one, 1, "answer purple"), 1, "undo").lives == 3
expect update(update(update(challenge_one, 1, Str.concat("answer ", challenge_one.target)), 1, "hint"), 1, "undo").score == 100 and update(update(update(challenge_one, 1, Str.concat("answer ", challenge_one.target)), 1, "hint"), 1, "undo").hinted == Bool.False
expect update(update(challenge_one, 1, "next"), 1, "undo").round_no == 1
expect !update(challenge_one, 1, "undo").ok
expect update(challenge_play_perfect(1), 1, "undo").gmode == 1 and update(challenge_play_perfect(1), 1, "undo").round_no == 9 and update(challenge_play_perfect(1), 1, "undo").score == 1400 and update(challenge_play_perfect(1), 1, "undo").streak == 8
expect update(update(update(challenge_one, 1, "answer purple"), 1, "answer purple"), 1, "answer purple").has_undo and update(update(update(update(challenge_one, 1, "answer purple"), 1, "answer purple"), 1, "answer purple"), 1, "undo").lives == 1
harder_run = update(challenge_play_perfect(1), 1, "next")
expect harder_run.bank == 1650 and harder_run.tier == 1 and harder_run.seed == 2 and harder_run.score == 0 and harder_run.gmode == 1
expect Str.contains(view(harder_run), "Score: 0 / Goal: 750") and Str.contains(view(harder_run), "Bank: 1650  Run: 2")
harder_scored = update(harder_run, 1, Str.concat("answer ", perfect_number(harder_run)))
expect harder_scored.score == 110 and harder_scored.round_no == 2
expect update(harder_scored, 1, "restart").bank == 1650 and update(harder_scored, 1, "restart").tier == 1 and update(harder_scored, 1, "restart").seed == 2 and update(harder_scored, 1, "restart").score == 0
expect update(harder_run, 1, "challenge 7").bank == 0 and update(harder_run, 1, "challenge 7").tier == 0 and update(harder_run, 1, "challenge 7").seed == 7
expect update(challenge_one, 1, "quit").gmode == 3 and update(challenge_one, 1, "quit").debt == 50 and Str.contains(update(challenge_one, 1, "quit").message, "recorded as a loss") and update(challenge_one, 1, "off").gmode == 3
expect update(update(challenge_one, 1, "quit"), 1, "quit").gmode == 0 and snapshot(update(update(challenge_one, 1, "quit"), 1, "quit")) == "tab-state 50 0"
expect snapshot(update(update(update(update(init(0), 1, "contrast #000000 #FFFFFF"), 1, "challenge 1"), 1, "quit"), 1, "quit")) == "tab-state 50 0 contrast #000000 #FFFFFF"
expect !update(init(0), 1, "quit").ok and !update(init(0), 1, "off").ok and !update(init(0), 1, "undo").ok
expect restore(snapshot(harder_scored)).bank == 1650 and restore(snapshot(harder_scored)).tier == 1 and restore(snapshot(harder_scored)).score == 110
expect snapshot(restore(snapshot(harder_scored))) == snapshot(harder_scored)
expect update(restore(snapshot(harder_scored)), 1, "undo").score == 0 and update(restore(snapshot(harder_scored)), 1, "undo").round_no == 1
expect restore("contrast #000000 #FFFFFF").gmode == 0 and restore("contrast #000000 #FFFFFF").bank == 0 and restore("contrast #000000 #FFFFFF").tier == 0 and restore("contrast #000000 #FFFFFF").has_undo == Bool.False
expect restore("challenge-state 1 9 1650 3 9 2 0").gmode == 2 and restore("challenge-state 1 9 1650 3 9 2 0").score == 1650 and restore("challenge-state 1 9 1650 3 9 2 0").bank == 0 and restore("challenge-state 1 9 1650 3 9 2 0").tier == 0
expect restore("challenge-state 1 1 0 3 0 1 0 contrast #000000 #FFFFFF").mode == "contrast" and restore("challenge-state 1 1 0 3 0 1 0 contrast #000000 #FFFFFF").gmode == 1
expect restore("challenge-state 1 1 0 3 0 1 0 5") == init(0)

# Second pass: verbatim state-aware Buttons, GOAL/DANGER/SCORE/GRADE,
# calculator oracle lock, debt-priced hint/undo/forfeit surviving
# quit/restart/reset/restore, salted restart boards, win escalation /
# loss easing, ERROR junk with zero state change, snapshot forgery
# bounds, and every grade band played to completion.
expect Str.contains(view(init(0)), "Buttons: challenge example help reset") and Str.contains(view(init(0)), "GOAL: Score 600+ net points in 9 rounds")
expect Str.contains(view(checked_pair), "Buttons: challenge example help reset save")
expect Str.contains(view(two_saved), "Buttons: challenge example help reset forget")
expect Str.contains(view(challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "correct"])), "Buttons: 1 2 3 4 hint next undo restart quit help")
expect Str.contains(view(challenge_play_perfect(1)), "Buttons: next undo restart quit help")
expect Str.contains(view(challenge_one), "GOAL: Reach 600 net points by round 9") and Str.contains(view(challenge_one), "DANGER: A wrong answer loses a life") and Str.contains(view(challenge_one), "SCORE: 0 / 600  Debt: 0  Net: 0") and Str.contains(view(challenge_one), "GRADE: F so far")
expect !update(challenge_one, 1, "[Hint]").ok and Str.starts_with(update(challenge_one, 1, "[Hint]").message, "ERROR:") and snapshot(update(challenge_one, 1, "[Hint]")) == snapshot(challenge_one) and update(challenge_one, 1, "[Hint]").lives == 3
expect !update(init(0), 1, "[Challenge]").ok and snapshot(update(init(0), 1, "[Challenge]")) == "" and !update(challenge_one, 1, "hint extra").ok and snapshot(update(challenge_one, 1, "next now")) == snapshot(challenge_one)
expect !update(init(0), 1, "restart").ok and Str.starts_with(update(init(0), 1, "restart").message, "ERROR:") and !update(init(0), 1, "tab-state 0 0").ok and snapshot(update(init(0), 1, "quit now")) == ""
expect List.all(["contrast #000000 #FFFFFF", "convert #336699", "palette #336699", "save", "example"], |cmd| {
    after = update(challenge_one, 1, cmd)
    !after.ok and Str.starts_with(after.message, "ERROR:") and snapshot(after) == snapshot(challenge_one)
})
expect lines(update(update(update(init(0), 1, "contrast #000000 #FFFFFF"), 1, "save"), 1, "challenge 1")) == [] and !Str.contains(view(update(update(update(init(0), 1, "contrast #000000 #FFFFFF"), 1, "save"), 1, "challenge 1")), "21.00:1")
expect !update(challenge_play_perfect(1), 1, "contrast #000000 #FFFFFF").ok and update(update(challenge_play_perfect(1), 1, "quit"), 1, "contrast #000000 #FFFFFF").mode == "contrast"
expect update(challenge_one, 1, "hint").debt == 25 and update(challenge_one, 1, "hint").score == 0 and update(update(challenge_one, 1, "hint"), 1, "hint").debt == 25
expect update(update(challenge_one, 1, "hint"), 1, perfect_number(challenge_one)).score == 75 and update(update(challenge_one, 1, "hint"), 1, perfect_number(challenge_one)).debt == 0
expect update(update(challenge_one, 1, perfect_number(challenge_one)), 1, "undo").debt == 100 and update(update(update(challenge_one, 1, perfect_number(challenge_one)), 1, "undo"), 1, perfect_number(challenge_one)).score == 0 and update(update(update(challenge_one, 1, perfect_number(challenge_one)), 1, "undo"), 1, perfect_number(challenge_one)).round_no == 2
expect update(update(challenge_one, 1, "answer purple"), 1, "undo").debt == 100 and !Str.contains(update(challenge_one, 1, "next").message, "answer was") and update(update(challenge_one, 1, "next"), 1, "undo").round_no == 1 and update(update(challenge_one, 1, "next"), 1, "undo").debt == 100
expect update(update(update(challenge_one, 1, perfect_number(challenge_one)), 1, "hint"), 1, "undo").debt == 100 and update(challenge_play_perfect(1), 1, "undo").debt == 100
expect update(challenge_one, 1, "restart").prompt != challenge_one.prompt and update(challenge_one, 1, "restart").seed == 1 and update(challenge_one, 1, "restart").attempt == 1 and update(challenge_one, 1, "restart").debt == 50 and update(challenge_one, 1, "restart").lives == 3
expect update(challenge_play_perfect(1), 1, "restart").prompt != challenge_one.prompt and update(challenge_play_perfect(1), 1, "restart").debt == 0 and update(skipped_all, 1, "restart").attempt == 1 and update(skipped_all, 1, "restart").lives == 3
expect update(harder_scored, 1, "challenge 7").debt == 50 and update(harder_scored, 1, "challenge 7").attempt == 1
expect update(challenge_one, 1, "reset").debt == 50 and update(challenge_one, 1, "reset").attempt == 1 and snapshot(update(challenge_one, 1, "reset")) == "tab-state 50 1"
expect snapshot(update(restore("tab-state 50 0"), 1, "reset")) == "tab-state 50 0" and snapshot(update(update(challenge_one, 1, "quit"), 1, "reset")) == "tab-state 50 0"
expect restore(snapshot(update(update(challenge_one, 1, "quit"), 1, "quit"))).debt == 50 and update(restore("tab-state 50 0"), 1, "challenge 1").debt == 50 and update(update(restore("tab-state 50 0"), 1, "challenge 1"), 1, perfect_number(challenge_one)).score == 50
expect update(skipped_all, 1, "next").lives == 4 and update(skipped_all, 1, "next").tier == 0 and update(skipped_all, 1, "next").seed == 2 and update(skipped_all, 1, "next").bank == 0 and Str.contains(update(skipped_all, 1, "next").message, "Eased retry")
harder_lost = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], harder_run, |model, _round| update(model, 1, "next"))
expect harder_lost.gmode == 3 and harder_lost.bank == 1650 and update(harder_lost, 1, "next").lives == 4 and update(harder_lost, 1, "next").tier == 1 and update(harder_lost, 1, "next").bank == 1650 and update(harder_lost, 1, "next").seed == 3
expect Str.contains(view(harder_run), "GOAL: Reach 750 net points by round 9")
expect challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "correct", "next", "next", "next"]).score == 900 and Str.contains(challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "correct", "next", "next", "next"]).message, "Grade A")
expect challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "correct", "hint", "next", "hint", "next", "hint", "next"]).score == 825 and Str.contains(challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "correct", "hint", "next", "hint", "next", "hint", "next"]).message, "Grade B")
expect challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "next", "next", "next", "next"]).score == 700 and challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "next", "next", "next", "next"]).gmode == 2 and Str.contains(challenge_play_plan(["correct", "correct", "correct", "correct", "correct", "next", "next", "next", "next"]).message, "Grade C")
expect challenge_play_plan(["correct", "correct", "correct", "correct", "next", "next", "next", "next", "next"]).score == 510 and challenge_play_plan(["correct", "correct", "correct", "correct", "next", "next", "next", "next", "next"]).gmode == 3 and Str.contains(challenge_play_plan(["correct", "correct", "correct", "correct", "next", "next", "next", "next", "next"]).message, "Grade D")
expect {
    undone = update(challenge_play_perfect(1), 1, "undo")
    replayed = update(undone, 1, perfect_number(undone))
    replayed.score == 1550 and replayed.debt == 0 and update(replayed, 1, "next").bank == 1550 and update(replayed, 1, "next").tier == 1
}
expect update(challenge_play_plan(["correct", "correct", "correct", "correct", "next", "next", "next", "next", "next"]), 1, "next").bank == 0 and update(challenge_play_plan(["correct", "correct", "correct", "correct", "next", "next", "next", "next", "next"]), 1, "next").lives == 4
expect restore("challenge-state 1 9 100000 3 9 2 0") == init(0) and restore("challenge-state 1 9 0 3 0 2 0") == init(0) and restore("challenge-state 1 1 1650 3 0 1 0") == init(0)
expect restore("challenge-state 1 1 0 3 8 1 0") == init(0) and restore("challenge-state 1 1 0 5 0 1 0") == init(0) and restore("challenge-state 1 4 302 3 3 1 0") == init(0)
expect restore("challenge-state 1 1 0 3 0 1 0 10000 0 0 0 0 0 0 0 0") == init(0) and restore("challenge-state 1 1 0 3 0 1 0 10000 1 0 0 0 0 0 0 0") == init(0)
expect restore("challenge-state 1 2 100 3 1 1 0 0 0 1 1 1 100000 3 0 0") == init(0) and restore("challenge-state 1 1 0 3 0 1 0 0 0 0 1 9 0 0 0 0") == init(0)
expect restore("challenge-state 1 1 0 3 0 1 1 0 0 0 0 0 0 0 0 0 1000001 0") == init(0) and restore("tab-state 1000001 0") == init(0) and restore("tab-state 0 0") == init(0) and restore("tab-state 0 1000001") == init(0)
expect snapshot(restore(snapshot(update(challenge_one, 1, "restart")))) == snapshot(update(challenge_one, 1, "restart")) and restore(snapshot(update(challenge_one, 1, "restart"))).prompt == update(challenge_one, 1, "restart").prompt
expect snapshot(restore(snapshot(update(skipped_all, 1, "next")))) == snapshot(update(skipped_all, 1, "next")) and restore(snapshot(update(skipped_all, 1, "next"))).lives == 4
expect snapshot(restore(snapshot(update(challenge_one, 1, "quit")))) == snapshot(update(challenge_one, 1, "quit")) and restore(snapshot(update(challenge_one, 1, "quit"))).debt == 50
expect restore(snapshot(update(challenge_one, 1, "hint"))).debt == 25 and restore(snapshot(update(challenge_one, 1, "hint"))).hinted and snapshot(restore(snapshot(update(challenge_one, 1, "hint")))) == snapshot(update(challenge_one, 1, "hint"))
expect snapshot(restore("contrast #000000 #FFFFFF;save;contrast #777777 #FFFFFF")) == "contrast #000000 #FFFFFF;save;contrast #777777 #FFFFFF"
