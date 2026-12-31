import kit.Commands
import kit.Panel
import lib.RocList
import primitives.OptionalCap

## LoRa Link-Budget Calculator (#26020).
##
## Adds transmit power and both antenna gains, subtracts the receiver
## sensitivity, cable losses and a fade margin, and turns what is left into
## a free-space range. For a path length it also shows the free-space path
## loss, the received power, the margin over sensitivity and the radius of
## the first Fresnel zone at mid-path.
##
## Free-space path loss is 20 log10(d km) + 20 log10(f MHz) + 32.4478 dB.
## All arithmetic is integer: decibels are kept in ten-thousandths,
## base-2 logarithms and powers are fixed point with 30 fractional bits,
## and the Fresnel radius is an integer square root in millimetres.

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

## Powers, gains and losses are tenths of a dB or dBm. `freq` is in kHz and
## `dist` in metres, 0 until a path length is given.
Model : {
    set : Bool,
    tx : I64,
    gain_tx : I64,
    gain_rx : I64,
    sens : I64,
    freq : U64,
    dist : U64,
    loss : I64,
    fade : I64,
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
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_status : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_pick : U64,
    has_prev : Bool,
    game_offset : U64,
    game_debt : U64,
}

title = "LoRa Link Budget"
app_id = "lora-link-budget"
help = "Calculator: link <tx dBm> <gain tx dBi> <gain rx dBi> <sensitivity dBm> <MHz>, such as link 14 2 2 -137 915; then distance <km>, loss <dB> or fade <dB>; example, clear. Challenge: play, answer <n> (or a bare number; + / - / up / down move the pick, answer commits it), hint (15 points, debt if broke), undo (pick only), score, next, quit, reset."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

## While a job is live the calculator rows are hidden, so a result worked
## out before play can never answer the job; idle and finished states show
## the calculator rows plus the GOAL and declared Buttons rows.
panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: if model.game_status == 1 { challenge_lines(model) } else { List.concat(lines(model), challenge_lines(model)) }, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), challenge_actions(model))

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## The seed rotates the challenge job order (seed 0 is the original
## order); it is setup, kept across reset, quit and snapshots.
init : U64 -> Model
init = |seed| { set: Bool.False, tx: 0, gain_tx: 0, gain_rx: 0, sens: 0, freq: 0, dist: 0, loss: 0, fade: 0, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 3, prev_tries: 3, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False, game_offset: seed % 8, game_debt: 0 }

## Commands are canonicalised before dispatch: case is folded, brackets
## and trailing punctuation are stripped and aliases fold to one verb, so
## the declared Buttons row ([Play], [Up], ...) works verbatim from a
## text box or terminal, as do PLAY and play. A known verb with stray
## extra words is refused with a NOTICE and changes nothing.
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

canon_verb : Str -> Str
canon_verb = |word| match canon_word(word) {
    "start" => "play"
    "begin" => "play"
    "again" => "next"
    "retry" => "next"
    "clue" => "hint"
    "more" => "+"
    "plus" => "+"
    "less" => "-"
    "minus" => "-"
    "stop" => "quit"
    "leave" => "quit"
    "guess" => "answer"
    "submit" => "answer"
    "enter" => "answer"
    "go" => "answer"
    "restart" => "reset"
    "demo" => "example"
    other => other
}

canon_words : List(Str) -> List(Str)
canon_words = |words| List.map_with_index(words, |word, i| if i == 0 { canon_verb(word) } else { canon_word(word) })

raw_words : Str -> List(Str)
raw_words = |raw| List.keep_if(List.join(List.map(Str.split_on(raw, " "), |w| Str.split_on(w, "\t"))), |w| w != "")

stray : Model, Str -> Model
stray = |model, verb| { ..model, ok: Bool.False, message: "NOTICE: \"${verb}\" takes no extra words here. That changed nothing. ${challenge_buttons(model)}" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = canon_words(raw_words(raw))
    verb = Commands.arg(words, 0)
    if Str.count_utf8_bytes(raw) <= 200 and !(Str.contains(raw, "\n")) and !(Str.contains(raw, "\r")) and (verb == "help" or verb == "?" or verb == "example" or verb == "reset") {
        apply(model, words)
    } else {
        match Commands.read(raw, 200) {
            TooLong => { ..model, ok: Bool.False, message: "NOTICE: use at most 200 UTF-8 bytes for one command. That changed nothing." }
            Multiline => { ..model, ok: Bool.False, message: "NOTICE: enter one command at a time. That changed nothing." }
            Help => apply(model, ["help"])
            Reset => apply(model, ["reset"])
            Example => apply(model, ["example"])
            Submit(submitted) => apply(model, canon_words(submitted))
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = Commands.arg(words, 0)
    count = List.len(words)
    if verb == "" {
        { ..model, ok: Bool.False, message: "NOTICE: nothing typed. Type help for commands, or play for the challenge. ${challenge_buttons(model)}" }
    } else if verb == "help" or verb == "?" {
        if count == 1 {
            { ..model, ok: Bool.True, message: "Free space ignores terrain, the Earth's curve and obstacles, so real ranges are far shorter; keep the Fresnel zone clear and add a fade margin. ${help} ${challenge_buttons(model)}" }
        } else {
            stray(model, verb)
        }
    } else if verb == "example" {
        if count != 1 {
            stray(model, verb)
        } else if model.game_status == 1 {
            challenge_paused(model)
        } else {
            example_model(model)
        }
    } else if verb == "reset" {
        if count != 1 { stray(model, verb) } else { challenge_reset(model) }
    } else if verb == "clear" {
        if count != 1 {
            stray(model, verb)
        } else if model.game_status == 1 {
            challenge_paused(model)
        } else {
            { ..model, set: Bool.False, tx: 0, gain_tx: 0, gain_rx: 0, sens: 0, freq: 0, dist: 0, loss: 0, fade: 0, ok: Bool.True, message: "Calculator cleared; seed order, hint debt and any finished campaign are kept. ${challenge_buttons(model)}" }
        }
    } else if verb == "game" or verb == "setup" {
        { ..model, ok: Bool.False, message: "NOTICE: challenge state cannot be typed in. Type play to start, score to see it, or quit to leave it. That changed nothing." }
    } else if verb == "link" or verb == "distance" or verb == "loss" or verb == "fade" {
        if model.game_status == 1 { challenge_paused(model) } else { apply_calc(model, words) }
    } else {
        challenge_route(model, words)
    }
}

## The worked example, keeping the seed order, hint debt and any finished
## campaign (it never clears a score by stealth).
example_model : Model -> Model
example_model = |model| {
    base = { ..model, set: Bool.False, tx: 0, gain_tx: 0, gain_rx: 0, sens: 0, freq: 0, dist: 0, loss: 0, fade: 0 }
    apply_calc(apply_calc(base, ["link", "14", "2", "2", "-137", "915"]), ["distance", "10"])
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if command == "link" and count != 6 {
        Commands.fail(model, "NOTICE: link takes exactly five numbers - link <tx dBm> <gain tx dBi> <gain rx dBi> <sensitivity dBm> <MHz>. Extra or missing words changed nothing.")
    } else if command == "link" {
        link(model, words)
    } else if (command == "distance" or command == "loss" or command == "fade") and count != 2 {
        Commands.fail(model, "NOTICE: ${command} takes exactly one number. Extra or missing words changed nothing.")
    } else if !model.set and (command == "distance" or command == "loss" or command == "fade") {
        Commands.fail(model, "Enter the radio first, such as link 14 2 2 -137 915.")
    } else if command == "distance" and count == 2 {
        match decimal(Commands.arg(words, 1), 3) {
            Ok(m) => if m < 1 or m > 10000000 {
                Commands.fail(model, "Use a distance from 0.001 to 10000 km.")
            } else {
                { ..model, dist: I64.to_u64_wrap(m), ok: Bool.True, message: "Path length set to ${km(I64.to_u64_wrap(m))}." }
            }
            Err(_) => Commands.fail(model, "Write the distance in km with up to three decimals, such as distance 2.5.")
        }
    } else if command == "loss" and count == 2 {
        match decimal(Commands.arg(words, 1), 1) {
            Ok(t) => if t < 0 or t > 500 {
                Commands.fail(model, "Use a cable and connector loss from 0 to 50 dB.")
            } else {
                { ..model, loss: t, ok: Bool.True, message: "Losses set to ${tenth_text(t)} dB." }
            }
            Err(_) => Commands.fail(model, "Write the loss in dB with up to one decimal, such as loss 1.5.")
        }
    } else if command == "fade" and count == 2 {
        match decimal(Commands.arg(words, 1), 1) {
            Ok(t) => if t < 0 or t > 500 {
                Commands.fail(model, "Use a fade margin from 0 to 50 dB.")
            } else {
                { ..model, fade: t, ok: Bool.True, message: "Fade margin set to ${tenth_text(t)} dB." }
            }
            Err(_) => Commands.fail(model, "Write the fade margin in dB with up to one decimal, such as fade 10.")
        }
    } else {
        Commands.fail(model, "NOTICE: unknown calculator command \"${command}\". ${help}")
    }
}

link : Model, List(Str) -> Model
link = |model, words| {
    values = List.map([1, 2, 3, 4], |i| decimal(Commands.arg(words, i), 1))
    tx = List.get(values, 0) ?? Err(Bad)
    gain_tx = List.get(values, 1) ?? Err(Bad)
    gain_rx = List.get(values, 2) ?? Err(Bad)
    sens = List.get(values, 3) ?? Err(Bad)
    freq = decimal(Commands.arg(words, 5), 3)
    match tx {
        Err(_) => Commands.fail(model, "Write the transmit power in dBm with up to one decimal, such as 14 or 20.5.")
        Ok(t) => match gain_tx {
            Err(_) => Commands.fail(model, "Write the transmit antenna gain in dBi with up to one decimal, such as 2.")
            Ok(g1) => match gain_rx {
                Err(_) => Commands.fail(model, "Write the receive antenna gain in dBi with up to one decimal, such as 2.")
                Ok(g2) => match sens {
                    Err(_) => Commands.fail(model, "Write the receiver sensitivity in dBm with up to one decimal, such as -137.")
                    Ok(s) => match freq {
                        Err(_) => Commands.fail(model, "Write the frequency in MHz with up to three decimals, such as 915 or 868.1.")
                        Ok(f) => if t < -300 or t > 400 {
                            Commands.fail(model, "Use a transmit power from -30 to 40 dBm.")
                        } else if g1 < -100 or g1 > 400 or g2 < -100 or g2 > 400 {
                            Commands.fail(model, "Use antenna gains from -10 to 40 dBi.")
                        } else if s < -1500 or s > 0 {
                            Commands.fail(model, "Use a receiver sensitivity from -150 to 0 dBm.")
                        } else if f < 1000 or f > 100000000 {
                            Commands.fail(model, "Use a frequency from 1 MHz to 100000 MHz.")
                        } else {
                            { ..model, set: Bool.True, tx: t, gain_tx: g1, gain_rx: g2, sens: s, freq: I64.to_u64_wrap(f), ok: Bool.True, message: "Radio set. Add distance, loss or fade to see more." }
                        }
                    }
                }
            }
        }
    }
}

## ---- parsing and formatting ---------------------------------------------------

pow2 : U64 -> U64
pow2 = |k| List.fold(RocList.range(0, k), 1, |acc, _i| acc * 2)

pow10 : U64 -> U64
pow10 = |k| List.fold(RocList.range(0, k), 1, |acc, _i| acc * 10)

## A signed decimal with at most `places` decimals, scaled to a whole
## number of 10^-places.
decimal : Str, U64 -> Try(I64, [Bad])
decimal = |text, places| {
    bytes = Str.to_utf8(text)
    negative = (List.first(bytes) ?? 0) == 45
    signed = negative or (List.first(bytes) ?? 0) == 43
    body = if signed { List.drop_first(bytes, 1) } else { bytes }
    halves = Str.split_on(Str.from_utf8_lossy(body), ".")
    whole_part = Str.to_utf8(List.first(halves) ?? "")
    frac_part = Str.to_utf8(List.get(halves, 1) ?? "")
    digits_ok = |ds| List.all(ds, |b| b >= 48 and b <= 57)
    if List.len(halves) > 2 or List.is_empty(whole_part) or List.len(whole_part) > 9 or !(digits_ok(whole_part)) or !(digits_ok(frac_part)) {
        Err(Bad)
    } else if List.len(halves) == 2 and (List.is_empty(frac_part) or List.len(frac_part) > places) {
        Err(Bad)
    } else {
        w = List.fold(whole_part, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        f = List.fold(frac_part, 0, |acc, b| acc * 10 + (b - 48).to_u64()) * pow10(places - List.len(frac_part))
        magnitude = U64.to_i64_wrap(w * pow10(places) + f)
        Ok(if negative { 0 - magnitude } else { magnitude })
    }
}

group : Str -> Str
group = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    Str.from_utf8_lossy(List.fold(RocList.range(0, n), [], |acc, i| {
        b = List.get(bytes, i) ?? 48
        if i > 0 and (n - i) % 3 == 0 { List.concat(acc, [44, b]) } else { List.append(acc, b) }
    }))
}

## A non-negative whole number of 10^-places as text, keeping `places`
## digits, with the whole part grouped in threes.
fixed : U64, U64 -> Str
fixed = |value, places| decimal_text(value, places, Bool.True)

## The same without grouping, for commands that can be typed back.
plain : U64, U64 -> Str
plain = |value, places| decimal_text(value, places, Bool.False)

decimal_text : U64, U64, Bool -> Str
decimal_text = |value, places, grouped| {
    unit = pow10(places)
    digits = (value / unit).to_str()
    whole = if grouped { group(digits) } else { digits }
    if places == 0 {
        whole
    } else {
        tail = Str.from_utf8_lossy(List.drop_first(Str.to_utf8((unit + value % unit).to_str()), 1))
        "${whole}.${tail}"
    }
}

tenth_text : I64 -> Str
tenth_text = |t| if t < 0 { "-${plain(I64.to_u64_wrap(I64.abs(t)), 1)}" } else { plain(I64.to_u64_wrap(t), 1) }

## Ten-thousandths of a dB rounded half away from zero to tenths.
db_text : I64 -> Str
db_text = |v| {
    t = (I64.to_u64_wrap(I64.abs(v)) + 500) / 1000
    if v < 0 and t > 0 { "-${fixed(t, 1)}" } else { fixed(t, 1) }
}

## Metres as km, without trailing zeros.
km : U64 -> Str
km = |m| {
    text = fixed(m, 3)
    trimmed = List.fold(RocList.range(0, 3), Str.to_utf8(text), |acc, _i| if (List.last(acc) ?? 0) == 48 { List.drop_last(acc, 1) } else { acc })
    cut = if (List.last(trimmed) ?? 0) == 46 { List.drop_last(trimmed, 1) } else { trimmed }
    "${Str.from_utf8_lossy(cut)} km"
}

mhz : U64 -> Str
mhz = |k| {
    text = km(k)
    "${Str.from_utf8_lossy(List.drop_last(Str.to_utf8(text), 3))} MHz"
}

## ---- fixed-point logarithms ---------------------------------------------------

one : U64
one = 1073741824

## log2(n) for 1 <= n < 2^34, with 30 fractional bits.
log2q : U64 -> U64
log2q = |n| {
    k = List.fold(RocList.range(1, 40), 0, |acc, j| if n >= pow2(j) { j } else { acc })
    start = n * one / pow2(k)
    frac = List.fold(RocList.range(0, 30), { y: start, f: 0 }, |acc, _i| {
        y = acc.y * acc.y / one
        if y >= 2 * one { { y: y / 2, f: acc.f * 2 + 1 } } else { { y, f: acc.f * 2 } }
    }).f
    k * one + frac
}

## log10(2) with 30 fractional bits.
log10_2 : U64
log10_2 = 323228497

## 20 log10(n) in ten-thousandths of a dB.
db20 : U64 -> I64
db20 = |n| U64.to_i64_wrap(log2q(n) * log10_2 / one * 200000 / one)

## 2^(2^-i) for i = 1 to 30, with 30 fractional bits.
roots : List(U64)
roots = [1518500250, 1276901417, 1170923762, 1121280436, 1097253708, 1085434106, 1079572136, 1076653033, 1075196443, 1074468888, 1074105294, 1073923544, 1073832680, 1073787251, 1073764537, 1073753181, 1073747502, 1073744663, 1073743244, 1073742534, 1073742179, 1073742001, 1073741913, 1073741868, 1073741846, 1073741835, 1073741830, 1073741827, 1073741825, 1073741825]

## The n with 20 log10(n) = x ten-thousandths of a dB, for 0 <= x below
## about 200 dB; n = 2^(x / (200000 log10 2)).
undb20 : U64 -> U64
undb20 = |x| {
    e = x * one / 60206
    whole = e / one
    frac = e % one
    scaled = List.fold(RocList.range(0, 30), one, |acc, i| {
        if (frac / pow2(29 - i)) % 2 == 1 { acc * (List.get(roots, i) ?? one) / one } else { acc }
    })
    if whole >= 30 { scaled * pow2(whole - 30) } else { (scaled + pow2(29 - whole)) / pow2(30 - whole) }
}

## 20 log10(4 pi / c) for d in km and f in MHz, in ten-thousandths of a dB.
fspl_constant : I64
fspl_constant = 324478

## Free-space path loss for metres and kHz: both are 10^3 times the km and
## MHz in the formula, which removes 60 dB each.
path_loss : U64, U64 -> I64
path_loss = |m, khz| db20(m) + db20(khz) - 1200000 + fspl_constant

isqrt : U64 -> U64
isqrt = |n| List.fold(RocList.range(0, 32), 0, |r, i| {
    c = r + pow2(31 - i)
    if c * c <= n { c } else { r }
})

## ---- results -------------------------------------------------------------------

budget : Model -> I64
budget = |m| (m.tx + m.gain_tx + m.gain_rx - m.sens) * 1000

## The longest free-space path for this budget after losses and the fade
## margin; text because it can be under a metre or past the 100,000 km cap.
reach : Model -> Str
reach = |m| {
    usable = budget(m) - (m.loss + m.fade) * 1000
    x = usable - db20(m.freq) + 1200000 - fspl_constant
    if x < 0 {
        "under 1 m"
    } else if x > 1600000 {
        "over 100,000 km"
    } else {
        metres = undb20(I64.to_u64_wrap(x))
        if metres < 1000 { "${metres.to_str()} m" } else { "${fixed((metres + 50) / 100, 1)} km" }
    }
}

lines : Model -> List(Str)
lines = |m| {
    if !m.set {
        []
    } else {
        extra = m.loss + m.fade
        adjusted = if extra == 0 {
            []
        } else {
            ["After ${tenth_text(m.loss)} dB of losses and a ${tenth_text(m.fade)} dB fade margin: ${db_text(budget(m) - extra * 1000)} dB"]
        }
        head = List.concat(["Link budget: ${db_text(budget(m))} dB at ${mhz(m.freq)}"], adjusted)
        ranged = List.append(head, "Free-space range: ${reach(m)}")
        if m.dist == 0 {
            ranged
        } else {
            loss = path_loss(m.dist, m.freq)
            received = (m.tx + m.gain_tx + m.gain_rx - m.loss) * 1000 - loss
            spare = received - m.sens * 1000 - m.fade * 1000
            ## Radius at mid-path: r^2 = lambda D / 4, with lambda = c / f.
            radius = isqrt(299792458 * m.dist * 1000 / (4 * m.freq))
            verdict = if spare >= 0 {
                "The link closes with ${db_text(spare)} dB to spare"
            } else {
                "The link falls ${db_text(0 - spare)} dB short"
            }
            List.concat(ranged, [
                "At ${km(m.dist)}: path loss ${db_text(loss)} dB",
                "Received: ${db_text(received)} dBm, ${db_text(received - m.sens * 1000)} dB above sensitivity",
                verdict,
                "Fresnel zone at mid-path: ${fixed((radius + 50) / 100, 1)} m radius, keep ${fixed((radius * 6 + 500) / 1000, 1)} m (60%) clear",
            ])
        }
    }
}

## ---- snapshot and restore ------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    base = if !m.set {
        ""
    } else {
        radio = "link ${tenth_text(m.tx)} ${tenth_text(m.gain_tx)} ${tenth_text(m.gain_rx)} ${tenth_text(m.sens)} ${plain(m.freq, 3)}"
        path = if m.dist == 0 { [] } else { ["distance ${plain(m.dist, 3)}"] }
        Str.join_with(List.concat(List.concat([radio], path), ["loss ${tenth_text(m.loss)}", "fade ${tenth_text(m.fade)}"]), "; ")
    }
    ## Seed order and hint debt are setup: with no campaign live they ride
    ## in a setup record; a live/finished campaign carries both in its
    ## game suffix. Legacy calculator snapshots (neither record) restore
    ## byte-identical.
    setup = if m.game_status == 0 and (m.game_offset != 0 or m.game_debt != 0) {
        "; setup ${m.game_offset.to_str()} ${m.game_debt.to_str()}"
    } else {
        ""
    }
    joined = "${base}${setup}${challenge_suffix(m)}"
    if Str.starts_with(joined, "; ") { Str.drop_prefix(joined, "; ") } else { joined }
}

## Replay a snapshot. The game/setup records are applied directly, never
## through typed commands, so they cannot be forged from the text box.
## A malformed save starts fresh and says so instead of failing silently.
restore : Str -> Model
restore = |text| {
    if text == "" {
        init(0)
    } else {
        commands = Str.split_on(text, "; ")
        replayed = List.fold(commands, init(0), |m, c| if !m.ok {
            m
        } else if Str.starts_with(c, "game ") or c == "game" {
            challenge_restore_cmd(m, Str.split_on(c, " "))
        } else if Str.starts_with(c, "setup ") or c == "setup" {
            setup_restore_cmd(m, Str.split_on(c, " "))
        } else {
            update(m, 1, c)
        })
        if replayed.ok and (Str.starts_with(text, "link ") or Str.starts_with(text, "game ") or Str.starts_with(text, "setup ")) and (snapshot(replayed) == text or challenge_legacy_game(text, replayed)) {
            replayed
        } else {
            { ..init(0), ok: Bool.False, message: "NOTICE: that saved game was malformed, so a fresh calculator was started. Type help for commands, or play for the challenge." }
        }
    }
}

setup_restore_cmd : Model, List(Str) -> Model
setup_restore_cmd = |m, words| {
    offset = U64.from_str(Commands.arg(words, 1)) ?? 99
    debt = U64.from_str(Commands.arg(words, 2)) ?? 999999999
    if List.len(words) == 3 and m.game_status == 0 and offset <= 7 and debt <= 100000 and challenge_digits(Commands.arg(words, 1)) and challenge_digits(Commands.arg(words, 2)) {
        { ..m, game_offset: offset, game_debt: debt, ok: Bool.True }
    } else {
        { ..m, ok: Bool.False, message: "Bad setup state." }
    }
}

## ---- oracles: hand calculation ----------------------------------------------------

lines_after : List(Str) -> List(Str)
lines_after = |commands| lines(List.fold(commands, init(0), |m, c| update(m, 1, c)))

## The worked example from #26020: 14 + 2 + 2 + 137 = 155 dB. At 915 MHz,
## 20 log10(915) = 59.2284 and 155 - 59.2284 - 32.4478 = 63.3238, so the
## free-space range is 10^(63.3238 / 20) = 1,466.19 km. (The issue's 28 km
## is not a free-space figure.) At 10 km the path loss is
## 20 + 59.2284 + 32.4478 = 111.6762 dB, and the Fresnel radius is
## 0.5 sqrt(0.32764 m x 10,000 m) = 28.62 m.
expect lines_after(["link 14 2 2 -137 915"]) == ["Link budget: 155.0 dB at 915 MHz", "Free-space range: 1,466.2 km"]
expect lines_after(["link 14 2 2 -137 915", "distance 10"]) == [
    "Link budget: 155.0 dB at 915 MHz",
    "Free-space range: 1,466.2 km",
    "At 10 km: path loss 111.7 dB",
    "Received: -93.7 dBm, 43.3 dB above sensitivity",
    "The link closes with 43.3 dB to spare",
    "Fresnel zone at mid-path: 28.6 m radius, keep 17.2 m (60%) clear",
]
expect lines(update(init(0), 1, "example")) == lines_after(["link 14 2 2 -137 915", "distance 10"])

## Losses and a fade margin shrink the range by 10^(12/20) = 3.98 times.
expect lines_after(["link 14 2 2 -137 915", "loss 2", "fade 10"]) == [
    "Link budget: 155.0 dB at 915 MHz",
    "After 2.0 dB of losses and a 10.0 dB fade margin: 143.0 dB",
    "Free-space range: 368.3 km",
]

## A path that cannot close.
expect List.get(lines_after(["link 14 2 2 -137 915", "fade 50", "distance 10000"]), 5) == Ok("The link falls 66.7 dB short")

## Known path losses: 1 km at 2400 MHz is 100.05 dB; 1 m at 1 MHz is
## -27.55 dB, the formula's lower edge; a quarter km at 915 MHz is 79.64 dB.
expect db_text(path_loss(1000, 2400000)) == "100.1" and db_text(path_loss(1, 1000)) == "-27.6"
expect db20(1) == 0 and db20(10) == 200000 and db20(1000000) == 1200000
expect undb20(0) == 1 and undb20(200000) == 10 and undb20(1200000) == 1000000

## Boundaries of the range text.
expect List.get(lines_after(["link -30 -10 -10 0 100000"]), 1) == Ok("Free-space range: under 1 m")
expect List.get(lines_after(["link 40 40 40 -150 1"]), 1) == Ok("Free-space range: over 100,000 km")
expect List.get(lines_after(["link 0 0 0 -50 2400"]), 1) == Ok("Free-space range: 3 m")

## Units: fractional inputs and the 868 MHz band.
expect List.first(lines_after(["link 20.5 2.1 -1.5 -120.4 868.1"])) == Ok("Link budget: 141.5 dB at 868.1 MHz")
expect List.get(lines_after(["link 14 2 2 -137 915", "distance 0.25"]), 2) == Ok("At 0.25 km: path loss 79.6 dB")

## Malformed and out-of-range input is a typed error that keeps the result.
expect List.all([
    "", "link 14 2 2 -137", "link 14 2 2 -137 0.5", "link 41 2 2 -137 915", "link 14 2 2 1 915", "link 14 2 2 -137 915.0001",
    "link 14.25 2 2 -137 915", "link 1e3 2 2 -137 915", "link 14 2 2 --137 915", "distance 0", "distance 10001", "distance ten",
    "loss -1", "loss 50.1", "fade 1.25", "range 10",
], |command| {
    good = List.fold(["link 14 2 2 -137 915", "distance 10"], init(0), |m, c| update(m, 1, c))
    m = update(good, 1, command)
    !m.ok and lines(m) == lines(good) and snapshot(m) == snapshot(good)
})
expect !update(init(0), 1, "distance 10").ok and lines(init(0)) == [] and init(0).ok

## Save and restore.
expect {
    m = List.fold(["link 14 2 2 -137 915", "distance 2.5", "loss 1.5", "fade 10"], init(0), |s, c| update(s, 1, c))
    text = snapshot(m)
    r = restore(text)
    text == "link 14.0 2.0 2.0 -137.0 915.000; distance 2.500; loss 1.5; fade 10.0" and lines(r) == lines(m) and snapshot(r) == text
}
expect restore("") == init(0) and !restore("help").ok and Str.contains(restore("help").message, "malformed") and !restore("link 99 2 2 -137 915").ok and !restore("distance 5").ok and restore("distance 5").game_status == 0
expect Str.contains(view(update(init(0), 1, "example")), "Free-space range: 1,466.2 km")

## --- Challenge campaign (lane UH/DD, arcade-quarter second pass) -------
## Eight escalating exact-answer jobs over the calculator's own link-budget
## maths. The seed rotates the job order (offset 0 keeps the original
## order, so legacy snapshots play the same campaign). Rounds 6-8 allow
## only two tries and a miss costs 10 + 5 per round past the first; three
## lives a campaign; award is 50 + 25*round + 25*unused tries + 10*streak.
## Three staged hints a job (method, substitution, range - never the exact
## value) cost 15 points each at once, as debt when the score cannot pay;
## debt is repaid from the next award and survives undo, quit and reset,
## and hints stay spent across a life loss. A failed round never reveals
## its answer. Undo takes back a pick move only: hints and guesses reveal
## information, so they are irreversible and cannot resurrect a finished
## campaign. Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator and
## example pause while a job is live and its rows are hidden, so pre-play
## calculations are not an oracle; a finished campaign survives calculator
## use. Campaign state rides in a `game ...` snapshot suffix (legacy
## calculator snapshots and the older 8- and 17-field game suffixes
## restore unchanged; the new fields are the seed offset and hint debt);
## it cannot be typed in as a command. Declared Buttons rows are
## state-aware and the Panel actions send the same words.
challenge_prompt : U64 -> Str
challenge_prompt = |job| if job == 1 { "TX 14 dBm, gains 2+2 dBi, sensitivity -137 dBm: link budget in dB?" } else if job == 2 { "TX 10 dBm, gains 2+2 dBi, sensitivity -120 dBm: link budget in dB?" } else if job == 3 { "TX 14, gains 5+5, sensitivity -137, losses 2, fade 10: usable budget in dB?" } else if job == 4 { "TX 17, gains 3+0, sensitivity -125: link budget in dB?" } else if job == 5 { "TX 14, gains 2+2, sensitivity -140, losses 5, fade 10: usable budget in dB?" } else if job == 6 { "TX 20.5, gains 2.1 and -1.5, sensitivity -120.4: budget in whole dB, rounded?" } else if job == 7 { "TX 8, gains 0+0, sensitivity -110, losses 3, fade 6: usable budget in dB?" } else if job == 8 { "TX 22, gains 6+6, sensitivity -142, losses 4, fade 15: usable budget in dB?" } else { "No round." }

challenge_answer : U64 -> U64
challenge_answer = |job| if job == 1 { 155 } else if job == 2 { 134 } else if job == 3 { 149 } else if job == 4 { 145 } else if job == 5 { 143 } else if job == 6 { 142 } else if job == 7 { 109 } else if job == 8 { 157 } else { 0 }

challenge_hint : U64, U64 -> Str
challenge_hint = |job, which| if which == 1 {
    if job == 3 or job == 5 or job == 7 or job == 8 { "Work out the full budget first, then subtract losses and fade." } else if job == 6 { "Add the tenths carefully, then round to whole dB." } else { "Add TX and both gains, then subtract sensitivity (a negative, so it adds)." }
} else if which == 2 {
    if job == 1 { "14 + 2 + 2 - (-137)." } else if job == 2 { "10 + 2 + 2 - (-120)." } else if job == 3 { "14 + 5 + 5 - (-137) - 2 - 10." } else if job == 4 { "17 + 3 + 0 - (-125)." } else if job == 5 { "14 + 2 + 2 - (-140) - 5 - 10." } else if job == 6 { "20.5 + 2.1 - 1.5 - (-120.4), rounded." } else if job == 7 { "8 + 0 + 0 - (-110) - 3 - 6." } else if job == 8 { "22 + 6 + 6 - (-142) - 4 - 15." } else { "No hint." }
} else {
    if job == 1 { "The answer is between 145 and 165 dB." } else if job == 2 { "The answer is between 125 and 145 dB." } else if job == 3 { "The answer is between 140 and 160 dB." } else if job == 4 { "The answer is between 135 and 155 dB." } else if job == 5 { "The answer is between 135 and 155 dB." } else if job == 6 { "The answer is between 135 and 150 dB." } else if job == 7 { "The answer is between 100 and 120 dB." } else if job == 8 { "The answer is between 150 and 170 dB." } else { "No hint." }
}

## The job played in the current round: the seed offset rotates the order.
challenge_job : Model -> U64
challenge_job = |m| {
    base = if m.game_level == 0 { 0 } else { m.game_level - 1 }
    rotated = base + m.game_offset
    (if rotated >= 8 { rotated - 8 } else { rotated }) + 1
}

challenge_tries_for : U64 -> U64
challenge_tries_for = |round| if round >= 6 { 2 } else { 3 }

challenge_grade : Model -> Str
challenge_grade = |m| if m.game_status == 2 {
    if m.game_score >= 1750 { "S" } else if m.game_score >= 1400 { "A" } else if m.game_score >= 1000 { "B" } else if m.game_score >= 600 { "C" } else { "D" }
} else {
    "F"
}

## Declared button labels for the current state; the Buttons row and the
## Panel actions are both built from this list, verbatim, and every label
## works typed exactly as shown in the state where it appears.
challenge_button_labels : Model -> List(Str)
challenge_button_labels = |m| if m.game_status == 1 {
    List.concat(List.concat(["Answer", "+", "-", "Up", "Down"], if m.game_hints < 3 { ["Hint"] } else { [] }), List.concat(if m.has_prev { ["Undo"] } else { [] }, ["Score", "Quit", "Reset"]))
} else if m.game_status == 0 {
    List.concat(List.concat(["Play", "Example"], if m.set { ["Clear"] } else { [] }), ["Help", "Reset"])
} else {
    List.concat(List.concat(["Next", "Example"], if m.set { ["Clear"] } else { [] }), ["Score", "Quit", "Help", "Reset"])
}

challenge_buttons : Model -> Str
challenge_buttons = |m| "Buttons: ${Str.join_with(List.map(challenge_button_labels(m), |label| "[${label}]"), " ")}"

challenge_actions : Model -> List({ id : Str, action : Str, label : Str })
challenge_actions = |m| List.map(challenge_button_labels(m), |label| { id: canon_word(label), action: canon_word(label), label })

challenge_paused : Model -> Model
challenge_paused = |model| { ..model, ok: Bool.False, message: "NOTICE: the calculator is paused during round ${model.game_level.to_str()}/8 - answer, hint, or quit first. Your radio setup is untouched. ${challenge_buttons(model)}" }

challenge_debt_text : Model -> Str
challenge_debt_text = |m| if m.game_debt > 0 { "  Debt: ${m.game_debt.to_str()}" } else { "" }

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}${challenge_debt_text(m)}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Lives left: ${m.game_lives.to_str()}${challenge_debt_text(m)}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Reached round: ${m.game_level.to_str()}/8${challenge_debt_text(m)}. Type next to retry."
} else {
    "No game running. Type play to start the 8-round challenge.${challenge_debt_text(m)}"
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["GOAL: type play and clear 8 link-budget jobs; 3 lives, rounds 6-8 allow only 2 tries, hints cost 15.", challenge_buttons(m)]
} else if m.game_status == 1 {
    danger = List.concat(
        if m.game_tries == 1 { ["DANGER: last try on this job - a miss costs a life."] } else { [] },
        List.concat(
            if m.game_lives == 1 { ["DANGER: last life - running out of tries ends the campaign."] } else { [] },
            if m.game_level == 8 { ["DANGER: final round - clear it to win the campaign."] } else { [] },
        ),
    )
    List.concat(List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(challenge_job(m))}", challenge_score_text(m), "Hints: ${m.game_hints.to_str()}/3 (15 points each, debt if broke, spent for good). Answer with answer <n> or a bare number; + / - / up / down move the pick, answer commits it."], danger), [challenge_buttons(m)])
} else {
    [challenge_score_text(m), "GOAL: type next for a fresh campaign (radio setup and seed order are kept), or quit to return to the calculator.", challenge_buttons(m)]
}

## Clearing a campaign keeps the calculator, seed order and hint debt.
challenge_clear : Model -> Model
challenge_clear = |m| { ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 3, prev_tries: 3, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False }

challenge_save_prev : Model -> Model
challenge_save_prev = |m| { ..m, prev_level: m.game_level, prev_score: m.game_score, prev_lives: m.game_lives, prev_tries: m.game_tries, prev_status: m.game_status, prev_hints: m.game_hints, prev_streak: m.game_streak, prev_pick: m.game_pick, has_prev: Bool.True }

## Undo is pick-only. A hint or guess clears the undo state when it is
## made, and a restored undo state that is not a plain pick move in the
## current round is refused, so information already seen can never be
## refunded and a won or lost campaign cannot be resurrected.
challenge_undo : Model -> Model
challenge_undo = |m| if !m.has_prev or m.game_status != 1 or m.prev_status != 1 or m.prev_level != m.game_level or m.prev_score != m.game_score or m.prev_lives != m.game_lives or m.prev_tries != m.game_tries or m.prev_hints != m.game_hints or m.prev_streak != m.game_streak {
    { ..m, ok: Bool.False, message: "NOTICE: nothing to undo - undo takes back a pick move (+ / -) only; hints and guesses stand. ${challenge_buttons(m)}" }
} else {
    back = { ..m, game_pick: m.prev_pick, has_prev: Bool.False, ok: Bool.True, message: "" }
    { ..back, message: "Undid the pick move. Pick: ${back.game_pick.to_str()} dB. ${challenge_score_text(back)}" }
}

challenge_start : Model -> Model
challenge_start = |m| {
    started = { ..challenge_clear(m), game_level: 1, game_status: 1, game_tries: challenge_tries_for(1), ok: Bool.True, message: "" }
    { ..started, message: "Round 1/8: ${challenge_prompt(challenge_job(started))} Guess the exact whole number; ${started.game_tries.to_str()} tries, 3 lives.${challenge_debt_text(started)} ${challenge_buttons(started)}" }
}

## Reset restarts the campaign and always keeps the radio setup, seed
## order and hint debt; while idle it changes nothing and says so,
## instead of wiping the calculator (clear does that).
challenge_reset : Model -> Model
challenge_reset = |m| if m.game_status == 0 {
    { ..m, ok: Bool.True, message: "Nothing to reset: your radio setup, seed order and hint debt are kept. Type play to start the challenge, or clear to drop the radio. ${challenge_buttons(m)}" }
} else {
    started = challenge_start(m)
    { ..started, message: "Reset: fresh campaign, radio setup, seed order and hint debt kept. ${started.message}" }
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "NOTICE: no game running. Type play to start the 8-round challenge. ${challenge_buttons(m)}" }
} else if m.game_status == 1 {
    { ..challenge_clear(m), ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator." }
} else {
    { ..challenge_clear(m), ok: Bool.True, message: "Closed the finished campaign (final score ${m.game_score.to_str()}, grade ${challenge_grade(m)}). Type play to start again, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "NOTICE: no round live. Type play to start the challenge. ${challenge_buttons(m)}" }
} else if m.game_hints >= 3 {
    { ..m, ok: Bool.False, message: "NOTICE: no hints left on this job (3/3 spent). Answer with your best whole number. ${challenge_buttons(m)}" }
} else {
    hints = m.game_hints + 1
    paid = if m.game_score >= 15 { { score: m.game_score - 15, debt: m.game_debt } } else { { score: 0, debt: m.game_debt + (15 - m.game_score) } }
    debt_note = if paid.debt > m.game_debt { ", debt now ${paid.debt.to_str()}" } else { "" }
    { ..m, game_hints: hints, game_score: paid.score, game_debt: paid.debt, has_prev: Bool.False, ok: Bool.True, message: "Hint ${hints.to_str()}/3 (-15 points${debt_note}, cannot be undone): ${challenge_hint(challenge_job(m), hints)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "NOTICE: no round live. Type play to start the challenge. ${challenge_buttons(m)}" }
} else {
    pick = if up { if m.game_pick + step > 999999 { 999999 } else { m.game_pick + step } } else if m.game_pick > step { m.game_pick - step } else { 1 }
    if pick == m.game_pick {
        { ..m, ok: Bool.False, message: "NOTICE: pick stays at ${m.game_pick.to_str()}; the pick range is 1 to 999999. ${challenge_buttons(m)}" }
    } else {
        { ..challenge_save_prev(m), game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()} dB. Type answer to commit it, or + / - / up / down to move it." }
    }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |model, guess| {
    m = { ..model, has_prev: Bool.False }
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "NOTICE: no round live. Type play to start the challenge, then answer <n>. ${challenge_buttons(m)}" }
    } else if guess == challenge_answer(challenge_job(m)) {
        award = 50 + 25 * m.game_level + 25 * (m.game_tries - 1) + 10 * m.game_streak
        repaid = if m.game_debt > award { award } else { m.game_debt }
        score = m.game_score + (award - repaid)
        debt = m.game_debt - repaid
        earned = if repaid > 0 { "+${(award - repaid).to_str()} points (${repaid.to_str()} repaid hint debt)" } else { "+${award.to_str()} points" }
        if m.game_level >= 8 {
            won = { ..m, game_score: score, game_debt: debt, game_status: 2, game_streak: m.game_streak + 1, ok: Bool.True, message: "" }
            { ..won, message: "Correct! ${earned}. ${challenge_score_text(won)} ${challenge_buttons(won)}" }
        } else {
            next_level = m.game_level + 1
            advanced = { ..m, game_level: next_level, game_score: score, game_debt: debt, game_tries: challenge_tries_for(next_level), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "" }
            { ..advanced, message: "Correct! ${earned}. Round ${next_level.to_str()}/8: ${challenge_prompt(challenge_job(advanced))} ${advanced.game_tries.to_str()} tries." }
        }
    } else {
        answer = challenge_answer(challenge_job(m))
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        cost = 10 + 5 * (m.game_level - 1)
        score = if m.game_score >= cost { m.game_score - cost } else { 0 }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, game_score: score, game_tries: tries, game_pick: guess, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. -${cost.to_str()} points, ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, game_score: score, game_lives: lives, game_tries: challenge_tries_for(m.game_level), game_streak: 0, game_pick: 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed. -${cost.to_str()} points, ${lives.to_str()} lives left; hints stay spent (${m.game_hints.to_str()}/3). Same job again: ${challenge_prompt(challenge_job(m))}" }
        } else {
            lost = { ..m, game_score: score, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: guess, ok: Bool.True, message: "" }
            { ..lost, message: "${near}${guess.to_str()} is ${direction} - round failed. ${challenge_score_text(lost)} ${challenge_buttons(lost)}" }
        }
    }
}

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_status.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_pick.to_str()} ${if m.has_prev { "1" } else { "0" }} ${m.game_offset.to_str()} ${m.game_debt.to_str()}"
}

challenge_digits : Str -> Bool
challenge_digits = |text| List.len(Str.to_utf8(text)) >= 1 and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

challenge_num : List(Str), U64 -> U64
challenge_num = |words, idx| U64.from_str(Commands.arg(words, idx)) ?? 999999999

## Highest score reachable before a round under the legacy three-try
## awards, so a forged snapshot cannot carry an impossible score while
## legacy campaigns still restore.
challenge_max_score : U64, U64 -> U64
challenge_max_score = |level, status| if status == 2 {
    1980
} else if level == 1 {
    0
} else if level == 2 {
    125
} else if level == 3 {
    285
} else if level == 4 {
    480
} else if level == 5 {
    710
} else if level == 6 {
    975
} else if level == 7 {
    1275
} else {
    1610
}

## The pre-second-pass suffixes carried 8 fields (no undo state) or 17
## (with it); they restore with offset and debt 0, and their text is a
## prefix of the new snapshot.
challenge_legacy_game : Str, Model -> Bool
challenge_legacy_game = |text, replayed| {
    parts = Str.split_on(text, "game ")
    game_words = if List.len(parts) == 2 { Str.split_on(List.get(parts, 1) ?? "", " ") } else { [] }
    (List.len(game_words) == 8 or List.len(game_words) == 17) and Str.starts_with(snapshot(replayed), "${text} ")
}

challenge_restore_cmd : Model, List(Str) -> Model
challenge_restore_cmd = |m, words| {
    count = if List.len(words) >= 1 { List.len(words) - 1 } else { 0 }
    level = challenge_num(words, 1)
    score = challenge_num(words, 2)
    lives = challenge_num(words, 3)
    tries = challenge_num(words, 4)
    status = challenge_num(words, 5)
    hints = challenge_num(words, 6)
    streak = challenge_num(words, 7)
    pick = challenge_num(words, 8)
    prev_level = if count >= 17 { challenge_num(words, 9) } else { 0 }
    prev_score = if count >= 17 { challenge_num(words, 10) } else { 0 }
    prev_lives = if count >= 17 { challenge_num(words, 11) } else { 3 }
    prev_tries = if count >= 17 { challenge_num(words, 12) } else { 3 }
    prev_status = if count >= 17 { challenge_num(words, 13) } else { 0 }
    prev_hints = if count >= 17 { challenge_num(words, 14) } else { 0 }
    prev_streak = if count >= 17 { challenge_num(words, 15) } else { 0 }
    prev_pick = if count >= 17 { challenge_num(words, 16) } else { 1 }
    has_prev = count >= 17 and challenge_num(words, 17) == 1
    offset = if count == 19 { challenge_num(words, 18) } else { 0 }
    debt = if count == 19 { challenge_num(words, 19) } else { 0 }
    state_ok = if status == 1 { lives >= 1 and tries >= 1 } else if status == 2 { level == 8 and lives >= 1 and tries >= 1 } else if status == 3 { lives == 0 and tries == 0 } else { Bool.False }
    ## A new-format undo state must be a pick move in the current round,
    ## never a resurrection; legacy undo states restore but undo refuses
    ## anything that is not a plain pick move.
    prev_ok = count != 19 or !has_prev or (status == 1 and prev_status == 1 and prev_level == level and prev_score == score and prev_lives == lives and prev_tries == tries and prev_hints == hints and prev_streak == streak)
    if (count == 8 or count == 17 or count == 19) and List.all(RocList.range(1, count + 1), |i| challenge_digits(Commands.arg(words, i))) and state_ok and prev_ok and level >= 1 and level <= 8 and score <= challenge_max_score(level, status) and lives <= 3 and tries <= 3 and hints <= 3 and streak <= 8 and pick >= 1 and pick <= 999999 and prev_level <= 8 and prev_score <= 1980 and prev_lives <= 3 and prev_tries <= 3 and prev_status <= 3 and prev_hints <= 3 and prev_streak <= 8 and prev_pick >= 1 and prev_pick <= 999999 and (count == 8 or challenge_num(words, 17) <= 1) and offset <= 7 and debt <= 100000 {
        restored = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, prev_level, prev_score, prev_lives, prev_tries, prev_status, prev_hints, prev_streak, prev_pick, has_prev, game_offset: offset, game_debt: debt, ok: Bool.True, message: "" }
        { ..restored, message: challenge_score_text(restored) }
    } else {
        { ..m, ok: Bool.False, message: "Bad challenge state." }
    }
}

## `answer` commits the pick; `answer <n>` commits n. A bad or
## out-of-range number is refused with a NOTICE and does not use a try.
challenge_answer_cmd : Model, List(Str) -> Model
challenge_answer_cmd = |model, words| {
    if List.len(words) == 1 {
        challenge_guess(model, model.game_pick)
    } else if List.len(words) == 2 and challenge_digits(Commands.arg(words, 1)) and challenge_num(words, 1) >= 1 and challenge_num(words, 1) <= 999999 {
        challenge_guess(model, challenge_num(words, 1))
    } else {
        { ..model, ok: Bool.False, message: "NOTICE: answer 1 to 999999 - answer <n>, or + / - then answer. That try was not used. ${challenge_buttons(model)}" }
    }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| {
    verb = Commands.arg(words, 0)
    count = List.len(words)
    if verb == "play" {
        if count != 1 { stray(model, verb) } else if model.game_status == 1 { { ..model, ok: Bool.False, message: "NOTICE: finish round ${model.game_level.to_str()}/8 first - answer, hint, or quit. Reset restarts the campaign. ${challenge_buttons(model)}" } } else { challenge_start(model) }
    } else if verb == "next" {
        if count != 1 { stray(model, verb) } else if model.game_status == 1 { { ..model, ok: Bool.False, message: "NOTICE: finish round ${model.game_level.to_str()}/8 first - answer, hint, or quit. Next restarts after a win or loss. ${challenge_buttons(model)}" } } else { challenge_start(model) }
    } else if verb == "hint" {
        if count != 1 { stray(model, verb) } else { challenge_hint_cmd(model) }
    } else if verb == "undo" {
        if count != 1 { stray(model, verb) } else { challenge_undo(model) }
    } else if verb == "score" {
        if count != 1 { stray(model, verb) } else { { ..model, ok: Bool.True, message: "${challenge_score_text(model)} ${challenge_buttons(model)}" } }
    } else if verb == "quit" {
        if count != 1 { stray(model, verb) } else { challenge_quit(model) }
    } else if verb == "+" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 1, Bool.True) }
    } else if verb == "up" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 10, Bool.True) }
    } else if verb == "-" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 1, Bool.False) }
    } else if verb == "down" {
        if count != 1 { stray(model, verb) } else { challenge_adjust(model, 10, Bool.False) }
    } else if verb == "answer" {
        challenge_answer_cmd(model, words)
    } else if count == 1 and challenge_digits(verb) {
        if model.game_status == 1 and challenge_num(words, 0) >= 1 and challenge_num(words, 0) <= 999999 {
            challenge_guess(model, challenge_num(words, 0))
        } else if model.game_status == 1 {
            { ..model, ok: Bool.False, message: "NOTICE: answer 1 to 999999 - answer <n>, or + / - then answer. That try was not used. ${challenge_buttons(model)}" }
        } else {
            { ..model, ok: Bool.False, message: "NOTICE: a bare number only answers a live job. Type play to start the challenge. ${challenge_buttons(model)}" }
        }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "NOTICE: unknown command \"${verb}\" during round ${model.game_level.to_str()}/8 - answer, hint, undo, or quit. That changed nothing. ${challenge_buttons(model)}" }
    } else {
        { ..model, ok: Bool.False, message: "NOTICE: unknown command \"${verb}\". ${help} ${challenge_buttons(model)}" }
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Button presses that walk the pick from 1 to a target and commit it.
challenge_presses : U64 -> List(Str)
challenge_presses = |target| List.concat(List.repeat("Up", (target - 1) / 10), List.append(List.repeat("+", (target - 1) % 10), "Answer"))

## A full winning campaign to completion, typed and button-only. Awards
## first-try, no hints: 125+160+195+230+265 (three tries, streaks 0-4)
## then 275+310+345 (rounds 6-8 allow two tries) = 1905, grade S.
expect {
    won = challenge_play(init(0), ["play", "answer 155", "answer 134", "answer 149", "answer 145", "answer 143", "answer 142", "answer 109", "answer 157"])
    buttons_won = challenge_play(init(0), List.concat(["Play"], List.join(List.map([155, 134, 149, 145, 143, 142, 109, 157], challenge_presses))))
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1905 and won.game_lives == 3
        and Str.contains(challenge_score_text(won), "YOU WIN")
        and Str.contains(challenge_score_text(won), "Grade: S")
        and buttons_won.game_status == 2 and buttons_won.game_score == 1905
        and Str.contains(view(won), "Buttons: [Next] [Example] [Score] [Quit] [Help] [Reset]")
        and challenge_play(won, ["next"]).game_status == 1
        and challenge_play(won, ["next"]).game_score == 0
        and !challenge_play(won, ["undo"]).ok and challenge_play(won, ["undo"]).game_status == 2
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and challenge_play(won, ["link 14 2 2 -137 915"]).game_status == 2
        and challenge_play(won, ["example"]).game_status == 2
        and challenge_play(won, ["clear"]).game_status == 2
}
## The seed rotates the job order: seed 1 starts on the second job and
## wraps around, and the offset survives snapshots and reset.
expect {
    seeded = challenge_play(init(1), ["play"])
    seeded_won = challenge_play(init(1), ["play", "answer 134", "answer 149", "answer 145", "answer 143", "answer 142", "answer 109", "answer 157", "answer 155"])
    Str.contains(seeded.message, "TX 10 dBm")
        and seeded_won.game_status == 2 and seeded_won.game_score == 1905
        and restore(snapshot(seeded)).game_offset == 1
        and snapshot(restore(snapshot(seeded))) == snapshot(seeded)
        and restore(snapshot(init(3))).game_offset == 3
        and challenge_play(seeded, ["reset"]).game_offset == 1
        and Str.contains(challenge_play(seeded, ["reset"]).message, "TX 10 dBm")
}
## A losing campaign to completion: three lives of misses (rounds 1-5
## take three tries each), no answer revealed, no undo resurrection,
## next retries with the radio setup kept.
expect {
    setup = challenge_play(init(0), ["link 14 2 2 -137 915", "distance 10"])
    lost = challenge_play(setup, List.concat(["play"], List.repeat("answer 1", 9)))
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0 and lost.game_score == 0
        and Str.contains(challenge_score_text(lost), "GAME OVER")
        and Str.contains(challenge_score_text(lost), "Grade: F")
        and !Str.contains(lost.message, "answer was")
        and !challenge_play(lost, ["undo"]).ok and challenge_play(lost, ["undo"]).game_status == 3
        and challenge_play(lost, ["next"]).game_status == 1
        and challenge_play(lost, ["next"]).set
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
        and Str.contains(view(lost), "Buttons: [Next] [Example] [Clear] [Score] [Quit] [Help] [Reset]")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 155"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 155", "hint"])
    snapshot(restore(snapshot(mid))) == snapshot(mid) and restore(snapshot(mid)).game_status == 1 and restore(snapshot(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")
expect Str.contains(view(init(0)), "Buttons: [Play] [Example] [Help] [Reset]")
expect Str.contains(view(challenge_play(init(0), ["example"])), "Buttons: [Play] [Example] [Clear] [Help] [Reset]")
expect Str.contains(view(challenge_play(init(0), ["play"])), "Buttons: [Answer] [+] [-] [Up] [Down] [Hint] [Score] [Quit] [Reset]")
expect Str.contains(stdio_view(challenge_play(init(0), ["play", "+"])), "Buttons: [Answer] [+] [-] [Up] [Down] [Hint] [Undo] [Score] [Quit] [Reset]")
## Misses escalate (round 2 costs 15) and floor at 0; hints are staged,
## capped, costed at once as score or debt, never exact and never
## refundable by undo, life loss, quit or reset; undo is pick-only; the
## calculator and example pause mid-job and their rows stay hidden.
expect {
    m1 = challenge_play(init(0), ["play"])
    m2 = challenge_play(m1, ["answer 155", "answer 1"])
    hinted = challenge_play(m1, ["hint", "hint", "hint", "hint"])
    broke = challenge_play(m1, ["hint"])
    repaid = challenge_play(broke, ["answer 155"])
    picked = challenge_play(m1, ["+", "+", "-"])
    life_lost = challenge_play(m1, ["hint", "hint", "answer 1", "answer 1", "answer 1"])
    m2.game_score == 110 and m2.game_tries == 2
        and hinted.game_hints == 3 and !hinted.ok and hinted.game_debt == 45
        and broke.game_score == 0 and broke.game_debt == 15 and !challenge_play(broke, ["undo"]).ok
        and challenge_play(broke, ["undo"]).game_debt == 15
        and repaid.game_score == 110 and repaid.game_debt == 0
        and challenge_play(broke, ["reset"]).game_debt == 15
        and challenge_play(broke, ["quit", "play"]).game_debt == 15
        and picked.game_pick == 2 and challenge_play(picked, ["undo"]).game_pick == 3
        and !challenge_play(challenge_play(picked, ["undo"]), ["undo"]).ok
        and life_lost.game_lives == 2 and life_lost.game_hints == 2 and life_lost.game_debt == 30
        and !challenge_play(m1, ["link 14 2 2 -137 915"]).ok
        and !challenge_play(m1, ["example"]).ok
        and challenge_play(m1, ["example"]).game_status == 1
        and !Str.contains(view(challenge_play(init(0), ["example", "play"])), "Free-space range")
        and !Str.contains(records(challenge_play(init(0), ["example", "play"])), "155.0 dB")
}
## Canonicalisation and stray words: case, brackets and aliases drive the
## same commands; extra words, bad answers and unknown verbs are refused
## with a NOTICE, change nothing and never use a try.
expect {
    m1 = challenge_play(init(0), ["[PLAY]"])
    m2 = challenge_play(init(0), ["play", "[Hint]"])
    m1.game_status == 1 and m2.game_hints == 1
        and challenge_play(init(0), ["Start", "GUESS 155"]).game_level == 2
        and challenge_play(init(0), ["play", "[Up]", "[Up]", "answer 21"]).game_tries == 2
        and !challenge_play(m1, ["hint please"]).ok and challenge_play(m1, ["hint please"]).game_hints == 0
        and !challenge_play(m1, ["play again"]).ok
        and !challenge_play(m1, ["answer abc"]).ok and challenge_play(m1, ["answer abc"]).game_tries == 3
        and !challenge_play(m1, ["answer 0"]).ok and challenge_play(m1, ["answer 0"]).game_tries == 3
        and !challenge_play(m1, ["answer 155 extra"]).ok and challenge_play(m1, ["answer 155 extra"]).game_level == 1
        and !challenge_play(m1, ["frobnicate"]).ok and Str.contains(challenge_play(m1, ["frobnicate"]).message, "NOTICE")
        and !challenge_play(init(0), ["link 14 2 2 -137 915 extra"]).ok
        and !challenge_play(init(0), ["distance 10 20"]).ok
        and !challenge_play(init(0), ["game 8 1905 3 3 2 0 8 157"]).ok
        and challenge_play(init(0), ["game 8 1905 3 3 2 0 8 157"]).game_status == 0
        and Str.contains(challenge_play(m1, ["hint please"]).message, "NOTICE")
}
## Lives and danger: DANGER on last try/life/final round, third failed
## job ends the campaign, quit leaves, reset keeps the radio, and a
## snapshot restore preserves a pick-only undo.
expect {
    m1 = challenge_play(init(0), ["play", "answer 1", "answer 1"])
    m2 = update(m1, 1, "answer 1")
    over = challenge_play(init(0), List.concat(["play"], List.repeat("answer 1", 9)))
    mid = challenge_play(init(0), ["example", "play", "+"])
    restored = restore(snapshot(mid))
    final_round = challenge_play(init(0), ["play", "answer 155", "answer 134", "answer 149", "answer 145", "answer 143", "answer 142", "answer 109"])
    Str.contains(view(m1), "DANGER: last try") and m2.game_lives == 2 and m2.game_tries == 3 and m2.game_streak == 0
        and over.game_status == 3 and over.game_lives == 0 and over.game_score == 0
        and Str.contains(view(challenge_play(over, ["next", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])), "DANGER: last life")
        and Str.contains(view(final_round), "DANGER: final round") and final_round.game_tries == 2
        and update(m2, 1, "quit").game_status == 0
        and challenge_play(mid, ["reset"]).set and challenge_play(mid, ["reset"]).game_level == 1
        and snapshot(restored) == snapshot(mid) and update(restored, 1, "undo").game_pick == 1
        and challenge_play(init(0), ["example", "reset"]).set
}
## Legacy snapshots: calculator-only and the older 8- and 17-field game
## suffixes restore (and re-snapshot to the new form, which restores);
## crafted impossible states are rejected with feedback, and a legacy
## undo state that is not a pick move cannot refund a guess.
expect {
    legacy8 = restore("game 2 125 3 3 1 0 1 1")
    legacy17 = restore("game 2 125 3 3 1 0 1 1 1 0 3 3 1 0 0 155 1")
    restore("link 14.0 2.0 2.0 -137.0 915.000; distance 2.500; loss 1.5; fade 10.0").game_status == 0
        and legacy8.game_level == 2 and restore(snapshot(legacy8)).game_level == 2
        and legacy17.game_level == 2 and !challenge_play(legacy17, ["undo"]).ok
        and challenge_play(legacy17, ["undo"]).game_level == 2
        and restore("game 2 125 3 0 1 0 1 1").game_status == 0
        and !restore("game 2 125 3 0 1 0 1 1").ok
        and restore("game 2 125 0 3 1 0 1 1").game_status == 0
        and restore("game 1 99999 3 3 1 0 0 1").game_status == 0
        and restore("game 2 125 3 3 1 99 1 1").game_status == 0
        and Str.contains(restore("game 1 99999 3 3 1 0 0 1").message, "malformed")
}
