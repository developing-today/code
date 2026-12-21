import kit.Commands
import kit.Panel
import hash.Blake3
import hash.Bytes
import hash.Crc32
import hash.Md5
import hash.Sha1
import hash.Sha256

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

## `lines` holds the last result and `command` the input line that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Hash & Checksum Inspector"
app_id = "hash-checksum"
help = "Enter hash and the text, like hash abc, for MD5, SHA-1, SHA-256, BLAKE3 and CRC32 together, or one of md5, sha1, sha256, blake3 or crc32 and the text. Enter verify, the expected value and the text to check it, or hex and bytes in hex, like hex 616263."

## Everything after the command word and one space is hashed exactly, so
## the limit covers the whole line.
limit : U64
limit = 1024

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => fail(model, "Use at most 1024 UTF-8 bytes. Enter help for an example.")
    Multiline => fail(model, "Hash one line at a time: the text cannot hold a line break.")
    Help => { ..model, ok: Bool.True, message: "Text is hashed as UTF-8, exactly as typed after the command and one space, spaces included. ${help}" }
    Reset => init(0)
    Example => apply(model, "hash abc", ["hash", "abc"])
    Submit(words) => apply(model, line_of(raw), words)
}

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

done : Str, List(Str), Str -> Model
done = |command, result, message| { lines: result, command, ok: Bool.True, message }

apply : Model, Str, List(Str) -> Model
apply = |model, line, words| {
    text = Str.to_utf8(after_words(line, 1))
    match Commands.arg(words, 0) {
        "hash" => done(line, List.prepend(all(text), size_line(text)), advice)
        "md5" => one(line, text, Md5Algo)
        "sha1" => one(line, text, Sha1Algo)
        "sha256" => one(line, text, Sha256Algo)
        "blake3" => one(line, text, Blake3Algo)
        "crc32" => one(line, text, Crc32Algo)
        "verify" => verify(model, line, Commands.arg(words, 1))
        "hex" => from_hex(model, line, words)
        _ => fail(model, help)
    }
}

advice = "Use SHA-256 or BLAKE3 to detect tampering. MD5 and SHA-1 still catch accidents but can be forged, and CRC32 only catches accidents."

Algo : [Md5Algo, Sha1Algo, Sha256Algo, Blake3Algo, Crc32Algo]

algos : List(Algo)
algos = [Md5Algo, Sha1Algo, Sha256Algo, Blake3Algo, Crc32Algo]

name : Algo -> Str
name = |algo| match algo {
    Md5Algo => "MD5"
    Sha1Algo => "SHA-1"
    Sha256Algo => "SHA-256"
    Blake3Algo => "BLAKE3"
    Crc32Algo => "CRC32"
}

digest : Algo, List(U8) -> Str
digest = |algo, text| match algo {
    Md5Algo => Md5.hash_bytes(text)
    Sha1Algo => Sha1.hash_bytes(text)
    Sha256Algo => Sha256.hash_bytes(text)
    Blake3Algo => Blake3.hash_bytes(text)
    Crc32Algo => Bytes.hex_upper(Crc32.of_bytes(text))
}

## Why an algorithm should not guard against tampering, if it should not.
weakness : Algo -> Str
weakness = |algo| match algo {
    Md5Algo => " (weak: collisions take seconds)"
    Sha1Algo => " (weak: collisions shown in 2017)"
    Crc32Algo => " (checksum: no protection against tampering)"
    _ => ""
}

digest_line : Algo, List(U8) -> Str
digest_line = |algo, text| "${name(algo)} ${digest(algo, text)}${weakness(algo)}"

all : List(U8) -> List(Str)
all = |text| List.map(algos, |algo| digest_line(algo, text))

one : Str, List(U8), Algo -> Model
one = |line, text, algo| done(line, [size_line(text), digest_line(algo, text)], if weakness(algo) == "" { "Suitable for integrity checks." } else { advice })

size_line : List(U8) -> Str
size_line = |text| {
    count = List.len(text)
    if count == 0 { "Empty input, 0 bytes" } else if count == 1 { "1 byte" } else { "${count.to_str()} bytes" }
}

## Check an expected value against the text after it. Its length names the
## algorithm; 64 hex digits may be SHA-256 or BLAKE3, so both are tried.
verify : Model, Str, Str -> Model
verify = |model, line, expected| {
    wanted = lower(expected)
    text = Str.to_utf8(after_words(line, 2))
    candidates = match Str.count_utf8_bytes(wanted) {
        8 => [Crc32Algo]
        32 => [Md5Algo]
        40 => [Sha1Algo]
        64 => [Sha256Algo, Blake3Algo]
        _ => []
    }
    if expected == "" {
        fail(model, "Enter verify, the expected value and the text, like verify CBF43926 123456789.")
    } else if !is_hex(wanted) or List.is_empty(candidates) {
        fail(model, "Give the expected value as 8 (CRC32), 32 (MD5), 40 (SHA-1) or 64 (SHA-256 or BLAKE3) hex digits.")
    } else {
        matched = List.keep_if(candidates, |algo| lower(digest(algo, text)) == wanted)
        checked = List.map(candidates, |algo| digest_line(algo, text))
        match List.first(matched) {
            Ok(algo) => done(line, List.prepend(checked, size_line(text)), "Matches ${name(algo)}.${verdict(algo)}")
            Err(_) => done(line, List.prepend(checked, size_line(text)), "Does not match: the text or the expected value differs.")
        }
    }
}

verdict : Algo -> Str
verdict = |algo| if weakness(algo) == "" { "" } else { " ${name(algo)} can be forced to match, so it only rules out accidents." }

from_hex : Model, Str, List(Str) -> Model
from_hex = |model, line, words| {
    digits = Str.to_utf8(lower(Str.join_with(List.drop_first(words, 1), "")))
    if List.len(digits) % 2 != 0 or !is_hex(Str.from_utf8_lossy(digits)) {
        fail(model, "Give whole bytes as pairs of hex digits, like hex 616263 or hex 61 62 63.")
    } else {
        data = decode(digits, 0, [])
        done(line, List.prepend(all(data), size_line(data)), advice)
    }
}

decode : List(U8), U64, List(U8) -> List(U8)
decode = |digits, i, out| match (List.get(digits, i), List.get(digits, i + 1)) {
    (Ok(hi), Ok(lo)) => decode(digits, i + 2, List.append(out, U8.shl_wrap(value(hi), 4) + value(lo)))
    _ => out
}

value : U8 -> U8
value = |c| if c >= 97 { c - 87 } else { c - 48 }

is_hex : Str -> Bool
is_hex = |text| List.all(Str.to_utf8(text), |c| (c >= 48 and c <= 57) or (c >= 97 and c <= 102))

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c }))

## The raw line without its LF or CRLF terminator.
line_of : Str -> Str
line_of = |raw| {
    bytes = Str.to_utf8(raw)
    no_lf = if List.last(bytes) == Ok(10) { List.drop_last(bytes, 1) } else { bytes }
    Str.from_utf8_lossy(if List.last(no_lf) == Ok(13) { List.drop_last(no_lf, 1) } else { no_lf })
}

## The text after `count` space-separated words and the one space that
## follows the last of them; later spaces belong to the text.
after_words : Str, U64 -> Str
after_words = |line, count| Str.from_utf8_lossy(skip_words(Str.to_utf8(line), count))

skip_words : List(U8), U64 -> List(U8)
skip_words = |bytes, count| {
    if count == 0 {
        bytes
    } else {
        word_start = drop_spaces(bytes)
        rest = drop_word(word_start)
        if count == 1 {
            match List.first(rest) {
                Ok(32) => List.drop_first(rest, 1)
                _ => rest
            }
        } else {
            skip_words(rest, count - 1)
        }
    }
}

drop_spaces : List(U8) -> List(U8)
drop_spaces = |bytes| match List.first(bytes) {
    Ok(32) => drop_spaces(List.drop_first(bytes, 1))
    _ => bytes
}

drop_word : List(U8) -> List(U8)
drop_word = |bytes| match List.first(bytes) {
    Ok(32) => bytes
    Ok(_) => drop_word(List.drop_first(bytes, 1))
    Err(_) => bytes
}

snapshot : Model -> Str
snapshot = |model| model.command

restore : Str -> Model
restore = |text| {
    restored = update(init(0), 1, text)
    if text != "" and restored.ok and snapshot(restored) == text { restored } else { init(0) }
}

## The issue's golden fixtures: FIPS 180-4's SHA-256 of "abc" and the CRC
## catalogue check value for "123456789".
expect {
    shown = update(init(0), 1, "hash abc")
    lines(shown) == [
        "3 bytes",
        "MD5 900150983cd24fb0d6963f7d28e17f72 (weak: collisions take seconds)",
        "SHA-1 a9993e364706816aba3e25717850c26c9cd0d89d (weak: collisions shown in 2017)",
        "SHA-256 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "BLAKE3 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
        "CRC32 352441C2 (checksum: no protection against tampering)",
    ]
}

expect lines(update(init(0), 1, "crc32 123456789")) == ["9 bytes", "CRC32 CBF43926 (checksum: no protection against tampering)"]

# Empty input has the published empty-message digests.
expect lines(update(init(0), 1, "sha256")) == ["Empty input, 0 bytes", "SHA-256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"]
expect lines(update(init(0), 1, "md5 ")) == ["Empty input, 0 bytes", "MD5 d41d8cd98f00b204e9800998ecf8427e (weak: collisions take seconds)"]

# Spaces after the first one are part of the text (Python hashlib computed these).
expect lines(update(init(0), 1, "sha1  abc")) == ["4 bytes", "SHA-1 3a2d0af63d31343a13054b9758c00398c772c5fd (weak: collisions shown in 2017)"]

expect {
    checked = update(init(0), 1, "verify CBF43926 123456789")
    checked.ok and checked.message == "Matches CRC32. CRC32 can be forced to match, so it only rules out accidents."
}

expect update(init(0), 1, "verify BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD abc").message == "Matches SHA-256."
expect update(init(0), 1, "verify 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85 abc").message == "Matches BLAKE3."
expect update(init(0), 1, "verify 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85 abd").message == "Does not match: the text or the expected value differs."
expect lines(update(init(0), 1, "hex 61 62 63")) == lines(update(init(0), 1, "hash abc"))

# Errors keep the previous result and say what to fix.
expect {
    shown = update(init(0), 1, "hash abc")
    List.all(["verify", "verify 123 abc", "verify zzzzzzzz abc", "hex 6", "hex 6g", "whirlpool abc", ""], |command| {
        after = update(shown, 1, command)
        !after.ok and lines(after) == lines(shown) and after.command == shown.command
    })
}

# Snapshots restore the same state and view (hashlib computed the digest).
expect {
    shown = update(init(0), 1, "sha256 hello   world ")
    restore(snapshot(shown)) == shown
    and lines(shown) == ["14 bytes", "SHA-256 a6de22698afb0e0cec3fe16ac7451eebcd37b422c784cab5f39870fe1f9d3db3"]
}
