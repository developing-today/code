import kit.Commands
import kit.Panel
import graph.Graph
import lib.RocJson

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

Preset : { name : Str, command : Str }

ParsedUrl : {
    scheme : Str,
    host : Str,
    path : Str,
    query : Str,
    fragment : Str,
}

Param : { key : Str, value : Str }

## `command` is the canonical validated command line; `result` is the panel lines
## it produced. Workspace fields (`presets`, `pinned`, `ws_rev`, `ws_history`) stay
## empty on plain legacy commands so plain snapshots remain byte-identical.
Model : {
    command : Str,
    active_url : Str,
    result : List(Str),
    message : Str,
    ok : Bool,
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
}

title = "URL and Percent-Encoding Workbench"
app_id = "url-codec"
help = "Enter encode, decode, encode-form, decode-form, parse, param set/del/sort, diff, save, load, presets, unsave, history, pin or unpin. Try encode a b&c"

max_command_bytes : U64
max_command_bytes = 4096

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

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

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| {
    command: "",
    active_url: "",
    result: [],
    message: help,
    ok: Bool.True,
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
}

fail : Model, Str -> Model
fail = |model, msg| { ..model, ok: Bool.False, message: msg }

example : Model -> Model
example = |model| apply(model, ["encode", "a", "b&c"], 0)

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| match Commands.read(raw, max_command_bytes) {
    TooLong => fail(model, "Use at most 4096 UTF-8 bytes. Enter help for an example.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: "Encode or decode a component, parse or edit URL query params, or diff two URLs. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words, depth)
}

## ---- Percent & Form Encoding ------------------------------------------------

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

## Form-encode (application/x-www-form-urlencoded): space -> '+', unreserved as-is, else %XX.
encode_form_text : Str -> Str
encode_form_text = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b| {
        if b == 32 {
            List.append(acc, 43)
        } else if is_unreserved(b) {
            List.append(acc, b)
        } else {
            List.concat(acc, [37, hex_digit(b / 16), hex_digit(b % 16)])
        }
    })
    Str.from_utf8_lossy(bytes)
}

hex_value : U8 -> Try(U8, [BadHex])
hex_value = |b| {
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err(BadHex)
    }
}

byte_excerpt : List(U8), U64, U64 -> Str
byte_excerpt = |bytes, start, count| {
    slice = List.sublist(bytes, { start, len: count })
    Str.from_utf8_lossy(slice)
}

decode_bytes : List(U8), U64, U64, Bool, List(U8) -> Try(List(U8), Str)
decode_bytes = |bytes, idx, len, plus_as_space, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == 43 and plus_as_space {
            decode_bytes(bytes, idx + 1, len, plus_as_space, List.append(acc, 32))
        } else if b == 37 {
            if idx + 2 >= len {
                snippet = byte_excerpt(bytes, idx, len - idx)
                Err("Invalid percent-escape '${snippet}' at byte ${idx.to_str()}: every % needs two hex digits.")
            } else {
                h1 = List.get(bytes, idx + 1) ?? 0
                h2 = List.get(bytes, idx + 2) ?? 0
                match (hex_value(h1), hex_value(h2)) {
                    (Ok(hi), Ok(lo)) => decode_bytes(bytes, idx + 3, len, plus_as_space, List.append(acc, hi * 16 + lo))
                    _ => {
                        snippet = byte_excerpt(bytes, idx, 3)
                        Err("Invalid percent-escape '${snippet}' at byte ${idx.to_str()}: expected two hex digits (0-9, A-F).")
                    }
                }
            }
        } else {
            decode_bytes(bytes, idx + 1, len, plus_as_space, List.append(acc, b))
        }
    }
}

## Percent-decode a component; decoded bytes must be valid UTF-8.
decode_text : Str, Bool -> Try(Str, Str)
decode_text = |text, plus_as_space| {
    bytes = Str.to_utf8(text)
    match decode_bytes(bytes, 0, List.len(bytes), plus_as_space, []) {
        Err(msg) => Err(msg)
        Ok(decoded) => match Str.from_utf8(decoded) {
            Ok(s) => Ok(s)
            Err(_) => Err("Decoded bytes are not valid UTF-8; check percent-encoded octets.")
        }
    }
}

## ---- URL Parsing, Query Params & Diff ---------------------------------------

split_once : Str, Str -> { before : Str, after : Str, found : Bool }
split_once = |text, sep| {
    match Str.split_first(text, sep) {
        Ok(parts) => { before: parts.before, after: parts.after, found: Bool.True }
        Err(_) => { before: text, after: "", found: Bool.False }
    }
}

shown : Str -> Str
shown = |part| if part == "" { "(none)" } else { part }

parse_url_parts : Str -> Try(ParsedUrl, Str)
parse_url_parts = |url| {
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
            Ok({
                scheme: scheme_split.before,
                host: host_split.before,
                path,
                query: query_split.after,
                fragment: frag_split.after,
            })
        }
    }
}

format_parsed_url : ParsedUrl -> List(Str)
format_parsed_url = |p| [
    "Scheme: ${p.scheme}",
    "Host: ${p.host}",
    "Path: ${p.path}",
    "Query: ${shown(p.query)}",
    "Fragment: ${shown(p.fragment)}",
]

rebuild_url : ParsedUrl -> Str
rebuild_url = |p| {
    base = "${p.scheme}://${p.host}${p.path}"
    with_q = if p.query == "" { base } else { "${base}?${p.query}" }
    if p.fragment == "" { with_q } else { "${with_q}#${p.fragment}" }
}

parse_query : Str -> List(Param)
parse_query = |query| {
    if query == "" {
        []
    } else {
        List.fold(Str.split_on(query, "&"), [], |acc, pair| {
            if pair == "" {
                acc
            } else {
                kv = split_once(pair, "=")
                List.append(acc, { key: kv.before, value: kv.after })
            }
        })
    }
}

render_query : List(Param) -> Str
render_query = |params| Str.join_with(List.map(params, |p| if p.value == "" { p.key } else { "${p.key}=${p.value}" }), "&")

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Ok(x), Ok(y)) => if x < y { Bool.True } else if x > y { Bool.False } else { bytes_lt(a, b, i + 1) }
    (Err(_), Ok(_)) => Bool.True
    _ => Bool.False
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

param_lt : Param, Param -> Bool
param_lt = |a, b| if a.key == b.key { str_lt(a.value, b.value) } else { str_lt(a.key, b.key) }

insert_param : List(Param), Param -> List(Param)
insert_param = |sorted, item| {
    split = List.fold(sorted, { before: [], after: [], placed: Bool.False }, |acc, cur| {
        if !acc.placed and param_lt(item, cur) {
            { before: List.append(acc.before, item), after: List.append(acc.after, cur), placed: Bool.True }
        } else if acc.placed {
            { ..acc, after: List.append(acc.after, cur) }
        } else {
            { ..acc, before: List.append(acc.before, cur) }
        }
    })
    if split.placed {
        List.concat(split.before, split.after)
    } else {
        List.append(split.before, item)
    }
}

sort_params : List(Param) -> List(Param)
sort_params = |params| List.fold(params, [], insert_param)

set_param : List(Param), Str, Str -> List(Param)
set_param = |params, key, encoded_val| {
    found = List.any(params, |p| p.key == key)
    if found {
        List.map(params, |p| if p.key == key { { key, value: encoded_val } } else { p })
    } else {
        List.append(params, { key, value: encoded_val })
    }
}

unique_keys : List(Param), List(Param) -> List(Str)
unique_keys = |a, b| {
    raw = List.concat(List.map(a, |p| p.key), List.map(b, |p| p.key))
    deduped = List.fold(raw, [], |acc, k| if List.any(acc, |x| x == k) { acc } else { List.append(acc, k) })
    List.fold(deduped, [], |sorted, k| {
        split = List.fold(sorted, { before: [], after: [], placed: Bool.False }, |acc, cur| {
            if !acc.placed and str_lt(k, cur) {
                { before: List.append(acc.before, k), after: List.append(acc.after, cur), placed: Bool.True }
            } else if acc.placed {
                { ..acc, after: List.append(acc.after, cur) }
            } else {
                { ..acc, before: List.append(acc.before, cur) }
            }
        })
        if split.placed { List.concat(split.before, split.after) } else { List.append(split.before, k) }
    })
}

vals_for_key : List(Param), Str -> Str
vals_for_key = |params, key| Str.join_with(List.map(List.keep_if(params, |p| p.key == key), |p| p.value), ",")

diff_part : Str, Str, Str -> Str
diff_part = |label, a, b| if a == b { "${label}: same (${shown(a)})" } else { "${label}: ${shown(a)} -> ${shown(b)}" }

diff_urls : ParsedUrl, ParsedUrl -> List(Str)
diff_urls = |a, b| {
    base = [
        diff_part("Scheme", a.scheme, b.scheme),
        diff_part("Host", a.host, b.host),
        diff_part("Path", a.path, b.path),
        diff_part("Fragment", a.fragment, b.fragment),
    ]
    qa = parse_query(a.query)
    qb = parse_query(b.query)
    keys = unique_keys(qa, qb)
    param_lines = List.map(keys, |k| {
        has_a = List.any(qa, |p| p.key == k)
        has_b = List.any(qb, |p| p.key == k)
        va = vals_for_key(qa, k)
        vb = vals_for_key(qb, k)
        if has_a and !has_b {
            "Param ${k}: removed (${va})"
        } else if !has_a and has_b {
            "Param ${k}: added (${vb})"
        } else if va == vb {
            "Param ${k}: same (${va})"
        } else {
            "Param ${k}: ${va} -> ${vb}"
        }
    })
    if List.is_empty(param_lines) {
        List.append(base, "Params: none")
    } else {
        List.concat(base, param_lines)
    }
}

## ---- Workspace Helpers ------------------------------------------------------

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 40 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
}

has_workspace_state : Model -> Bool
has_workspace_state = |model| !List.is_empty(model.presets) or model.pinned or model.ws_rev > 0 or !List.is_empty(model.ws_history)

push_history : List(Str), Str -> List(Str)
push_history = |hist, entry| {
    if entry == "" {
        hist
    } else {
        appended = List.append(hist, entry)
        len = List.len(appended)
        if len > max_history { List.drop_first(appended, len - max_history) } else { appended }
    }
}

bump_ws : Model, Str -> Model
bump_ws = |model, cmd| {
    ..model,
    ws_rev: if model.ws_rev < 18446744073709551615 { model.ws_rev + 1 } else { model.ws_rev },
    ws_history: push_history(model.ws_history, cmd),
}

with_ws_if_active : Model, Str -> Model
with_ws_if_active = |model, cmd| {
    if has_workspace_state(model) {
        bump_ws(model, cmd)
    } else {
        model
    }
}

upsert_preset : List(Preset), Str, Str -> Try(List(Preset), [Full])
upsert_preset = |presets, name, cmd| {
    if List.any(presets, |p| p.name == name) {
        Ok(List.map(presets, |p| if p.name == name { { name, command: cmd } } else { p }))
    } else if List.len(presets) >= max_presets {
        Err(Full)
    } else {
        Ok(List.append(presets, { name, command: cmd }))
    }
}

## ---- Command Dispatch -------------------------------------------------------

apply : Model, List(Str), U64 -> Model
apply = |model, words, depth| match arg(words, 0) {
    "encode" => {
        if List.len(words) < 2 {
            { ..model, ok: Bool.False, message: "Try encode a b&c to percent-encode a component." }
        } else {
            text = Str.join_with(List.drop_first(words, 1), " ")
            encoded = encode_text(text)
            cmd = "encode ${text}"
            with_ws_if_active({ ..model, command: cmd, active_url: "", result: ["Encoded: ${encoded}"], ok: Bool.True, message: "${text} encodes to ${encoded}." }, cmd)
        }
    }
    "decode" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try decode a%20b%26c to decode one component." }
        } else {
            raw_arg = arg(words, 1)
            match decode_text(raw_arg, Bool.False) {
                Ok(decoded) => {
                    cmd = "decode ${raw_arg}"
                    with_ws_if_active({ ..model, command: cmd, active_url: "", result: ["Decoded: ${decoded}"], ok: Bool.True, message: "${raw_arg} decodes to ${decoded}." }, cmd)
                }
                Err(why) => { ..model, ok: Bool.False, message: why }
            }
        }
    }
    "encode-form" => {
        if List.len(words) < 2 {
            { ..model, ok: Bool.False, message: "Try encode-form a b&c to form-encode a component (+ for space)." }
        } else {
            text = Str.join_with(List.drop_first(words, 1), " ")
            encoded = encode_form_text(text)
            cmd = "encode-form ${text}"
            bump_ws({ ..model, command: cmd, active_url: "", result: ["Form-encoded: ${encoded}"], ok: Bool.True, message: "${text} form-encodes to ${encoded}." }, cmd)
        }
    }
    "decode-form" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try decode-form a+b%26c to decode a form component (+ as space)." }
        } else {
            raw_arg = arg(words, 1)
            match decode_text(raw_arg, Bool.True) {
                Ok(decoded) => {
                    cmd = "decode-form ${raw_arg}"
                    bump_ws({ ..model, command: cmd, active_url: "", result: ["Form-decoded: ${decoded}"], ok: Bool.True, message: "${raw_arg} form-decodes to ${decoded}." }, cmd)
                }
                Err(why) => { ..model, ok: Bool.False, message: why }
            }
        }
    }
    "parse" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try parse https://x.test/p?q=1#f to split a URL into its five parts." }
        } else {
            url = arg(words, 1)
            match parse_url_parts(url) {
                Ok(parsed) => {
                    cmd = "parse ${url}"
                    with_ws_if_active({ ..model, command: cmd, active_url: url, result: format_parsed_url(parsed), ok: Bool.True, message: "Parsed ${url} into five parts." }, cmd)
                }
                Err(_) => { ..model, ok: Bool.False, message: "Enter an absolute URL with a scheme and host, e.g. parse https://x.test/p?q=1#f." }
            }
        }
    }
    "param" => apply_param(model, words)
    "diff" => {
        if List.len(words) != 3 {
            { ..model, ok: Bool.False, message: "Enter diff and two absolute URLs, e.g. diff https://a.test/p?x=1 https://a.test/p?x=2&y=3." }
        } else {
            u1 = arg(words, 1)
            u2 = arg(words, 2)
            match (parse_url_parts(u1), parse_url_parts(u2)) {
                (Ok(p1), Ok(p2)) => {
                    cmd = "diff ${u1} ${u2}"
                    bump_ws({ ..model, command: cmd, result: diff_urls(p1, p2), ok: Bool.True, message: "Compared two URLs." }, cmd)
                }
                _ => { ..model, ok: Bool.False, message: "Both URLs in diff must be absolute URLs with scheme and host." }
            }
        }
    }
    "save" => {
        name = arg(words, 1)
        if List.len(words) != 2 or !is_valid_name(name) {
            { ..model, ok: Bool.False, message: "Use save <name> with 1 to 40 letters, digits, -, _ or .." }
        } else if model.command == "" {
            { ..model, ok: Bool.False, message: "Run a URL command before saving a preset." }
        } else {
            match upsert_preset(model.presets, name, model.command) {
                Err(Full) => { ..model, ok: Bool.False, message: "At most 16 presets can be saved. Use unsave <name> first." }
                Ok(presets) => bump_ws({ ..model, presets, ok: Bool.True, message: "Saved preset '${name}'." }, "save ${name}")
            }
        }
    }
    "load" => {
        name = arg(words, 1)
        if List.len(words) != 2 {
            fail(model, "Use load <name> to replay a saved preset.")
        } else if depth > 0 {
            fail(model, "Nested load is not allowed.")
        } else {
            match List.find_first(model.presets, |p| p.name == name) {
                Err(_) => fail(model, "No saved preset named '${name}'.")
                Ok(found) => {
                    replayed = run_raw(model, found.command, depth + 1)
                    if replayed.ok {
                        { ..replayed, message: "Loaded preset '${name}': ${replayed.message}" }
                    } else {
                        replayed
                    }
                }
            }
        }
    }
    "presets" => {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter presets on its own." }
        } else if List.is_empty(model.presets) {
            { ..model, result: ["No saved presets."], ok: Bool.True, message: "No saved presets yet. Use save <name>." }
        } else {
            rows = List.map(model.presets, |p| "${p.name}: ${p.command}")
            { ..model, result: rows, ok: Bool.True, message: "Listing ${List.len(model.presets).to_str()} saved preset(s)." }
        }
    }
    "unsave" => {
        name = arg(words, 1)
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Use unsave <name> to remove a preset." }
        } else if !List.any(model.presets, |p| p.name == name) {
            { ..model, ok: Bool.False, message: "No saved preset named '${name}'." }
        } else {
            next_presets = List.keep_if(model.presets, |p| p.name != name)
            bump_ws({ ..model, presets: next_presets, ok: Bool.True, message: "Removed preset '${name}'." }, "unsave ${name}")
        }
    }
    "history" => {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter history on its own." }
        } else {
            hist = effective_history(model)
            if List.is_empty(hist) {
                { ..model, result: ["No command history yet."], ok: Bool.True, message: "No commands recorded yet." }
            } else {
                rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
                { ..model, result: rows, ok: Bool.True, message: "Showing ${List.len(hist).to_str()} history entries." }
            }
        }
    }
    "pin" => {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter pin on its own." }
        } else {
            bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin")
        }
    }
    "unpin" => {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter unpin on its own." }
        } else {
            bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin")
        }
    }
    _ => { ..model, ok: Bool.False, message: "Try encode a b&c, decode a%20b%26c or parse https://x.test/p?q=1#f." }
}

apply_param : Model, List(Str) -> Model
apply_param = |model, words| {
    if model.active_url == "" {
        { ..model, ok: Bool.False, message: "Parse a URL first (e.g. parse https://x.test/p?b=2&a=1) before editing params." }
    } else {
        match parse_url_parts(model.active_url) {
            Err(_) => { ..model, ok: Bool.False, message: "Active URL could not be parsed." }
            Ok(parsed) => {
                params = parse_query(parsed.query)
                match arg(words, 1) {
                    "set" => {
                        if List.len(words) < 4 {
                            { ..model, ok: Bool.False, message: "Use param set <key> <value>." }
                        } else {
                            key = encode_text(arg(words, 2))
                            val = encode_text(Str.join_with(List.drop_first(words, 3), " "))
                            updated = { ..parsed, query: render_query(set_param(params, key, val)) }
                            next_url = rebuild_url(updated)
                            cmd = "parse ${next_url}"
                            bump_ws({ ..model, command: cmd, active_url: next_url, result: List.append(format_parsed_url(updated), "URL: ${next_url}"), ok: Bool.True, message: "Set query parameter '${key}'." }, Str.join_with(words, " "))
                        }
                    }
                    "del" => {
                        if List.len(words) != 3 {
                            { ..model, ok: Bool.False, message: "Use param del <key>." }
                        } else {
                            key = arg(words, 2)
                            updated = { ..parsed, query: render_query(List.keep_if(params, |p| p.key != key)) }
                            next_url = rebuild_url(updated)
                            cmd = "parse ${next_url}"
                            bump_ws({ ..model, command: cmd, active_url: next_url, result: List.append(format_parsed_url(updated), "URL: ${next_url}"), ok: Bool.True, message: "Removed query parameter '${key}'." }, Str.join_with(words, " "))
                        }
                    }
                    "sort" => {
                        if List.len(words) != 2 {
                            { ..model, ok: Bool.False, message: "Use param sort on its own." }
                        } else {
                            updated = { ..parsed, query: render_query(sort_params(params)) }
                            next_url = rebuild_url(updated)
                            cmd = "parse ${next_url}"
                            bump_ws({ ..model, command: cmd, active_url: next_url, result: List.append(format_parsed_url(updated), "URL: ${next_url}"), ok: Bool.True, message: "Sorted query parameters canonically." }, "param sort")
                        }
                    }
                    _ => { ..model, ok: Bool.False, message: "Use param set <key> <value>, param del <key>, or param sort." }
                }
            }
        }
    }
}

lines : Model -> List(Str)
lines = |model| model.result

## ---- Records, Graph Plan & Persistence Hint ---------------------------------

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.command != "" { 1 } else { 0 }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else if model.command != "" {
        [model.command]
    } else {
        []
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.command == "" and List.is_empty(model.presets) and List.is_empty(model.ws_history) {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

workspace_export_json : Model -> RocJson
workspace_export_json = |model| {
    hist = effective_history(model)
    RocJson.Object([
        { key: "schema", value: RocJson.String("id.workspace/v1") },
        { key: "app_id", value: RocJson.String(app_id) },
        { key: "rev", value: RocJson.Number(effective_rev(model).to_str()) },
        { key: "pinned", value: RocJson.Bool(model.pinned) },
        { key: "preset_count", value: RocJson.Number(List.len(model.presets).to_str()) },
        { key: "history_count", value: RocJson.Number(List.len(hist).to_str()) },
        {
            key: "presets",
            value: RocJson.Array(List.map(model.presets, |p| RocJson.Object([
                { key: "name", value: RocJson.String(p.name) },
                { key: "command", value: RocJson.String(p.command) },
            ]))),
        },
        { key: "history", value: RocJson.Array(List.map(hist, |h| RocJson.String(h))) },
    ])
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot_body(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String(app_id) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "ok", value: RocJson.Bool(model.ok) },
        { key: "lines", value: RocJson.Array(List.map(model.result, |l| RocJson.String(l))) },
        { key: "workspace_schema", value: RocJson.String("id.workspace/v1") },
        { key: "persistence_hint", value: RocJson.String(persistence_hint(model)) },
        { key: "workspace_export", value: workspace_export_json(model) },
        { key: "graph_proposal", value: RocJson.String(graph_proposal_str(model)) },
    ])
    match RocJson.encode_document(doc) {
        Ok(text) => text
        Err(_) => Panel.records(panel(model))
    }
}

## ---- Dual-Mode Snapshot / Restore -------------------------------------------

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
    if !has_workspace_state(model) {
        model.command
    } else {
        doc = RocJson.Object([
            { key: "schema", value: RocJson.String("id.workspace/v1") },
            { key: "v", value: RocJson.Number("1") },
            { key: "app_id", value: RocJson.String(app_id) },
            { key: "command", value: RocJson.String(model.command) },
            { key: "active_url", value: RocJson.String(model.active_url) },
            { key: "pinned", value: RocJson.Bool(model.pinned) },
            { key: "ws_rev", value: RocJson.Number(model.ws_rev.to_str()) },
            {
                key: "presets",
                value: RocJson.Array(List.map(model.presets, |p| RocJson.Object([
                    { key: "name", value: RocJson.String(p.name) },
                    { key: "command", value: RocJson.String(p.command) },
                ]))),
            },
            { key: "history", value: RocJson.Array(List.map(model.ws_history, |h| RocJson.String(h))) },
        ])
        match RocJson.encode(doc) {
            Ok(text) => text
            Err(_) => model.command
        }
    }
}

json_str : RocJson, Str -> Try(Str, [Bad])
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

json_bool : RocJson, Str -> Try(Bool, [Bad])
json_bool = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

json_u64 : RocJson, Str -> Try(U64, [Bad])
json_u64 = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) if n <= 999999999999999999 => Ok(n)
            _ => Err(Bad)
        }
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

json_array : RocJson, Str -> Try(List(RocJson), [Bad])
json_array = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => Ok(items)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

restore_json : Str -> Model
restore_json = |text| {
    match RocJson.decode_bounded(text, 65536) {
        Err(_) => init(0)
        Ok(doc) => {
            schema_ok = json_str(doc, "schema") == Ok("id.workspace/v1")
            app_ok = json_str(doc, "app_id") == Ok(app_id)
            if !schema_ok or !app_ok {
                init(0)
            } else {
                cmd = json_str(doc, "command") ?? ""
                active_url = json_str(doc, "active_url") ?? ""
                pinned = json_bool(doc, "pinned") ?? Bool.False
                ws_rev = json_u64(doc, "ws_rev") ?? 0
                raw_presets = json_array(doc, "presets") ?? []
                raw_history = json_array(doc, "history") ?? []
                presets = List.fold(List.take_first(raw_presets, max_presets), [], |acc, item| {
                    pname = json_str(item, "name") ?? ""
                    pcmd = json_str(item, "command") ?? ""
                    if is_valid_name(pname) and pcmd != "" and Str.count_utf8_bytes(pcmd) <= max_command_bytes and !List.any(acc, |p| p.name == pname) {
                        List.append(acc, { name: pname, command: pcmd })
                    } else {
                        acc
                    }
                })
                ws_history = List.fold(List.take_first(raw_history, max_history), [], |acc, item| match RocJson.as_string(item) {
                    Ok(s) if s != "" and Str.count_utf8_bytes(s) <= max_command_bytes => List.append(acc, s)
                    _ => acc
                })
                base = if cmd == "" {
                    init(0)
                } else {
                    replayed = update(init(0), 1, cmd)
                    if replayed.ok { replayed } else { init(0) }
                }
                checked_url = if active_url != "" {
                    match parse_url_parts(active_url) {
                        Ok(_) => active_url
                        Err(_) => base.active_url
                    }
                } else {
                    base.active_url
                }
                { ..base, active_url: checked_url, presets, pinned, ws_rev, ws_history }
            }
        }
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if text == "" or Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else if Str.starts_with(text, "{") {
        restore_json(text)
    } else if Str.starts_with(text, "encode ") or Str.starts_with(text, "decode ") or Str.starts_with(text, "parse ") or Str.starts_with(text, "encode-form ") or Str.starts_with(text, "decode-form ") or Str.starts_with(text, "diff ") {
        replayed = update(init(0), 1, text)
        if replayed.ok { replayed } else { init(0) }
    } else {
        init(0)
    }
}

## ---- Existing Oracles (All 18 Preserved 100%) -------------------------------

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
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "parse https://x.test/p?q=1#f"))) == update(init(0), 1, "parse https://x.test/p?q=1#f")
expect Str.contains(records(example(init(0))), "a%20b%26c")
expect Str.contains(view(example(init(0))), "URL and Percent-Encoding Workbench")
expect Str.contains(stdio_view(update(init(0), 1, "parse https://x.test/p?q=1#f")), "Fragment: f")

## ---- Hardened M4 Oracles ----------------------------------------------------

# Form encoding (+ vs %20) and byte-offset diagnostics.
expect lines(update(init(0), 1, "encode-form hello world&more")) == ["Form-encoded: hello+world%26more"]
expect lines(update(init(0), 1, "decode-form hello+world%26more")) == ["Form-decoded: hello world&more"]
expect Str.contains(update(init(0), 1, "decode a%zz").message, "byte 1")
expect Str.contains(update(init(0), 1, "decode a%2").message, "byte 1")

# Long OAuth/S3 URL > 160 bytes succeeds up to 4096 bytes.
expect {
    long_tok = Str.from_utf8_lossy(List.repeat(97, 220))
    m = update(init(0), 1, "parse https://auth.example.test/oauth?token=${long_tok}")
    m.ok and List.contains(lines(m), "Host: auth.example.test")
}

# Query param workbench: set, sort, del.
expect {
    m0 = update(init(0), 1, "parse https://api.test/v1?z=9&a=1")
    m1 = update(m0, 1, "param set m hello world")
    m2 = update(m1, 1, "param sort")
    m3 = update(m2, 1, "param del z")
    m1.ok and List.contains(lines(m2), "Query: a=1&m=hello%20world&z=9") and List.contains(lines(m3), "Query: a=1&m=hello%20world")
}

# Diff two URLs.
expect {
    d = update(init(0), 1, "diff https://a.test/p?x=1&old=yes https://a.test/q?x=2&new=ok")
    d.ok and List.contains(lines(d), "Path: /p -> /q") and List.contains(lines(d), "Param old: removed (yes)") and List.contains(lines(d), "Param new: added (ok)") and List.contains(lines(d), "Param x: 1 -> 2")
}

# Workspace presets, pin/unpin, history, Graph.plan, Dual-Mode snapshot/restore.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "save demo")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "parse https://x.test/p?q=1")
    m4 = update(m3, 1, "load demo")
    snap = snapshot_body(m2)
    restored = restore_body(snap)
    rec = records(m2)
    snapshot_body(m0) == "encode a b&c"
    and Str.starts_with(snap, "{")
    and restored.presets == m2.presets
    and restored.pinned == Bool.True
    and restored.command == m2.command
    and List.contains(lines(m4), "Encoded: a%20b%26c")
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and Str.contains(records(m0), "\"persistence_hint\":\"auto_saved\"")
    and restore_body("{bad json") == init(0)
}

# Regression (F1): direct recursive preset and mutually recursive presets fail cleanly without stack overflow.
expect {
    direct = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"loop\",\"command\":\"load loop\"}],\"history\":[]}")
    r_direct = update(direct, 1, "load loop")
    mutual = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"a\",\"command\":\"load b\"},{\"name\":\"b\",\"command\":\"load a\"}],\"history\":[]}")
    r_mutual = update(mutual, 1, "load a")
    !r_direct.ok
    and r_direct.message == "Nested load is not allowed."
    and !r_mutual.ok
    and r_mutual.message == "Nested load is not allowed."
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    after.ok and after.pinned
}
