import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocText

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
}

title = "Serial Baud Timing"
app_id = "serial-baud-timing"
help = "Enter baud rate, data bits, parity (n, e or o) and stop bits, optionally a clock in hertz: uart 9600 8 n 1 16000000"

## One MiB, the transfer size every plan below reports.
mib_bytes = 1048576

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "guess", action: "guess", label: "Guess" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "next", action: "next", label: "Next" },
    { id: "help", action: "help", label: "How to use" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { baud: 0, data: 0, parity: 0, stop: 0, clock: 0, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "8N1 means eight data bits, no parity and one stop bit. Leave the clock out unless you want the divider and baud error. ${help}", { reset: init, example, apply: challenge_route })

example : Model -> Model
example = |model| apply_calc(model, ["uart", "9600", "8", "n", "1", "16000000"])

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
    if Commands.arg(words, 0) != "uart" or words_len < 5 or words_len > 6 {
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
        { baud, data, parity, stop, clock, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, message: "One frame is one start bit, the data bits, the parity bit and the stop bits." }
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
    if !m.ok {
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
    base = if m.baud == 0 { "" } else {
        "uart ${m.baud.to_str()} ${m.data.to_str()} ${parity_shorthand(m.parity)} ${m.stop.to_str()}${if m.clock == 0 { "" } else { " ${m.clock.to_str()}" }}"
    }
    suffix = challenge_suffix(m)
    if suffix == "" { base } else if base == "" { Str.drop_prefix(suffix, "; ") } else { "${base}${suffix}" }
}

parity_shorthand : U64 -> Str
parity_shorthand = |code| if code == 1 { "e" } else if code == 2 { "o" } else { "n" }

restore_body : Str -> Model
restore_body = |text| {
    if Str.contains(text, "; game ") or Str.starts_with(text, "game ") {
        replayed = List.fold(Str.split_on(text, "; "), init(0), |m, c| if m.ok { update(m, 1, c) } else { m })
        if replayed.ok and snapshot_body(replayed) == text { replayed } else { init(0) }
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
expect lines(restore_body("uart 115200 8 e 2")) == [
    "Frame: 12 bits, even parity",
    "Frame time: 104.17 us",
    "Throughput: 9600 bytes/s",
    "1 MiB: 109.23 s",
]
## A divider that lands exactly has no baud error: 1,536,000 / 153,600 = 10.
expect lines(restore_body("uart 9600 8 n 1 1536000")) == [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 10",
    "Baud error: +0.00%",
]
## A divider rounded up is slow: 9600 baud needs 153,600 Hz, so a 1 MHz
## clock takes divider 7 (1,075,200 Hz) and falls 6.99% short.
expect lines(restore_body("uart 9600 8 n 1 1000000")) == [
    "Frame: 10 bits, none parity",
    "Frame time: 1041.67 us",
    "Throughput: 960 bytes/s",
    "1 MiB: 1092.27 s",
    "Divider: 7",
    "Baud error: -6.99%",
]
## 7O1 is ten bit times too, and 1 baud is one frame a second times ten bits.
expect lines(restore_body("uart 1 7 o 1")) == [
    "Frame: 10 bits, odd parity",
    "Frame time: 10000000.00 us",
    "Throughput: 0 bytes/s",
    "1 MiB: 10485760.00 s",
]
expect !restore_body("uart 0 8 n 1").ok
expect !restore_body("uart 9600 4 n 1").ok
expect !restore_body("uart 9600 10 n 1").ok
expect !restore_body("uart 9600 8 x 1").ok
expect !restore_body("uart 9600 8 n 0").ok
expect !restore_body("uart 9600 8 n 3").ok
expect !restore_body("uart 9600 8 n").ok
expect !restore_body("uart 9600 8 n 1 16000000 2").ok
expect !restore_body("uart 9600 8 n 1 1000").ok
expect !update(init(0), 1, "paint 9600 8 n 1").ok
## A foreign snapshot restores a fresh empty plan rather than a wrong one.
expect snapshot_body(restore_body("paint 9600 8 n 1")) == ""
expect snapshot_body(example(init(0))) == "uart 9600 8 n 1 16000000"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Serial Baud Timing")
expect Str.contains(stdio_view(example(init(0))), "Frame time: 1041.67 us")

## --- Challenge mode (lane TY, tranche CV) ----------------------------------
## Eight escalating rounds over the calculator's own maths. Guess the exact
## whole-number answer: three tries a round, three lives a campaign, hints
## shave the award, streaks raise it. Status: 0 idle, 1 playing, 2 won,
## 3 lost. The calculator pauses while a round is live; quit leaves.
challenge_prompt : U64 -> Str
challenge_prompt = |level| if level == 1 { "9600 baud 8N1: whole bytes per second?" } else if level == 2 { "8E2 frame: how many bit times per frame?" } else if level == 3 { "115200 baud 8N1: whole bytes per second?" } else if level == 4 { "9600 baud 8N1: frame time in whole microseconds, rounded?" } else if level == 5 { "16 MHz clock, 9600 baud, 16x oversampling: nearest divider?" } else if level == 6 { "57600 baud 7E1: whole bytes per second?" } else if level == 7 { "115200 baud 8N1: seconds for 1 MiB, rounded whole?" } else if level == 8 { "250000 baud 8N2: whole bytes per second?" } else { "No round." }

challenge_answer : U64 -> U64
challenge_answer = |level| if level == 1 { 960 } else if level == 2 { 12 } else if level == 3 { 11520 } else if level == 4 { 1042 } else if level == 5 { 104 } else if level == 6 { 5760 } else if level == 7 { 91 } else if level == 8 { 22727 } else { 0 }

challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "Frame is 10 bits; 9600 / 10." } else if level == 2 { "Start + 8 data + parity + 2 stop." } else if level == 3 { "115200 / 10." } else if level == 4 { "10 bits at 9600 baud is about 1041.67 us." } else if level == 5 { "16000000 / (16 x 9600) is about 104.17." } else if level == 6 { "Frame is 1+7+1+1 = 10 bits." } else if level == 7 { "1048576 bytes x 10 bits / 115200." } else if level == 8 { "Frame is 11 bits; 250000 / 11, whole bytes only." } else { "No hint." }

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

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["Challenge: type play for 8 rounds, guess the exact answer, hint helps, next restarts."]
} else if m.game_status == 1 {
    danger = if m.game_lives == 1 or m.game_tries == 1 { ["DANGER: last ${if m.game_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if m.game_tries == 1 { "a life" } else { "a try" }}!"] } else { [] }
    List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level)}", challenge_score_text(m), "Guess with guess <n> or a bare number; + / - moves the pick, guess commits it."], danger)
} else {
    [challenge_score_text(m)]
}

challenge_start : Model -> Model
challenge_start = |m| { ..m, game_level: 1, game_score: 0, game_lives: 3, game_tries: 3, game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Round 1/8: ${challenge_prompt(1)} Guess the exact whole number." }

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    { ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    { ..m, game_hints: m.game_hints + 1, ok: Bool.True, message: "Hint (-15 award): ${challenge_hint(m.game_level)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    { ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak
        paid = if award > 15 * m.game_hints { award - 15 * m.game_hints } else { 40 }
        score = m.game_score + paid
        if m.game_level >= 8 {
            { ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. YOU WIN! Final score: ${score.to_str()}. Type next to play again." }
        } else {
            next_level = m.game_level + 1
            { ..m, game_level: next_level, game_score: score, game_tries: 3, game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level)}" }
        }
    } else {
        answer = challenge_answer(m.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, game_tries: tries, game_pick: guess, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, game_lives: lives, game_tries: 3, game_streak: 0, game_pick: 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. ${lives.to_str()} lives left; same round again: ${challenge_prompt(m.game_level)}" }
        } else {
            { ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry." }
        }
    }
}

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()}"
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
    if List.len(words) == 9 and level >= 1 and level <= 8 and score <= 100000 and lives <= 3 and tries <= 3 and status >= 1 and status <= 3 and hints <= 99 and streak <= 8 and pick >= 1 and pick <= 1000000 {
        { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick, ok: Bool.True, message: challenge_score_text({ ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick }) }
    } else {
        { ..m, ok: Bool.False, message: "Bad challenge state." }
    }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match Commands.arg(words, 0) {
    "play" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "start" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "next" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next restarts after a win or loss." } } else { challenge_start(model) }
    "again" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "clue" => challenge_hint_cmd(model)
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
    "enter" => challenge_guess(model, model.game_pick)
    "go" => challenge_guess(model, model.game_pick)
    "game" => challenge_restore_cmd(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and (U64.from_str(Commands.arg(words, 0)) ?? 0) >= 1 {
        challenge_guess(model, U64.from_str(Commands.arg(words, 0)) ?? 0)
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "The calculator is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first." }
    } else {
        result = apply_calc(model, words)
        { ..result, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick }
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
    snapshot_body(restore_body(snapshot_body(mid))) == snapshot_body(mid) and restore_body(snapshot_body(mid)).game_status == 1 and restore_body(snapshot_body(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")
