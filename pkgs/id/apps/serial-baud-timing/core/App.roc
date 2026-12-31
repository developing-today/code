import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText
import primitives.OptionalCap

## UART frame timing.
##
## One frame is one start bit, the data bits, at most one parity bit and
## the stop bits, so an 8N1 frame is ten bit times. Every figure below is
## integer arithmetic over that frame length: bits per second, whole bytes
## per second, hundredths of a microsecond per frame and hundredths of a
## second per megabyte. A clock and its oversampling divider, when given,
## produce the exact divider and the baud error that divider causes.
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

## Parity is stored as a code: 0 none, 1 even, 2 odd.
Model : {
    baud : U64,
    data : U64,
    parity : U64,
    stop : U64,
    clock : U64,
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
    game_bank : U64,
    game_campaign : U64,
    game_variant : U64,
    game_debt : U64,
}

title = "Serial Baud Timing"
app_id = "serial-baud-timing"
help = "Enter baud rate, data bits, parity (n, e or o) and stop bits, optionally a clock in hertz: uart 9600 8 n 1 16000000. Or type play for the 8-round guessing challenge."

## One MiB, the transfer size every plan below reports.
mib_bytes = 1048576

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), challenge_lines(model)), message: model.message, ok: model.ok }

## Buttons are state-aware and every label is the exact typed command:
## idle offers example/play, a live round offers the pick steps and
## guess (hint only while unused), a finished campaign offers next.
## The same commands work in the text box and the Quake terminal.
challenge_primary : Model -> Str
challenge_primary = |m| if m.game_status == 1 { "guess" } else if m.game_status == 2 or m.game_status == 3 { "next" } else { "example" }

challenge_actions : Model -> List({ id : Str, action : Str, label : Str })
challenge_actions = |m| if m.game_status == 1 {
    steps = [
        { id: "plus1", action: "+1", label: "+1" },
        { id: "plus10", action: "+10", label: "+10" },
        { id: "plus100", action: "+100", label: "+100" },
        { id: "plus1000", action: "+1000", label: "+1000" },
        { id: "plus10000", action: "+10000", label: "+10000" },
        { id: "minus1", action: "-1", label: "-1" },
        { id: "minus10", action: "-10", label: "-10" },
        { id: "minus100", action: "-100", label: "-100" },
        { id: "minus1000", action: "-1000", label: "-1000" },
        { id: "minus10000", action: "-10000", label: "-10000" },
    ]
    tail = if m.game_hints >= 1 {
        [
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "help", action: "help", label: "help" },
        ]
    } else {
        [
            { id: "hint", action: "hint", label: "hint" },
            { id: "score", action: "score", label: "score" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "help", action: "help", label: "help" },
        ]
    }
    List.concat(steps, tail)
} else if m.game_status == 2 or m.game_status == 3 {
    [
        { id: "example", action: "example", label: "example" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ]
} else {
    [
        { id: "play", action: "play", label: "play" },
        { id: "score", action: "score", label: "score" },
        { id: "help", action: "help", label: "help" },
    ]
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), challenge_primary(model), challenge_actions(model))

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## The seed picks the question variant (seed 0 is the legacy set);
## quit, reset and next advance it so a replay is never the same paper.
init : U64 -> Model
init = |seed| { baud: 0, data: 0, parity: 0, stop: 0, clock: 0, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_bank: 0, game_campaign: 1, game_variant: seed % 4, game_debt: 0 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    Reset => reset_model(model)
    _ => Commands.dispatch(model, raw, 160, "8N1 means eight data bits, no parity and one stop bit. Leave the clock out unless you want the divider and baud error. Challenge: play starts 8 rounds; guess <n> (or a bare number, or +1/+10/+100/+1000/+10000 and -steps then guess) answers, hint helps once a round for 15 hint debt repaid from awards, score shows standing, quit leaves, next banks a win into a harder campaign. The calculator figures are hidden while a round is live. ${help}", { reset: init, example, apply: challenge_route })
}

## Reset abandons any live round but preserves the setup: calculator
## plan, bank, campaign and hint debt all survive, a finished win is
## banked first, and the variant advances so reset cannot farm hints
## or replay the same questions.
reset_model : Model -> Model
reset_model = |m| {
    banked = if m.game_status == 2 { m.game_bank + m.game_score } else { m.game_bank }
    campaign = if m.game_status == 2 { challenge_next_campaign(m.game_campaign) } else { m.game_campaign }
    { ..m, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: challenge_tries_for(campaign), game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_bank: banked, game_campaign: campaign, game_variant: m.game_variant + 1, message: "Reset. Calculator plan, bank (${banked.to_str()}), campaign ${campaign.to_str()} and hint debt (${m.game_debt.to_str()}) kept; questions rotate to a new variant. Type play to start, or use the calculator." }
}

example : Model -> Model
example = |model| if model.game_status == 1 {
    { ..model, ok: Bool.False, message: "The calculator is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first." }
} else {
    apply_calc(model, ["uart", "9600", "8", "n", "1", "16000000"])
}

## Hundredths shown as a decimal with two places.
hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

## Signed hundredths shown with a sign and two places.
signed_hundredths : I64 -> Str
signed_hundredths = |n| {
    magnitude = hundredths(if n < 0.I64 { (0.I64 - n).to_u64_wrap() } else { n.to_u64_wrap() })
    if n < 0.I64 { "-${magnitude}" } else { "+${magnitude}" }
}

parity_code : Str -> U64
parity_code = |text| if text == "n" or text == "N" { 0 } else if text == "e" or text == "E" { 1 } else if text == "o" or text == "O" { 2 } else { 9 }

parity_name : U64 -> Str
parity_name = |code| if code == 1 { "even" } else if code == 2 { "odd" } else { "none" }

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    baud = (U64.from_str(Commands.arg(words, 1)) ?? 0)
    data = (U64.from_str(Commands.arg(words, 2)) ?? 0)
    parity = parity_code(Commands.arg(words, 3))
    stop = (U64.from_str(Commands.arg(words, 4)) ?? 0)
    clock = (U64.from_str(Commands.arg(words, 5)) ?? 0)
    words_len = List.len(words)
    if RocText.lowercase(Commands.arg(words, 0)) != "uart" or words_len < 5 or words_len > 6 {
        { ..model, ok: Bool.False, message: help }
    } else if baud < 1 or baud > 1000000000 {
        { ..model, ok: Bool.False, message: "Use a baud rate from 1 to 1000000000." }
    } else if data < 5 or data > 9 {
        { ..model, ok: Bool.False, message: "Use 5 to 9 data bits." }
    } else if parity == 9 {
        { ..model, ok: Bool.False, message: "Use parity n (none), e (even) or o (odd)." }
    } else if stop < 1 or stop > 2 {
        { ..model, ok: Bool.False, message: "Use one or two stop bits." }
    } else if words_len == 6 and (clock < 100000 or clock > 1000000000) {
        { ..model, ok: Bool.False, message: "Use a clock from 100000 to 1000000000 hertz, or leave it out." }
    } else {
        { baud, data, parity, stop, clock, ok: Bool.True, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_bank: model.game_bank, game_campaign: model.game_campaign, game_variant: model.game_variant, game_debt: model.game_debt, message: "One frame is one start bit, the data bits, the parity bit and the stop bits." }
    }
}

## Frame length in bit times: start, data, parity when present, stop.
frame_bits : Model -> U64
frame_bits = |m| 1 + m.data + (if m.parity == 0 { 0 } else { 1 }) + m.stop

## Hundredths of a microsecond per frame, rounded half up.
frame_micros : Model -> U64
frame_micros = |m| (frame_bits(m) * 100000000 + m.baud / 2) / m.baud

## Whole bytes per second; a partial byte at the end of a second is not sent.
throughput : Model -> U64
throughput = |m| m.baud / frame_bits(m)

## Hundredths of a second for one MiB, rounded half up.
mib_seconds : Model -> U64
mib_seconds = |m| (mib_bytes * frame_bits(m) * 100 + m.baud / 2) / m.baud

## Nearest oversampling divider, and the baud error it causes in hundredths
## of a percent. The divider is clock / (16 * baud), rounded to the nearest
## whole count no lower than one.
divider : Model -> U64
divider = |m| {
    step = m.baud * 16
    count = (m.clock + step / 2) / step
    if count < 1 { 1 } else { count }
}

## Signed baud error in hundredths of a percent, from the exact rational
## (clock / (16 * count) - baud) / baud, rounded half up away from zero.
baud_error : Model -> I64
baud_error = |m| {
    denom = m.baud * 16 * divider(m)
    if m.clock >= denom {
        up = (m.clock - denom) * 10000
        ((up + denom / 2) / denom).to_i64_wrap()
    } else {
        down = (denom - m.clock) * 10000
        0.I64 - ((down + denom / 2) / denom).to_i64_wrap()
    }
}

lines : Model -> List(Str)
lines = |m| {
    if m.game_status == 1 {
        ## The plan's figures are an answer oracle mid-round (throughput
        ## and divider are rounds in their own right), so they are
        ## masked while a round is live and return when it ends.
        ["Calculator paused: figures hidden while round ${m.game_level.to_str()}/8 is live."]
    } else if !m.ok {
        []
    } else if m.baud == 0 {
        []
    } else {
        base = [
            "Frame: ${frame_bits(m).to_str()} bits, ${parity_name(m.parity)} parity",
            "Frame time: ${hundredths(frame_micros(m))} us",
            "Throughput: ${throughput(m).to_str()} bytes/s",
            "1 MiB: ${hundredths(mib_seconds(m))} s",
        ]
        if m.clock == 0 {
            base
        } else {
            List.concat(base, [
                "Divider: ${divider(m).to_str()}",
                "Baud error: ${signed_hundredths(baud_error(m))}%",
            ])
        }
    }
}

snapshot : Model -> Str
snapshot = |m| {
    base = if m.baud == 0 { "" } else {
        "uart ${m.baud.to_str()} ${m.data.to_str()} ${parity_shorthand(m.parity)} ${m.stop.to_str()}${if m.clock == 0 { "" } else { " ${m.clock.to_str()}" }}"
    }
    suffix = challenge_suffix(m)
    if suffix == "" { base } else if base == "" { Str.drop_prefix(suffix, "; ") } else { "${base}${suffix}" }
}

parity_shorthand : U64 -> Str
parity_shorthand = |code| if code == 1 { "e" } else if code == 2 { "o" } else { "n" }

restore : Str -> Model
restore = |text| {
    if Str.contains(text, "; game ") or Str.starts_with(text, "game ") {
        replayed = List.fold(Str.split_on(text, "; "), init(0), |m, c| if !m.ok {
            m
        } else if Str.starts_with(c, "game ") {
            challenge_restore_cmd(m, Str.split_on(c, " "))
        } else {
            update(m, 1, c)
        })
        if replayed.ok and snapshot(replayed) == text { replayed } else { init(0) }
    } else if Str.starts_with(text, "uart ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracle: every figure is hand-computed from the frame length.
##
## 9600 8N1 is ten bit times, so one frame is 10 / 9600 s = 1041.67 us,
## 9600 / 10 = 960 whole bytes a second, and one MiB
## (1,048,576 bytes x 10 bits = 10,485,760 bits) is 1092.27 s.
## A 16 MHz clock at 9600 baud oversamples sixteen times: 16,000,000 /
## 153,600 = 104.17, so the nearest divider is 104. That gives
## 16,000,000 / 1664 = 9615.38 bits/s, which is 0.16% fast.
expect lines(example(init(0))) == [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 104",
    "Baud error: +0.16%",
]
## 115200 8E2 is twelve bit times: 104.17 us a frame, 9600 bytes a second,
## and one MiB (12,582,912 bits) in 109.23 s.
expect lines(restore("uart 115200 8 e 2")) == [
    "Frame: 12 bits, even parity",
    "Frame time: 104.17 us",
    "Throughput: 9600 bytes/s",
    "1 MiB: 109.23 s",
]
## A divider that lands exactly has no baud error: 1,536,000 / 153,600 = 10.
expect lines(restore("uart 9600 8 n 1 1536000")) == [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 10",
    "Baud error: +0.00%",
]
## A divider rounded up is slow: 9600 baud needs 153,600 Hz, so a 1 MHz
## clock takes divider 7 (1,075,200 Hz) and falls 6.99% short.
expect lines(restore("uart 9600 8 n 1 1000000")) == [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 7",
    "Baud error: -6.99%",
]
## 7O1 is ten bit times too, and 1 baud is one frame a second times ten bits.
expect lines(restore("uart 1 7 o 1")) == [
    "Frame: 10 bits, odd parity",
    "Frame time: 10000000.00 us",
    "Throughput: 0 bytes/s",
    "1 MiB: 10485760.00 s",
]
expect !restore("uart 0 8 n 1").ok
expect !restore("uart 9600 4 n 1").ok
expect !restore("uart 9600 10 n 1").ok
expect !restore("uart 9600 8 x 1").ok
expect !restore("uart 9600 8 n 0").ok
expect !restore("uart 9600 8 n 3").ok
expect !restore("uart 9600 8 n").ok
expect !restore("uart 9600 8 n 1 16000000 2").ok
expect !restore("uart 9600 8 n 1 1000").ok
expect !update(init(0), 1, "paint 9600 8 n 1").ok
## A foreign snapshot restores a fresh empty plan rather than a wrong one.
expect snapshot(restore("paint 9600 8 n 1")) == ""
expect snapshot(example(init(0))) == "uart 9600 8 n 1 16000000"
expect restore(snapshot(example(init(0)))) == example(init(0))
## Reset preserves the calculator plan and rotates the variant.
expect snapshot(update(example(init(0)), 1, "reset")) == "uart 9600 8 n 1 16000000; game 0 0 3 3 0 0 0 1 0 1 1 0"
expect Str.contains(view(example(init(0))), "Serial Baud Timing")
expect Str.contains(stdio_view(example(init(0))), "Frame time: 1041.67 us")

## --- Challenge mode (lane TY, tranche CV) ----------------------------------
## Eight escalating rounds over the calculator's own maths. Guess the exact
## whole-number answer: three tries a round, three lives a campaign, one
## hint a round shaves the award, streaks raise it. Winning banks the
## score and the next campaign allows fewer tries for a bigger award.
## Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator pauses while
## a round is live; quit leaves, keeping the bank and campaign.
## Four question variants; variant 0 (seed 0) is the legacy paper.
## Every answer is the calculator's own integer maths over the frame:
## throughput is baud / frame bits (whole bytes), frame time rounds
## frame bits / baud to whole microseconds, the divider is the nearest
## clock / (16 x baud), and the MiB time rounds 1048576 x frame bits
## / baud. Hints give the formula only, never the figure.
pick4 : U64, U64, U64, U64, U64 -> U64
pick4 = |v, a, b, c, d| if v == 0 { a } else if v == 1 { b } else if v == 2 { c } else { d }

pick4_str : U64, Str, Str, Str, Str -> Str
pick4_str = |v, a, b, c, d| if v == 0 { a } else if v == 1 { b } else if v == 2 { c } else { d }

challenge_prompt : U64, U64 -> Str
challenge_prompt = |level, variant| {
    v = variant % 4
    if level == 1 {
        pick4_str(v, "9600 baud 8N1: whole bytes per second?", "19200 baud 8N1: whole bytes per second?", "38400 baud 8N1: whole bytes per second?", "57600 baud 8N1: whole bytes per second?")
    } else if level == 2 {
        pick4_str(v, "8E2 frame: how many bit times per frame?", "8N2 frame: how many bit times per frame?", "7E2 frame: how many bit times per frame?", "5N2 frame: how many bit times per frame?")
    } else if level == 3 {
        pick4_str(v, "115200 baud 8N1: whole bytes per second?", "57600 baud 8E1: whole bytes per second?", "38400 baud 8N2: whole bytes per second?", "230400 baud 8N1: whole bytes per second?")
    } else if level == 4 {
        pick4_str(v, "9600 baud 8N1: frame time in whole microseconds, rounded?", "19200 baud 8N1: frame time in whole microseconds, rounded?", "9600 baud 8E1: frame time in whole microseconds, rounded?", "115200 baud 8N1: frame time in whole microseconds, rounded?")
    } else if level == 5 {
        pick4_str(v, "16 MHz clock, 9600 baud, 16x oversampling: nearest divider?", "16 MHz clock, 115200 baud, 16x oversampling: nearest divider?", "8 MHz clock, 9600 baud, 16x oversampling: nearest divider?", "20 MHz clock, 57600 baud, 16x oversampling: nearest divider?")
    } else if level == 6 {
        pick4_str(v, "57600 baud 7E1: whole bytes per second?", "28800 baud 8N1: whole bytes per second?", "14400 baud 7E1: whole bytes per second?", "115200 baud 8E1: whole bytes per second?")
    } else if level == 7 {
        pick4_str(v, "115200 baud 8N1: seconds for 1 MiB, rounded whole?", "9600 baud 8N1: seconds for 1 MiB, rounded whole?", "57600 baud 8N1: seconds for 1 MiB, rounded whole?", "230400 baud 8N1: seconds for 1 MiB, rounded whole?")
    } else if level == 8 {
        pick4_str(v, "250000 baud 8N2: whole bytes per second?", "500000 baud 8N1: whole bytes per second?", "125000 baud 8E1: whole bytes per second?", "1000000 baud 8N2: whole bytes per second?")
    } else {
        "No round."
    }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |level, variant| {
    v = variant % 4
    if level == 1 {
        pick4(v, 960, 1920, 3840, 5760)
    } else if level == 2 {
        pick4(v, 12, 11, 11, 8)
    } else if level == 3 {
        pick4(v, 11520, 5236, 3490, 23040)
    } else if level == 4 {
        pick4(v, 1042, 521, 1146, 87)
    } else if level == 5 {
        pick4(v, 104, 9, 52, 22)
    } else if level == 6 {
        pick4(v, 5760, 2880, 1440, 10472)
    } else if level == 7 {
        pick4(v, 91, 1092, 182, 46)
    } else if level == 8 {
        pick4(v, 22727, 50000, 11363, 90909)
    } else {
        0
    }
}

challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "Frame is 10 bits; baud / 10." } else if level == 2 { "Start bit + data bits + parity bit if any + stop bits." } else if level == 3 { "Baud / frame bits, whole bytes only." } else if level == 4 { "Frame bits / baud, in microseconds, rounded whole." } else if level == 5 { "Clock / (16 x baud), nearest whole divider." } else if level == 6 { "Baud / frame bits, whole bytes only." } else if level == 7 { "1048576 bytes x frame bits / baud, rounded whole." } else if level == 8 { "Baud / frame bits, whole bytes only." } else { "No hint." }

## Reachable score bounds for the rounds completed so far, used to
## grade a finish and to reject forged snapshots. A round awards
## 60 + 20 x tries left + 10 x level + 25 x streak + 50 x (campaign
## - 1); the maximum takes every try and a full streak, the minimum
## gross takes the last try with no streak, before hint debt.
challenge_max_score : U64, U64 -> U64
challenge_max_score = |completed, campaign| if completed == 0 {
    0
} else {
    challenge_max_score(completed - 1, campaign) + 60 + 20 * challenge_tries_for(campaign) + 10 * completed + 25 * (completed - 1) + 50 * (campaign - 1)
}

challenge_min_gross : U64, U64 -> U64
challenge_min_gross = |completed, campaign| if completed == 0 {
    0
} else {
    challenge_min_gross(completed - 1, campaign) + 60 + 20 + 10 * completed + 50 * (campaign - 1)
}

## S-F grade against the campaign's perfect score: S at 90% or more,
## then A/B/C/D at 75/60/45/30%, F below that (a first-round loss).
challenge_grade : Model -> Str
challenge_grade = |m| {
    perfect = challenge_max_score(8, m.game_campaign)
    if m.game_score * 100 >= 90 * perfect { "S" } else if m.game_score * 100 >= 75 * perfect { "A" } else if m.game_score * 100 >= 60 * perfect { "B" } else if m.game_score * 100 >= 45 * perfect { "C" } else if m.game_score * 100 >= 30 * perfect { "D" } else { "F" }
}

## Tries a round shrink as campaigns escalate: 3, then 2, then 1.
challenge_tries_for : U64 -> U64
challenge_tries_for = |campaign| if campaign <= 1 { 3 } else if campaign == 2 { 2 } else { 1 }

challenge_next_campaign : U64 -> U64
challenge_next_campaign = |campaign| if campaign >= 9 { 9 } else { campaign + 1 }

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Bank: ${m.game_bank.to_str()}  Campaign: ${m.game_campaign.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Hint debt: ${m.game_debt.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()} (bank: ${m.game_bank.to_str()}) Grade: ${challenge_grade(m)}. Type next to bank it and start campaign ${challenge_next_campaign(m.game_campaign).to_str()} with ${challenge_tries_for(challenge_next_campaign(m.game_campaign)).to_str()} tries a round."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()} (bank: ${m.game_bank.to_str()}) Grade: ${challenge_grade(m)}. Type next to retry campaign ${m.game_campaign.to_str()}."
} else if m.game_bank > 0 or m.game_campaign > 1 or m.game_debt > 0 {
    "No game running. Bank: ${m.game_bank.to_str()}. Hint debt: ${m.game_debt.to_str()}. Type play to start campaign ${m.game_campaign.to_str()} (${challenge_tries_for(m.game_campaign).to_str()} tries a round)."
} else {
    "No game running. Type play to start the 8-round challenge."
}

## The declared button row, mirroring challenge_actions: labels are
## the exact typed commands for the current state.
challenge_buttons : Model -> Str
challenge_buttons = |m| if m.game_status == 1 {
    if m.game_hints >= 1 {
        "Buttons: [guess] [+1] [+10] [+100] [+1000] [+10000] [-1] [-10] [-100] [-1000] [-10000] [score] [quit] [help]"
    } else {
        "Buttons: [guess] [+1] [+10] [+100] [+1000] [+10000] [-1] [-10] [-100] [-1000] [-10000] [hint] [score] [quit] [help]"
    }
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [next] [example] [score] [quit] [help]"
} else {
    "Buttons: [example] [play] [score] [help]"
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    [
        "GOAL: type play, clear 8 rounds by guessing exact answers.",
        "hint helps once a round (15 hint debt); next banks a win, harder each time.",
        challenge_score_text(m),
        challenge_buttons(m),
    ]
} else if m.game_status == 1 {
    danger = if m.game_tries == 1 and m.game_lives == 1 {
        ["DANGER: last try and last life - a wrong guess ends the game!"]
    } else if m.game_tries == 1 {
        ["DANGER: last try this round - a wrong guess costs a life!"]
    } else if m.game_lives == 1 {
        ["DANGER: last life - failing this round ends the game!"]
    } else {
        []
    }
    List.concat([
        "GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level, m.game_variant)}",
        challenge_score_text(m),
        "guess <n>, a bare number, or +1/+10/+100/+1000/+10000 (and -steps) then guess commits the pick.",
    ], List.concat(danger, [challenge_buttons(m)]))
} else {
    [challenge_score_text(m), challenge_buttons(m)]
}

## Start (or restart) the current campaign, preserving the calculator
## plan, the bank and the campaign difficulty.
challenge_start : Model -> Model
challenge_start = |m| {
    tries = challenge_tries_for(m.game_campaign)
    { ..m, game_level: 1, game_score: 0, game_lives: 3, game_tries: tries, game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Campaign ${m.game_campaign.to_str()} (bank: ${m.game_bank.to_str()}), ${tries.to_str()} tries a round. Round 1/8: ${challenge_prompt(1, m.game_variant)} Guess the exact whole number." }
}

## next/play/again after a win banks the score and escalates; after a
## loss it retries the same campaign with the bank intact. Either way
## the variant advances (quit/reset already advanced it for a fresh
## play), and hint debt carries into the new campaign.
challenge_next : Model -> Model
challenge_next = |m| if m.game_status == 2 {
    challenge_start({ ..m, game_bank: m.game_bank + m.game_score, game_campaign: challenge_next_campaign(m.game_campaign), game_variant: m.game_variant + 1 })
} else if m.game_status == 3 {
    challenge_start({ ..m, game_variant: m.game_variant + 1 })
} else {
    challenge_start(m)
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    banked = if m.game_status == 2 { m.game_bank + m.game_score } else { m.game_bank }
    campaign = if m.game_status == 2 { challenge_next_campaign(m.game_campaign) } else { m.game_campaign }
    { ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: challenge_tries_for(campaign), game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_bank: banked, game_campaign: campaign, game_variant: m.game_variant + 1, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Bank: ${banked.to_str()}, campaign ${campaign.to_str()} and hint debt ${m.game_debt.to_str()} kept; questions rotate. Type play to start again, or use the calculator." }
}

## One hint a round, charged as 15 hint debt (capped at 120) that is
## repaid out of future awards and survives failing the round, quit,
## reset and retry - so a hint is never free, even when abandoned.
challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 1 {
    { ..m, ok: Bool.False, message: "Hint already used this round: ${challenge_hint(m.game_level)} No extra charge." }
} else if m.game_debt >= 120 {
    { ..m, ok: Bool.False, message: "Hint debt is at the 120 cap - win a round to repay some before another hint." }
} else {
    debt = m.game_debt + 15
    { ..m, game_hints: m.game_hints + 1, game_debt: debt, ok: Bool.True, message: "Hint (15 hint debt, ${debt.to_str()} owed; repaid from awards, survives quit/reset/retry): ${challenge_hint(m.game_level)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up {
        if m.game_pick + step > 1000000 { 1000000 } else { m.game_pick + step }
    } else if m.game_pick > step {
        m.game_pick - step
    } else {
        1
    }
    note = if up and pick == m.game_pick {
        " Pick is already at the 1000000 cap."
    } else if !up and pick == m.game_pick {
        " Pick is already at the lowest value."
    } else {
        ""
    }
    { ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}.${note} Type guess to commit it, or + / - to move it." }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess < 1 or guess > 1000000 {
        { ..m, ok: Bool.False, message: "Guess a whole number from 1 to 1000000 - no try used." }
    } else if guess == challenge_answer(m.game_level, m.game_variant) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 50 * (m.game_campaign - 1)
        repaid = if award < m.game_debt { award } else { m.game_debt }
        paid = award - repaid
        debt = m.game_debt - repaid
        debt_note = if repaid > 0 { " (${repaid.to_str()} repaid hint debt, ${debt.to_str()} still owed)" } else { "" }
        score = m.game_score + paid
        if m.game_level >= 8 {
            won = { ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, game_debt: debt, ok: Bool.True, message: "" }
            { ..won, message: "Correct! +${paid.to_str()} points${debt_note}. YOU WIN! Final score: ${score.to_str()} (bank: ${m.game_bank.to_str()}) Grade: ${challenge_grade(won)}. Type next to bank it and start campaign ${challenge_next_campaign(m.game_campaign).to_str()}." }
        } else {
            next_level = m.game_level + 1
            { ..m, game_level: next_level, game_score: score, game_tries: challenge_tries_for(m.game_campaign), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, game_debt: debt, ok: Bool.True, message: "Correct! +${paid.to_str()} points${debt_note}. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level, m.game_variant)}" }
        }
    } else {
        answer = challenge_answer(m.game_level, m.game_variant)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, game_tries: tries, game_streak: 0, game_pick: guess, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, game_lives: lives, game_tries: challenge_tries_for(m.game_campaign), game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. ${lives.to_str()} lives left; same round again: ${challenge_prompt(m.game_level, m.game_variant)}" }
        } else {
            lost = { ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True, message: "" }
            { ..lost, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()} (bank: ${m.game_bank.to_str()}) Grade: ${challenge_grade(lost)}. Type next to retry campaign ${m.game_campaign.to_str()}." }
        }
    }
}

## A guess word must be a whole number in range; anything else is refused
## without burning a try. No word commits the pick.
challenge_guess_cmd : Model, List(Str) -> Model
challenge_guess_cmd = |m, words| if List.len(words) == 1 {
    challenge_guess(m, m.game_pick)
} else if List.len(words) == 2 {
    match U64.from_str(Commands.arg(words, 1)) {
        Ok(n) => challenge_guess(m, n)
        Err(_) => { ..m, ok: Bool.False, message: "Guess a whole number from 1 to 1000000, like guess 42 - no try used." }
    }
} else {
    { ..m, ok: Bool.False, message: "Use guess <n> with one whole number - no try used." }
}

## Snapshot suffix. Bank/campaign are appended only when not the
## fresh 0/1, and variant/debt only when nonzero, so snapshots written
## before banking (nine words) or before variants (eleven words) keep
## their exact text; an idle banked/rotated/indebted state still
## saves (status 0).
challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 and m.game_bank == 0 and m.game_campaign <= 1 and m.game_variant == 0 and m.game_debt == 0 {
    ""
} else {
    extra = if m.game_variant != 0 or m.game_debt != 0 {
        " ${m.game_bank.to_str()} ${m.game_campaign.to_str()} ${m.game_variant.to_str()} ${m.game_debt.to_str()}"
    } else if m.game_bank == 0 and m.game_campaign <= 1 {
        ""
    } else {
        " ${m.game_bank.to_str()} ${m.game_campaign.to_str()}"
    }
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()}${extra}"
}

## Restore-only: typed `game ...` is refused in the route, so a player
## cannot forge a win; restore replays the segment through here.
## Legacy nine- and eleven-word lines restore exactly. Reachable-state
## bounds reject the rest: score between the minimum gross for the
## rounds completed (less the most hint debt that could have been
## repaid: 120 carried in plus 15 a hint over completed rounds, two
## failed attempts and the live one) and the perfect score for those
## rounds, at most one hint, streak no longer than the rounds
## completed (and zero after a wrong guess this round), debt a
## multiple of 15 up to the 120 cap, no win before round 8, no loss
## with lives left, no live round with no tries.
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
    bank = if List.len(words) >= 11 { U64.from_str(Commands.arg(words, 9)) ?? 9999999 } else { 0 }
    campaign = if List.len(words) >= 11 { U64.from_str(Commands.arg(words, 10)) ?? 99 } else { 1 }
    variant = if List.len(words) == 13 { U64.from_str(Commands.arg(words, 11)) ?? 9999999 } else { 0 }
    debt = if List.len(words) == 13 { U64.from_str(Commands.arg(words, 12)) ?? 999 } else { 0 }
    max_tries = challenge_tries_for(campaign)
    completed = if status == 2 { 8 } else if level >= 1 and level <= 8 { level - 1 } else { 0 }
    gross_min = challenge_min_gross(completed, campaign)
    repayable = 120 + 15 * (completed + 3)
    score_min = if gross_min > repayable { gross_min - repayable } else { 0 }
    shape_ok = (List.len(words) == 9 or List.len(words) == 11 or List.len(words) == 13) and campaign >= 1 and campaign <= 9 and score >= score_min and score <= challenge_max_score(completed, campaign) and hints <= 1 and streak <= 8 and pick >= 1 and pick <= 1000000 and bank <= 1000000 and variant <= 1000000 and debt <= 120 and debt % 15 == 0
    state_ok = if status == 0 {
        level == 0 and score == 0 and lives == 3 and tries == max_tries and hints == 0 and streak == 0 and pick == 1 and (bank > 0 or campaign > 1 or variant > 0 or debt > 0)
    } else if status == 1 {
        level >= 1 and level <= 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= max_tries and streak <= level - 1 and (tries == max_tries or streak == 0)
    } else if status == 2 {
        level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= max_tries and streak >= 1 and (tries == max_tries or streak == 1)
    } else if status == 3 {
        level >= 1 and level <= 8 and lives == 0 and tries == 0 and streak == 0
    } else {
        Bool.False
    }
    if shape_ok and state_ok {
        restored = { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, game_bank: bank, game_campaign: campaign, game_variant: variant, game_debt: debt, ok: Bool.True, message: "" }
        { ..restored, message: challenge_score_text(restored) }
    } else {
        { ..m, ok: Bool.False, message: "Bad challenge state." }
    }
}

## One-word commands refuse extra words instead of silently acting.
challenge_one : Model, List(Str), (Model -> Model) -> Model
challenge_one = |m, words, act| if List.len(words) == 1 {
    act(m)
} else {
    { ..m, ok: Bool.False, message: "Use ${Commands.arg(words, 0)} on its own, with no extra words." }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match RocText.lowercase(Commands.arg(words, 0)) {
    "play" => challenge_one(model, words, |m| if m.game_status == 1 { { ..m, ok: Bool.False, message: "Finish round ${m.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_next(m) })
    "start" => challenge_one(model, words, |m| if m.game_status == 1 { { ..m, ok: Bool.False, message: "Finish round ${m.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_next(m) })
    "next" => challenge_one(model, words, |m| if m.game_status == 1 { { ..m, ok: Bool.False, message: "Finish round ${m.game_level.to_str()}/8 first: guess, hint, or quit. Next banks a win or retries after a loss." } } else { challenge_next(m) })
    "again" => challenge_one(model, words, |m| if m.game_status == 1 { { ..m, ok: Bool.False, message: "Finish round ${m.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_next(m) })
    "hint" => challenge_one(model, words, challenge_hint_cmd)
    "clue" => challenge_one(model, words, challenge_hint_cmd)
    "score" => challenge_one(model, words, |m| { ..m, ok: Bool.True, message: challenge_score_text(m) })
    "quit" => challenge_one(model, words, challenge_quit)
    "stop" => challenge_one(model, words, challenge_quit)
    "+" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.True))
    "+1" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.True))
    "+10" => challenge_one(model, words, |m| challenge_adjust(m, 10, Bool.True))
    "+100" => challenge_one(model, words, |m| challenge_adjust(m, 100, Bool.True))
    "+1000" => challenge_one(model, words, |m| challenge_adjust(m, 1000, Bool.True))
    "+10000" => challenge_one(model, words, |m| challenge_adjust(m, 10000, Bool.True))
    "more" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.True))
    "up" => challenge_one(model, words, |m| challenge_adjust(m, 10, Bool.True))
    "-" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.False))
    "-1" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.False))
    "-10" => challenge_one(model, words, |m| challenge_adjust(m, 10, Bool.False))
    "-100" => challenge_one(model, words, |m| challenge_adjust(m, 100, Bool.False))
    "-1000" => challenge_one(model, words, |m| challenge_adjust(m, 1000, Bool.False))
    "-10000" => challenge_one(model, words, |m| challenge_adjust(m, 10000, Bool.False))
    "less" => challenge_one(model, words, |m| challenge_adjust(m, 1, Bool.False))
    "down" => challenge_one(model, words, |m| challenge_adjust(m, 10, Bool.False))
    "guess" => challenge_guess_cmd(model, words)
    "answer" => challenge_guess_cmd(model, words)
    "enter" => challenge_one(model, words, |m| challenge_guess(m, m.game_pick))
    "go" => challenge_one(model, words, |m| challenge_guess(m, m.game_pick))
    "game" => { ..model, ok: Bool.False, message: "That is a saved-game line, not a command. Type play, guess, hint, score, next, or quit." }
    "reset" => challenge_one(model, words, reset_model)
    "example" => challenge_one(model, words, example)
    "help" => challenge_one(model, words, |m| { ..m, ok: Bool.True, message: help })
    _ => if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "Type a command: uart ..., example, play, or help." }
    } else if List.len(words) == 1 and (match U64.from_str(Commands.arg(words, 0)) { Ok(_) => Bool.True, Err(_) => Bool.False }) {
        if model.game_status == 1 {
            challenge_guess(model, U64.from_str(Commands.arg(words, 0)) ?? 0)
        } else {
            { ..model, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess that number." }
        }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during round ${model.game_level.to_str()}/8 - guess, hint, score, or quit first." }
    } else {
        apply_calc(model, words)
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))


## Challenge: a full winning campaign, a losing one, hint/next/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 960", "guess 12", "guess 11520", "guess 1042", "guess 104", "guess 5760", "guess 91", "guess 22727"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 960"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 960", "hint"])
    snapshot(restore(snapshot(mid))) == snapshot(mid) and restore(snapshot(mid)).game_status == 1 and restore(snapshot(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## Regression: invalid guesses and extra words never burn a try or act.
expect {
    m = challenge_play(init(0), ["play", "guess abc", "guess 0", "guess 1000001", "guess 960 extra", "hint extra", "quit now"])
    m.game_status == 1 and m.game_tries == 3 and m.game_lives == 3 and !m.ok
}
expect !update(init(0), 1, "960").ok and update(init(0), 1, "960").game_status == 0
expect challenge_play(init(0), ["play", "0"]).game_tries == 3
expect !update(init(0), 1, "").ok
## Regression: a typed saved-game line cannot forge a win, live or idle.
expect {
    forged = update(init(0), 1, "game 8 100000 3 3 2 0 8 1")
    live = challenge_play(init(0), ["play", "game 8 100000 3 3 2 0 8 1"])
    !forged.ok and forged.game_status == 0 and live.game_status == 1 and live.game_level == 1
}
## Regression: example cannot bypass a live round or wipe a finished one.
expect {
    live = challenge_play(init(0), ["play", "example"])
    won = challenge_play(challenge_play(init(0), ["play", "guess 960", "guess 12", "guess 11520", "guess 1042", "guess 104", "guess 5760", "guess 91", "guess 22727"]), ["example"])
    !live.ok and live.game_status == 1 and live.baud == 0 and won.game_status == 2 and won.baud == 9600
}
## Regression: one hint a round, charged once; a wrong guess ends a streak.
expect {
    hinted = challenge_play(init(0), ["play", "hint", "hint"])
    scored = challenge_play(hinted, ["guess 960"])
    streak = challenge_play(init(0), ["play", "guess 960", "guess 1"])
    hinted.game_hints == 1 and !hinted.ok and scored.game_score == 115 and streak.game_streak == 0 and streak.game_tries == 2
}
## Regression: the pick caps at the snapshot limit and round-trips.
expect {
    capped = challenge_play(init(0), ["play", "guess 1000000", "+"])
    capped.game_pick == 1000000 and capped.game_tries == 2 and snapshot(restore(snapshot(capped))) == snapshot(capped)
}
## DANGER wording matches what a wrong guess actually costs.
expect {
    last_life = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 6)))
    last_life.game_lives == 1 and last_life.game_tries == 3 and Str.contains(view(last_life), "DANGER: last life - failing this round")
}
## Legacy snapshots restore exactly; impossible states restore fresh.
expect snapshot(restore("uart 9600 8 n 1; game 2 130 3 3 1 1 1 1")) == "uart 9600 8 n 1; game 2 130 3 3 1 1 1 1"
expect snapshot(restore("game 8 2020 3 3 2 0 8 1")) == "game 8 2020 3 3 2 0 8 1"
expect snapshot(restore("game 1 0 3 3 2 0 1 1")) == ""
expect snapshot(restore("game 1 0 3 0 1 0 0 1")) == ""
expect snapshot(restore("game 3 100 2 0 3 0 0 1")) == ""
## Win to completion, then next banks 2020 and escalates to 2 tries;
## the calculator plan survives the restart. Perfect-run awards, with
## 3 tries, campaign 1 and streak = level - 1: 130, 165, 200, 235, 270,
## 305, 340, 375, totalling 2020.
expect {
    won = challenge_play(update(init(0), 1, "uart 115200 8 n 1"), ["play", "guess 960", "guess 12", "guess 11520", "guess 1042", "guess 104", "guess 5760", "guess 91", "guess 22727"])
    harder = challenge_play(won, ["next"])
    won.game_status == 2 and won.game_score == 2020 and harder.game_status == 1 and harder.game_bank == 2020 and harder.game_campaign == 2 and harder.game_tries == 2 and harder.baud == 115200 and snapshot(restore(snapshot(harder))) == snapshot(harder)
}
## Lose to completion, then next retries the same campaign.
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = challenge_play(lost, ["next"])
    lost.game_status == 3 and lost.game_lives == 0 and retry.game_status == 1 and retry.game_campaign == 1 and retry.game_bank == 0 and retry.game_tries == 3 and retry.game_lives == 3
}
## Quitting after a win banks it; the idle banked state round-trips and
## play resumes at the harder campaign.
expect {
    idle = challenge_play(challenge_play(init(0), ["play", "guess 960", "guess 12", "guess 11520", "guess 1042", "guess 104", "guess 5760", "guess 91", "guess 22727"]), ["quit"])
    resumed = challenge_play(idle, ["play"])
    idle.game_status == 0 and idle.game_bank == 2020 and idle.game_campaign == 2 and snapshot(restore(snapshot(idle))) == snapshot(idle) and resumed.game_campaign == 2 and resumed.game_tries == 2
}

## Seed variants: seed 1/2 ask different first rounds, seed 4 wraps to
## the legacy paper; next after a win rotates the variant too.
expect {
    v1 = challenge_play(init(1), ["play", "guess 1920"])
    v2 = challenge_play(init(2), ["play", "guess 3840"])
    v4 = challenge_play(init(4), ["play", "guess 960"])
    v1.game_level == 2 and v2.game_level == 2 and v4.game_level == 2 and Str.contains(challenge_play(init(1), ["play"]).message, "19200 baud")
}
expect {
    won = challenge_play(init(0), ["play", "guess 960", "guess 12", "guess 11520", "guess 1042", "guess 104", "guess 5760", "guess 91", "guess 22727"])
    harder = challenge_play(won, ["next"])
    harder.game_variant == 1 and Str.contains(harder.message, "19200 baud") and Str.contains(won.message, "Grade: S")
}
## Hint debt survives quit (and the variant rotates, so the hinted
## paper is gone) and survives failing the round; awards repay it.
expect {
    quit = challenge_play(init(0), ["play", "hint", "quit", "play"])
    repaid = challenge_play(quit, ["guess 1920"])
    failed = challenge_play(init(0), ["play", "hint", "guess 999999", "guess 999999", "guess 999999"])
    scored = challenge_play(failed, ["guess 960"])
    quit.game_debt == 15 and quit.game_variant == 1 and repaid.game_score == 115 and repaid.game_debt == 0 and failed.game_lives == 2 and failed.game_debt == 15 and scored.game_score == 115 and scored.game_debt == 0
}
## Reset mid-round preserves plan and debt, rotates the variant, and
## the resulting idle state round-trips through a snapshot.
expect {
    reset = challenge_play(example(init(0)), ["play", "hint", "reset"])
    reset.game_status == 0 and reset.baud == 9600 and reset.game_debt == 15 and reset.game_variant == 1 and snapshot(restore(snapshot(reset))) == snapshot(reset)
}
## The calculator oracle is masked while a round is live and returns
## after quit; junk mid-round is a notice with zero state change.
expect {
    live = challenge_play(example(init(0)), ["play"])
    junk = challenge_play(live, ["florp zorp"])
    calc = challenge_play(live, ["uart 115200 8 n 1"])
    left = challenge_play(live, ["quit"])
    Str.contains(view(live), "figures hidden") and !Str.contains(view(live), "Throughput: 960") and !junk.ok and snapshot(junk) == snapshot(live) and !calc.ok and snapshot(calc) == snapshot(live) and Str.contains(view(left), "Throughput: 960")
}
## Declared Buttons rows are state-aware verbatim commands; the hint
## button disappears once the round's hint is spent.
expect {
    idle = view(init(0))
    live = view(challenge_play(init(0), ["play"]))
    hinted = view(challenge_play(init(0), ["play", "hint"]))
    Str.contains(idle, "Buttons: [example] [play] [score] [help]") and Str.contains(live, "[guess] [+1] [+10] [+100] [+1000] [+10000]") and Str.contains(live, "[hint] [score] [quit] [help]") and !Str.contains(live, "[next]") and !Str.contains(hinted, "[hint]")
}
## Capitalised commands work the same as the lowercase buttons.
expect {
    played = challenge_play(init(0), ["PLAY", "Hint", "GUESS 960"])
    calc = update(init(0), 1, "UART 9600 8 N 1")
    played.game_level == 2 and played.game_score == 115 and calc.ok and calc.baud == 9600
}
## Forged snapshots outside reachable bounds restore fresh; a real
## variant/debt state restores exactly, and the debt cap refuses hints.
expect snapshot(restore("game 2 131 3 3 1 0 1 1")) == ""
expect snapshot(restore("game 2 130 3 3 1 2 1 1")) == ""
expect snapshot(restore("game 2 130 3 3 1 0 2 1")) == ""
expect snapshot(restore("game 8 100 3 3 2 0 8 1")) == ""
expect snapshot(restore("game 1 0 3 2 1 0 1 1")) == ""
expect snapshot(restore("game 1 0 3 3 1 0 0 1 0 1 1 7")) == ""
expect snapshot(restore("game 1 0 3 3 1 1 0 1 0 1 3 15")) == "game 1 0 3 3 1 1 0 1 0 1 3 15"
expect {
    capped = challenge_play(restore("game 1 0 3 3 1 0 0 1 0 1 0 120"), ["hint"])
    !capped.ok and capped.game_debt == 120 and capped.game_hints == 0
}
## Button-only play to completion: pick steps plus guess win the
## legacy paper with a perfect score; guess alone loses it (grade F).
expect {
    r1 = List.concat(List.repeat("+100", 9), List.concat(List.repeat("+10", 5), List.concat(List.repeat("+1", 9), ["guess"])))
    r2 = ["+10", "+1", "guess"]
    r3 = List.concat(["+10000", "+1000"], List.concat(List.repeat("+100", 5), List.concat(["+10"], List.concat(List.repeat("+1", 9), ["guess"]))))
    r4 = List.concat(["+1000"], List.concat(List.repeat("+10", 4), ["+1", "guess"]))
    r5 = ["+100", "+1", "+1", "+1", "guess"]
    r6 = List.concat(List.repeat("+1000", 5), List.concat(List.repeat("+100", 7), List.concat(List.repeat("+10", 5), List.concat(List.repeat("+1", 9), ["guess"]))))
    r7 = List.concat(List.repeat("+10", 9), ["guess"])
    r8 = List.concat(List.repeat("+10000", 2), List.concat(List.repeat("+1000", 2), List.concat(List.repeat("+100", 7), List.concat(List.repeat("+10", 2), List.concat(List.repeat("+1", 6), ["guess"])))))
    cmds = List.concat(["play"], List.concat(r1, List.concat(r2, List.concat(r3, List.concat(r4, List.concat(r5, List.concat(r6, List.concat(r7, r8))))))))
    won = challenge_play(init(0), cmds)
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 9)))
    won.game_status == 2 and won.game_score == 2020 and Str.contains(won.message, "Grade: S") and lost.game_status == 3 and Str.contains(lost.message, "Grade: F")
}
