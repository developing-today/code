import kit.Commands
import kit.Panel
import lib.RocText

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

## Channels are 0 to 255.
Color : { r : U64, g : U64, b : U64 }
Pair : { fg : Color, bg : Color }
Parsed : { ok : Bool, color : Color }

## `mode` is the last result shown: "", "contrast", "convert" or "palette".
Model : { mode : Str, first : Color, second : Color, saved : List(Pair), message : Str, ok : Bool, gmode : U64, score : U64, lives : U64, streak : U64, round_no : U64, seed : U64, target : Str, prompt : Str, hinted : Bool }

title = "Color Contrast & Palette Checker"
app_id = "color-contrast-palette"
help = "Colours are hex (#336699 or #369), rgb(51,102,153) or hsl(210,50%,40%), with no spaces inside. Try contrast #777777 #FFFFFF, convert #336699 or palette #336699. save keeps a checked pair and forget clears them. Or play the arcade challenge: challenge starts a seeded 9-round quiz (goal 600, 3 lives), answer <value> (or guess) answers, hint costs 25 points, next skips a round, restart retries the seed."

max_saved : U64
max_saved = 8

black : Color
black = { r: 0, g: 0, b: 0 }

white : Color
white = { r: 255, g: 255, b: 255 }

init : U64 -> Model
init = |_seed| { mode: "", first: black, second: white, saved: [], message: help, ok: Bool.True, gmode: 0, score: 0, lives: 0, streak: 0, round_no: 0, seed: 0, target: "", prompt: "", hinted: Bool.False }

wants : Model -> Str
wants = |_model| "{}"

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
    TooLong => fail(model, "Use at most 160 UTF-8 bytes. Enter help for the formats.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply(model, ["contrast", "#777777", "#FFFFFF"])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, text| { ..model, ok: Bool.False, message: text }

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
    } else if verb == "challenge-state" {
        restore_challenge(model, words)
    } else if (verb == "contrast" or verb == "check") and count == 3 {
        fg = parse_color(Commands.arg(words, 1))
        bg = parse_color(Commands.arg(words, 2))
        if !fg.ok { fail(model, bad_color(Commands.arg(words, 1))) }
        else if !bg.ok { fail(model, bad_color(Commands.arg(words, 2))) }
        else { { ..model, mode: "contrast", first: fg.color, second: bg.color, ok: Bool.True, message: "Large text is 18pt, or 14pt bold. Ratios are rounded to two decimals; passes use the exact ratio." } }
    } else if (verb == "convert" or verb == "palette") and count == 2 {
        parsed = parse_color(Commands.arg(words, 1))
        if !parsed.ok { fail(model, bad_color(Commands.arg(words, 1))) }
        else if verb == "convert" { { ..model, mode: "convert", first: parsed.color, ok: Bool.True, message: "HSL values are rounded to whole degrees and percents." } }
        else {
            grey = saturation(parsed.color) == 0
            note = if grey { "A grey has no hue, so every hue-based colour matches the base. Tints and shades still change." } else { "Hue-based colours keep the base saturation and lightness." }
            { ..model, mode: "palette", first: parsed.color, ok: Bool.True, message: note }
        }
    } else if verb == "save" and count == 1 {
        pair = { fg: model.first, bg: model.second }
        if model.mode != "contrast" { fail(model, "Check a pair with contrast first, then save it.") }
        else if List.any(model.saved, |p| p == pair) { fail(model, "That pair is already saved.") }
        else if List.len(model.saved) >= max_saved { fail(model, "Up to 8 pairs can be saved. Enter forget to clear them.") }
        else { { ..model, saved: List.append(model.saved, pair), ok: Bool.True, message: "Saved ${hex(pair.fg)} on ${hex(pair.bg)}." } }
    } else if verb == "forget" and count == 1 {
        { ..model, saved: [], ok: Bool.True, message: "Cleared the saved pairs." }
    } else {
        fail(model, "Unknown command. ${help}")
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
    result =
        if model.mode == "contrast" { contrast_lines(model.first, model.second) }
        else if model.mode == "convert" { convert_lines(model.first) }
        else if model.mode == "palette" { palette_lines(model.first) }
        else { [] }
    List.concat(result, saved_lines(model))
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


fail_msg : Model, Str -> Model
fail_msg = |model, text| fail(model, text)

## Questions use the same luminance/ratio helpers as contrast: level 1
## pick the better text colour, level 2 judge AA normal (4.5:1), level 3
## name the rating. Target is the canonical answer word(s).
challenge_color : U64, U64, U64 -> Color
challenge_color = |seed, round_no, salt| {
    steps = [0, 51, 102, 153, 204, 255]
    {
        r: List.get(steps, challenge_pick(seed, round_no, salt, 6)) ?? 0,
        g: List.get(steps, challenge_pick(seed, round_no, salt + 1, 6)) ?? 0,
        b: List.get(steps, challenge_pick(seed, round_no, salt + 2, 6)) ?? 0,
    }
}

challenge_question : U64, U64 -> { prompt : Str, target : Str }
challenge_question = |seed, round_no| {
    level = challenge_level(round_no)
    first = challenge_color(seed, round_no, 0)
    raw_second = challenge_color(seed, round_no, 3)
    second = if raw_second == first { { ..raw_second, r: (raw_second.r + 51) % 256 } } else { raw_second }
    if level == 1 {
        target = if hundredths(ratio(first, black)) >= hundredths(ratio(first, white)) { "black" } else { "white" }
        { prompt: "Which text colour has more contrast on ${hex(first)} — answer black or white.", target }
    } else if level == 2 {
        target = if at_least(ratio(first, second), 9, 2) { "yes" } else { "no" }
        { prompt: "Does ${hex(first)} on ${hex(second)} pass AA normal text (4.5:1)? Answer yes or no.", target }
    } else {
        { prompt: "Rate ${hex(first)} on ${hex(second)} — answer aaa, aa, aa-large or fails.", target: rating(ratio(first, second)) }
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

check_answer : Model, Str -> U64
check_answer = |model, text| {
    guess = normalize_answer(text)
    if guess == "" { 0 } else if guess == normalize_answer(model.target) { 1 } else { 2 }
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
## 3 lives, goal 600. Correct answers pay 50 + 50/level plus a streak
## bonus; hint costs 25 points once per round; next skips a round (or,
## after the end, starts the next seed); restart retries the seed.
challenge_rounds : U64
challenge_rounds = 9

challenge_goal : U64
challenge_goal = 600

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
game_lines : Model -> List(Str)
game_lines = |model| {
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if model.gmode == 0 {
        [buttons]
    } else {
        status = "Score: ${model.score.to_str()} / Goal: ${challenge_goal.to_str()}  Streak: ${model.streak.to_str()}  Level: ${challenge_level(model.round_no).to_str()}  Round: ${model.round_no.to_str()}/${challenge_rounds.to_str()}  Lives: ${model.lives.to_str()}"
        headline = if model.gmode == 1 {
            model.prompt
        } else if model.gmode == 2 {
            "🏆 You win! Final score ${model.score.to_str()}."
        } else {
            "Game over. Final score ${model.score.to_str()}."
        }
        base = [status, headline]
        warned = if model.gmode == 1 and model.lives == 1 { List.append(base, "⚠ Danger: 1 life left!") } else { base }
        List.append(warned, buttons)
    }
}

view_lines : Model -> List(Str)
view_lines = |model| List.concat(lines(model), game_lines(model))

start_challenge : Model, U64 -> Model
start_challenge = |model, seed| {
    question = challenge_question(seed, 1)
    { ..model, gmode: 1, score: 0, lives: 3, streak: 0, round_no: 1, seed, target: question.target, prompt: question.prompt, hinted: Bool.False, ok: Bool.True, message: "Challenge started (seed ${seed.to_str()})! ${question.prompt} Hint costs 25 points, next skips a round." }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    if List.len(words) == 1 {
        start_challenge(model, if model.seed == 0 { 1 } else { model.seed + 1 })
    } else if List.len(words) == 2 {
        seed = parse_nat(Commands.arg(words, 1))
        if seed == 0 or seed > 100000000 {
            fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
        } else {
            start_challenge(model, seed)
        }
    } else {
        fail_msg(model, "Enter challenge or challenge <seed>, like challenge 42.")
    }
}

finish_challenge : Model, Str -> Model
finish_challenge = |model, prefix| {
    won = model.score >= challenge_goal
    gmode = if won { 2 } else { 3 }
    outcome = if won { "You win! 🏆" } else { "Game over." }
    { ..model, gmode, target: "", prompt: "", ok: Bool.True, message: "${prefix} ${outcome} Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry seed ${model.seed.to_str()}, or next for a new seed." }
}

advance_challenge : Model, Str -> Model
advance_challenge = |model, prefix| {
    if model.round_no >= challenge_rounds {
        finish_challenge(model, prefix)
    } else {
        round_no = model.round_no + 1
        question = challenge_question(model.seed, round_no)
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
    } else {
        outcome = check_answer(model, answer_text_of(words))
        if outcome == 0 {
            fail_msg(model, "Answer black or white, yes or no, or a rating like aa-large, depending on the question.")
        } else if outcome == 1 {
            bonus = if model.streak > 5 { 50 } else { model.streak * 10 }
            points = 50 + challenge_level(model.round_no) * 50 + bonus
            scored = { ..model, score: model.score + points, streak: model.streak + 1 }
            advance_challenge(scored, "Correct! +${points.to_str()} points (score ${scored.score.to_str()}).")
        } else {
            lives = model.lives - 1
            hurt = { ..model, lives, streak: 0 }
            if lives == 0 {
                { ..hurt, gmode: 3, target: "", prompt: "", ok: Bool.False, message: "Wrong — out of lives! The answer was ${answer_display(model)}. Final score ${model.score.to_str()} / goal ${challenge_goal.to_str()}. Type restart to retry, or next for a new seed." }
            } else {
                life_word = if lives == 1 { "life" } else { "lives" }
                warning = if lives == 1 { " ⚠ Danger: 1 life left!" } else { "" }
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
        charged = { ..model, score, hinted: Bool.True }
        { ..charged, ok: Bool.True, message: hint_text(charged, "Hint (-25 points, score ${score.to_str()}):") }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    if model.gmode == 1 {
        advance_challenge({ ..model, streak: 0 }, "Skipped — the answer was ${answer_display(model)}.")
    } else if model.gmode == 2 or model.gmode == 3 {
        start_challenge(model, model.seed + 1)
    } else {
        fail_msg(model, "No challenge is running. Type challenge to start one.")
    }
}

restart_cmd : Model -> Model
restart_cmd = |model| start_challenge(model, if model.seed == 0 { 1 } else { model.seed })

## Snapshot form for challenge state: numeric state, then the legacy
## snapshot text, replayed so the normal result matches. Prompt/target
## are re-derived from seed+round_no, never stored.
restore_challenge : Model, List(Str) -> Model
restore_challenge = |model, words| {
    seed = parse_nat(Commands.arg(words, 1))
    round_no = parse_nat(Commands.arg(words, 2))
    score = parse_nat(Commands.arg(words, 3))
    lives = parse_nat(Commands.arg(words, 4))
    streak = parse_nat(Commands.arg(words, 5))
    gmode = parse_nat(Commands.arg(words, 6))
    hinted = parse_nat(Commands.arg(words, 7))
    legacy = List.fold(words, { index: 0, text: "" }, |acc, word| {
        if acc.index < 8 {
            { index: acc.index + 1, text: "" }
        } else if acc.text == "" {
            { index: acc.index + 1, text: word }
        } else {
            { index: acc.index + 1, text: "${acc.text} ${word}" }
        }
    }).text
    valid = seed >= 1 and seed <= 100000000 and round_no >= 1 and round_no <= challenge_rounds and score <= 100000 and lives <= 3 and streak <= challenge_rounds and gmode >= 1 and gmode <= 3 and hinted <= 1 and (gmode != 1 or lives >= 1)
    if !valid {
        fail_msg(model, "That challenge snapshot is not valid.")
    } else {
        base = if legacy == "" { init(0) } else { legacy_restore(legacy) }
        if legacy != "" and legacy_snapshot(base) != legacy {
            fail_msg(model, "That challenge snapshot is not valid.")
        } else {
            question = challenge_question(seed, round_no)
            prompt = if gmode == 1 { question.prompt } else { "" }
            target = if gmode == 1 { question.target } else { "" }
            message = if gmode == 1 {
                "Challenge restored. ${question.prompt}"
            } else if gmode == 2 {
                "Challenge restored: you won with ${score.to_str()} points! Type restart or next."
            } else {
                "Challenge restored: game over with ${score.to_str()} points. Type restart or next."
            }
            { ..base, gmode, score, lives, streak, round_no, seed, target, prompt, hinted: hinted == 1, ok: Bool.True, message }
        }
    }
}

## Test driver: answer every round exactly, through the public commands.
challenge_play_perfect : U64 -> Model
challenge_play_perfect = |seed| List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9], update(init(0), 1, "challenge ${seed.to_str()}"), |model, _round| update(model, 1, "answer ${perfect_answer(model)}"))

## With no challenge running the snapshot is exactly the legacy form, so
## old snapshots restore unchanged; a challenge adds its numeric state
## ahead of the same legacy text (aliases like guess are never stored).
snapshot : Model -> Str
snapshot = |model| {
    if model.gmode == 0 {
        legacy_snapshot(model)
    } else {
        hinted = if model.hinted { "1" } else { "0" }
        state = "challenge-state ${model.seed.to_str()} ${model.round_no.to_str()} ${model.score.to_str()} ${model.lives.to_str()} ${model.streak.to_str()} ${model.gmode.to_str()} ${hinted}"
        legacy = legacy_snapshot(model)
        if legacy == "" { state } else { "${state} ${legacy}" }
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "challenge-state ") {
        restored = restore_challenge(init(0), Str.split_on(text, " "))
        if restored.ok { restored } else { init(0) }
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
expect update(init(0), 1, "convert #12345").message == "#12345 is not a colour. Use #RRGGBB, #RGB, rgb(r,g,b) with 0 to 255, or hsl(h,s%,l%) with h 0 to 360."
expect !update(init(0), 1, Str.from_utf8_lossy(List.repeat(97, 161))).ok and !update(init(0), 1, "contrast #000\n#FFF").ok
expect update(init(0), 1, "").ok == Bool.False and lines(init(0)) == [] and init(0).ok
expect update(checked_pair, 1, "help").message == help and update(checked_pair, 1, "reset") == init(0)
# Saving pairs, refusing duplicates and the ninth pair, and forgetting.
two_saved = List.fold(["save", "contrast #777 #FFF", "save", "save"], checked_pair, |m, cmd| update(m, 1, cmd))
expect List.len(two_saved.saved) == 2 and !two_saved.ok and two_saved.message == "That pair is already saved."
expect List.drop_first(lines(two_saved), 5) == ["Saved pairs:", "1. #000000 on #FFFFFF: 21.00:1 (AAA)", "2. #777777 on #FFFFFF: 4.48:1 (AA large only)"]
expect !update(init(0), 1, "save").ok and update(two_saved, 1, "forget").saved == []
expect {
    shades = ["#111", "#222", "#333", "#444", "#555", "#666", "#777", "#888", "#999"]
    full = List.fold(shades, init(0), |m, shade| update(update(m, 1, "contrast ${shade} #FFF"), 1, "save"))
    List.len(full.saved) == 8 and !full.ok and full.message == "Up to 8 pairs can be saved. Enter forget to clear them."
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
expect Str.contains(view(update(init(0), 1, "challenge 1")), "[Challenge] [Hint] [Next] [Help]")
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
expect restore(snapshot(update(update(update(init(0), 1, "challenge 1"), 1, "contrast #000000 #FFFFFF"), 1, Str.concat("answer ", update(init(0), 1, "challenge 1").target)))).mode == "contrast"
