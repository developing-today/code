import kit.Commands
import kit.Panel

## PWM, Duty Cycle & Frequency Calculator: frequency and duty to period, high
## and low times and average voltage; a period and high time back to
## frequency and duty; and the prescaler and compare values a hardware timer
## needs for a target PWM frequency.
##
## Pure fixed point, never floating point: frequencies are kept in
## millihertz, times in picoseconds, duty in hundredths of a percent and
## voltages in millivolts, and every division rounds half up.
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

## `command` is the last accepted command, written back in a standard form,
## and `lines` its results.
Model : { command : Str, lines : List(Str), message : Str, ok : Bool,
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

title = "PWM Calculator"
app_id = "pwm-frequency"
help = "Play the 8-job challenge with play (answer <n>, hint, undo, next, quit, score), or use the calculator. Enter pwm <frequency> <duty %> [volts], period <period> <high time>, or timer <clock> <frequency> [bits] [duty %]. Frequencies take Hz, kHz or MHz, times s, ms, us or ns. Try pwm 1kHz 25 5"

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { command: "", lines: [], message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, help, { reset: init, example, apply: challenge_route })

example : Model -> Model
example = |model| apply_calc(model, ["pwm", "1kHz", "25", "5"])

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match Commands.arg(words, 0) {
    "pwm" => pwm(model, words)
    "period" => from_period(model, words)
    "timer" => timer(model, words)
    _ => refuse(model, help)
}

refuse : Model, Str -> Model
refuse = |model, why| { ..model, ok: Bool.False, message: why }

accept : Str, List(Str), Str -> Model
accept = |command, lines, note| { command, lines, message: note, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 1, has_prev: Bool.False }

# --- Fixed point ---------------------------------------------------------------

## Above every valid quantity.
bad : U64
bad = 18446744073709551615

## `a / b`, rounded half up.
div_round : U64, U64 -> U64
div_round = |a, b| (a + b / 2) / b

ten_to : U64 -> U64
ten_to = |n| List.fold(List.repeat(10, n), 1, |acc, k| acc * k)

## A decimal number then a unit, as `units` lists them: each unit's spelling
## and how many base units one of it is. At most nine digits and six
## after the point. `bad` when the text is not one, or rounds to zero.
quantity : Str, List({ unit : Str, scale : U64 }) -> U64
quantity = |text, units| {
    bytes = Str.to_utf8(text)
    numeric = List.len(List.take_first(bytes, first_unit_byte(bytes)))
    unit = Str.from_utf8(List.drop_first(bytes, numeric)) ?? "?"
    scale = List.fold(units, 0, |found, u| if u.unit == unit { u.scale } else { found })
    parsed = List.fold(List.take_first(bytes, numeric), { value: 0, digits: 0, dot: Bool.False, fraction: 0, ok: Bool.True }, |acc, b| {
        if !acc.ok {
            acc
        } else if b == 46 {
            if acc.dot or acc.digits == 0 { { ..acc, ok: Bool.False } } else { { ..acc, dot: Bool.True } }
        } else {
            value = acc.value * 10 + (b - 48).to_u64()
            next = { ..acc, value, digits: acc.digits + 1 }
            if acc.dot { { ..next, fraction: acc.fraction + 1 } } else { next }
        }
    })
    if !parsed.ok or parsed.digits == 0 or parsed.digits > 9 or parsed.fraction > 6 or (parsed.dot and parsed.fraction == 0) or scale == 0 {
        bad
    } else if parsed.value > 18000000000000000000 / scale {
        bad
    } else {
        result = div_round(parsed.value * scale, ten_to(parsed.fraction))
        if result == 0 { bad } else { result }
    }
}

## Where the number ends and the unit starts.
first_unit_byte : List(U8) -> U64
first_unit_byte = |bytes| {
    walked = List.fold(bytes, { at: 0, done: Bool.False }, |acc, b| {
        if acc.done or !((b >= 48 and b <= 57) or b == 46) { { ..acc, done: Bool.True } } else { { ..acc, at: acc.at + 1 } }
    })
    walked.at
}

## Frequencies in millihertz.
hertz : List({ unit : Str, scale : U64 })
hertz = [
    { unit: "", scale: 1000 },
    { unit: "Hz", scale: 1000 },
    { unit: "hz", scale: 1000 },
    { unit: "k", scale: 1000000 },
    { unit: "kHz", scale: 1000000 },
    { unit: "khz", scale: 1000000 },
    { unit: "M", scale: 1000000000 },
    { unit: "MHz", scale: 1000000000 },
    { unit: "mhz", scale: 1000000000 },
]

## Times in picoseconds.
seconds : List({ unit : Str, scale : U64 })
seconds = [
    { unit: "s", scale: 1000000000000 },
    { unit: "ms", scale: 1000000000 },
    { unit: "us", scale: 1000000 },
    { unit: "ns", scale: 1000 },
]

## Duty in hundredths of a percent.
percent : List({ unit : Str, scale : U64 })
percent = [{ unit: "", scale: 100 }, { unit: "%", scale: 100 }]

## Voltages in millivolts.
volts : List({ unit : Str, scale : U64 })
volts = [{ unit: "", scale: 1000 }, { unit: "V", scale: 1000 }, { unit: "v", scale: 1000 }]

## The highest frequency: 1 GHz in millihertz. The longest time: 1000 s.
max_hertz : U64
max_hertz = 1000000000000

max_time : U64
max_time = 1000000000000000

# --- Formatting ----------------------------------------------------------------

## A number in thousandths, with trailing zeros dropped.
thousandths : U64 -> Str
thousandths = |n| {
    whole = (n / 1000).to_str()
    fraction = n % 1000
    if fraction == 0 { whole } else { "${whole}.${trim(pad(fraction.to_str(), 3))}" }
}

pad : Str, U64 -> Str
pad = |text, width| if List.len(Str.to_utf8(text)) >= width { text } else { pad("0${text}", width) }

trim : Str -> Str
trim = |text| {
    bytes = Str.to_utf8(text)
    if (List.last(bytes) ?? 0) == 48 { trim(Str.from_utf8(List.drop_last(bytes, 1)) ?? "") } else { text }
}

## A value in base units, shown in the largest unit it reaches, to three
## decimals.
shown : U64, List({ unit : Str, scale : U64 }) -> Str
shown = |value, units| {
    pick = List.fold(units, { unit: "", scale: 0 }, |best, u| if value >= u.scale and u.scale > best.scale { u } else { best })
    chosen = if pick.scale == 0 { List.last(units) ?? { unit: "", scale: 1 } } else { pick }
    count = if chosen.scale >= 1000 { div_round(value, chosen.scale / 1000) } else { value * 1000 / chosen.scale }
    "${thousandths(count)} ${chosen.unit}"
}

freq_units : List({ unit : Str, scale : U64 })
freq_units = [{ unit: "mHz", scale: 1 }, { unit: "Hz", scale: 1000 }, { unit: "kHz", scale: 1000000 }, { unit: "MHz", scale: 1000000000 }]

time_units : List({ unit : Str, scale : U64 })
time_units = [{ unit: "ps", scale: 1 }, { unit: "ns", scale: 1000 }, { unit: "us", scale: 1000000 }, { unit: "ms", scale: 1000000000 }, { unit: "s", scale: 1000000000000 }]

freq_text : U64 -> Str
freq_text = |mhz| shown(mhz, freq_units)

time_text : U64 -> Str
time_text = |ps| shown(ps, time_units)

duty_text : U64 -> Str
duty_text = |bp| "${thousandths(bp * 10)}%"

volt_text : U64 -> Str
volt_text = |mv| "${thousandths(mv)} V"

## One period in picoseconds for a frequency in millihertz, and back.
period_of : U64 -> U64
period_of = |mhz| div_round(1000000000000000, mhz)

freq_of : U64 -> U64
freq_of = |ps| div_round(1000000000000000, ps)

# --- Commands ------------------------------------------------------------------

## `pwm <frequency> <duty> [volts]`
pwm : Model, List(Str) -> Model
pwm = |model, words| {
    count = List.len(words)
    f = quantity(Commands.arg(words, 1), hertz)
    duty = quantity(Commands.arg(words, 2), percent)
    supply = if count == 4 { quantity(Commands.arg(words, 3), volts) } else { 0 }
    if count < 3 or count > 4 {
        refuse(model, "Enter pwm <frequency> <duty %> [volts], such as pwm 1kHz 25 5.")
    } else if f == bad or f > max_hertz {
        refuse(model, "Use a frequency above 0 and up to 1 GHz, such as 50, 1.5k or 16MHz.")
    } else if duty == bad or duty > 10000 {
        refuse(model, "Choose a duty cycle above 0 and up to 100 percent.")
    } else if supply == bad or supply > 1000000 {
        refuse(model, "Use a supply voltage above 0 and up to 1000 V.")
    } else {
        period = period_of(f)
        high = div_round(period * duty, 10000)
        base = [
            "Period ${time_text(period)} at ${freq_text(f)}",
            "High ${time_text(high)}, low ${time_text(period - high)} (${duty_text(duty)} duty)",
        ]
        lines = if supply == 0 { base } else { List.append(base, "Average ${volt_text(div_round(supply * duty, 10000))} from ${volt_text(supply)}") }
        volts_word = if supply == 0 { "" } else { " ${thousandths(supply)}V" }
        accept("pwm ${word_in(f, hertz_words)} ${thousandths(duty * 10)}%${volts_word}", lines, "Average voltage assumes an ideal switch and a resistive load.")
    }
}

## `period <period> <high time>`
from_period : Model, List(Str) -> Model
from_period = |model, words| {
    period = quantity(Commands.arg(words, 1), seconds)
    high = quantity(Commands.arg(words, 2), seconds)
    if List.len(words) != 3 {
        refuse(model, "Enter period <period> <high time>, such as period 20ms 1.5ms.")
    } else if period == bad or period > max_time or period < 1000 {
        refuse(model, "Use a period from 1 ns to 1000 s, with a unit: s, ms, us or ns.")
    } else if high == bad or high > period {
        refuse(model, "The high time needs a unit and must not be longer than the period.")
    } else {
        duty = div_round(high * 10000, period)
        lines = [
            "Frequency ${freq_text(freq_of(period))} (period ${time_text(period)})",
            "Duty ${duty_text(duty)}: high ${time_text(high)}, low ${time_text(period - high)}",
        ]
        accept("period ${word_in(period, seconds)} ${word_in(high, seconds)}", lines, "Frequency is one over the period; duty is the high time over the period.")
    }
}

## A value written back as input, in the largest unit that keeps it exact.
word_in : U64, List({ unit : Str, scale : U64 }) -> Str
word_in = |value, units| {
    exact = List.keep_if(units, |u| u.scale >= 1000 and value >= u.scale and value % (u.scale / 1000) == 0)
    smallest = List.first(List.keep_if(units, |u| u.scale == 1000)) ?? { unit: "", scale: 1000 }
    chosen = List.fold(exact, smallest, |best, u| if u.scale > best.scale { u } else { best })
    "${thousandths(value / (chosen.scale / 1000))}${chosen.unit}"
}

## The units a value is written back in.
hertz_words : List({ unit : Str, scale : U64 })
hertz_words = [{ unit: "Hz", scale: 1000 }, { unit: "kHz", scale: 1000000 }, { unit: "MHz", scale: 1000000000 }]

## Prescalers a typical 8-bit microcontroller timer offers.
prescalers : List(U64)
prescalers = [1, 8, 64, 256, 1024]

Fit : { prescaler : U64, counts : U64, actual : U64, ppm : U64 }

## The prescaler and count giving the frequency closest to `target`, the
## smaller prescaler on a tie for the finer duty steps. Counts reach from 2
## to 2^bits.
best_fit : U64, U64, U64 -> Try(Fit, [NoFit])
best_fit = |clock, target, bits| {
    limit = two_to(bits)
    List.fold(prescalers, Err(NoFit), |found, p| {
        counts = div_round(clock, p * target)
        if counts < 2 or counts > limit {
            found
        } else {
            actual = div_round(clock, p * counts)
            diff = if actual > target { actual - target } else { target - actual }
            fit = { prescaler: p, counts, actual, ppm: div_round(diff * 1000000, target) }
            match found {
                Ok(old) => if fit.ppm < old.ppm { Ok(fit) } else { found }
                Err(_) => Ok(fit)
            }
        }
    })
}

## 2 to the power `bits`.
two_to : U64 -> U64
two_to = |bits| List.fold(List.repeat(2, bits), 1, |acc, k| acc * k)

## `timer <clock> <frequency> [bits] [duty]`
timer : Model, List(Str) -> Model
timer = |model, words| {
    count = List.len(words)
    clock = quantity(Commands.arg(words, 1), hertz)
    target = quantity(Commands.arg(words, 2), hertz)
    bits_text = if count >= 4 { Commands.arg(words, 3) } else { "16" }
    bits = quantity(bits_text, [{ unit: "", scale: 1 }])
    duty = if count == 5 { quantity(Commands.arg(words, 4), percent) } else { 5000 }
    if count < 3 or count > 5 {
        refuse(model, "Enter timer <clock> <frequency> [bits] [duty %], such as timer 16MHz 1kHz 16 25.")
    } else if clock == bad or clock > max_hertz {
        refuse(model, "Use a timer clock above 0 and up to 1 GHz, such as 16MHz.")
    } else if target == bad or target > clock {
        refuse(model, "Use a PWM frequency above 0 and no higher than the clock.")
    } else if bits == bad or bits < 2 or bits > 32 {
        refuse(model, "Use a counter width from 2 to 32 bits.")
    } else if duty == bad or duty > 10000 {
        refuse(model, "Choose a duty cycle above 0 and up to 100 percent.")
    } else {
        command = "timer ${word_in(clock, hertz_words)} ${word_in(target, hertz_words)} ${bits.to_str()} ${thousandths(duty * 10)}%"
        match best_fit(clock, target, bits) {
            Err(NoFit) => refuse(model, "No prescaler from 1 to 1024 reaches ${freq_text(target)} from ${freq_text(clock)} with ${bits.to_str()} counter bits.")
            Ok(fit) => {
                compare = div_round(fit.counts * duty, 10000)
                got = div_round(compare * 10000, fit.counts)
                asked = if got == duty { "" } else { " (asked ${duty_text(duty)})" }
                lines = [
                    "Prescaler ${fit.prescaler.to_str()}, TOP ${(fit.counts - 1).to_str()} (${fit.counts.to_str()} counts per period)",
                    "Actual ${freq_text(fit.actual)}, ${error_text(fit.ppm)}",
                    "Compare ${compare.to_str()} gives ${duty_text(got)} duty${asked}",
                    "Duty resolution: ${fit.counts.to_str()} steps",
                ]
                accept(command, lines, "Fast PWM: the counter runs from 0 to TOP, and the output is high while it is below the compare value.")
            }
        }
    }
}

error_text : U64 -> Str
error_text = |ppm| if ppm == 0 { "exactly the target" } else { "off by ${thousandths(div_round(ppm, 10))}% (${ppm.to_str()} ppm)" }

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
snapshot_body = |model| {
    suffix = challenge_suffix(model)
    if suffix == "" { model.command } else if model.command == "" { Str.drop_prefix(suffix, "; ") } else { "${model.command}${suffix}" }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.contains(text, "; game ") or Str.starts_with(text, "game ") {
        replayed = List.fold(Str.split_on(text, "; "), init(0), |m, c| if m.ok { update(m, 1, c) } else { m })
        if replayed.ok and (snapshot_body(replayed) == text or Str.starts_with(snapshot_body(replayed), "${text} ")) { replayed } else { init(0) }
    } else if Str.starts_with(text, "pwm ") or Str.starts_with(text, "period ") or Str.starts_with(text, "timer ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }
}

run : Str -> Model
run = |line| update(init(0), 1, line)

# Quantities: units, decimals and refusals, never floating point.
expect quantity("1.5k", hertz) == 1500000 and quantity("16MHz", hertz) == 16000000000 and quantity("50", hertz) == 50000 and quantity("0.001", hertz) == 1
expect quantity("20ms", seconds) == 20000000000 and quantity("0.5ns", seconds) == 500 and quantity("1000s", seconds) == 1000000000000000
expect quantity("33.33", percent) == 3333 and quantity("25%", percent) == 2500 and quantity("3.3V", volts) == 3300
expect quantity("0", hertz) == bad and quantity("1.", hertz) == bad and quantity(".5", hertz) == bad and quantity("-1", hertz) == bad
expect quantity("2GHz", hertz) == bad and quantity("1x", hertz) == bad and quantity("1234567890", hertz) == bad and quantity("1.1234567", hertz) == bad
expect quantity("20", seconds) == bad and quantity("", hertz) == bad and quantity("1.2.3", hertz) == bad
expect thousandths(1250) == "1.25" and thousandths(5) == "0.005" and thousandths(7000) == "7" and thousandths(0) == "0"
expect freq_text(3012048) == "3.012 kHz" and time_text(62500) == "62.5 ns" and time_text(20000000000) == "20 ms" and duty_text(3333) == "33.33%"

# pwm: worked by hand. 1 kHz is 1 ms; a quarter of it is 250 us, and a
# quarter of 5 V is 1.25 V.
expect example(init(0)).lines == ["Period 1 ms at 1 kHz", "High 250 us, low 750 us (25% duty)", "Average 1.25 V from 5 V"]
expect run("pwm 50 7.5").lines == ["Period 20 ms at 50 Hz", "High 1.5 ms, low 18.5 ms (7.5% duty)"]
expect run("pwm 16MHz 33.33 3.3").lines == ["Period 62.5 ns at 16 MHz", "High 20.831 ns, low 41.669 ns (33.33% duty)", "Average 1.1 V from 3.3 V"]
expect run("pwm 1k 100").lines == ["Period 1 ms at 1 kHz", "High 1 ms, low 0 s (100% duty)"]

# period: 1.5 ms of 20 ms is 7.5% at 50 Hz.
expect run("period 20ms 1.5ms").lines == ["Frequency 50 Hz (period 20 ms)", "Duty 7.5%: high 1.5 ms, low 18.5 ms"]
expect run("period 1us 250ns").lines == ["Frequency 1 MHz (period 1 us)", "Duty 25%: high 250 ns, low 750 ns"]

# timer: 16 MHz / 1 kHz is 16000 counts with no prescaler; with an 8-bit
# counter it takes /64 and 250 counts. 3 kHz from 16 MHz on 8 bits is best
# at /64 and 83 counts: 16 MHz / 5312 = 3012.048 Hz, 4016 ppm high.
expect run("timer 16MHz 1kHz 16 25").lines == ["Prescaler 1, TOP 15999 (16000 counts per period)", "Actual 1 kHz, exactly the target", "Compare 4000 gives 25% duty", "Duty resolution: 16000 steps"]
expect List.first(run("timer 16MHz 1kHz 8").lines) == Ok("Prescaler 64, TOP 249 (250 counts per period)")
expect run("timer 16MHz 3kHz 8").lines == ["Prescaler 64, TOP 82 (83 counts per period)", "Actual 3.012 kHz, off by 0.402% (4016 ppm)", "Compare 42 gives 50.6% duty (asked 50%)", "Duty resolution: 83 steps"]
expect List.first(run("timer 16MHz 50Hz").lines) == Ok("Prescaler 8, TOP 39999 (40000 counts per period)")
expect run("timer 16MHz 50Hz 8").message == "No prescaler from 1 to 1024 reaches 50 Hz from 16 MHz with 8 counter bits."

# Errors say what to fix and keep the previous result.
expect !(run("pwm 0 50").ok) and !(run("pwm 1k 0").ok) and !(run("pwm 1k 101").ok) and !(run("pwm 2GHz 50").ok) and !(run("pwm 1k 50 0").ok) and !(run("pwm 1k").ok)
expect !(run("period 20 1.5").ok) and !(run("period 1ms 2ms").ok) and !(run("period 0.5ns 0.1ns").ok)
expect !(run("timer 16MHz 32MHz").ok) and !(run("timer 16MHz 1kHz 40").ok) and !(run("timer 16MHz 1kHz 1").ok) and !(run("timer 16MHz").ok)
expect !(run("frobnicate 1 2").ok) and run("frobnicate").message == help
expect update(example(init(0)), 1, "pwm 0 50").lines == example(init(0)).lines and !(update(example(init(0)), 1, "pwm 0 50").ok)
expect run("help").message == help and init(0).lines == [] and init(0).ok

# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "pwm 1kHz 25% 5V" and snapshot_body(run("pwm 1.5k 50")) == "pwm 1.5kHz 50%"
expect snapshot_body(run("period 20ms 1.5ms")) == "period 20ms 1.5ms" and snapshot_body(run("timer 16MHz 1kHz 16 25")) == "timer 16MHz 1kHz 16 25%"
expect List.all(["pwm 1k 25 5", "pwm 16MHz 33.33 3.3", "pwm 0.001 50", "period 1us 250ns", "period 1000s 0.5ns", "timer 16MHz 3kHz 8", "timer 1000MHz 1Hz 32 0.01"], |line| restore_body(snapshot_body(run(line))) == run(line))
expect restore_body("") == init(0) and restore_body("pwm 0 50") == init(0) and restore_body("battery 1 2") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "PWM Calculator") and Str.contains(records(example(init(0))), "Average 1.25 V from 5 V")
expect Str.contains(stdio_view(example(init(0))), "High 250 us, low 750 us (25% duty)")

## --- Challenge campaign (lane TY, upgraded lane UH tranche DD) -------------
## Eight escalating jobs over the calculator's own maths, exact whole-number
## answers only (every job is exact by construction in the calculator's
## fixed-point units - no rounded answers). Award per job:
## 50 + 25*level + 25*unused tries + 10*streak - 15*hints; a miss costs
## 10 points (floored at 0). Three tries per job, three lives per campaign,
## three staged hints per job, one-move undo. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator pauses mid-job; using it after a win or
## loss clears the campaign. Campaign state rides in a `game ...` snapshot
## suffix, so legacy calculator snapshots restore unchanged; game rows and
## the button row appear in view/records only during/after a campaign, so
## idle records stay exact.
challenge_prompt : U64 -> Str
challenge_prompt = |level| if level == 1 { "Job 1: 1 kHz PWM at 25% duty: high time in microseconds?" } else if level == 2 { "Job 2: 50 Hz PWM at 7.5% duty: high time in tenths of a millisecond?" } else if level == 3 { "Job 3: period 20 ms, high 1.5 ms: duty in tenths of a percent?" } else if level == 4 { "Job 4: 10 kHz PWM at 21% duty: high time in microseconds?" } else if level == 5 { "Job 5: 2 kHz PWM, 50% duty, 5 V supply: average in millivolts?" } else if level == 6 { "Job 6: 16 MHz clock, 1 kHz target, 16-bit timer: TOP value?" } else if level == 7 { "Job 7: 20 kHz PWM: period in microseconds?" } else if level == 8 { "Job 8: 16 MHz clock, 3 kHz target, 8-bit timer: TOP value?" } else { "No job." }

challenge_answer : U64 -> U64
challenge_answer = |level| if level == 1 { 250 } else if level == 2 { 15 } else if level == 3 { 75 } else if level == 4 { 21 } else if level == 5 { 2500 } else if level == 6 { 15999 } else if level == 7 { 50 } else if level == 8 { 82 } else { 0 }

challenge_unit : U64 -> Str
challenge_unit = |level| if level == 1 { "microseconds" } else if level == 2 { "tenths of a millisecond" } else if level == 3 { "tenths of a percent" } else if level == 4 { "microseconds" } else if level == 5 { "millivolts" } else if level == 6 { "TOP" } else if level == 7 { "microseconds" } else if level == 8 { "TOP" } else { "" }

challenge_hint : U64, U64 -> Str
challenge_hint = |level, which| if which == 1 {
    if level == 1 { "Period is 1 / frequency; the high time is the duty share of it." } else if level == 2 { "50 Hz is the servo rate: work out its period first." } else if level == 3 { "Duty is high time over period, as a percentage." } else if level == 4 { "Period is 1 / frequency; the high time is the duty share of it." } else if level == 5 { "Average is the duty share of the supply voltage." } else if level == 6 { "Counts per period is clock / target, with the right prescaler." } else if level == 7 { "Period is 1 / frequency." } else if level == 8 { "An 8-bit counter holds at most 256 counts, so a prescaler is needed." } else { "No hint." }
} else if which == 2 {
    if level == 1 { "Period 1000 us; a quarter of it is high." } else if level == 2 { "Period 20 ms; 7.5% of it is high." } else if level == 3 { "1.5 / 20 as a percentage, then in tenths." } else if level == 4 { "Period 100 us; 21% of it is high." } else if level == 5 { "Half of 5 V, in millivolts." } else if level == 6 { "Prescaler 1 gives 16000 counts; TOP is counts - 1." } else if level == 7 { "1 / 20000 s, in microseconds." } else if level == 8 { "Prescaler 64 gives 83 counts; TOP is counts - 1." } else { "No hint." }
} else {
    if level == 1 { "1000 / 4 microseconds." } else if level == 2 { "20 ms x 0.075 = 1.5 ms; count the tenths." } else if level == 3 { "0.075 as a percent is 7.5%; count the tenths." } else if level == 4 { "100 x 21 / 100 microseconds." } else if level == 5 { "5000 / 2 millivolts." } else if level == 6 { "16000 - 1." } else if level == 7 { "1000000 / 20000 microseconds." } else if level == 8 { "83 - 1." } else { "No hint." }
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 1 {
    head = [
        "GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level)}",
        challenge_score_text(m),
        "Pick: ${m.game_pick.to_str()} ${challenge_unit(m.game_level)}. Answer exactly with answer <n>, a bare number, or + / - then answer; hint, undo, quit.",
    ]
    danger_try = if m.game_tries == 1 { ["DANGER: last try on this job - a miss costs a life."] } else { [] }
    danger_life = if m.game_lives == 1 { ["DANGER: last life - running out of tries ends the campaign."] } else { [] }
    List.concat(List.concat(head, danger_try), danger_life)
} else if m.game_status == 2 {
    ["YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.", "Type next to play again, reset to clear, or use the calculator."]
} else if m.game_status == 3 {
    ["GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.", "Type next to retry the campaign, or reset to clear."]
} else {
    []
}

## Calculator rows untouched while idle (records stay exact); game rows
## plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 { m.lines } else { List.append(challenge_lines(m), button_row) }

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_status: m.game_status,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_pick: m.game_pick,
    has_prev: Bool.True,
}

challenge_undo : Model -> Model
challenge_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_status: m.prev_status,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_pick: m.prev_pick,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${challenge_score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_status: 0,
    game_hints: 0,
    game_streak: 0,
    game_pick: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_status: 0,
    prev_hints: 0,
    prev_streak: 0,
    prev_pick: 1,
    has_prev: Bool.False,
}

challenge_start : Model -> Model
challenge_start = |m| { ..clear_game(m), game_level: 1, game_status: 1, ok: Bool.True, message: "Job 1/8: ${challenge_prompt(1)} Answer exactly - + / - sets your pick, answer commits it (or answer <n>)." }

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    { ..clear_game(m), ok: Bool.True, message: "Left the challenge at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No job live. Type play to start the challenge." }
} else if m.game_hints >= 3 {
    { ..m, ok: Bool.True, message: "Hint 3/3: ${challenge_hint(m.game_level, 3)} No hints left on this job." }
} else {
    hints = m.game_hints + 1
    { ..save_prev(m), game_hints: hints, ok: Bool.True, message: "Hint ${hints.to_str()}/3: ${challenge_hint(m.game_level, hints)} Each hint takes 15 points off this job's award." }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No job live. Type play to start the challenge." }
} else {
    pick = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    if pick == m.game_pick or pick > 999999 {
        { ..m, ok: Bool.False, message: "Pick stays at ${m.game_pick.to_str()}; the pick range is 1 to 999999." }
    } else {
        { ..save_prev(m), game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()} ${challenge_unit(m.game_level)}. Answer to commit it, or + / - to move it." }
    }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No job live. Type play to start the challenge, then answer <n>." }
    } else if guess < 1 or guess > 999999 {
        { ..m, ok: Bool.False, message: "Answer 1 to 999999: answer <n>, or + / - then answer. That try was not used." }
    } else {
        settle_answer(save_prev(m), guess)
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |m, guess| {
    level = m.game_level
    exact = challenge_answer(level)
    if guess == exact {
        award = 50 + 25 * level + 25 * (m.game_tries - 1) + 10 * m.game_streak - 15 * m.game_hints
        score = m.game_score + award
        if level >= 8 {
            { ..m, game_pick: guess, game_score: score, game_streak: m.game_streak + 1, game_status: 2, ok: Bool.True, message: "Exact - ${exact.to_str()} ${challenge_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear." }
        } else {
            next_level = level + 1
            { ..m, game_level: next_level, game_pick: 1, game_score: score, game_tries: 3, game_hints: 0, game_streak: m.game_streak + 1, ok: Bool.True, message: "Exact - ${exact.to_str()} ${challenge_unit(level)}! +${award.to_str()} points. Job ${next_level.to_str()}/8: ${challenge_prompt(next_level)}" }
        }
    } else {
        tries = m.game_tries - 1
        score = if m.game_score >= 10 { m.game_score - 10 } else { 0 }
        miss = if guess < exact { "Too low: ${guess.to_str()} ${challenge_unit(level)} falls short." } else { "Too high: ${guess.to_str()} ${challenge_unit(level)} overshoots." }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..m, game_pick: guess, game_score: score, game_tries: tries, ok: Bool.True, message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new number." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, game_pick: 1, game_score: score, game_tries: 3, game_hints: 0, game_streak: 0, game_lives: lives, ok: Bool.True, message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${challenge_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8: ${challenge_prompt(level)}" }
        } else {
            { ..m, game_pick: guess, game_score: score, game_tries: 0, game_streak: 0, game_lives: 0, game_status: 3, ok: Bool.True, message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${challenge_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear." }
        }
    }
}

## Suffix field order extends the lane-TY record: the first eight fields
## are unchanged, then the one-move undo state. Legacy 9-word records
## still restore (with no undo move).
challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_status.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_pick.to_str()} ${prev_flag}"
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
    prev_lives = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 11)) ?? 99 } else { 0 }
    prev_tries = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 12)) ?? 99 } else { 0 }
    prev_status = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 13)) ?? 99 } else { 0 }
    prev_hints = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 14)) ?? 99 } else { 0 }
    prev_streak = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 15)) ?? 99 } else { 0 }
    prev_pick = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 16)) ?? 0 } else { 1 }
    prev_flag = if List.len(words) == 18 { U64.from_str(Commands.arg(words, 17)) ?? 99 } else { 0 }
    live_ok = status != 1 or (lives >= 1 and tries >= 1)
    if (List.len(words) == 9 or List.len(words) == 18) and level >= 1 and level <= 8 and score <= 100000 and lives <= 3 and tries <= 3 and status >= 1 and status <= 3 and hints <= 3 and streak <= 8 and pick >= 1 and pick <= 999999 and live_ok and prev_level <= 8 and prev_score <= 100000 and prev_lives <= 3 and prev_tries <= 3 and prev_status <= 3 and prev_hints <= 3 and prev_streak <= 8 and prev_pick >= 1 and prev_pick <= 999999 and prev_flag <= 1 {
        restored = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, prev_level, prev_score, prev_lives, prev_tries, prev_status, prev_hints, prev_streak, prev_pick, has_prev: prev_flag == 1, ok: Bool.True, message: "" }
        { ..restored, message: challenge_score_text(restored) }
    } else {
        { ..m, ok: Bool.False, message: "Bad challenge state." }
    }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match Commands.arg(words, 0) {
    "play" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "start" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "next" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." } } else { challenge_start(model) }
    "again" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit." } } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "clue" => challenge_hint_cmd(model)
    "score" => { ..model, ok: Bool.True, message: challenge_score_text(model) }
    "quit" => challenge_quit(model)
    "stop" => challenge_quit(model)
    "undo" => if model.has_prev and model.game_status != 0 and List.len(words) == 1 { challenge_undo(model) } else { { ..model, ok: Bool.False, message: "Nothing to undo." } }
    "+" => challenge_adjust(model, 1, Bool.True)
    "more" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "less" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "guess" => challenge_guess(model, if List.len(words) >= 2 { U64.from_str(Commands.arg(words, 1)) ?? 0 } else { model.game_pick })
    "answer" => challenge_guess(model, if List.len(words) >= 2 { U64.from_str(Commands.arg(words, 1)) ?? 0 } else { model.game_pick })
    "enter" => challenge_guess(model, model.game_pick)
    "go" => challenge_guess(model, model.game_pick)
    "game" => challenge_restore_cmd(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and (U64.from_str(Commands.arg(words, 0)) ?? 0) >= 1 {
        challenge_guess(model, U64.from_str(Commands.arg(words, 0)) ?? 0)
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }
    } else {
        ## A successful calculation clears a finished campaign (accept
        ## resets the game fields); a refusal keeps the model as-is.
        apply_calc(model, words)
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))


## Challenge: a full winning campaign, a losing one, hint/next/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 250", "guess 15", "guess 75", "guess 21", "guess 2500", "guess 15999", "guess 50", "guess 82"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 250"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 250", "hint"])
    snapshot_body(restore_body(snapshot_body(mid))) == snapshot_body(mid) and restore_body(snapshot_body(mid)).game_status == 1 and restore_body(snapshot_body(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## Campaign oracles (lane UH): first-try awards 125+160+195+230+265+300+
## 335+370 = 1980; a miss costs 10 (floored at 0) and a try; each staged
## hint takes 15 off the award; undo takes back one move; the calculator
## pauses mid-job and clears a finished campaign; idle view/records carry
## no game rows.
expect {
    won = challenge_play(init(0), ["play", "answer 250", "answer 15", "answer 75", "answer 21", "answer 2500", "answer 15999", "answer 50", "answer 82"])
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and snapshot_body(restore_body(snapshot_body(won))) == snapshot_body(won)
        and update(won, 1, "pwm 1k 25 5").game_status == 0
        and !(Str.contains(view(example(init(0))), "[Play]"))
        and !(Str.contains(records(example(init(0))), "GOAL"))
}
expect {
    m1 = challenge_play(init(0), ["play", "answer 1"])
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "answer 250")
    hinted = challenge_play(init(0), ["play", "hint", "hint", "hint", "hint", "answer 250"])
    m1.game_tries == 2 and m1.game_score == 0 and m2.game_hints == 1
        and m3.game_hints == 0 and m3.game_tries == 2
        and m4.game_level == 2 and m4.game_score == 100
        and hinted.game_level == 2 and hinted.game_score == 80
        and !update(challenge_play(init(0), ["play"]), 1, "pwm 1k 25 5").ok
        and update(challenge_play(init(0), ["play"]), 1, "pwm 1k 25 5").game_status == 1
}
expect {
    m1 = challenge_play(init(0), ["play", "answer 1", "answer 1"])
    m2 = update(m1, 1, "answer 1")
    over = challenge_play(m2, List.repeat("answer 1", 6))
    m1.game_tries == 1 and Str.contains(view(m1), "DANGER: last try")
        and m2.game_lives == 2 and m2.game_tries == 3 and m2.game_status == 1
        and over.game_status == 3 and over.game_lives == 0
        and Str.contains(view(over), "GAME OVER")
        and update(over, 1, "next").game_status == 1
}
expect {
    picked = challenge_play(init(0), ["play", "+", "+", "-"])
    restored = restore_body(snapshot_body(picked))
    picked.game_pick == 2
        and snapshot_body(restored) == snapshot_body(picked)
        and update(restored, 1, "undo").game_pick == 3
        and challenge_play(init(0), ["play", "250"]).game_level == 2
        and challenge_play(init(0), ["play", "+", "answer"]).game_tries == 2
        and snapshot_body(challenge_play(picked, ["quit"])) == ""
        and Str.contains(update(picked, 1, "score").message, "Score: 0")
}
expect restore_body("pwm 1kHz 25% 5V") == example(init(0))
    and snapshot_body(restore_body("pwm 1kHz 25% 5V")) == "pwm 1kHz 25% 5V"
    and restore_body("game 2 125 3 3 1 0 1 1").game_level == 2
    and restore_body("game 1 0 3 0 1 0 0 1") == init(0)
