import kit.Commands
import kit.Panel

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.result, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Encode or decode a component, or parse a URL into its five parts. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## `command` is the canonical validated command line, replayed by restore;
## `result` is the panel lines it produced.
Model : { command : Str, result : List(Str), message : Str, ok : Bool }

title = "URL and Percent-Encoding Workbench"
app_id = "url-codec"
help = "Enter text to encode. Try encode a b&c"

init : U64 -> Model
init = |_seed| { command: "", result: [], message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["encode", "a", "b&c"])

is_unreserved : U8 -> Bool
is_unreserved = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 46 or b == 95 or b == 126

hex_digit : U8 -> U8
hex_digit = |n| if n < 10 { 48 + n } else { 55 + n }

## Percent-encode every byte outside the RFC 3986 unreserved set, using
## uppercase hex: "a b&c" -> "a%20b%26c".
encode_text : Str -> Str
encode_text = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b| List.concat(acc, if is_unreserved(b) { [b] } else { [37, hex_digit(b / 16), hex_digit(b % 16)] }))
    Str.from_utf8_lossy(bytes)
}

hex_value : U8 -> Try(U8, Str)
hex_value = |b| {
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err("BAD")
    }
}

decode_bytes : List(U8), U64, U64, List(U8) -> Try(List(U8), Str)
decode_bytes = |bytes, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == 37 {
            if idx + 2 >= len {
                Err("BAD")
            } else {
                match hex_value(List.get(bytes, idx + 1) ?? 0) {
                    Err(_) => Err("BAD")
                    Ok(hi) => match hex_value(List.get(bytes, idx + 2) ?? 0) {
                        Err(_) => Err("BAD")
                        Ok(lo) => decode_bytes(bytes, idx + 3, len, List.append(acc, hi * 16 + lo))
                    }
                }
            }
        } else {
            decode_bytes(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

## Percent-decode a component; the decoded bytes must be valid UTF-8.
decode_text : Str -> Try(Str, Str)
decode_text = |text| {
    bytes = Str.to_utf8(text)
    match decode_bytes(bytes, 0, List.len(bytes), []) {
        Err(_) => Err("BAD")
        Ok(decoded) => match Str.from_utf8(decoded) {
            Ok(s) => Ok(s)
            Err(_) => Err("BAD")
        }
    }
}

## Split at the first occurrence of `sep`: (before, after, found).
split_once : Str, Str -> { before : Str, after : Str, found : Bool }
split_once = |text, sep| {
    match Str.split_first(text, sep) {
        Ok(parts) => { before: parts.before, after: parts.after, found: Bool.True }
        Err(_) => { before: text, after: "", found: Bool.False }
    }
}

shown : Str -> Str
shown = |part| if part == "" { "(none)" } else { part }

## Parse an absolute URL into its five components. The fragment splits at
## the first '#', the query at the first '?', the scheme at "://", and the
## host at the first '/' after it.
parse_url : Str -> Try(List(Str), Str)
parse_url = |url| {
    frag_split = split_once(url, "#")
    query_split = split_once(frag_split.before, "?")
    scheme_split = split_once(query_split.before, "://")
    if !scheme_split.found or scheme_split.before == "" {
        Err("BAD")
    } else {
        host_split = split_once(scheme_split.after, "/")
        if host_split.before == "" {
            Err("BAD")
        } else {
            path = if host_split.found { Str.concat("/", host_split.after) } else { "/" }
            Ok([
                "Scheme: ${scheme_split.before}",
                "Host: ${host_split.before}",
                "Path: ${path}",
                "Query: ${shown(query_split.after)}",
                "Fragment: ${shown(frag_split.after)}",
            ])
        }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "encode" => {
        if List.len(words) < 2 {
            { ..model, ok: Bool.False, message: "Try encode a b&c to percent-encode a component." }
        } else {
            text = Str.join_with(List.drop_first(words, 1), " ")
            encoded = encode_text(text)
            { command: "encode ${text}", result: ["Encoded: ${encoded}"], ok: Bool.True, message: "${text} encodes to ${encoded}." }
        }
    }
    "decode" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try decode a%20b%26c to decode one component." }
        } else {
            match decode_text(arg(words, 1)) {
                Ok(decoded) => { command: "decode ${arg(words, 1)}", result: ["Decoded: ${decoded}"], ok: Bool.True, message: "${arg(words, 1)} decodes to ${decoded}." }
                Err(_) => { ..model, ok: Bool.False, message: "Enter percent-encoded text: every % needs two hex digits and the result must be UTF-8, e.g. decode a%20b%26c." }
            }
        }
    }
    "parse" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try parse https://x.test/p?q=1#f to split a URL into its five parts." }
        } else {
            match parse_url(arg(words, 1)) {
                Ok(parts) => { command: "parse ${arg(words, 1)}", result: parts, ok: Bool.True, message: "Parsed ${arg(words, 1)} into five parts." }
                Err(_) => { ..model, ok: Bool.False, message: "Enter an absolute URL with a scheme and host, e.g. parse https://x.test/p?q=1#f." }
            }
        }
    }
    _ => { ..model, ok: Bool.False, message: "Try encode a b&c, decode a%20b%26c or parse https://x.test/p?q=1#f." }
}

lines : Model -> List(Str)
lines = |model| model.result

## Snapshot the validated input, never the calculated result.
snapshot : Model -> Str
snapshot = |model| model.command

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "encode ") or Str.starts_with(text, "decode ") or Str.starts_with(text, "parse ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples — 'a b&c' percent-encodes to
## a%20b%26c (space and & are outside the unreserved set) and
## https://x.test/p?q=1#f splits into its five components — plus the
## decode inverse, typed errors, and round-trip equality.
expect lines(example(init(0))) == ["Encoded: a%20b%26c"]
expect lines(update(init(0), 1, "decode a%20b%26c")) == ["Decoded: a b&c"]
expect lines(update(init(0), 1, "parse https://x.test/p?q=1#f")) == [
    "Scheme: https",
    "Host: x.test",
    "Path: /p",
    "Query: q=1",
    "Fragment: f",
]
expect lines(update(init(0), 1, "parse https://x.test/p")) == [
    "Scheme: https",
    "Host: x.test",
    "Path: /p",
    "Query: (none)",
    "Fragment: (none)",
]
expect lines(update(init(0), 1, "encode café")) == ["Encoded: caf%C3%A9"]
expect lines(update(init(0), 1, "decode caf%C3%A9")) == ["Decoded: café"]
expect lines(update(init(0), 1, "encode ~ok-1.2_x")) == ["Encoded: ~ok-1.2_x"]
expect !update(init(0), 1, "decode a%2").ok
expect !update(init(0), 1, "decode a%zz").ok
expect !update(init(0), 1, "decode %ff").ok
expect !update(init(0), 1, "parse x.test/p").ok
expect !update(init(0), 1, "parse https:///p").ok
expect update(example(init(0)), 1, "decode a%2").result == ["Encoded: a%20b%26c"]
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "parse https://x.test/p?q=1#f"))) == update(init(0), 1, "parse https://x.test/p?q=1#f")
expect Str.contains(records(example(init(0))), "a%20b%26c")
expect Str.contains(view(example(init(0))), "URL and Percent-Encoding Workbench")
expect Str.contains(stdio_view(update(init(0), 1, "parse https://x.test/p?q=1#f")), "Fragment: f")
