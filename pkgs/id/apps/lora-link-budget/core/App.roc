import kit.Commands
import kit.Panel
import lib.RocList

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
}

title = "LoRa Link Budget"
app_id = "lora-link-budget"
help = "Enter link with transmit power in dBm, both antenna gains in dBi, receiver sensitivity in dBm and frequency in MHz, such as link 14 2 2 -137 915. Then try distance 10, loss 2 or fade 10"

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: if model.game_status == 0 { lines(model) } else { challenge_lines(model) }, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { set: Bool.False, tx: 0, gain_tx: 0, gain_rx: 0, sens: 0, freq: 0, dist: 0, loss: 0, fade: 0, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 3, prev_tries: 3, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 200, "Free space ignores terrain, the Earth's curve and obstacles, so real ranges are far shorter; keep the Fresnel zone clear and add a fade margin. ${help}", { reset: init, example: |_m| apply_calc(apply_calc(init(0), ["link", "14", "2", "2", "-137", "915"]), ["distance", "10"]), apply: challenge_route })

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if command == "link" and count == 6 {
        link(model, words)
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
        Commands.fail(model, help)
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

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |m| {
    suffix = challenge_suffix(m)
    base = if !m.set {
        ""
    } else {
        radio = "link ${tenth_text(m.tx)} ${tenth_text(m.gain_tx)} ${tenth_text(m.gain_rx)} ${tenth_text(m.sens)} ${plain(m.freq, 3)}"
        path = if m.dist == 0 { [] } else { ["distance ${plain(m.dist, 3)}"] }
        Str.join_with(List.concat(List.concat([radio], path), ["loss ${tenth_text(m.loss)}", "fade ${tenth_text(m.fade)}"]), "; ")
    }
    if suffix == "" { base } else if base == "" { Str.drop_prefix(suffix, "; ") } else { "${base}${suffix}" }
}

restore_body : Str -> Model
restore_body = |text| {
    commands = Str.split_on(text, "; ")
    replayed = List.fold(commands, init(0), |m, c| if m.ok { update(m, 1, c) } else { m })
    if text != "" and replayed.ok and (Str.starts_with(text, "link ") or Str.starts_with(text, "game ")) and (snapshot_body(replayed) == text or challenge_legacy_game(text, replayed)) { replayed } else { init(0) }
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
    !m.ok and lines(m) == lines(good) and snapshot_body(m) == snapshot_body(good)
})
expect !update(init(0), 1, "distance 10").ok and lines(init(0)) == [] and init(0).ok

## Save and restore.
expect {
    m = List.fold(["link 14 2 2 -137 915", "distance 2.5", "loss 1.5", "fade 10"], init(0), |s, c| update(s, 1, c))
    text = snapshot_body(m)
    r = restore_body(text)
    text == "link 14.0 2.0 2.0 -137.0 915.000; distance 2.500; loss 1.5; fade 10.0" and lines(r) == lines(m) and snapshot_body(r) == text
}
expect restore_body("") == init(0) and restore_body("help") == init(0) and restore_body("link 99 2 2 -137 915") == init(0) and restore_body("distance 5") == init(0)
expect Str.contains(view(update(init(0), 1, "example")), "Free-space range: 1,466.2 km")

## --- Challenge campaign (lane UH, tranche DD; jobs from lane TY) -----------
## Eight escalating exact-answer jobs over the calculator's own link-budget
## maths: three tries a job, three lives a campaign, staged hints (3/job)
## shave the award, streaks raise it, a miss costs 10 points floored at 0,
## and one-move undo takes back an answer, hint or pick change. Status:
## 0 idle, 1 playing, 2 won, 3 lost. The calculator pauses mid-job and
## using it after a win/loss clears the campaign; game rows and the button
## row appear only during/after a campaign, so idle view/records are the
## calculator rows exactly. Campaign state rides in a `game ...` snapshot
## suffix (legacy calculator snapshots, and the older 8-field game suffix,
## restore unchanged).
challenge_prompt : U64 -> Str
challenge_prompt = |level| if level == 1 { "TX 14 dBm, gains 2+2 dBi, sensitivity -137 dBm: link budget in dB?" } else if level == 2 { "TX 10 dBm, gains 2+2 dBi, sensitivity -120 dBm: link budget in dB?" } else if level == 3 { "TX 14, gains 5+5, sensitivity -137, losses 2, fade 10: usable budget in dB?" } else if level == 4 { "TX 17, gains 3+0, sensitivity -125: link budget in dB?" } else if level == 5 { "TX 14, gains 2+2, sensitivity -140, losses 5, fade 10: usable budget in dB?" } else if level == 6 { "TX 20.5, gains 2.1 and -1.5, sensitivity -120.4: budget in whole dB, rounded?" } else if level == 7 { "TX 8, gains 0+0, sensitivity -110, losses 3, fade 6: usable budget in dB?" } else if level == 8 { "TX 22, gains 6+6, sensitivity -142, losses 4, fade 15: usable budget in dB?" } else { "No round." }

challenge_answer : U64 -> U64
challenge_answer = |level| if level == 1 { 155 } else if level == 2 { 134 } else if level == 3 { 149 } else if level == 4 { 145 } else if level == 5 { 143 } else if level == 6 { 142 } else if level == 7 { 109 } else if level == 8 { 157 } else { 0 }

challenge_hint : U64, U64 -> Str
challenge_hint = |level, which| if which == 1 {
    if level == 1 { "Add TX and gains, subtract sensitivity." } else if level == 2 { "Same budget sum: TX plus both gains minus sensitivity." } else if level == 3 { "Work out the full budget first, then subtract losses and fade." } else if level == 4 { "One gain is zero; the rest is the budget sum." } else if level == 5 { "Full budget first, then subtract losses and fade." } else if level == 6 { "Add the tenths carefully, then round to whole dB." } else if level == 7 { "Full budget first, then subtract losses and fade." } else if level == 8 { "Full budget first, then subtract losses and fade." } else { "No hint." }
} else if which == 2 {
    if level == 1 { "14 + 2 + 2 + 137." } else if level == 2 { "10 + 2 + 2 + 120." } else if level == 3 { "Budget 161, minus losses and fade." } else if level == 4 { "17 + 3 + 0 + 125." } else if level == 5 { "Budget 158, minus 15." } else if level == 6 { "Sum is 141.5 dB." } else if level == 7 { "Budget 118, minus 9." } else if level == 8 { "Budget 176, minus 19." } else { "No hint." }
} else {
    if level == 1 { "18 + 137." } else if level == 2 { "14 + 120." } else if level == 3 { "161 - 12." } else if level == 4 { "20 + 125." } else if level == 5 { "158 - 15." } else if level == 6 { "141.5 rounds up." } else if level == 7 { "118 - 9." } else if level == 8 { "176 - 19." } else { "No hint." }
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-round challenge."
}

challenge_button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    []
} else if m.game_status == 1 {
    head = ["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level)}", challenge_score_text(m), "Answer with answer <n> or a bare number; + / - moves the pick, answer commits it. Hints: ${m.game_hints.to_str()}/3"]
    danger_try = if m.game_tries == 1 { ["DANGER: last try on this job - a miss costs a life."] } else { [] }
    danger_life = if m.game_lives == 1 { ["DANGER: last life - three misses end the campaign."] } else { [] }
    List.concat(List.concat(head, danger_try), List.append(danger_life, challenge_button_row))
} else {
    [challenge_score_text(m), challenge_button_row]
}

challenge_save_prev : Model -> Model
challenge_save_prev = |m| { ..m, prev_level: m.game_level, prev_score: m.game_score, prev_lives: m.game_lives, prev_tries: m.game_tries, prev_status: m.game_status, prev_hints: m.game_hints, prev_streak: m.game_streak, prev_pick: m.game_pick, has_prev: Bool.True }

challenge_clear : Model -> Model
challenge_clear = |m| { ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 3, prev_tries: 3, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False }

challenge_undo : Model -> Model
challenge_undo = |m| if m.has_prev and m.game_status != 0 {
    back = { ..m, game_level: m.prev_level, game_score: m.prev_score, game_lives: m.prev_lives, game_tries: m.prev_tries, game_status: m.prev_status, game_hints: m.prev_hints, game_streak: m.prev_streak, game_pick: m.prev_pick, has_prev: Bool.False, ok: Bool.True, message: "Undid the last move." }
    { ..back, message: "Undid the last move. ${challenge_score_text(back)}" }
} else {
    { ..m, ok: Bool.False, message: "Nothing to undo." }
}

challenge_start : Model -> Model
challenge_start = |m| { ..challenge_clear(m), game_level: 1, game_status: 1, ok: Bool.True, message: "Round 1/8: ${challenge_prompt(1)} Guess the exact whole number." }

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    { ..challenge_clear(m), ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 3 {
    { ..m, ok: Bool.True, message: "Hint 3/3: ${challenge_hint(m.game_level, 3)} No hints left on this job." }
} else {
    hints = m.game_hints + 1
    { ..challenge_save_prev(m), game_hints: hints, ok: Bool.True, message: "Hint ${hints.to_str()}/3 (-15 award each): ${challenge_hint(m.game_level, hints)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    if pick == m.game_pick or pick > 999999 {
        { ..m, ok: Bool.False, message: "Pick stays at ${m.game_pick.to_str()}; the pick range is 1 to 999999." }
    } else {
        { ..challenge_save_prev(m), game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()} dB. Type answer to commit it, or + / - to move it." }
    }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |model, guess| {
    m = challenge_save_prev(model)
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(model.game_level) {
        base = 50 + 25 * model.game_level + 25 * (model.game_tries - 1) + 10 * model.game_streak
        paid = if base > 15 * model.game_hints { base - 15 * model.game_hints } else { 0 }
        score = model.game_score + paid
        if model.game_level >= 8 {
            { ..m, game_pick: guess, game_score: score, game_streak: model.game_streak + 1, ok: Bool.True, game_status: 2, message: "Correct! +${paid.to_str()} points. YOU WIN! Final score: ${score.to_str()}. Type next to play again." }
        } else {
            next_level = model.game_level + 1
            { ..m, game_level: next_level, game_score: score, game_tries: 3, game_hints: 0, game_streak: model.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level)}" }
        }
    } else {
        answer = challenge_answer(model.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        if model.game_tries > 1 {
            tries = model.game_tries - 1
            { ..m, game_tries: tries, game_pick: guess, game_score: score, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. -10 points. ${tries.to_str()} tries left this round." }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..m, game_lives: lives, game_tries: 3, game_hints: 0, game_streak: 0, game_pick: 1, game_score: score, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. -10 points. ${lives.to_str()} lives left; same round again: ${challenge_prompt(model.game_level)}" }
        } else {
            { ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: guess, game_score: score, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. -10 points. GAME OVER. Final score: ${score.to_str()}. Type next to retry." }
        }
    }
}

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_status.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_pick.to_str()} ${prev_flag}"
}

## The pre-UH suffix carried only the first eight fields; it restores with
## no undo state, and its text is a prefix of the new snapshot.
challenge_legacy_game : Str, Model -> Bool
challenge_legacy_game = |text, replayed| {
    parts = Str.split_on(text, "game ")
    game_words = if List.len(parts) == 2 { Str.split_on(List.get(parts, 1) ?? "", " ") } else { [] }
    List.len(game_words) == 8 and Str.starts_with(snapshot_body(replayed), "${text} ")
}

challenge_restore_cmd : Model, List(Str) -> Model
challenge_restore_cmd = |m, words| {
    level = U64.from_str(Commands.arg(words, 1)) ?? 99
    score = U64.from_str(Commands.arg(words, 2)) ?? 999999
    lives = U64.from_str(Commands.arg(words, 3)) ?? 99
    tries = U64.from_str(Commands.arg(words, 4)) ?? 99
    status = U64.from_str(Commands.arg(words, 5)) ?? 99
    hints = U64.from_str(Commands.arg(words, 6)) ?? 99
    streak = U64.from_str(Commands.arg(words, 7)) ?? 99
    pick = U64.from_str(Commands.arg(words, 8)) ?? 0
    prev_level = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 9)) ?? 99 } else { 0 }
    prev_score = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 10)) ?? 999999 } else { 0 }
    prev_lives = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 11)) ?? 99 } else { 3 }
    prev_tries = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 12)) ?? 99 } else { 3 }
    prev_status = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 13)) ?? 99 } else { 0 }
    prev_hints = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 14)) ?? 99 } else { 0 }
    prev_streak = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 15)) ?? 99 } else { 0 }
    prev_pick = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 16)) ?? 0 } else { 1 }
    has_prev = List.len(words) == 18 and (U64.from_str(Commands.arg(words, 17)) ?? 99) == 1
    flag_ok = List.len(words) == 9 or (U64.from_str(Commands.arg(words, 17)) ?? 99) <= 1
    state_ok = if status == 1 { lives >= 1 and tries >= 1 } else if status == 2 { level == 8 and lives >= 1 and tries >= 1 } else if status == 3 { lives == 0 and tries == 0 } else { Bool.False }
    if (List.len(words) == 9 or List.len(words) == 18) and flag_ok and state_ok and level >= 1 and level <= 8 and score <= 100000 and lives <= 3 and tries <= 3 and hints <= 99 and streak <= 8 and pick >= 1 and pick <= 999999 and prev_level <= 8 and prev_score <= 100000 and prev_lives <= 3 and prev_tries <= 3 and prev_status <= 3 and prev_hints <= 99 and prev_streak <= 8 and prev_pick >= 1 and prev_pick <= 999999 {
        restored = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, prev_level, prev_score, prev_lives, prev_tries, prev_status, prev_hints, prev_streak, prev_pick, has_prev, ok: Bool.True, message: "" }
        { ..restored, message: challenge_score_text(restored) }
    } else {
        { ..m, ok: Bool.False, message: "Bad challenge state." }
    }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match Commands.arg(words, 0) {
    "play" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "start" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "begin" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "next" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." } } else { challenge_start(model) }
    "again" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "clue" => challenge_hint_cmd(model)
    "undo" => challenge_undo(model)
    "score" => { ..model, ok: Bool.True, message: challenge_score_text(model) }
    "quit" => challenge_quit(model)
    "stop" => challenge_quit(model)
    "+" => challenge_adjust(model, 1, Bool.True)
    "more" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "less" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "guess" => challenge_guess(model, if List.len(words) >= 2 { U64.from_str(Commands.arg(words, 1)) ?? 0 } else { model.game_pick })
    "answer" => challenge_guess(model, if List.len(words) >= 2 { U64.from_str(Commands.arg(words, 1)) ?? 0 } else { model.game_pick })
    "submit" => challenge_guess(model, if List.len(words) >= 2 { U64.from_str(Commands.arg(words, 1)) ?? 0 } else { model.game_pick })
    "enter" => challenge_guess(model, model.game_pick)
    "go" => challenge_guess(model, model.game_pick)
    "game" => challenge_restore_cmd(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and (U64.from_str(Commands.arg(words, 0)) ?? 0) >= 1 {
        challenge_guess(model, U64.from_str(Commands.arg(words, 0)) ?? 0)
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during round ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
    } else {
        result = apply_calc(model, words)
        if result.ok { challenge_clear(result) } else { result }
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: a full winning campaign, a losing one, hint/next/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 155", "guess 134", "guess 149", "guess 145", "guess 143", "guess 142", "guess 109", "guess 157"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 155"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 155", "hint"])
    snapshot_body(restore_body(snapshot_body(mid))) == snapshot_body(mid) and restore_body(snapshot_body(mid)).game_status == 1 and restore_body(snapshot_body(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## UH oracles: exact flawless score, button row, restart, calculator
## clearing a finished campaign, and idle rows staying calculator-only.
expect {
    won = challenge_play(init(0), ["play", "answer 155", "answer 134", "answer 149", "answer 145", "answer 143", "answer 142", "answer 109", "answer 157"])
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and update(won, 1, "link 14 2 2 -137 915").game_status == 0
        and !Str.contains(view(update(init(0), 1, "example")), "[Play]")
        and !Str.contains(records(update(init(0), 1, "example")), "[Play]")
}
## Miss costs 10 floored at 0 and a try; staged hints cap at 3; undo
## takes back one move only; pick +/- commits with plain answer.
expect {
    m1 = challenge_play(init(0), ["play", "answer 155", "answer 1"])
    m2 = challenge_play(m1, ["hint", "hint", "hint", "hint"])
    m3 = update(m2, 1, "undo")
    picked = challenge_play(init(0), ["play", "+"])
    m1.game_score == 115 and m1.game_tries == 2 and m2.game_hints == 3
        and m3.game_hints == 2 and m3.game_tries == 2 and !update(m3, 1, "undo").ok
        and picked.game_pick == 2 and update(picked, 1, "-").game_pick == 1
        and challenge_play(init(0), ["play", "155"]).game_level == 2
        and !challenge_play(init(0), ["play", "link 14 2 2 -137 915"]).ok
}
## Lives: DANGER on last try/life, third failed job ends the campaign,
## quit leaves, and snapshot restore preserves the undo state.
expect {
    m1 = challenge_play(init(0), ["play", "answer 1", "answer 1"])
    m2 = update(m1, 1, "answer 1")
    over = challenge_play(init(0), List.concat(["play"], List.repeat("answer 1", 9)))
    mid = challenge_play(init(0), ["play", "answer 155", "hint"])
    restored = restore_body(snapshot_body(mid))
    Str.contains(view(m1), "DANGER: last try") and m2.game_lives == 2 and m2.game_tries == 3 and m2.game_streak == 0
        and over.game_status == 3 and over.game_lives == 0 and over.game_score == 0
        and Str.contains(view(challenge_play(over, ["next", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])), "DANGER: last life")
        and update(m2, 1, "quit").game_status == 0
        and snapshot_body(restored) == snapshot_body(mid) and update(restored, 1, "undo").game_hints == 0
}
## Legacy snapshots: calculator-only and the older 8-field game suffix
## restore; crafted 0-tries/0-lives playing states are rejected.
expect {
    restore_body("link 14.0 2.0 2.0 -137.0 915.000; distance 2.500; loss 1.5; fade 10.0").game_status == 0
        and restore_body("game 2 125 3 3 1 0 1 1").game_level == 2
        and restore_body("game 2 125 3 0 1 0 1 1") == init(0)
        and restore_body("game 2 125 0 3 1 0 1 1") == init(0)
}
