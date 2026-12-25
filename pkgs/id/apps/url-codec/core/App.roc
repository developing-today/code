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

Preset : { name : Str, command : Str }

ParsedUrl : {
    scheme : Str,
    host : Str,
    path : Str,
    query : Str,
    fragment : Str,
}

Param : { key : Str, value : Str }

## Arcade challenge state. `on` stays true after a win/lose banner until the
## player leaves with `challenge off` or `lab`, so the final state snapshots.
ChallengeState : {
    on : Bool,
    round : U64,
    score : I64,
    streak : U64,
    attempts : U64,
    resolved : Bool,
    over : Bool,
    won : Bool,
    hinted : Bool,
    last_answer : Str,
    level : U64,
    lives : U64,
    banked : I64,
    vault : I64,
    can_undo : Bool,
    undo_used : Bool,
    prev_score : I64,
    prev_attempts : U64,
    prev_streak : U64,
    prev_hinted : Bool,
    prev_last : Str,
}

ChallengeRound : { task : Str, prompt : Str, answer : Str, alt : Str, clue : Str }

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
    game : ChallengeState,
}

default_game : ChallengeState
default_game = {
    on: Bool.False,
    round: 0,
    score: 0,
    streak: 0,
    attempts: 0,
    resolved: Bool.False,
    over: Bool.False,
    won: Bool.False,
    hinted: Bool.False,
    last_answer: "",
    level: 1,
    lives: 3,
    banked: 0,
    vault: 0,
    can_undo: Bool.False,
    undo_used: Bool.False,
    prev_score: 0,
    prev_attempts: 0,
    prev_streak: 0,
    prev_hinted: Bool.False,
    prev_last: "",
}

button_row = "[Example] [Challenge] [Hint] [Undo] [Next] [Help] [Reset]"

## State-aware declared rows: every label is a real command (lowercased by
## the host deck / text box / terminal), so no button is ever dead.
button_row_for : Model -> Str
button_row_for = |model| {
    if !model.game.on {
        button_row
    } else if model.game.over and model.game.won and model.game.level == 1 {
        "[Next] [Bank] [Challenge] [Lab] [Help] [Reset]"
    } else if model.game.over {
        "[Challenge] [Bank] [Lab] [Help] [Reset]"
    } else if model.game.resolved {
        "[Next] [Bank] [Status] [Lab] [Help] [Reset]"
    } else {
        "[Hint] [Undo] [Status] [Lab] [Help] [Reset]"
    }
}

title = "URL and Percent-Encoding Workbench"
app_id = "url-codec"
help = "Enter encode, decode, encode-form, decode-form, parse, param set/del/sort, diff, save, load, presets, unsave, history, pin or unpin. Try encode a b&c, or challenge for arcade mode: answer <text> (a), hint (h, costs points), undo (u, once/round), bank after a round, next (n), status, restart, lab/quit to exit."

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
layout = |model, _w, _h| Str.concat(Panel.with_help(panel(model), "Try an example"), view_suffix(model))

stdio_view : Model -> Str
stdio_view = |model| Str.concat(Panel.text(panel(model)), view_suffix(model))

## Button row (50 cols) is always declared; during a challenge the goal /
## score / round / streak line and the current prompt sit above it, with
## DANGER flagged when the next answer is the last attempt of the round.
view_suffix : Model -> Str
view_suffix = |model| {
    if model.game.on {
        game = model.game
        danger = if !game.over and game.lives == 1 { " DANGER: 1 life left!" } else if !game.over and !game.resolved and game.attempts == 2 { " DANGER: last attempt!" } else { "" }
        status = "Goal ${goal_for_level(game.level).to_str()} | Score ${game.score.to_str()} | Banked ${game.banked.to_str()} | Vault ${game.vault.to_str()}"
        status2 = "Level ${game.level.to_str()} | Round ${game.round.to_str()}/5 | Streak ${game.streak.to_str()} | Lives ${game.lives.to_str()} | Tries ${game.attempts.to_str()}/3${danger}"
        prompt_line = if game.over and game.won and game.level == 1 {
            "Level 1 WIN - enter next or bank to bank your points and start Level 2, or lab to exit."
        } else if game.over {
            "Challenge over - enter challenge to play again or lab to exit."
        } else {
            round_line(game.level, game.round)
        }
        "\n${status}\n${status2}\n${prompt_line}\n${button_row_for(model)}"
    } else {
        "\n${button_row}"
    }
}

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
    game: default_game,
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

valid_scheme : Str -> Bool
valid_scheme = |scheme| {
    bytes = Str.to_utf8(scheme)
    first = List.get(bytes, 0) ?? 0
    !List.is_empty(bytes)
    and ((first >= 97 and first <= 122) or (first >= 65 and first <= 90))
    and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 43 or b == 45 or b == 46)
}

valid_host : Str -> Bool
valid_host = |host| {
    bytes = Str.to_utf8(host)
    !List.is_empty(bytes)
    and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 46 or b == 95 or b == 58)
}

## Every % in the URL must start a two-hex-digit escape.
valid_pct_escapes : Str -> Bool
valid_pct_escapes = |url| pct_scan(Str.to_utf8(url), 0)

pct_scan : List(U8), U64 -> Bool
pct_scan = |bytes, idx| {
    if idx >= List.len(bytes) {
        Bool.True
    } else if (List.get(bytes, idx) ?? 0) == 37 {
        match (hex_value(List.get(bytes, idx + 1) ?? 0), hex_value(List.get(bytes, idx + 2) ?? 0)) {
            (Ok(_), Ok(_)) => pct_scan(bytes, idx + 3)
            _ => Bool.False
        }
    } else {
        pct_scan(bytes, idx + 1)
    }
}

parse_url_parts : Str -> Try(ParsedUrl, Str)
parse_url_parts = |url| {
    frag_split = split_once(url, "#")
    query_split = split_once(frag_split.before, "?")
    scheme_split = split_once(query_split.before, "://")
    if !scheme_split.found or !valid_scheme(scheme_split.before) or !valid_pct_escapes(url) {
        Err("BAD")
    } else {
        host_split = split_once(scheme_split.after, "/")
        if host_split.before == "" or !valid_host(host_split.before) {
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

## Text aliases drive exactly the same commands as the declared buttons.
canonical_word : Str -> Str
canonical_word = |word| match word {
    "play" => "challenge"
    "start" => "challenge"
    "a" => "answer"
    "h" => "hint"
    "u" => "undo"
    "b" => "bank"
    "n" => "next"
    "quit" => "lab"
    "exit" => "lab"
    _ => word
}

apply : Model, List(Str), U64 -> Model
apply = |model, words, depth| match canonical_word(Commands.arg(words, 0)) {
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
            raw_arg = Commands.arg(words, 1)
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
            raw_arg = Commands.arg(words, 1)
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
            url = Commands.arg(words, 1)
            match parse_url_parts(url) {
                Ok(parsed) => {
                    cmd = "parse ${url}"
                    with_ws_if_active({ ..model, command: cmd, active_url: url, result: format_parsed_url(parsed), ok: Bool.True, message: "Parsed ${url} into five parts." }, cmd)
                }
                Err(_) => { ..model, ok: Bool.False, message: "Invalid URL: need a letter-led scheme, a plain host, and %XX escapes with two hex digits, e.g. parse https://x.test/p?q=1#f." }
            }
        }
    }
    "param" => apply_param(model, words)
    "diff" => {
        if List.len(words) != 3 {
            { ..model, ok: Bool.False, message: "Enter diff and two absolute URLs, e.g. diff https://a.test/p?x=1 https://a.test/p?x=2&y=3." }
        } else {
            u1 = Commands.arg(words, 1)
            u2 = Commands.arg(words, 2)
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
        name = Commands.arg(words, 1)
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
        name = Commands.arg(words, 1)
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
        name = Commands.arg(words, 1)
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
    "challenge" => {
        if List.len(words) == 1 {
            if model.game.on and !model.game.over {
                fail(model, "Challenge already running (Level ${model.game.level.to_str()} round ${model.game.round.to_str()}/5, score ${model.game.score.to_str()}). Enter restart to start over, or lab to exit - nothing was reset.")
            } else {
                start_challenge(model)
            }
        } else if List.len(words) == 2 and Commands.arg(words, 1) == "off" {
            exit_challenge(model)
        } else if List.len(words) == 2 and Commands.arg(words, 1) == "restart" {
            start_challenge(model)
        } else {
            fail(model, "Use challenge to start, restart to restart, challenge off or lab to exit, answer <text>, hint, undo, bank, status, or next.")
        }
    }
    "restart" => {
        if List.len(words) != 1 {
            fail(model, "Enter restart on its own to restart the challenge from Level 1.")
        } else {
            start_challenge(model)
        }
    }
    "answer" => answer_challenge(model, words)
    "hint" => {
        if List.len(words) != 1 {
            fail(model, "Enter hint on its own during a challenge round.")
        } else {
            hint_challenge(model)
        }
    }
    "undo" => {
        if List.len(words) != 1 {
            fail(model, "Enter undo on its own to undo your last wrong answer or hint (once per round, -10).")
        } else {
            undo_challenge(model)
        }
    }
    "bank" => {
        if List.len(words) != 1 {
            fail(model, "Enter bank on its own after a resolved round to protect your points.")
        } else {
            bank_challenge(model)
        }
    }
    "status" => {
        if List.len(words) != 1 {
            fail(model, "Enter status on its own during a challenge.")
        } else {
            status_challenge(model)
        }
    }
    "next" => {
        if List.len(words) != 1 {
            fail(model, "Enter next on its own after a challenge round is resolved.")
        } else {
            next_challenge(model)
        }
    }
    "lab" => {
        if List.len(words) != 1 {
            fail(model, "Enter lab on its own to leave challenge mode.")
        } else {
            exit_challenge(model)
        }
    }
    _ => { ..model, ok: Bool.False, message: "Unknown command '${Commands.arg(words, 0)}'. Try encode a b&c, decode a%20b%26c, parse https://x.test/p?q=1#f, challenge, or help." }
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
                match Commands.arg(words, 1) {
                    "set" => {
                        if List.len(words) < 4 {
                            { ..model, ok: Bool.False, message: "Use param set <key> <value>." }
                        } else {
                            key = encode_text(Commands.arg(words, 2))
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
                            raw_key = Commands.arg(words, 2)
                            ## `param set` stores the percent-encoded key, so
                            ## accept either the raw or the stored form.
                            key = if List.any(params, |p| p.key == raw_key) { raw_key } else { encode_text(raw_key) }
                            if !List.any(params, |p| p.key == key) {
                                { ..model, ok: Bool.False, message: "No query parameter named '${raw_key}' to delete. Nothing changed." }
                            } else {
                                updated = { ..parsed, query: render_query(List.keep_if(params, |p| p.key != key)) }
                                next_url = rebuild_url(updated)
                                cmd = "parse ${next_url}"
                                bump_ws({ ..model, command: cmd, active_url: next_url, result: List.append(format_parsed_url(updated), "URL: ${next_url}"), ok: Bool.True, message: "Removed query parameter '${key}'." }, Str.join_with(words, " "))
                            }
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

## ---- Arcade Challenge -------------------------------------------------------
##
## Two levels of five rounds, 3 attempts each, 3 lives. Level 1: goal 300,
## attempts score 100/60/30, hint -25, streak bonus +10. Banking a Level 1
## win (next/bank) vaults the points and starts Level 2: goal 400, harder
## rounds, 120/80/40, hint -35, streak bonus +15, +1 life (max 3). Failing
## a round costs a life and all unbanked points (`bank` after a resolved
## round protects them); 0 lives or finishing round 5 below goal is GAME
## OVER, graded D/F on progress. `undo` reverts one wrong answer or hint
## per round for -10. Judging is exact-match after trimming, except
## percent-escape hex case is insignificant and form-encode rounds accept
## both `+` and `%20`. Challenge play never touches the lab command,
## presets, or history tape, so exiting restores the prior lab.

challenge_rounds : List(ChallengeRound)
challenge_rounds = [
    {
        task: "Decode this path:",
        prompt: "/files/my%20report%20%28final%29.pdf",
        answer: "/files/my report (final).pdf",
        alt: "",
        clue: "%20 is a space; %28 and %29 are parentheses.",
    },
    {
        task: "Decode this form query value (+ means space):",
        prompt: "hello+world%21",
        answer: "hello world!",
        alt: "",
        clue: "In a form query + is a space, and %21 is !.",
    },
    {
        task: "Percent-encode this string:",
        prompt: "a b&c=d",
        answer: "a%20b%26c%3Dd",
        alt: "",
        clue: "Space, & and = must encode as %20, %26 and %3D.",
    },
    {
        task: "Double-encoded - give the fully decoded form:",
        prompt: "hello%2520world",
        answer: "hello world",
        alt: "",
        clue: "%25 is % itself, so decode twice: %2520 -> %20 -> space.",
    },
    {
        task: "Encode as a form query value:",
        prompt: "rock & roll",
        answer: "rock+%26+roll",
        alt: "rock%20%26%20roll",
        clue: "& must be %26; spaces may be + or %20 in a query value.",
    },
]

## Level 2 (unlocked by banking a Level 1 win): harder material, goal 400,
## attempts score 120/80/40, hint -35, streak bonus +15.
challenge_rounds2 : List(ChallengeRound)
challenge_rounds2 = [
    {
        task: "Percent-encode this string (UTF-8):",
        prompt: "café & tea",
        answer: "caf%C3%A9%20%26%20tea",
        alt: "",
        clue: "é is two UTF-8 bytes: %C3%A9. Space %20, & %26.",
    },
    {
        task: "Decode this price tag:",
        prompt: "%E2%82%AC100%20only%21",
        answer: "€100 only!",
        alt: "",
        clue: "%E2%82%AC is the euro sign; %20 space, %21 !.",
    },
    {
        task: "Percent-encode this string:",
        prompt: "100% sure?",
        answer: "100%25%20sure%3F",
        alt: "",
        clue: "A literal % encodes as %25; ? is %3F.",
    },
    {
        task: "Double-encoded - give the fully decoded form:",
        prompt: "a%252Fb%2520c",
        answer: "a/b c",
        alt: "",
        clue: "Decode twice: %252F -> %2F -> / and %2520 -> %20 -> space.",
    },
    {
        task: "Encode as a form query value:",
        prompt: "fish & chips!",
        answer: "fish+%26+chips%21",
        alt: "fish%20%26%20chips%21",
        clue: "& is %26 and ! is %21; spaces may be + or %20.",
    },
]

goal_for_level : U64 -> I64
goal_for_level = |level| if level >= 2 { 400 } else { 300 }

hint_cost : U64 -> I64
hint_cost = |level| if level >= 2 { 35 } else { 25 }

streak_bonus_for : U64 -> I64
streak_bonus_for = |level| if level >= 2 { 15 } else { 10 }

round_at : U64 -> ChallengeRound
round_at = |n| round_at_level(1, n)

round_at_level : U64, U64 -> ChallengeRound
round_at_level = |level, n| {
    rounds = if level >= 2 { challenge_rounds2 } else { challenge_rounds }
    match List.get(rounds, if n >= 1 { n - 1 } else { 0 }) {
        Ok(found) => found
        Err(_) => { task: "Decode this path:", prompt: "/files/my%20report%20%28final%29.pdf", answer: "/files/my report (final).pdf", alt: "", clue: "%20 is a space." }
    }
}

round_line : U64, U64 -> Str
round_line = |level, n| {
    current = round_at_level(level, n)
    "Round ${n.to_str()}/5: ${current.task} ${current.prompt}"
}

## Percent-escape hex case is not significant: a%2f == a%2F.
normalize_pct_hex : Str -> Str
normalize_pct_hex = |text| Str.from_utf8_lossy(normalize_bytes(Str.to_utf8(text), 0, []))

normalize_bytes : List(U8), U64, List(U8) -> List(U8)
normalize_bytes = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = List.get(bytes, idx) ?? 0
        h1 = List.get(bytes, idx + 1) ?? 0
        h2 = List.get(bytes, idx + 2) ?? 0
        if b == 37 and hex_value(h1) != Err(BadHex) and hex_value(h2) != Err(BadHex) {
            normalize_bytes(bytes, idx + 3, List.concat(acc, [37, upper_hex(h1), upper_hex(h2)]))
        } else {
            normalize_bytes(bytes, idx + 1, List.append(acc, b))
        }
    }
}

upper_hex : U8 -> U8
upper_hex = |b| if b >= 97 and b <= 102 { b - 32 } else { b }

is_correct_answer : ChallengeRound, Str -> Bool
is_correct_answer = |current, given| {
    norm = normalize_pct_hex(given)
    norm == normalize_pct_hex(current.answer) or (current.alt != "" and norm == normalize_pct_hex(current.alt))
}

points_for_attempt : U64 -> I64
points_for_attempt = |attempt_no| points_for(1, attempt_no)

points_for : U64, U64 -> I64
points_for = |level, attempt_no| {
    if level >= 2 {
        match attempt_no {
            1 => 120
            2 => 80
            _ => 40
        }
    } else {
        match attempt_no {
            1 => 100
            2 => 60
            _ => 30
        }
    }
}

grade_for : I64 -> Str
grade_for = |score| {
    if score >= 320 {
        "S"
    } else if score >= 310 {
        "A"
    } else if score >= 301 {
        "B"
    } else {
        "C"
    }
}

## Final campaign grade over vault + banked + score (Level 2 win).
campaign_grade : I64 -> Str
campaign_grade = |total| {
    if total >= 850 {
        "S"
    } else if total >= 780 {
        "A"
    } else if total >= 720 {
        "B"
    } else {
        "C"
    }
}

## A loss is graded on progress toward the level goal, not always C.
lose_grade : I64, I64 -> Str
lose_grade = |progress, goal| if progress * 2 >= goal { "D" } else { "F" }

## Remember the pre-move state so `undo` can revert one wrong answer/hint.
remember : ChallengeState -> ChallengeState
remember = |game| {
    ..game,
    can_undo: !game.undo_used,
    prev_score: game.score,
    prev_attempts: game.attempts,
    prev_streak: game.streak,
    prev_hinted: game.hinted,
    prev_last: game.last_answer,
}

start_challenge : Model -> Model
start_challenge = |model| {
    game = { ..default_game, on: Bool.True, round: 1 }
    {
        ..model,
        game,
        result: [
            "CHALLENGE MODE - reach 300 points in 5 rounds! 3 lives: failing a round costs a life and your unbanked points (bank after a round to protect them). Win to bank into Level 2 (goal 400).",
            round_line(1, 1),
            "Reply answer <text>. 3 attempts (100/60/30), hint -25, streak bonus +10, undo once per round (-10).",
        ],
        ok: Bool.True,
        message: "Challenge started. ${round_line(1, 1)}",
    }
}

exit_challenge : Model -> Model
exit_challenge = |model| {
    if !model.game.on {
        fail(model, "No challenge running - already in the lab. Enter challenge to start.")
    } else {
        {
            ..model,
            game: default_game,
            result: ["Challenge off. Back in the lab."],
            ok: Bool.True,
            message: "Back in the lab. Try encode a b&c, or challenge to play again.",
        }
    }
}

status_challenge : Model -> Model
status_challenge = |model| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else {
        danger = if !game.over and game.lives == 1 { " DANGER: 1 life left!" } else { "" }
        line = "Level ${game.level.to_str()} | Goal ${goal_for_level(game.level).to_str()} | Score ${game.score.to_str()} | Banked ${game.banked.to_str()} | Vault ${game.vault.to_str()} | Round ${game.round.to_str()}/5 | Streak ${game.streak.to_str()} | Lives ${game.lives.to_str()} | Tries ${game.attempts.to_str()}/3${danger}"
        { ..model, result: [line, if game.over { "Challenge over." } else { round_line(game.level, game.round) }], ok: Bool.True, message: line }
    }
}

undo_challenge : Model -> Model
undo_challenge = |model| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else if game.over or game.resolved {
        fail(model, "Nothing to undo: the round is already resolved. Enter next, bank, challenge, or lab.")
    } else if game.undo_used {
        fail(model, "Undo already used this round. Answer, hint, or lab.")
    } else if !game.can_undo {
        fail(model, "Nothing to undo yet this round. Undo reverts your last wrong answer or hint (-10).")
    } else {
        new_score = game.prev_score - 10
        {
            ..model,
            game: { ..game, score: new_score, attempts: game.prev_attempts, streak: game.prev_streak, hinted: game.prev_hinted, last_answer: game.prev_last, can_undo: Bool.False, undo_used: Bool.True },
            result: ["Undone (-10, score ${new_score.to_str()}). Tries ${game.prev_attempts.to_str()}/3.", round_line(game.level, game.round)],
            ok: Bool.True,
            message: "Undone (-10). ${round_line(game.level, game.round)}",
        }
    }
}

## Bank unbanked points after a resolved round so a later failed round
## cannot take them; after a Level 1 win, bank starts Level 2; after the
## final win, bank vaults the campaign total.
bank_challenge : Model -> Model
bank_challenge = |model| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else if game.over and game.won and game.level == 1 {
        start_level2(model)
    } else if game.over and game.won {
        if game.score + game.banked == 0 {
            fail(model, "Campaign total already banked in the vault (${game.vault.to_str()}). Enter challenge to play again or lab to exit.")
        } else {
            total = game.vault + game.banked + game.score
            {
                ..model,
                game: { ..game, vault: total, banked: 0, score: 0 },
                result: ["Banked! Campaign total ${total.to_str()} in the vault. Grade ${campaign_grade(total)}"],
                ok: Bool.True,
                message: "Banked campaign total ${total.to_str()}. Grade ${campaign_grade(total)} Enter challenge to play again or lab to exit.",
            }
        }
    } else if game.over {
        fail(model, "Challenge over - nothing to bank. Enter challenge to play again or lab to exit.")
    } else if !game.resolved {
        fail(model, "Bank after the round resolves: answer first, then bank to protect your points.")
    } else if game.score <= 0 {
        fail(model, "No unbanked points to bank (score ${game.score.to_str()}, banked ${game.banked.to_str()}). Enter next.")
    } else {
        new_banked = game.banked + game.score
        {
            ..model,
            game: { ..game, banked: new_banked, score: 0 },
            result: ["Banked ${game.score.to_str()} points. Banked ${new_banked.to_str()} is safe from a failed round. Enter next."],
            ok: Bool.True,
            message: "Banked. Banked ${new_banked.to_str()} safe. Enter next for round ${(game.round + 1).to_str()}/5.",
        }
    }
}

start_level2 : Model -> Model
start_level2 = |model| {
    game = model.game
    vaulted = game.vault + game.banked + game.score
    lives = if game.lives >= 3 { 3 } else { game.lives + 1 }
    {
        ..model,
        game: { ..default_game, on: Bool.True, round: 1, level: 2, lives, vault: vaulted },
        result: [
            "Banked ${vaulted.to_str()} points in the vault. LEVEL 2 - reach 400 points in 5 harder rounds! Lives ${lives.to_str()}.",
            round_line(2, 1),
            "Reply answer <text>. 3 attempts (120/80/40), hint -35, streak bonus +15, undo once per round (-10).",
        ],
        ok: Bool.True,
        message: "Level 2 started. Vault ${vaulted.to_str()}. ${round_line(2, 1)}",
    }
}

answer_challenge : Model, List(Str) -> Model
answer_challenge = |model, words| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else if game.over {
        fail(model, "Challenge over. Enter challenge to play again or lab to exit.")
    } else if game.resolved {
        fail(model, "Round already resolved. Enter next to advance, or bank to protect your points.")
    } else if List.len(words) < 2 {
        fail(model, "Use answer <text> to answer the challenge round.")
    } else {
        given = Str.join_with(List.drop_first(words, 1), " ")
        current = round_at_level(game.level, game.round)
        attempt_no = game.attempts + 1
        goal = goal_for_level(game.level)
        if is_correct_answer(current, given) {
            base_pts = points_for(game.level, attempt_no)
            new_streak = game.streak + 1
            bonus = if new_streak >= 2 { streak_bonus_for(game.level) } else { 0 }
            pts = base_pts + bonus
            new_score = game.score + pts
            progress = game.banked + new_score
            won = progress >= goal
            over = won or game.round >= 5
            banner = if won and game.level == 1 {
                "WIN! Goal 300 reached with ${progress.to_str()} points. Grade ${grade_for(progress)} Enter next or bank to bank them and start Level 2 (goal 400), or lab to exit."
            } else if won {
                total = game.vault + progress
                "WIN! CHAMPION - Level 2 goal 400 reached. Campaign total ${total.to_str()} points. Grade ${campaign_grade(total)} Enter bank to vault it, challenge to play again, or lab to exit."
            } else if over {
                "GAME OVER - LOSE ${progress.to_str()}/${goal.to_str()} after 5 rounds. Grade ${lose_grade(progress, goal)}. Enter challenge to retry or lab to exit."
            } else {
                "Round resolved. Enter bank to protect points, or next for round ${(game.round + 1).to_str()}/5."
            }
            {
                ..model,
                game: { ..game, score: new_score, streak: new_streak, attempts: attempt_no, resolved: Bool.True, over, won, last_answer: given, can_undo: Bool.False },
                result: ["Correct! +${pts.to_str()} points (${base_pts.to_str()} base + ${bonus.to_str()} streak bonus).", banner],
                ok: Bool.True,
                message: banner,
            }
        } else if attempt_no >= 3 {
            new_lives = if game.lives >= 1 { game.lives - 1 } else { 0 }
            lost_unbanked = if game.score > 0 { game.score } else { 0 }
            new_score = if game.score > 0 { 0 } else { game.score }
            over = game.round >= 5 or new_lives == 0
            progress = game.banked + new_score
            banner = if new_lives == 0 {
                "GAME OVER - out of lives. ${progress.to_str()}/${goal.to_str()}. Grade ${lose_grade(progress, goal)}. Enter challenge to retry or lab to exit."
            } else if over {
                "GAME OVER - LOSE ${progress.to_str()}/${goal.to_str()} after 5 rounds. Grade ${lose_grade(progress, goal)}. Enter challenge to retry or lab to exit."
            } else {
                life_danger = if new_lives == 1 { " - DANGER: 1 life left!" } else { "" }
                "Life lost (${new_lives.to_str()} left${life_danger}). Unbanked points lost: ${lost_unbanked.to_str()} (banked ${game.banked.to_str()} safe). Enter next for round ${(game.round + 1).to_str()}/5."
            }
            {
                ..model,
                game: { ..game, score: new_score, lives: new_lives, streak: 0, attempts: attempt_no, resolved: Bool.True, over, won: Bool.False, last_answer: given, can_undo: Bool.False },
                result: ["Out of attempts. The answer was: ${current.answer}", banner],
                ok: Bool.False,
                message: "Out of attempts. The answer was: ${current.answer} ${banner}",
            }
        } else {
            left = 3 - attempt_no
            danger = if left == 1 { " DANGER: last attempt!" } else { "" }
            life_note = if game.lives == 1 { " DANGER: 1 life left!" } else { "" }
            {
                ..model,
                game: { ..remember(game), attempts: attempt_no, last_answer: given },
                result: ["Not quite. ${left.to_str()} attempt(s) left.${danger}${life_note}", round_line(game.level, game.round)],
                ok: Bool.False,
                message: "Wrong answer. ${left.to_str()} attempt(s) left.${danger}${life_note}",
            }
        }
    }
}

first_diff_pos : List(U8), List(U8), U64 -> U64
first_diff_pos = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Ok(x), Ok(y)) => if x == y { first_diff_pos(a, b, i + 1) } else { i + 1 }
    _ => i + 1
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else if game.over {
        fail(model, "Challenge over - no hint available. Enter challenge to play again or lab to exit.")
    } else if game.resolved {
        fail(model, "Round already resolved - no hint needed. Enter next, or bank to protect your points.")
    } else {
        current = round_at_level(game.level, game.round)
        diff_note = if game.last_answer == "" {
            ""
        } else {
            pos = first_diff_pos(Str.to_utf8(game.last_answer), Str.to_utf8(current.answer), 0)
            " Your last answer first differs at character ${pos.to_str()}."
        }
        if game.hinted {
            {
                ..model,
                result: ["Hint (already paid): ${current.clue}${diff_note}", round_line(game.level, game.round)],
                ok: Bool.True,
                message: "Hint: ${current.clue}${diff_note}",
            }
        } else {
            cost = hint_cost(game.level)
            new_score = game.score - cost
            {
                ..model,
                game: { ..remember(game), score: new_score, hinted: Bool.True },
                result: ["Hint (-${cost.to_str()}, score ${new_score.to_str()}): ${current.clue}${diff_note}", round_line(game.level, game.round)],
                ok: Bool.True,
                message: "Hint (-${cost.to_str()}): ${current.clue}${diff_note}",
            }
        }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    game = model.game
    if !game.on {
        fail(model, "No challenge running. Enter challenge to start a round.")
    } else if game.over and game.won and game.level == 1 {
        start_level2(model)
    } else if game.over {
        fail(model, "Challenge over. Enter challenge to play again or lab to exit.")
    } else if !game.resolved {
        fail(model, "Answer the current round first (answer <text>), or hint for a clue.")
    } else {
        next_round = game.round + 1
        {
            ..model,
            game: { ..game, round: next_round, attempts: 0, resolved: Bool.False, hinted: Bool.False, last_answer: "", can_undo: Bool.False, undo_used: Bool.False, prev_last: "" },
            result: [round_line(game.level, next_round), "Reply answer <text>. 3 attempts, hint -${hint_cost(game.level).to_str()}, streak bonus +${streak_bonus_for(game.level).to_str()}."],
            ok: Bool.True,
            message: round_line(game.level, next_round),
        }
    }
}

lines : Model -> List(Str)
lines = |model| model.result

## ---- Records, Graph Plan & Persistence Hint ---------------------------------

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.command != "" or model.game.on { 1 } else { 0 }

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
    } else if model.command == "" and !model.game.on and List.is_empty(model.presets) and List.is_empty(model.ws_history) {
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
        { key: "history", value: RocJson.from_strings(hist) },
    ])
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String(app_id) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "ok", value: RocJson.Bool(model.ok) },
        { key: "lines", value: RocJson.from_strings(model.result) },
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

snapshot : Model -> Str
snapshot = |model| {
    if !has_workspace_state(model) and !model.game.on {
        model.command
    } else {
        base_fields = [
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
            { key: "history", value: RocJson.from_strings(model.ws_history) },
        ]
        ## Challenge fields are added only while a challenge is on (including
        ## after a win/lose banner), so lab-only snapshots stay byte-identical
        ## to the legacy form and legacy snapshots restore with challenge off.
        ## The panel result/message/ok ride along so a mid-round restore is
        ## exact, not a replay of the underlying lab command.
        game_fields = if model.game.on {
            [
                {
                    key: "challenge",
                    value: RocJson.Object([
                        { key: "on", value: RocJson.Bool(model.game.on) },
                        { key: "round", value: RocJson.Number(model.game.round.to_str()) },
                        { key: "score", value: RocJson.Number(model.game.score.to_str()) },
                        { key: "streak", value: RocJson.Number(model.game.streak.to_str()) },
                        { key: "attempts", value: RocJson.Number(model.game.attempts.to_str()) },
                        { key: "resolved", value: RocJson.Bool(model.game.resolved) },
                        { key: "over", value: RocJson.Bool(model.game.over) },
                        { key: "won", value: RocJson.Bool(model.game.won) },
                        { key: "hinted", value: RocJson.Bool(model.game.hinted) },
                        { key: "last_answer", value: RocJson.String(model.game.last_answer) },
                        { key: "level", value: RocJson.Number(model.game.level.to_str()) },
                        { key: "lives", value: RocJson.Number(model.game.lives.to_str()) },
                        { key: "banked", value: RocJson.Number(model.game.banked.to_str()) },
                        { key: "vault", value: RocJson.Number(model.game.vault.to_str()) },
                        { key: "can_undo", value: RocJson.Bool(model.game.can_undo) },
                        { key: "undo_used", value: RocJson.Bool(model.game.undo_used) },
                        { key: "prev_score", value: RocJson.Number(model.game.prev_score.to_str()) },
                        { key: "prev_attempts", value: RocJson.Number(model.game.prev_attempts.to_str()) },
                        { key: "prev_streak", value: RocJson.Number(model.game.prev_streak.to_str()) },
                        { key: "prev_hinted", value: RocJson.Bool(model.game.prev_hinted) },
                        { key: "prev_last", value: RocJson.String(model.game.prev_last) },
                    ]),
                },
                { key: "ch_result", value: RocJson.from_strings(model.result) },
                { key: "ch_message", value: RocJson.String(model.message) },
                { key: "ch_ok", value: RocJson.Bool(model.ok) },
            ]
        } else {
            []
        }
        doc = RocJson.Object(List.concat(base_fields, game_fields))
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

json_i64 : RocJson, Str -> Try(I64, [Bad])
json_i64 = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match I64.from_str(s) {
            Ok(n) if n >= -10000 and n <= 10000 => Ok(n)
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

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |value, lo, hi| if value < lo { lo } else if value > hi { hi } else { value }

## Legacy snapshots have no `challenge` object and restore with the game off.
## Present-but-invalid fields are clamped into the reachable state space.
parse_game : RocJson -> ChallengeState
parse_game = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => default_game
    Ok(ch) => {
        on = json_bool(ch, "on") ?? Bool.False
        if !on {
            default_game
        } else {
            round_no = clamp_u64(json_u64(ch, "round") ?? 1, 1, 5)
            score = json_i64(ch, "score") ?? 0
            attempts = clamp_u64(json_u64(ch, "attempts") ?? 0, 0, 3)
            ## Second-pass fields default for first-pass challenge snapshots.
            level = clamp_u64(json_u64(ch, "level") ?? 1, 1, 2)
            lives = clamp_u64(json_u64(ch, "lives") ?? 3, 0, 3)
            banked_raw = json_i64(ch, "banked") ?? 0
            banked = if banked_raw < 0 { 0 } else { banked_raw }
            vault_raw = json_i64(ch, "vault") ?? 0
            vault = if vault_raw < 0 { 0 } else { vault_raw }
            won_raw = json_bool(ch, "won") ?? Bool.False
            won = won_raw and banked + score >= goal_for_level(level)
            over_raw = json_bool(ch, "over") ?? Bool.False
            resolved_raw = json_bool(ch, "resolved") ?? Bool.False
            resolved = resolved_raw or over_raw or won or attempts >= 3
            over = over_raw or won or lives == 0 or (round_no >= 5 and resolved)
            last_raw = json_str(ch, "last_answer") ?? ""
            prev_last_raw = json_str(ch, "prev_last") ?? ""
            {
                on: Bool.True,
                round: round_no,
                score,
                streak: clamp_u64(json_u64(ch, "streak") ?? 0, 0, 5),
                attempts,
                resolved,
                over,
                won,
                hinted: json_bool(ch, "hinted") ?? Bool.False,
                last_answer: if Str.count_utf8_bytes(last_raw) <= max_command_bytes { last_raw } else { "" },
                level,
                lives,
                banked,
                vault,
                can_undo: (json_bool(ch, "can_undo") ?? Bool.False) and !resolved and !over,
                undo_used: json_bool(ch, "undo_used") ?? Bool.False,
                prev_score: json_i64(ch, "prev_score") ?? 0,
                prev_attempts: clamp_u64(json_u64(ch, "prev_attempts") ?? 0, 0, 3),
                prev_streak: clamp_u64(json_u64(ch, "prev_streak") ?? 0, 0, 5),
                prev_hinted: json_bool(ch, "prev_hinted") ?? Bool.False,
                prev_last: if Str.count_utf8_bytes(prev_last_raw) <= max_command_bytes { prev_last_raw } else { "" },
            }
        }
    }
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
                parsed_game = parse_game(doc)
                restored = { ..base, active_url: checked_url, presets, pinned, ws_rev, ws_history, game: parsed_game }
                if parsed_game.on {
                    ch_result = match json_array(doc, "ch_result") {
                        Ok(items) => List.fold(List.take_first(items, 16), [], |acc, item| match RocJson.as_string(item) {
                            Ok(s) if Str.count_utf8_bytes(s) <= max_command_bytes => List.append(acc, s)
                            _ => acc
                        })
                        Err(_) => restored.result
                    }
                    {
                        ..restored,
                        command: cmd,
                        result: ch_result,
                        message: json_str(doc, "ch_message") ?? restored.message,
                        ok: json_bool(doc, "ch_ok") ?? restored.ok,
                    }
                } else {
                    restored
                }
            }
        }
    }
}

restore : Str -> Model
restore = |text| {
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "parse https://x.test/p?q=1#f"))) == update(init(0), 1, "parse https://x.test/p?q=1#f")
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
    snap = snapshot(m2)
    restored = restore(snap)
    rec = records(m2)
    snapshot(m0) == "encode a b&c"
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
    and restore("{bad json") == init(0)
}

# Regression (F1): direct recursive preset and mutually recursive presets fail cleanly without stack overflow.
expect {
    direct = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"loop\",\"command\":\"load loop\"}],\"history\":[]}")
    r_direct = update(direct, 1, "load loop")
    mutual = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"a\",\"command\":\"load b\"},{\"name\":\"b\",\"command\":\"load a\"}],\"history\":[]}")
    r_mutual = update(mutual, 1, "load a")
    !r_direct.ok
    and r_direct.message == "Nested load is not allowed."
    and !r_mutual.ok
    and r_mutual.message == "Nested load is not allowed."
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    after.ok and after.pinned
}

## ---- Arcade Challenge Oracles -----------------------------------------------

# Round start: prompt, status line, and the <=78-col button row in the view.
expect {
    m = update(init(0), 1, "challenge")
    m.ok
    and m.game.on
    and m.game.round == 1
    and m.game.score == 0
    and List.contains(lines(m), "Round 1/5: Decode this path: /files/my%20report%20%28final%29.pdf")
    and Str.contains(view(m), "Goal 300 | Score 0 | Banked 0 | Vault 0") and Str.contains(view(m), "Level 1 | Round 1/5 | Streak 0 | Lives 3 | Tries 0/3")
    and Str.contains(view(m), "[Hint] [Undo] [Status] [Lab] [Help] [Reset]")
    and Str.count_utf8_bytes("[Hint] [Undo] [Status] [Lab] [Help] [Reset]") <= 78
}

# Wrong answers consume attempts; the second wrong flags DANGER (last attempt).
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer /files/nope.pdf")
    m2 = update(m1, 1, "answer /files/still-nope.pdf")
    !m1.ok
    and m1.game.attempts == 1
    and m1.game.score == 0
    and !m1.game.resolved
    and m2.game.attempts == 2
    and Str.contains(m2.message, "DANGER")
    and Str.contains(view(m2), "DANGER: last attempt!")
}

# Correct answer scoring: 100 first try (extra whitespace trimmed/collapsed),
# 30 on the third attempt, and next advances only after resolution.
expect {
    m0 = update(init(0), 1, "challenge")
    blocked = update(m0, 1, "next")
    m1 = update(m0, 1, "answer   /files/my   report (final).pdf")
    m2 = update(m1, 1, "next")
    slow0 = update(update(m0, 1, "answer nope"), 1, "answer nope")
    slow1 = update(slow0, 1, "answer /files/my report (final).pdf")
    !blocked.ok
    and blocked.game.round == 1
    and m1.ok
    and m1.game.score == 100
    and m1.game.streak == 1
    and m1.game.resolved
    and m2.game.round == 2
    and m2.game.attempts == 0
    and List.contains(lines(m2), "Round 2/5: Decode this form query value (+ means space): hello+world%21")
    and slow1.game.score == 30
}

# Hint costs 25 once per round, repeats free, and names the first difference.
expect {
    m0 = update(init(0), 1, "challenge")
    wrong = update(m0, 1, "answer /files/my report (final).pdX")
    m1 = update(wrong, 1, "hint")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "answer /files/my report (final).pdf")
    m1.game.score == -25
    and m1.game.hinted
    and Str.contains(m1.message, "first differs at character")
    and m2.game.score == -25
    and m3.game.score == 35
}

# Form-encode round accepts both + and %20 for spaces; others are exact.
expect {
    is_correct_answer(round_at(5), "rock+%26+roll")
    and is_correct_answer(round_at(5), "rock%20%26%20roll")
    and !is_correct_answer(round_at(5), "rock & roll")
    and is_correct_answer(round_at(4), "hello world")
    and !is_correct_answer(round_at(4), "hello%20world")
}

# Win: three first-try rounds with streak bonus reach 320, grade S.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer /files/my report (final).pdf")
    m2 = update(update(m1, 1, "next"), 1, "answer hello world!")
    m3 = update(update(m2, 1, "next"), 1, "answer a%20b%26c%3Dd")
    m2.game.score == 210
    and m3.game.score == 320
    and m3.game.over
    and m3.game.won
    and Str.contains(m3.message, "WIN!")
    and Str.contains(m3.message, "Grade S")
    and restore(snapshot(m3)) == m3
}

# Lose by lives: failing 3 rounds costs all 3 lives -> GAME OVER, grade F,
# and unbanked points from an earlier correct round are lost on a fail.
expect {
    fail_round = |m| update(update(update(m, 1, "answer nope"), 1, "answer nope"), 1, "answer nope")
    m0 = update(init(0), 1, "challenge")
    m1 = update(update(m0, 1, "answer /files/my report (final).pdf"), 1, "next")
    m2 = update(fail_round(m1), 1, "next")
    m3 = update(fail_round(m2), 1, "next")
    m4 = fail_round(m3)
    m1.game.score == 100
    and m2.game.score == 0
    and m2.game.lives == 2
    and m4.game.lives == 0
    and m4.game.over
    and !m4.game.won
    and Str.contains(m4.message, "GAME OVER")
    and Str.contains(m4.message, "out of lives")
    and Str.contains(m4.message, "Grade F")
    and restore(snapshot(m4)) == m4
}

# Snapshot round-trip mid-round is exact; legacy snapshots restore game-off.
expect {
    m0 = update(example(init(0)), 1, "challenge")
    m1 = update(m0, 1, "answer nope")
    m2 = update(m1, 1, "hint")
    snap = snapshot(m2)
    legacy_plain = restore("encode a b&c")
    legacy_json = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"encode a b&c\",\"active_url\":\"\",\"pinned\":true,\"ws_rev\":2,\"presets\":[],\"history\":[]}")
    Str.starts_with(snap, "{")
    and Str.contains(snap, "\"challenge\"")
    and restore(snap) == m2
    and snapshot(example(init(0))) == "encode a b&c"
    and !legacy_plain.game.on
    and legacy_plain == example(init(0))
    and !legacy_json.game.on
    and legacy_json.pinned
}

# Exiting via challenge off and via lab; stray game commands fail in the lab.
expect {
    m0 = update(init(0), 1, "challenge")
    off = update(m0, 1, "challenge off")
    lab = update(m0, 1, "lab")
    !off.game.on
    and off.game == default_game
    and !lab.game.on
    and !update(init(0), 1, "answer hello").ok
    and !update(init(0), 1, "hint").ok
    and !update(init(0), 1, "next").ok
}

## ---- Second-Pass Arcade Oracles ---------------------------------------------

# Banking protects points from a failed round; bank/next guards are named.
expect {
    fail_round = |m| update(update(update(m, 1, "answer nope"), 1, "answer nope"), 1, "answer nope")
    m0 = update(init(0), 1, "challenge")
    early_bank = update(m0, 1, "bank")
    m1 = update(m0, 1, "answer /files/my report (final).pdf")
    m2 = update(m1, 1, "bank")
    m3 = update(update(m2, 1, "next"), 1, "answer hello world!")
    m4 = update(m3, 1, "next")
    m5 = fail_round(m4)
    !early_bank.ok
    and Str.contains(early_bank.message, "Bank after the round resolves")
    and m2.game.banked == 100
    and m2.game.score == 0
    and m3.game.score == 110
    and m5.game.banked == 100
    and m5.game.score == 0
    and m5.game.lives == 2
    and Str.contains(m5.message, "Unbanked points lost: 110")
}

# Undo reverts one wrong answer or hint per round for -10, then is spent.
expect {
    m0 = update(init(0), 1, "challenge")
    nothing = update(m0, 1, "undo")
    wrong = update(m0, 1, "answer nope")
    undone = update(wrong, 1, "undo")
    again = update(update(undone, 1, "answer nope"), 1, "undo")
    hinted = update(m0, 1, "hint")
    hint_undone = update(hinted, 1, "u")
    !nothing.ok
    and undone.game.attempts == 0
    and undone.game.score == -10
    and !again.ok
    and Str.contains(again.message, "Undo already used")
    and hinted.game.score == -25
    and hint_undone.game.score == -10
    and !hint_undone.game.hinted
    and restore(snapshot(undone)) == undone
}

# Level 2: banking a Level 1 win vaults points, harder rounds/goal/prices,
# and playing Level 2 through wins the campaign with a grade; bank vaults it.
expect {
    m0 = update(init(0), 1, "challenge")
    w1 = update(m0, 1, "answer /files/my report (final).pdf")
    w2 = update(update(w1, 1, "next"), 1, "answer hello world!")
    w3 = update(update(w2, 1, "next"), 1, "answer a%20b%26c%3Dd")
    l2 = update(w3, 1, "next")
    h = update(l2, 1, "hint")
    a1 = update(l2, 1, "answer caf%C3%A9%20%26%20tea")
    a2 = update(update(a1, 1, "n"), 1, "answer €100 only!")
    a3 = update(update(a2, 1, "next"), 1, "answer 100%25%20sure%3F")
    a4 = update(update(a3, 1, "next"), 1, "answer a/b c")
    banked = update(a4, 1, "bank")
    w3.game.won
    and l2.game.level == 2
    and l2.game.vault == 320
    and l2.game.score == 0
    and l2.game.lives == 3
    and Str.contains(view(l2), "Goal 400")
    and List.contains(lines(l2), "Round 1/5: Percent-encode this string (UTF-8): café & tea")
    and h.game.score == -35
    and a1.game.score == 120
    and a2.game.score == 255
    and a3.game.score == 390
    and a4.game.score == 525
    and a4.game.over
    and a4.game.won
    and Str.contains(a4.message, "WIN! CHAMPION")
    and Str.contains(a4.message, "Campaign total 845")
    and Str.contains(a4.message, "Grade A")
    and banked.game.vault == 845
    and banked.game.score == 0
    and restore(snapshot(a4)) == a4
    and !update(banked, 1, "bank").ok
}

# GAME OVER on points: reach round 5 alive but below goal (grade D), with
# DANGER shown at 1 life along the way.
expect {
    fail_round = |m| update(update(update(m, 1, "answer nope"), 1, "answer nope"), 1, "answer nope")
    m0 = update(init(0), 1, "challenge")
    m1 = update(update(update(m0, 1, "answer /files/my report (final).pdf"), 1, "bank"), 1, "next")
    m2 = update(fail_round(m1), 1, "next")
    m3 = update(update(update(m2, 1, "answer a%20b%26c%3Dd"), 1, "bank"), 1, "next")
    m4 = update(fail_round(m3), 1, "next")
    m5 = update(update(update(m4, 1, "answer nope"), 1, "answer nope"), 1, "answer rock+%26+roll")
    m4.game.lives == 1
    and Str.contains(view(m4), "DANGER: 1 life left!")
    and m5.game.over
    and !m5.game.won
    and m5.game.banked == 200
    and m5.game.score == 30
    and Str.contains(m5.message, "GAME OVER")
    and Str.contains(m5.message, "230/300")
    and Str.contains(m5.message, "Grade D")
}

# Dead/silent controls fixed: challenge mid-game does not reset, lab in the
# lab and unknown commands are named, aliases and status work, restart works.
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "a /files/my report (final).pdf")
    again = update(m1, 1, "challenge")
    st = update(m1, 1, "status")
    restarted = update(m1, 1, "restart")
    unknown = update(init(0), 1, "frobnicate x")
    m0.game.on
    and m1.game.score == 100
    and !again.ok
    and again.game.score == 100
    and Str.contains(again.message, "already running")
    and st.ok
    and Str.contains(st.message, "Lives 3")
    and restarted.game.score == 0
    and restarted.game.round == 1
    and !update(init(0), 1, "lab").ok
    and !update(init(0), 1, "quit").ok
    and !unknown.ok
    and Str.contains(unknown.message, "Unknown command 'frobnicate'")
    and update(m0, 1, "quit").game.on == Bool.False
}

# Percent-hex case is insignificant in answers; state-aware button rows.
expect {
    is_correct_answer(round_at(3), "a%20b%26c%3dd")
    and is_correct_answer(round_at_level(2, 1), "caf%c3%a9%20%26%20tea")
    and Str.contains(view(init(0)), button_row)
    and Str.contains(view(update(init(0), 1, "challenge")), "[Hint] [Undo] [Status] [Lab] [Help] [Reset]")
    and Str.count_utf8_bytes(button_row) <= 78
}

# Param del: missing key is a named no-op; raw key deletes the encoded key.
expect {
    m0 = update(init(0), 1, "parse https://x.test/p?a%26b=1&z=9")
    missing = update(m0, 1, "param del nope")
    deleted = update(m0, 1, "param del a&b")
    !missing.ok
    and Str.contains(missing.message, "No query parameter named 'nope'")
    and missing.active_url == m0.active_url
    and deleted.ok
    and List.contains(lines(deleted), "Query: z=9")
}

# Parse validation: bad scheme, bad host, and bad percent escapes are named.
expect {
    !update(init(0), 1, "parse 1http://x.test/p").ok
    and !update(init(0), 1, "parse https://x_test!.test/p").ok
    and !update(init(0), 1, "parse https://x.test/p?q=%zz").ok
    and Str.contains(update(init(0), 1, "parse https://x.test/p?q=%zz").message, "Invalid URL")
    and update(init(0), 1, "parse https://x.test:8443/p?q=a%20b").ok
}

# First-pass challenge snapshot (no level/lives/banked fields) restores with
# defaults; idle legacy snapshot stays byte-identical.
expect {
    old = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"url-codec\",\"command\":\"encode a b&c\",\"active_url\":\"\",\"pinned\":false,\"ws_rev\":0,\"presets\":[],\"history\":[],\"challenge\":{\"on\":true,\"round\":2,\"score\":100,\"streak\":1,\"attempts\":0,\"resolved\":false,\"over\":false,\"won\":false,\"hinted\":false,\"last_answer\":\"\"},\"ch_result\":[\"Round 2\"],\"ch_message\":\"m\",\"ch_ok\":true}")
    old.game.on
    and old.game.level == 1
    and old.game.lives == 3
    and old.game.banked == 0
    and old.game.score == 100
    and snapshot(example(init(0))) == "encode a b&c"
    and snapshot(init(0)) == ""
}
