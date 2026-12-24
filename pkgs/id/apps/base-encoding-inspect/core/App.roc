import kit.Commands
import kit.Panel
import encoding.Base16
import encoding.Base32
import encoding.Base58
import encoding.Base64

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

title = "Base Encoding Inspector"
app_id = "base-encoding-inspect"
help = "Enter encode and some text, like encode hello, to see it as hex, base32, base58, base64 and base64url. Enter hex, base32, base58, base64 or base64url and encoded text to decode it, or detect and the text to see which encodings accept it."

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
    Multiline => fail(model, "Enter one line at a time: the text cannot hold a line break.")
    Help => { ..model, ok: Bool.True, message: "Encode treats the text as UTF-8, exactly as typed after encode and one space. ${help}" }
    Reset => init(0)
    Example => apply(model, "encode hello", ["encode", "hello"])
    Submit(words) => apply(model, line_of(raw), words)
}

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

done : Str, List(Str), Str -> Model
done = |command, result, message| { lines: result, command, ok: Bool.True, message }

Codec : [Hex, B32, B58, B64, B64Url]

codecs : List(Codec)
codecs = [Hex, B32, B58, B64, B64Url]

name : Codec -> Str
name = |codec| match codec {
    Hex => "Hex"
    B32 => "Base32"
    B58 => "Base58"
    B64 => "Base64"
    B64Url => "Base64url"
}

encode : Codec, List(U8) -> Str
encode = |codec, bytes| match codec {
    Hex => Base16.encode(bytes)
    B32 => Base32.encode(bytes)
    B58 => Base58.encode(bytes)
    B64 => Base64.encode(bytes)
    B64Url => Base64.encode_url(bytes)
}

decode : Codec, Str -> Try(List(U8), [InvalidChar(U64), BadLength, BadPadding, TrailingBits])
decode = |codec, text| match codec {
    Hex => Base16.decode(text)
    B32 => Base32.decode(text)
    B58 => Base58.decode(text)
    B64 => Base64.decode(text)
    B64Url => Base64.decode_url(text)
}

apply : Model, Str, List(Str) -> Model
apply = |model, line, words| match Commands.arg(words, 0) {
    "encode" => {
        bytes = Str.to_utf8(after_words(line, 1))
        done(line, show(bytes), "Encoded ${size(bytes)} of UTF-8 text.")
    }
    "hex" => from(model, line, Hex, Str.join_with(List.drop_first(words, 1), ""))
    "base32" => one_word(model, line, B32, words)
    "base58" => one_word(model, line, B58, words)
    "base64" => one_word(model, line, B64, words)
    "base64url" => one_word(model, line, B64Url, words)
    "detect" => detect(model, line, words)
    _ => fail(model, help)
}

## Every encoding of `bytes`, with the bytes as text when they are
## printable UTF-8.
show : List(U8) -> List(Str)
show = |bytes| {
    if List.is_empty(bytes) {
        ["Empty input, 0 bytes"]
    } else {
        List.concat([size(bytes), "Text ${as_text(bytes)}"], List.map(codecs, |codec| "${name(codec)} ${encode(codec, bytes)}"))
    }
}

size : List(U8) -> Str
size = |bytes| {
    count = List.len(bytes)
    if count == 1 { "1 byte" } else { "${count.to_str()} bytes" }
}

as_text : List(U8) -> Str
as_text = |bytes| {
    printable = List.all(bytes, |b| b >= 32 and b != 127)
    match Str.from_utf8(bytes) {
        Ok(text) if printable => text
        _ => "(not printable UTF-8)"
    }
}

one_word : Model, Str, Codec, List(Str) -> Model
one_word = |model, line, codec, words| {
    if List.len(words) > 2 {
        fail(model, "Give the ${name(codec)} text as one word, without spaces.")
    } else {
        from(model, line, codec, Commands.arg(words, 1))
    }
}

from : Model, Str, Codec, Str -> Model
from = |model, line, codec, text| {
    if text == "" {
        fail(model, "Enter ${command_word(codec)} and the encoded text, like ${command_word(codec)} ${encode(codec, Str.to_utf8("hello"))}.")
    } else {
        match decode(codec, text) {
            Ok(bytes) => done(line, show(bytes), "Decoded ${name(codec)} to ${size(bytes)}.")
            Err(problem) => fail(model, explain(codec, text, problem))
        }
    }
}

command_word : Codec -> Str
command_word = |codec| match codec {
    Hex => "hex"
    B32 => "base32"
    B58 => "base58"
    B64 => "base64"
    B64Url => "base64url"
}

## Why `text` is not valid in the encoding, naming the first bad character
## by its position counted in characters from 1.
explain : Codec, Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits] -> Str
explain = |codec, text, problem| match problem {
    InvalidChar(offset) => {
        bytes = Str.to_utf8(text)
        c = List.get(bytes, offset) ?? 0
        place = List.len(List.keep_if(List.take_first(bytes, offset), |b| b < 128 or b >= 192)) + 1
        "${name(codec)} cannot contain ${shown(c)} at position ${place.to_str()}.${hint(codec, c)}"
    }
    BadLength => "${count_chars(text)} ${name(codec)} characters do not make whole bytes: one is missing or extra."
    BadPadding => match codec {
        Hex => "Hex has no = padding."
        B58 => "Base58 has no = padding."
        B32 => "The = padding does not fit: base32 pads to a multiple of 8 characters."
        _ => "The = padding does not fit: ${name(codec)} pads to a multiple of 4 characters."
    }
    TrailingBits => "The last character holds bits that should be zero, so this is not the ${name(codec)} encoding of any bytes."
}

count_chars : Str -> Str
count_chars = |text| List.len(List.keep_if(Str.to_utf8(text), |b| b < 128 or b >= 192)).to_str()

shown : U8 -> Str
shown = |c| {
    if c >= 128 {
        "a non-ASCII character"
    } else if c == 61 {
        "= padding"
    } else if c < 33 or c == 127 {
        "a control character"
    } else {
        "'${Str.from_utf8_lossy([c])}'"
    }
}

## A pointer to the encoding the character probably came from.
hint : Codec, U8 -> Str
hint = |codec, c| match codec {
    B64 if c == 45 or c == 95 => " It looks like base64url: try base64url."
    B64Url if c == 43 or c == 47 => " It looks like standard base64: try base64."
    B58 if c == 48 or c == 79 or c == 73 or c == 108 => " Base58 leaves out 0, O, I and l so that no two characters look alike."
    Hex if (c >= 103 and c <= 122) or (c >= 71 and c <= 90) => " Hex uses only 0 to 9 and a to f."
    _ => ""
}

## Which encodings accept the text, and why the others do not.
detect : Model, Str, List(Str) -> Model
detect = |model, line, words| {
    text = Commands.arg(words, 1)
    if text == "" or List.len(words) > 2 {
        fail(model, "Enter detect and one word of encoded text, like detect aGVsbG8=.")
    } else {
        results = List.map(codecs, |codec| match decode(codec, text) {
            Ok(bytes) => { codec, good: Bool.True, line: "${name(codec)}: ${size(bytes)}, text ${as_text(bytes)}" }
            Err(problem) => { codec, good: Bool.False, line: "${name(codec)}: no. ${explain(codec, text, problem)}" }
        })
        accepted = List.map(List.keep_if(results, |r| r.good), |r| name(r.codec))
        count = List.len(accepted)
        message = if count == 0 {
            "No encoding accepts this text."
        } else if count == 1 {
            "Only ${Str.join_with(accepted, "")} accepts this text."
        } else {
            "${Str.join_with(List.drop_last(accepted, 1), ", ")} and ${Str.join_with(List.drop_first(accepted, count - 1), "")} accept this text."
        }
        done(line, List.map(results, |r| r.line), message)
    }
}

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
        rest = drop_word(drop_spaces(bytes))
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
snapshot_body = |model| model.command

restore_body : Str -> Model
restore_body = |text| {
    restored = update(init(0), 1, text)
    if text != "" and restored.ok and snapshot_body(restored) == text { restored } else { init(0) }
}

hello_lines : List(Str)
hello_lines = ["5 bytes", "Text hello", "Hex 68656c6c6f", "Base32 NBSWY3DP", "Base58 Cn8eVZg", "Base64 aGVsbG8=", "Base64url aGVsbG8"]

# The issue's worked example: "hello" in base64 and base32 (RFC 4648), and
# in base58 (Bitcoin alphabet, checked with an independent Python encoder).
expect lines(update(init(0), 1, "encode hello")) == hello_lines
expect lines(update(init(0), 1, "example")) == hello_lines

# Every encoding decodes back to the same bytes.
expect List.all(["hex 68656C6C6F", "hex 68 65 6c 6c 6f", "base32 NBSWY3DP", "base32 nbswy3dp", "base58 Cn8eVZg", "base64 aGVsbG8=", "base64 aGVsbG8", "base64url aGVsbG8"], |command| lines(update(init(0), 1, command)) == hello_lines)

# The fixture's base58 value StV1DL6CwTryKyV is "hello world", with its space.
expect lines(update(init(0), 1, "base58 StV1DL6CwTryKyV")) == ["11 bytes", "Text hello world", "Hex 68656c6c6f20776f726c64", "Base32 NBSWY3DPEB3W64TMMQ======", "Base58 StV1DL6CwTryKyV", "Base64 aGVsbG8gd29ybGQ=", "Base64url aGVsbG8gd29ybGQ"]

# Text keeps its inner spaces exactly.
expect lines(update(init(0), 1, "encode a  b")) == ["4 bytes", "Text a  b", "Hex 61202062", "Base32 MEQCAYQ=", "Base58 3UzbDB", "Base64 YSAgYg==", "Base64url YSAgYg"]

expect lines(update(init(0), 1, "encode")) == ["Empty input, 0 bytes"]
expect lines(update(init(0), 1, "hex 00ff")) == ["2 bytes", "Text (not printable UTF-8)", "Hex 00ff", "Base32 AD7Q====", "Base58 15Q", "Base64 AP8=", "Base64url AP8"]

# Invalid input names the first bad character by position and keeps the
# previous result.
expect {
    shown_before = update(init(0), 1, "encode hello")
    after = update(shown_before, 1, "base64 aGV-bG8=")
    !after.ok and lines(after) == hello_lines and after.command == "encode hello"
    and after.message == "Base64 cannot contain '-' at position 4. It looks like base64url: try base64url."
}
expect update(init(0), 1, "base58 Cn0eVZg").message == "Base58 cannot contain '0' at position 3. Base58 leaves out 0, O, I and l so that no two characters look alike."
expect update(init(0), 1, "hex 6g").message == "Hex cannot contain 'g' at position 2. Hex uses only 0 to 9 and a to f."
expect update(init(0), 1, "hex abc").message == "3 Hex characters do not make whole bytes: one is missing or extra."
expect update(init(0), 1, "base64 Zg=").message == "The = padding does not fit: Base64 pads to a multiple of 4 characters."
expect update(init(0), 1, "base64 Zh==").message == "The last character holds bits that should be zero, so this is not the Base64 encoding of any bytes."
expect update(init(0), 1, "base32 MZXW1===").message == "Base32 cannot contain '1' at position 5."
expect update(init(0), 1, "base32 aé").message == "Base32 cannot contain a non-ASCII character at position 2."
expect update(init(0), 1, "base64 aGVs bG8=").message == "Give the Base64 text as one word, without spaces."
expect update(init(0), 1, "base64").message == "Enter base64 and the encoded text, like base64 aGVsbG8=."
expect !update(init(0), 1, "rot13 hello").ok

# Detect lists every encoding with its verdict.
expect {
    found = update(init(0), 1, "detect aGVsbG8=")
    found.message == "Base64 and Base64url accept this text."
    and lines(found) == [
        "Hex: no. Hex cannot contain 'G' at position 2. Hex uses only 0 to 9 and a to f.",
        "Base32: no. Base32 cannot contain '8' at position 7.",
        "Base58: no. Base58 cannot contain = padding at position 8.",
        "Base64: 5 bytes, text hello",
        "Base64url: 5 bytes, text hello",
    ]
}

# Snapshots restore the same state and view.
expect update(init(0), 1, "detect deadbeef").message == "Hex, Base32, Base58, Base64 and Base64url accept this text."
expect update(init(0), 1, "detect 0Ol!").message == "No encoding accepts this text."
expect List.all(["encode hello  world ", "base58 StV1DL6CwTryKyV", "detect deadbeef"], |command| {
    shown_before = update(init(0), 1, command)
    restore_body(snapshot_body(shown_before)) == shown_before
})
expect restore_body("") == init(0)
expect restore_body("hex zz") == init(0)
