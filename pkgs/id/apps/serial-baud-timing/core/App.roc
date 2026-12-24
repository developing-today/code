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
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| { baud: 0, data: 0, parity: 0, stop: 0, clock: 0, message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "8N1 means eight data bits, no parity and one stop bit. Leave the clock out unless you want the divider and baud error. ${help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply(model, ["uart", "9600", "8", "n", "1", "16000000"])

pair : U64 -> Str
pair = |n| RocText.zero_pad(n, 2)

## Hundredths shown as a decimal with two places.
hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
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

apply : Model, List(Str) -> Model
apply = |model, words| {
    baud = (U64.from_str(Commands.arg(words, 1)) ?? 0)
    data = (U64.from_str(Commands.arg(words, 2)) ?? 0)
    parity = parity_code(arg(words, 3))
    stop = (U64.from_str(Commands.arg(words, 4)) ?? 0)
    clock = (U64.from_str(Commands.arg(words, 5)) ?? 0)
    words_len = List.len(words)
    if arg(words, 0) != "uart" or words_len < 5 or words_len > 6 {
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
        { baud, data, parity, stop, clock, ok: Bool.True, message: "One frame is one start bit, the data bits, the parity bit and the stop bits." }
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
snapshot_body = |m| if m.baud == 0 { "" } else {
    "uart ${m.baud.to_str()} ${m.data.to_str()} ${parity_shorthand(m.parity)} ${m.stop.to_str()}${if m.clock == 0 { "" } else { " ${m.clock.to_str()}" }}"
}

parity_shorthand : U64 -> Str
parity_shorthand = |code| if code == 1 { "e" } else if code == 2 { "o" } else { "n" }

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "uart ") { update(init(0), 1, text) } else { init(0) }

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
