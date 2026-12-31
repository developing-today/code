# ABI.md drift-audit note (Run 132, 2026-12-27T17:04:52Z, Refs #20792, Refs #20785).
# Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
# and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
# Scope: pure Roc application core (App.program via Panel.keep_status and App.stdio_program);
# zero low-level FFI exports and zero Roc host ABI shims defined in this module.
# Drift status: none observed at base commit ad69a0aea6fd949e6f1a92066b71919f75602450.
import lib.RocText
import kit.Panel
import graph.Graph
import lib.RocJson
import lib.Line
import graph.Backup
import primitives.OptionalCap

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

EnvEntry : {
    key : Str,
    value : Str,
    line_no : U64,
    exported : Bool,
    quoted : Str,
    secret_rule : Str,
    secret_sev : Str,
}

EnvDoc : {
    name : Str,
    entries : List(EnvEntry),
    next_line : U64,
}

Preset : {
    name : Str,
    active_env : Str,
    envs : List(EnvDoc),
}

Model : {
    active_env : Str,
    envs : List(EnvDoc),
    presets : List(Preset),
    history : List(Str),
    rev : U64,
    pinned : Bool,
    result : List(Str),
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
    game_seed : U64,
    game_tier : U64,
    game_debt : U64,
    game_shift : U64,
}

title : Str
title = "Env & Config Audit Workbench"

app_id : Str
app_id = "env-config-audit"

help_text : Str
help_text = "Commands: env <name>, add <KEY=VAL>, set <KEY> <VAL>, del <KEY>, list, lint, diff <A> <B>, scan [all], template, save/load/unsave <name>, presets, history, pin, unpin, clear, example, reset, help. Challenge: play, guess <n>, hint (max 2 per round, 15 debt each), +, -, score, next, quit. Extra words are rejected; there is no undo."

max_cmd_bytes : U64
max_cmd_bytes = 4096

max_envs : U64
max_envs = 8

max_entries : U64
max_entries = 128

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

init : U64 -> Model
init = |seed| {
    active_env: "default",
    envs: [{ name: "default", entries: [], next_line: 1 }],
    presets: [],
    history: [],
    rev: 0,
    pinned: Bool.False,
    result: [],
    message: help_text,
    ok: Bool.True,
    game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1,
    game_seed: seed - (seed // 100000) * 100000, game_tier: 1, game_debt: 0, game_shift: 0,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(model.result, challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), challenge_primary(model), challenge_actions(model))

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

## Safe UTF-8 helpers (never reuse a Str binding after Str.to_utf8).

bytes_of : Str -> { text : Str, bytes : List(U8), len : U64 }
bytes_of = |raw| {
    bs = Str.to_utf8(raw)
    { text: Str.from_utf8_lossy(bs), bytes: bs, len: List.len(bs) }
}

slice_str : List(U8), U64, U64 -> Str
slice_str = |bs, start, end| {
    if end <= start or start >= List.len(bs) {
        ""
    } else {
        Str.from_utf8_lossy(List.sublist(bs, { start, len: end - start }))
    }
}

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bs| {
    n = List.len(bs)
    s = trim_left_idx(bs, 0, n)
    e = trim_right_idx(bs, s, n)
    if e <= s { [] } else { List.sublist(bs, { start: s, len: e - s }) }
}

is_space : U8 -> Bool
is_space = |b| b == 32 or b == 9 or b == 13 or b == 10

trim_left_idx : List(U8), U64, U64 -> U64
trim_left_idx = |bs, i, n| {
    if i >= n {
        n
    } else if is_space(List.get(bs, i) ?? 0) {
        trim_left_idx(bs, i + 1, n)
    } else {
        i
    }
}

trim_right_idx : List(U8), U64, U64 -> U64
trim_right_idx = |bs, s, e| {
    if e <= s {
        s
    } else if is_space(List.get(bs, e - 1) ?? 0) {
        trim_right_idx(bs, s, e - 1)
    } else {
        e
    }
}

to_lower_bytes : List(U8) -> List(U8)
to_lower_bytes = |bs| List.map(bs, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

to_upper_bytes : List(U8) -> List(U8)
to_upper_bytes = |bs| List.map(bs, |b| if b >= 97 and b <= 122 { b - 32 } else { b })

split_first_word : List(U8) -> { word : Str, rest : List(U8) }
split_first_word = |bs| {
    trimmed = trim_bytes(bs)
    n = List.len(trimmed)
    end = scan_non_space(trimmed, 0, n)
    word = slice_str(trimmed, 0, end)
    rest_start = trim_left_idx(trimmed, end, n)
    rest = if rest_start >= n { [] } else { List.sublist(trimmed, { start: rest_start, len: n - rest_start }) }
    { word, rest }
}

scan_non_space : List(U8), U64, U64 -> U64
scan_non_space = |bs, i, n| {
    if i >= n {
        n
    } else if is_space(List.get(bs, i) ?? 0) {
        i
    } else {
        scan_non_space(bs, i + 1, n)
    }
}

split_lines_bytes : List(U8) -> List(List(U8))
split_lines_bytes = |bs| split_lines_loop(bs, 0, List.len(bs), 0, [])

split_lines_loop : List(U8), U64, U64, U64, List(List(U8)) -> List(List(U8))
split_lines_loop = |bs, i, n, start, acc| {
    if i >= n {
        tail = List.sublist(bs, { start, len: n - start })
        List.append(acc, strip_cr(tail))
    } else if (List.get(bs, i) ?? 0) == 10 {
        chunk = List.sublist(bs, { start, len: i - start })
        split_lines_loop(bs, i + 1, n, i + 1, List.append(acc, strip_cr(chunk)))
    } else {
        split_lines_loop(bs, i + 1, n, start, acc)
    }
}

strip_cr : List(U8) -> List(U8)
strip_cr = |bs| {
    n = List.len(bs)
    if n > 0 and (List.get(bs, n - 1) ?? 0) == 13 {
        List.sublist(bs, { start: 0, len: n - 1 })
    } else {
        bs
    }
}

contains_sub : List(U8), List(U8) -> Bool
contains_sub = |hay, needle| {
    hn = List.len(hay)
    nn = List.len(needle)
    if nn == 0 {
        Bool.True
    } else if nn > hn {
        Bool.False
    } else {
        contains_sub_at(hay, needle, 0, hn - nn)
    }
}

contains_sub_at : List(U8), List(U8), U64, U64 -> Bool
contains_sub_at = |hay, needle, i, limit| {
    if match_at(hay, needle, i, 0, List.len(needle)) {
        Bool.True
    } else if i >= limit {
        Bool.False
    } else {
        contains_sub_at(hay, needle, i + 1, limit)
    }
}

match_at : List(U8), List(U8), U64, U64, U64 -> Bool
match_at = |hay, needle, hi, ni, nn| {
    if ni >= nn {
        Bool.True
    } else if (List.get(hay, hi + ni) ?? 0) != (List.get(needle, ni) ?? 0) {
        Bool.False
    } else {
        match_at(hay, needle, hi, ni + 1, nn)
    }
}

## Identifiers & Name Validation

is_valid_env_id : Str -> Bool
is_valid_env_id = |name| {
    bs = Str.to_utf8(name)
    n = List.len(bs)
    if n == 0 or n > 128 {
        Bool.False
    } else {
        first = List.get(bs, 0) ?? 0
        first_ok = (first >= 65 and first <= 90) or (first >= 97 and first <= 122) or first == 95
        first_ok and List.all(bs, |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 95)
    }
}

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bs = Str.to_utf8(name)
    n = List.len(bs)
    if n == 0 or n > 32 {
        Bool.False
    } else {
        List.all(bs, |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
    }
}

## .env Line Parser

ParsedLine := [Skip, Entry({ key : Str, value : Str, exported : Bool, quoted : Str }), BadLine(Str)]

parse_env_line : List(U8) -> ParsedLine
parse_env_line = |raw_line| {
    trimmed = trim_bytes(raw_line)
    n = List.len(trimmed)
    if n == 0 or (List.get(trimmed, 0) ?? 0) == 35 {
        Skip
    } else {
        # Strip optional `export ` prefix
        exp_prefix = [101, 120, 112, 111, 114, 116]
        has_export = n >= 7 and match_at(trimmed, exp_prefix, 0, 0, 6) and ((List.get(trimmed, 6) ?? 0) == 32 or (List.get(trimmed, 6) ?? 0) == 9)
        body = if has_export {
            trim_bytes(List.sublist(trimmed, { start: 7, len: n - 7 }))
        } else {
            trimmed
        }
        eq_idx = find_byte(body, 61, 0, List.len(body))
        match eq_idx {
            None => BadLine("Missing '=' in .env entry.")
            Some(pos) => {
                key_bs = trim_bytes(List.sublist(body, { start: 0, len: pos }))
                if List.len(key_bs) == 0 {
                    BadLine("Empty key before '='.")
                } else {
                    key = Str.from_utf8_lossy(key_bs)
                    val_start = pos + 1
                    val_raw = List.sublist(body, { start: val_start, len: List.len(body) - val_start })
                    match parse_env_value(val_raw) {
                        Ok(parsed) => Entry({ key, value: parsed.value, exported: has_export, quoted: parsed.quoted })
                        Err(msg) => BadLine(msg)
                    }
                }
            }
        }
    }
}

find_byte : List(U8), U8, U64, U64 -> [Some(U64), None]
find_byte = |bs, target, i, n| {
    if i >= n {
        None
    } else if (List.get(bs, i) ?? 0) == target {
        Some(i)
    } else {
        find_byte(bs, target, i + 1, n)
    }
}

parse_env_value : List(U8) -> Try({ value : Str, quoted : Str }, Str)
parse_env_value = |raw| {
    n = List.len(raw)
    s = trim_left_idx(raw, 0, n)
    if s >= n {
        Ok({ value: "", quoted: "none" })
    } else {
        first = List.get(raw, s) ?? 0
        if first == 39 or first == 34 {
            parse_quoted(raw, s + 1, n, first, [])
        } else {
            unquoted = strip_inline_comment(raw, s, n, [])
            Ok({ value: Str.from_utf8_lossy(trim_bytes(unquoted)), quoted: "none" })
        }
    }
}

parse_quoted : List(U8), U64, U64, U8, List(U8) -> Try({ value : Str, quoted : Str }, Str)
parse_quoted = |bs, i, n, q, acc| {
    qname = if q == 34 { "double" } else { "single" }
    if i >= n {
        Err("Unclosed ${qname}-quoted value.")
    } else {
        b = List.get(bs, i) ?? 0
        if b == q {
            trailing = trim_bytes(List.sublist(bs, { start: i + 1, len: n - (i + 1) }))
            if List.len(trailing) == 0 or (List.get(trailing, 0) ?? 0) == 35 {
                Ok({ value: Str.from_utf8_lossy(acc), quoted: qname })
            } else {
                Err("Unexpected characters after closing ${qname} quote.")
            }
        } else if q == 34 and b == 92 {
            if i + 1 >= n {
                Err("Trailing backslash in double-quoted value.")
            } else {
                nxt = List.get(bs, i + 1) ?? 0
                decoded = match nxt {
                    110 => 10
                    114 => 13
                    116 => 9
                    34 => 34
                    92 => 92
                    36 => 36
                    _ => nxt
                }
                parse_quoted(bs, i + 2, n, q, List.append(acc, decoded))
            }
        } else {
            parse_quoted(bs, i + 1, n, q, List.append(acc, b))
        }
    }
}

strip_inline_comment : List(U8), U64, U64, List(U8) -> List(U8)
strip_inline_comment = |bs, i, n, acc| {
    if i >= n {
        acc
    } else {
        b = List.get(bs, i) ?? 0
        prev_space = if List.len(acc) == 0 { Bool.True } else {
            p = List.get(acc, List.len(acc) - 1) ?? 0
            p == 32 or p == 9
        }
        if b == 35 and prev_space {
            acc
        } else {
            strip_inline_comment(bs, i + 1, n, List.append(acc, b))
        }
    }
}

## Genuine Secret Scanner (Zero Floats!)

SecretFinding : { rule : Str, severity : Str }

detect_secret : Str, Str -> [None, Found(SecretFinding)]
detect_secret = |key, val| {
    c = classify_secret(key, val)
    if c.sev == "" or c.sev == "INFO" {
        None
    } else {
        Found({ rule: c.rule, severity: c.sev })
    }
}

classify_secret : Str, Str -> { rule : Str, sev : Str }
classify_secret = |key, val| {
    vb = Str.to_utf8(val)
    vn = List.len(vb)
    non_ph = vn > 0 and !is_placeholder(vb)
    if non_ph and has_aws_access_key(vb, 0, vn) {
        { rule: "AWS_ACCESS_KEY", sev: "HIGH" }
    } else if non_ph and has_github_token(vb) {
        { rule: "GITHUB_TOKEN", sev: "HIGH" }
    } else if non_ph and has_private_key_header(vb) {
        { rule: "PRIVATE_KEY_PEM", sev: "CRITICAL" }
    } else if non_ph and has_slack_or_stripe(vb) {
        { rule: "SAAS_API_TOKEN", sev: "HIGH" }
    } else if non_ph and has_db_password_url(vb, 0, vn) {
        { rule: "DB_URL_PASSWORD", sev: "HIGH" }
    } else if non_ph and is_high_entropy_secret(vb, vn) {
        { rule: "HIGH_ENTROPY_SECRET", sev: "MEDIUM" }
    } else if is_sensitive_key_name(key) {
        if non_ph and vn >= 8 {
            { rule: "SENSITIVE_KEY_VALUE", sev: "MEDIUM" }
        } else {
            { rule: "SENSITIVE_KEY", sev: "INFO" }
        }
    } else {
        { rule: "", sev: "" }
    }
}

any_sub : List(U8), List(Str) -> Bool
any_sub = |bs, needles| List.any(needles, |nd| contains_sub(bs, Str.to_utf8(nd)))

is_placeholder : List(U8) -> Bool
is_placeholder = |vb| any_sub(to_upper_bytes(vb), ["REDACTED", "CHANGE_ME", "YOUR_", "EXAMPLE_PLACEHOLDER"])

has_aws_access_key : List(U8), U64, U64 -> Bool
has_aws_access_key = |bs, i, n| {
    if i + 20 > n {
        Bool.False
    } else if (List.get(bs, i) ?? 0) == 65
        and (List.get(bs, i + 1) ?? 0) == 75
        and (List.get(bs, i + 2) ?? 0) == 73
        and (List.get(bs, i + 3) ?? 0) == 65
        and all_upper_alnum(bs, i + 4, i + 20)
    {
        Bool.True
    } else {
        has_aws_access_key(bs, i + 1, n)
    }
}

all_upper_alnum : List(U8), U64, U64 -> Bool
all_upper_alnum = |bs, i, end| {
    if i >= end {
        Bool.True
    } else {
        b = List.get(bs, i) ?? 0
        if (b >= 48 and b <= 57) or (b >= 65 and b <= 90) {
            all_upper_alnum(bs, i + 1, end)
        } else {
            Bool.False
        }
    }
}

has_github_token : List(U8) -> Bool
has_github_token = |bs| List.len(bs) >= 12 and any_sub(bs, ["ghp_", "gho_", "ghu_", "ghs_", "github_pat_"])

has_private_key_header : List(U8) -> Bool
has_private_key_header = |bs| contains_sub(bs, Str.to_utf8("-----BEGIN ")) and contains_sub(bs, Str.to_utf8("PRIVATE KEY-----"))

has_slack_or_stripe : List(U8) -> Bool
has_slack_or_stripe = |bs| List.len(bs) >= 12 and any_sub(bs, ["xoxb-", "xoxp-", "xoxa-", "sk_live_", "rk_live_"])

has_db_password_url : List(U8), U64, U64 -> Bool
has_db_password_url = |bs, i, n| {
    # Look for "://" followed by ":" then "@" with non-empty password and no "/" before "@"
    if i + 6 > n {
        Bool.False
    } else if (List.get(bs, i) ?? 0) == 58 and (List.get(bs, i + 1) ?? 0) == 47 and (List.get(bs, i + 2) ?? 0) == 47 {
        check_userinfo_pass(bs, i + 3, n, Bool.False, 0)
    } else {
        has_db_password_url(bs, i + 1, n)
    }
}

check_userinfo_pass : List(U8), U64, U64, Bool, U64 -> Bool
check_userinfo_pass = |bs, i, n, saw_colon, pass_len| {
    if i >= n {
        Bool.False
    } else {
        b = List.get(bs, i) ?? 0
        if b == 47 or b == 63 or b == 35 or b == 32 {
            Bool.False
        } else if b == 64 {
            saw_colon and pass_len > 0
        } else if b == 58 and !saw_colon {
            check_userinfo_pass(bs, i + 1, n, Bool.True, 0)
        } else if saw_colon {
            check_userinfo_pass(bs, i + 1, n, Bool.True, pass_len + 1)
        } else {
            check_userinfo_pass(bs, i + 1, n, Bool.False, 0)
        }
    }
}

is_high_entropy_secret : List(U8), U64 -> Bool
is_high_entropy_secret = |bs, n| {
    if n < 20 or contains_sub(bs, Str.to_utf8("://")) or List.any(bs, is_space) or (List.get(bs, 0) ?? 0) == 47 {
        Bool.False
    } else {
        stats = List.fold(bs, { mask: 0.U8, uniq: [] }, |acc, b| {
            nu = if List.contains(acc.uniq, b) { acc.uniq } else { List.append(acc.uniq, b) }
            bit : U8
            bit = if b >= 65 and b <= 90 { 1 } else if b >= 97 and b <= 122 { 2 } else if b >= 48 and b <= 57 { 4 } else { 8 }
            { mask: U8.bitwise_or(acc.mask, bit), uniq: nu }
        })
        m = stats.mask
        classes : U64
        classes = (if U8.bitwise_and(m, 1) != 0 { 1 } else { 0 })
            + (if U8.bitwise_and(m, 2) != 0 { 1 } else { 0 })
            + (if U8.bitwise_and(m, 4) != 0 { 1 } else { 0 })
            + (if U8.bitwise_and(m, 8) != 0 { 1 } else { 0 })
        u = List.len(stats.uniq)
        (classes >= 3 and (u >= 14 or u * 100 >= n * 45)) or (n >= 32 and u >= 12 and classes >= 2)
    }
}

is_sensitive_key_name : Str -> Bool
is_sensitive_key_name = |key| any_sub(to_upper_bytes(Str.to_utf8(key)), ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "API_KEY", "PRIVATE_KEY", "AUTH_KEY", "CREDENTIAL"])

make_entry : Str, Str, U64, Bool, Str -> EnvEntry
make_entry = |key, value, line_no, exported, quoted| {
    cls = classify_secret(key, value)
    { key, value, line_no, exported, quoted, secret_rule: cls.rule, secret_sev: cls.sev }
}

## Environment Map Operations

find_env : List(EnvDoc), Str -> [Some(EnvDoc), None]
find_env = |envs, name| {
    List.fold(envs, None, |acc, doc| match acc {
        Some(found) => Some(found)
        None => if doc.name == name { Some(doc) } else { None }
    })
}

active_doc : Model -> EnvDoc
active_doc = |model| match find_env(model.envs, model.active_env) {
    Some(doc) => doc
    None => { name: model.active_env, entries: [], next_line: 1 }
}

put_env : List(EnvDoc), EnvDoc -> List(EnvDoc)
put_env = |envs, updated| {
    found = List.any(envs, |d| d.name == updated.name)
    if found {
        List.map(envs, |d| if d.name == updated.name { updated } else { d })
    } else {
        List.append(envs, updated)
    }
}

## Effective (deduplicated, last-write-wins, first-seen-order) entries for an EnvDoc.
effective_entries : EnvDoc -> List(EnvEntry)
effective_entries = |doc| {
    List.fold(doc.entries, [], |acc, e| {
        if List.any(acc, |x| x.key == e.key) {
            List.map(acc, |x| if x.key == e.key { e } else { x })
        } else {
            List.append(acc, e)
        }
    })
}

find_key_lines : List(EnvEntry), Str -> List(U64)
find_key_lines = |entries, key| {
    List.fold(entries, [], |acc, e| if e.key == key { List.append(acc, e.line_no) } else { acc })
}

## Command Dispatch

fail : Model, Str -> Model
fail = |model, msg| { ..model, ok: Bool.False, message: msg }

push_hist : List(Str), Str -> List(Str)
push_hist = |hist, raw| {
    clean = Line.sanitize(raw)
    next = List.append(hist, clean)
    n = List.len(next)
    if n > max_history {
        List.drop_first(next, n - max_history)
    } else {
        next
    }
}

StepOut : { model : Model, show_list : Bool, bump : Bool, extra : List(Str) }

keep_out : Model -> StepOut
keep_out = |m| { model: m, show_list: Bool.False, bump: Bool.False, extra: [] }

mut_out : Model -> StepOut
mut_out = |m| { model: m, show_list: Bool.False, bump: Bool.True, extra: [] }

list_out : Model, Bool, List(Str) -> StepOut
list_out = |m, bump, extra| { model: m, show_list: Bool.True, bump, extra }

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    words = challenge_words(raw)
    cmd = challenge_canon(challenge_lower(challenge_word(words, 0)))
    bare = challenge_is_number(cmd)
    if List.is_empty(words) {
        challenge_notice(model, if model.game_status == 1 { "Enter a guess, hint, +, -, score, or quit. Nothing changed." } else { "Enter a command. Try example, play, or help. Nothing changed." })
    } else if model.game_status == 1 and !challenge_is_cmd(cmd) and cmd != "help" and cmd != "reset" and !bare {
        challenge_notice(model, "The tool is paused and locked during round ${model.game_level.to_str()}/8 (example included) - guess, hint, +, -, score, or quit first. Nothing changed.")
    } else if challenge_extra_words(cmd, words) {
        challenge_notice(model, "Unexpected or invalid extra words after '${cmd}'. Nothing changed; try '${cmd}' with only its documented arguments.")
    } else if cmd == "set" and List.len(words) < 3 {
        challenge_notice(model, "Usage: set <KEY> <VAL>. Nothing changed.")
    } else if challenge_is_cmd(cmd) or bare {
        challenge_route(model, cmd, words)
    } else {
        result = update_tool(model, pid, raw)
        if cmd == "reset" {
            result
        } else {
            { ..result, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_seed: model.game_seed, game_tier: model.game_tier, game_debt: model.game_debt, game_shift: model.game_shift }
        }
    }
}

update_tool : Model, U64, Str -> Model
update_tool = |model, _pid, raw| {
    info = bytes_of(raw)
    if info.len > max_cmd_bytes {
        fail(model, "Command exceeds 4096 UTF-8 bytes.")
    } else {
        first = split_first_word(info.bytes)
        arg = split_first_word(first.rest)
        doc = active_doc(model)
        cmd = Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(first.word)))
        step = if cmd == "" {
            keep_out(fail(model, "Enter a command. Try example or help."))
        } else if cmd == "help" or cmd == "?" {
            keep_out({ ..model, ok: Bool.True, message: help_text })
        } else if cmd == "reset" {
            keep_out(challenge_reset(model))
        } else if cmd == "example" {
            mut_out(run_example(model))
        } else if cmd == "env" {
            cmd_env(model, arg.word)
        } else if cmd == "add" or cmd == "set" {
            cmd_ingest(model, doc, cmd == "set", first.rest, arg)
        } else if cmd == "del" {
            cmd_del(model, doc, arg.word)
        } else if cmd == "clear" {
            mut_out(cmd_clear(model, doc))
        } else if cmd == "list" {
            cmd_list(model, doc)
        } else if cmd == "lint" {
            keep_out(cmd_lint(model, doc))
        } else if cmd == "diff" {
            keep_out(cmd_diff(model, arg))
        } else if cmd == "scan" {
            keep_out(cmd_scan(model, arg.word))
        } else if cmd == "template" {
            keep_out(cmd_template(model, doc))
        } else if cmd == "save" {
            cmd_save(model, arg.word)
        } else if cmd == "load" {
            cmd_load(model, arg.word)
        } else if cmd == "presets" {
            keep_out(cmd_presets(model))
        } else if cmd == "unsave" {
            cmd_unsave(model, arg.word)
        } else if cmd == "history" {
            keep_out(cmd_history(model))
        } else if cmd == "pin" {
            mut_out({ ..model, pinned: Bool.True, ok: Bool.True, result: ["Workspace pinned (persistence_hint: pinned_permanent)."], message: "Pinned workspace." })
        } else if cmd == "unpin" {
            mut_out({ ..model, pinned: Bool.False, ok: Bool.True, result: ["Workspace unpinned."], message: "Unpinned workspace." })
        } else {
            keep_out(fail(model, "Unknown command '${first.word}'. Enter help for available commands."))
        }
        bumped = if step.bump {
            rest_text = Str.from_utf8_lossy(trim_bytes(first.rest))
            hcmd = if cmd == "scan" and rest_text != "" { "scan all" } else if rest_text == "" { cmd } else { "${cmd} ${rest_text}" }
            { ..step.model, rev: step.model.rev + 1, history: push_hist(step.model.history, hcmd) }
        } else {
            step.model
        }
        if step.show_list {
            cur = active_doc(bumped)
            { ..bumped, result: List.concat(render_env_list(cur, bumped.envs), step.extra) }
        } else {
            bumped
        }
    }
}

cmd_env : Model, Str -> StepOut
cmd_env = |model, name| {
    if name == "" or !is_valid_name(name) {
        keep_out(fail(model, "Provide a valid environment name (1-32 chars: A-Z, a-z, 0-9, ., _, -)."))
    } else {
        match find_env(model.envs, name) {
            Some(doc) =>
                list_out({ ..model, active_env: name, ok: Bool.True, message: "Switched to environment '${name}' (${U64.to_str(List.len(doc.entries))} entries)." }, Bool.True, [])
            None =>
                if List.len(model.envs) >= max_envs {
                    keep_out(fail(model, "Maximum of 8 environments reached."))
                } else {
                    new_doc = { name, entries: [], next_line: 1 }
                    next_envs = List.append(model.envs, new_doc)
                    list_out({ ..model, active_env: name, envs: next_envs, ok: Bool.True, message: "Created and switched to environment '${name}'." }, Bool.True, [])
                }
        }
    }
}

cmd_ingest : Model, EnvDoc, Bool, List(U8), { word : Str, rest : List(U8) } -> StepOut
cmd_ingest = |model, doc, is_set, rest, arg| {
    prep : Try({ base_doc : EnvDoc, items : List({ key : Str, value : Str, exported : Bool, quoted : Str, line_no : U64 }), final_next_line : U64, label : Str }, Str)
    prep = if is_set {
        if arg.word == "" {
            Err("Usage: set <KEY> <VAL>")
        } else if !is_valid_env_id(arg.word) {
            Err("Invalid identifier '${arg.word}' (expected [A-Za-z_][A-Za-z0-9_]*).")
        } else {
            val = Str.from_utf8_lossy(trim_bytes(arg.rest))
            filtered = List.keep_if(doc.entries, |e| e.key != arg.word)
            Ok({
                base_doc: { ..doc, entries: filtered },
                items: [{ key: arg.word, value: val, exported: Bool.False, quoted: "none", line_no: doc.next_line }],
                final_next_line: doc.next_line + 1,
                label: "Set ${arg.word} in '${doc.name}'.",
            })
        }
    } else if List.len(trim_bytes(rest)) == 0 {
        Err("Usage: add <KEY=VAL> (supports export prefix, quotes, escapes, inline # comments, and multi-line blocks).")
    } else {
        parsed = List.fold(split_lines_bytes(rest), Ok({ items: [], line_no: doc.next_line }), |st, ln| match st {
            Err(e) => Err(e)
            Ok(acc) => match parse_env_line(ln) {
                Skip => Ok({ ..acc, line_no: acc.line_no + 1 })
                BadLine(msg) => Err("Line ${U64.to_str(acc.line_no)}: ${msg}")
                Entry(e) => Ok({ items: List.append(acc.items, { key: e.key, value: e.value, exported: e.exported, quoted: e.quoted, line_no: acc.line_no }), line_no: acc.line_no + 1 })
            }
        })
        match parsed {
            Err(msg) => Err(msg)
            Ok(p) => Ok({ base_doc: doc, items: p.items, final_next_line: p.line_no, label: "" })
        }
    }
    match prep {
        Err(msg) => keep_out(fail(model, msg))
        Ok(p) => {
            outcome = List.fold(p.items, Ok({ doc: p.base_doc, added: 0, warnings: [] }), |st, e| match st {
                Err(er) => Err(er)
                Ok(acc) =>
                    if List.len(acc.doc.entries) >= max_entries {
                        Err("Environment entry limit (128) reached.")
                    } else {
                        prior = find_key_lines(acc.doc.entries, e.key)
                        w1 = if !is_valid_env_id(e.key) {
                            List.append(acc.warnings, "[LINT] line ${U64.to_str(e.line_no)}: invalid identifier '${e.key}'")
                        } else {
                            acc.warnings
                        }
                        w2 = if List.len(prior) > 0 {
                            prev_str = Str.join_with(List.map(prior, |n| U64.to_str(n)), ", ")
                            List.append(w1, "[DUP] line ${U64.to_str(e.line_no)}: duplicate key '${e.key}' (previously on line ${prev_str})")
                        } else {
                            w1
                        }
                        entry = make_entry(e.key, e.value, e.line_no, e.exported, e.quoted)
                        next_doc = { ..acc.doc, entries: List.append(acc.doc.entries, entry) }
                        Ok({ doc: next_doc, added: acc.added + 1, warnings: w2 })
                    }
            })
            match outcome {
                Err(msg) => keep_out(fail(model, msg))
                Ok(acc) => {
                    final_doc = { ..acc.doc, next_line: p.final_next_line }
                    next_envs = put_env(model.envs, final_doc)
                    msg = if p.label != "" {
                        p.label
                    } else if List.len(acc.warnings) > 0 {
                        "Added ${U64.to_str(acc.added)} entr(y/ies) to '${final_doc.name}' with ${U64.to_str(List.len(acc.warnings))} warning(s)."
                    } else {
                        "Added ${U64.to_str(acc.added)} entr(y/ies) to '${final_doc.name}'."
                    }
                    list_out({ ..model, envs: next_envs, ok: Bool.True, message: msg }, Bool.True, acc.warnings)
                }
            }
        }
    }
}

cmd_del : Model, EnvDoc, Str -> StepOut
cmd_del = |model, doc, key| {
    if key == "" {
        keep_out(fail(model, "Usage: del <KEY>"))
    } else {
        kept = List.keep_if(doc.entries, |e| e.key != key)
        if List.len(kept) == List.len(doc.entries) {
            keep_out(fail(model, "Key '${key}' not found in '${doc.name}'."))
        } else {
            next_doc = { ..doc, entries: kept }
            next_envs = put_env(model.envs, next_doc)
            list_out({ ..model, envs: next_envs, ok: Bool.True, message: "Removed '${key}' from '${doc.name}'." }, Bool.True, [])
        }
    }
}

cmd_clear : Model, EnvDoc -> Model
cmd_clear = |model, doc| {
    next_doc = { name: doc.name, entries: [], next_line: 1 }
    next_envs = put_env(model.envs, next_doc)
    { ..model, envs: next_envs, result: ["Cleared environment '${doc.name}'."], ok: Bool.True, message: "Cleared '${doc.name}'." }
}

cmd_list : Model, EnvDoc -> StepOut
cmd_list = |model, doc| {
    list_out({ ..model, ok: Bool.True, message: "Environment '${doc.name}': ${U64.to_str(List.len(doc.entries))} line(s), ${U64.to_str(List.len(effective_entries(doc)))} unique key(s)." }, Bool.False, [])
}

render_env_list : EnvDoc, List(EnvDoc) -> List(Str)
render_env_list = |doc, envs| {
    env_names = Str.join_with(List.map(envs, |d| if d.name == doc.name { "[${d.name}]" } else { d.name }), ", ")
    header = "Environments: ${env_names}"
    if List.is_empty(doc.entries) {
        [header, "(empty environment '${doc.name}')"]
    } else {
        rows = List.map(doc.entries, |e| {
            exp_tag = if e.exported { "export " } else { "" }
            shown_val = if e.secret_sev != "" and e.secret_sev != "INFO" {
                "[REDACTED:${e.secret_rule}]"
            } else if e.secret_rule != "" {
                "[REDACTED]"
            } else {
                e.value
            }
            "L${U64.to_str(e.line_no)}: ${exp_tag}${e.key}=${shown_val}"
        })
        List.concat([header], rows)
    }
}

cmd_lint : Model, EnvDoc -> Model
cmd_lint = |model, doc| {
    id_issues = List.fold(doc.entries, [], |acc, e| {
        if !is_valid_env_id(e.key) {
            List.append(acc, "[LINT] line ${U64.to_str(e.line_no)}: invalid identifier '${e.key}' (expected [A-Za-z_][A-Za-z0-9_]*)")
        } else {
            acc
        }
    })
    dup_state = List.fold(doc.entries, { seen: [], issues: [] }, |acc, e| {
        if List.contains(acc.seen, e.key) {
            acc
        } else {
            lns = find_key_lines(doc.entries, e.key)
            next_seen = List.append(acc.seen, e.key)
            if List.len(lns) > 1 {
                ln_txt = Str.join_with(List.map(lns, |n| U64.to_str(n)), ", ")
                { seen: next_seen, issues: List.append(acc.issues, "[DUP] key '${e.key}' defined ${U64.to_str(List.len(lns))} times on lines ${ln_txt}") }
            } else {
                { seen: next_seen, issues: acc.issues }
            }
        }
    })
    issues = List.concat(id_issues, dup_state.issues)
    if List.is_empty(issues) {
        { ..model, ok: Bool.True, result: ["Lint '${doc.name}': 0 issues across ${U64.to_str(List.len(doc.entries))} line(s)."], message: "No lint issues found." }
    } else {
        { ..model, ok: Bool.True, result: issues, message: "Lint '${doc.name}': found ${U64.to_str(List.len(issues))} issue(s)." }
    }
}

cmd_diff : Model, { word : Str, rest : List(U8) } -> Model
cmd_diff = |model, w1| {
    w2 = split_first_word(w1.rest)
    if w1.word == "" or w2.word == "" {
        fail(model, "Usage: diff <envA> <envB>")
    } else {
        match find_env(model.envs, w1.word) {
            None => fail(model, "Unknown environment '${w1.word}'.")
            Some(doc_a) => match find_env(model.envs, w2.word) {
                None => fail(model, "Unknown environment '${w2.word}'.")
                Some(doc_b) => {
                    eff_a = effective_entries(doc_a)
                    eff_b = effective_entries(doc_b)
                    # Missing in B, Changed, Unchanged
                    a_pass = List.fold(eff_a, { missing: [], changed: [], unchanged: 0 }, |acc, ea| {
                        match find_entry(eff_b, ea.key) {
                            None => { ..acc, missing: List.append(acc.missing, "- Missing in ${doc_b.name}: ${ea.key}") }
                            Some(eb) =>
                                if ea.value == eb.value {
                                    { ..acc, unchanged: acc.unchanged + 1 }
                                } else {
                                    va = if ea.secret_rule != "" { "[REDACTED]" } else { ea.value }
                                    vb = if eb.secret_rule != "" { "[REDACTED]" } else { eb.value }
                                    { ..acc, changed: List.append(acc.changed, "~ Changed ${ea.key}: ${va} -> ${vb}") }
                                }
                        }
                    })
                    extra = List.fold(eff_b, [], |acc, eb| {
                        match find_entry(eff_a, eb.key) {
                            None => List.append(acc, "+ Extra in ${doc_b.name}: ${eb.key}")
                            Some(_) => acc
                        }
                    })
                    summary = "Diff ${doc_a.name} vs ${doc_b.name}: ${U64.to_str(List.len(a_pass.missing))} missing, ${U64.to_str(List.len(extra))} extra, ${U64.to_str(List.len(a_pass.changed))} changed, ${U64.to_str(a_pass.unchanged)} unchanged"
                    lines = List.concat([summary], List.concat(a_pass.missing, List.concat(extra, a_pass.changed)))
                    { ..model, ok: Bool.True, result: lines, message: summary }
                }
            }
        }
    }
}

find_entry : List(EnvEntry), Str -> [Some(EnvEntry), None]
find_entry = |entries, key| {
    List.fold(entries, None, |acc, e| match acc {
        Some(found) => Some(found)
        None => if e.key == key { Some(e) } else { None }
    })
}

cmd_scan : Model, Str -> Model
cmd_scan = |model, scope_arg| {
    scan_all = Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(scope_arg))) == "all"
    docs = if scan_all { model.envs } else { [active_doc(model)] }
    findings = List.fold(docs, [], |acc, doc| {
        List.fold(doc.entries, acc, |inner, e| {
            if e.secret_sev != "" and e.secret_sev != "INFO" {
                List.append(inner, "[${e.secret_sev}] ${doc.name}:L${U64.to_str(e.line_no)} ${e.key} (${e.secret_rule}) = [REDACTED]")
            } else {
                inner
            }
        })
    })
    scope = if scan_all { "all environments" } else { "'${model.active_env}'" }
    if List.is_empty(findings) {
        { ..model, ok: Bool.True, result: ["Secret scan (${scope}): 0 findings."], message: "Clean secret scan (${scope})." }
    } else {
        { ..model, ok: Bool.True, result: findings, message: "Secret scan (${scope}): ${U64.to_str(List.len(findings))} finding(s)." }
    }
}

cmd_template : Model, EnvDoc -> Model
cmd_template = |model, doc| {
    eff = effective_entries(doc)
    if List.is_empty(eff) {
        { ..model, ok: Bool.True, result: ["# .env.example (${doc.name}) - empty"], message: "Generated empty template for '${doc.name}'." }
    } else {
        body = List.map(eff, |e| {
            exp_prefix = if e.exported { "export " } else { "" }
            out_val = if e.secret_rule != "" {
                "<REDACTED>"
            } else {
                format_env_val(e.value)
            }
            "${exp_prefix}${e.key}=${out_val}"
        })
        lines = List.concat(["# .env.example generated from '${doc.name}'"], body)
        { ..model, ok: Bool.True, result: lines, message: "Generated sanitized .env.example (${U64.to_str(List.len(eff))} keys)." }
    }
}

format_env_val : Str -> Str
format_env_val = |val| {
    info = bytes_of(val)
    needs_quote = List.any(info.bytes, |b| RocText.is_space(b) or b == 35 or b == 34)
    if !needs_quote {
        info.text
    } else {
        escaped = List.fold(info.bytes, [], |acc, b| match b {
            10 => List.concat(acc, [92, 110])
            13 => List.concat(acc, [92, 114])
            9 => List.concat(acc, [92, 116])
            34 => List.concat(acc, [92, 34])
            92 => List.concat(acc, [92, 92])
            _ => List.append(acc, b)
        })
        "\"${Str.from_utf8_lossy(escaped)}\""
    }
}

## Workspace Presets & History

cmd_save : Model, Str -> StepOut
cmd_save = |model, name| {
    if name == "" or !is_valid_name(name) {
        keep_out(fail(model, "Usage: save <name> (1-32 chars: A-Z, a-z, 0-9, ., _, -)."))
    } else {
        exists = List.any(model.presets, |p| p.name == name)
        if !exists and List.len(model.presets) >= max_presets {
            keep_out(fail(model, "Maximum of 16 presets reached."))
        } else {
            preset = { name, active_env: model.active_env, envs: model.envs }
            next_presets = if exists {
                List.map(model.presets, |p| if p.name == name { preset } else { p })
            } else {
                List.append(model.presets, preset)
            }
            mut_out({ ..model, presets: next_presets, result: ["Saved preset '${name}' (${U64.to_str(List.len(model.envs))} env(s))."], ok: Bool.True, message: "Saved preset '${name}'." })
        }
    }
}

cmd_load : Model, Str -> StepOut
cmd_load = |model, name| {
    if name == "" {
        keep_out(fail(model, "Usage: load <name>"))
    } else {
        found = List.fold(model.presets, None, |acc, p| match acc {
            Some(x) => Some(x)
            None => if p.name == name { Some(p) } else { None }
        })
        match found {
            None => keep_out(fail(model, "Preset '${name}' not found."))
            Some(p) => list_out({ ..model, active_env: p.active_env, envs: p.envs, ok: Bool.True, message: "Loaded preset '${name}'." }, Bool.True, [])
        }
    }
}

cmd_unsave : Model, Str -> StepOut
cmd_unsave = |model, name| {
    if name == "" {
        keep_out(fail(model, "Usage: unsave <name>"))
    } else {
        kept = List.keep_if(model.presets, |p| p.name != name)
        if List.len(kept) == List.len(model.presets) {
            keep_out(fail(model, "Preset '${name}' not found."))
        } else {
            mut_out({ ..model, presets: kept, result: ["Removed preset '${name}'."], ok: Bool.True, message: "Removed preset '${name}'." })
        }
    }
}

cmd_presets : Model -> Model
cmd_presets = |model| {
    if List.is_empty(model.presets) {
        { ..model, ok: Bool.True, result: ["No saved presets."], message: "0 saved presets." }
    } else {
        lines = List.map(model.presets, |p| "${p.name}: active=${p.active_env}, envs=${U64.to_str(List.len(p.envs))}")
        { ..model, ok: Bool.True, result: lines, message: "${U64.to_str(List.len(model.presets))} saved preset(s)." }
    }
}

cmd_history : Model -> Model
cmd_history = |model| {
    if List.is_empty(model.history) {
        { ..model, ok: Bool.True, result: ["No command history yet."], message: "History is empty." }
    } else {
        indexed = List.fold(model.history, { idx: 1, out: [] }, |acc, h| {
            { idx: acc.idx + 1, out: List.append(acc.out, "${U64.to_str(acc.idx)}. ${h}") }
        })
        { ..model, ok: Bool.True, result: indexed.out, message: "${U64.to_str(List.len(model.history))} recent command(s)." }
    }
}

run_example : Model -> Model
run_example = |model| {
    dev_doc : EnvDoc
    dev_doc = {
        name: "dev",
        next_line: 5,
        entries: [
            { key: "APP_ENV", value: "development", line_no: 1, exported: Bool.True, quoted: "none", secret_rule: "", secret_sev: "" },
            { key: "PORT", value: "3000", line_no: 2, exported: Bool.False, quoted: "none", secret_rule: "", secret_sev: "" },
            { key: "API_URL", value: "https://dev.example.com/v1", line_no: 3, exported: Bool.False, quoted: "double", secret_rule: "", secret_sev: "" },
            { key: "DATABASE_URL", value: "postgres://dev:devpass99@localhost:5432/app", line_no: 4, exported: Bool.False, quoted: "none", secret_rule: "DB_URL_PASSWORD", secret_sev: "HIGH" },
        ],
    }
    prod_doc : EnvDoc
    prod_doc = {
        name: "prod",
        next_line: 6,
        entries: [
            { key: "APP_ENV", value: "production", line_no: 1, exported: Bool.True, quoted: "double", secret_rule: "", secret_sev: "" },
            { key: "PORT", value: "8080", line_no: 2, exported: Bool.False, quoted: "none", secret_rule: "", secret_sev: "" },
            { key: "PORT", value: "8443", line_no: 3, exported: Bool.False, quoted: "none", secret_rule: "", secret_sev: "" },
            { key: "AWS_ACCESS_KEY_ID", value: "AKIAIOSFODNN7EXAMPLE", line_no: 4, exported: Bool.False, quoted: "none", secret_rule: "AWS_ACCESS_KEY", secret_sev: "HIGH" },
            { key: "DATABASE_URL", value: "postgres://app:prodPass123@db.internal:5432/app", line_no: 5, exported: Bool.False, quoted: "none", secret_rule: "DB_URL_PASSWORD", secret_sev: "HIGH" },
        ],
    }
    populated = {
        ..model,
        active_env: "prod",
        envs: [dev_doc, prod_doc],
    }
    cmd_scan(populated, "")
}

## Persistence Hint, id.workspace/v1 Snapshot/Restore, Graph Proposal, and id.backup/v2 Manifest

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or !List.is_empty(model.presets) or has_any_entries(model.envs) {
        "auto_saved"
    } else {
        "ephemeral"
    }
}

has_any_entries : List(EnvDoc) -> Bool
has_any_entries = |envs| List.any(envs, |d| !List.is_empty(d.entries))

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"

jobj : List(Str) -> Str
jobj = |pairs| "{${Str.join_with(pairs, ",")}}"

encode_entry_json : EnvEntry -> Str
encode_entry_json = |e| jobj([
    "\"key\":${jq(e.key)}",
    "\"value\":${jq(e.value)}",
    "\"line_no\":${U64.to_str(e.line_no)}",
    "\"exported\":${jbool(e.exported)}",
    "\"quoted\":${jq(e.quoted)}",
    "\"secret_rule\":${jq(e.secret_rule)}",
    "\"secret_sev\":${jq(e.secret_sev)}",
])

encode_doc_json : EnvDoc -> Str
encode_doc_json = |d| jobj([
    "\"name\":${jq(d.name)}",
    "\"next_line\":${U64.to_str(d.next_line)}",
    "\"entries\":${jarr(List.map(d.entries, encode_entry_json))}",
])

encode_preset_json : Preset -> Str
encode_preset_json = |p| jobj([
    "\"name\":${jq(p.name)}",
    "\"active_env\":${jq(p.active_env)}",
    "\"envs\":${jarr(List.map(p.envs, encode_doc_json))}",
])

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"active_env\":${jq(model.active_env)}",
    "\"envs\":${jarr(List.map(model.envs, encode_doc_json))}",
    "\"presets\":${jarr(List.map(model.presets, encode_preset_json))}",
    "\"history\":${jarr(List.map(model.history, jq))}",
    "\"game\":${jq(challenge_state_text(model))}",
])

snapshot : Model -> Str
snapshot = |model| {
    if model.game_status == 0 and model.rev == 0 and !model.pinned and List.is_empty(model.presets) and !has_any_entries(model.envs) and model.game_seed == 0 and model.game_tier == 1 and model.game_debt == 0 and model.game_shift == 0 {
        ""
    } else {
        workspace_snapshot_json(model)
    }
}

parse_u64_str : Str -> Try(U64, [Bad])
parse_u64_str = |s| {
    bs = Str.to_utf8(s)
    n = List.len(bs)
    if n == 0 or n > 18 {
        Err(Bad)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(_) => Err(Bad)
            Ok(v) =>
                if b >= 48 and b <= 57 {
                    Ok(v * 10 + U8.to_u64(b - 48))
                } else {
                    Err(Bad)
                }
        })
    }
}

j_str : RocJson, Str -> Try(Str, [Bad])
j_str = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_u64 : RocJson, Str -> Try(U64, [Bad])
j_u64 = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => parse_u64_str(ns)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_bool : RocJson, Str -> Try(Bool, [Bad])
j_bool = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_arr : RocJson, Str -> Try(List(RocJson), [Bad])
j_arr = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(arr) => Ok(arr)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

bind : Try(a, [Bad]), (a -> Try(b, [Bad])) -> Try(b, [Bad])
bind = |res, f| match res {
    Ok(v) => f(v)
    Err(_) => Err(Bad)
}

decode_entry_json : RocJson -> Try(EnvEntry, [Bad])
decode_entry_json = |j|
    bind(j_str(j, "key"), |key|
        bind(j_str(j, "value"), |value|
            bind(j_u64(j, "line_no"), |line_no|
                bind(j_bool(j, "exported"), |exported|
                    bind(j_str(j, "quoted"), |quoted|
                        bind(j_str(j, "secret_rule"), |_secret_rule|
                            bind(j_str(j, "secret_sev"), |_secret_sev|
                                Ok(make_entry(key, value, line_no, exported, quoted))
                            )
                        )
                    )
                )
            )
        )
    )

decode_doc_json : RocJson -> Try(EnvDoc, [Bad])
decode_doc_json = |j|
    bind(j_str(j, "name"), |name|
        if !is_valid_name(name) {
            Err(Bad)
        } else {
            bind(j_u64(j, "next_line"), |next_line|
                bind(j_arr(j, "entries"), |arr|
                    if List.len(arr) > max_entries {
                        Err(Bad)
                    } else {
                        bind(
                            List.fold(arr, Ok([]), |acc, item| match acc {
                                Err(_) => Err(Bad)
                                Ok(list) => match decode_entry_json(item) {
                                    Ok(ent) => Ok(List.append(list, ent))
                                    Err(_) => Err(Bad)
                                }
                            }),
                            |entries| Ok({ name, entries, next_line }),
                        )
                    }
                )
            )
        }
    )

decode_docs_list : List(RocJson) -> Try(List(EnvDoc), [Bad])
decode_docs_list = |arr| {
    if List.len(arr) == 0 or List.len(arr) > max_envs {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(list) => match decode_doc_json(item) {
                Ok(doc) => Ok(List.append(list, doc))
                Err(_) => Err(Bad)
            }
        })
    }
}

decode_preset_json : RocJson -> Try(Preset, [Bad])
decode_preset_json = |j|
    bind(j_str(j, "name"), |name|
        bind(j_str(j, "active_env"), |active_env|
            if !is_valid_name(name) or !is_valid_name(active_env) {
                Err(Bad)
            } else {
                bind(j_arr(j, "envs"), |arr|
                    bind(decode_docs_list(arr), |envs|
                        Ok({ name, active_env, envs })
                    )
                )
            }
        )
    )

decode_str_list : List(RocJson), U64 -> Try(List(Str), [Bad])
decode_str_list = |arr, limit| {
    if List.len(arr) > limit {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(list) => match RocJson.as_string(item) {
                Ok(s) => Ok(List.append(list, s))
                Err(_) => Err(Bad)
            }
        })
    }
}

decode_workspace : RocJson -> Try(Model, [Bad])
decode_workspace = |root|
    bind(j_str(root, "schema"), |sc|
        bind(j_u64(root, "v"), |ver|
            bind(j_str(root, "app_id"), |aid|
                if sc != "id.workspace/v1" or ver != 1 or aid != app_id {
                    Err(Bad)
                } else {
                    bind(j_u64(root, "rev"), |rev|
                        bind(j_bool(root, "pinned"), |pinned|
                            bind(j_str(root, "active_env"), |active_env|
                                if !is_valid_name(active_env) {
                                    Err(Bad)
                                } else {
                                    bind(j_arr(root, "envs"), |envs_arr|
                                        bind(decode_docs_list(envs_arr), |envs|
                                            bind(j_arr(root, "presets"), |p_arr|
                                                if List.len(p_arr) > max_presets {
                                                    Err(Bad)
                                                } else {
                                                    bind(
                                                        List.fold(p_arr, Ok([]), |acc, item| match acc {
                                                            Err(_) => Err(Bad)
                                                            Ok(list) => match decode_preset_json(item) {
                                                                Ok(p) => Ok(List.append(list, p))
                                                                Err(_) => Err(Bad)
                                                            }
                                                        }),
                                                        |presets|
                                                            bind(j_arr(root, "history"), |h_arr|
                                                                bind(decode_str_list(h_arr, max_history), |history|
                                                                    Ok({
                                                                        active_env,
                                                                        envs,
                                                                        presets,
                                                                        history,
                                                                        rev,
                                                                        pinned,
                                                                        result: ["Restored workspace (rev ${U64.to_str(rev)}, env '${active_env}')."],
                                                                        message: "Restored workspace (rev ${U64.to_str(rev)}, env '${active_env}').",
                                                                        ok: Bool.True,
                                                                        game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_seed: 0, game_tier: 1, game_debt: 0, game_shift: 0,
                                                                    })
                                                                )
                                                            ),
                                                    )
                                                }
                                            )
                                        )
                                    )
                                }
                            )
                        )
                    )
                }
            )
        )
    )

restore : Str -> Model
restore = |raw| {
    if raw == "" {
        init(0)
    } else {
        match RocJson.decode_bounded(raw, max_snapshot_bytes) {
            Err(_) => init(0)
            Ok(root) => match decode_workspace(root) {
                Ok(m) => challenge_apply_state(m, match j_str(root, "game") { Ok(v) => v Err(_) => "" })
                Err(_) => init(0)
            }
        }
    }
}

## Graph Proposal & Byte-Exact id.backup/v2 NodeBackupManifest

build_graph_proposal : Model, Str -> Str
build_graph_proposal = |model, ws_json| {
    hint = persistence_hint(model)
    base_ops = [
        Document("id.workspace/v1:${app_id}:${model.active_env}", ws_json),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", app_id),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", U64.to_i64_wrap(model.rev)),
        BoolProperty("$0", "pinned", model.pinned),
    ]
    all_ops = List.fold(model.presets, { idx: 1, ops: base_ops }, |acc, p| {
        if acc.idx > 12 {
            acc
        } else {
            p_ref = "$${U64.to_str(acc.idx)}"
            p_doc = Document("id.workspace/v1:${app_id}:preset:${p.name}", p.active_env)
            p_link = Link("$0", "has_preset", p_ref, p.name, Bool.False)
            { idx: acc.idx + 1, ops: List.concat(acc.ops, [p_doc, p_link]) }
        }
    }).ops
    match Graph.plan_with_limits(all_ops, { operations: 64, bytes: 65536 }) {
        Ok(plan_json) => plan_json
        Err(_) => "{\"operations\":[]}"
    }
}

build_backup_manifest_json : Model, Str, Str -> Str
build_backup_manifest_json = |model, gp_str, ws_str|
    Backup.manifest_json(app_id, "${app_id}-rev-${U64.to_str(model.rev)}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp_str),
        Backup.artifact("instances/${app_id}/workspace.json", "application/json", ws_str),
    ])

records : Model -> Str
records = |model| {
    ws_json = workspace_snapshot_json(model)
    ws_info = bytes_of(ws_json)
    gp_str = build_graph_proposal(model, ws_info.text)
    gp_info = bytes_of(gp_str)
    hint = persistence_hint(model)
    presets_summary = jarr(List.map(model.presets, |p| jobj([
        "\"name\":${jq(p.name)}",
        "\"active_env\":${jq(p.active_env)}",
        "\"env_count\":${U64.to_str(List.len(p.envs))}",
    ])))
    ws_export = jobj([
        "\"schema\":\"id.workspace/v1\"",
        "\"app_id\":${jq(app_id)}",
        "\"rev\":${U64.to_str(model.rev)}",
        "\"pinned\":${jbool(model.pinned)}",
        "\"preset_count\":${U64.to_str(List.len(model.presets))}",
        "\"history_count\":${U64.to_str(List.len(model.history))}",
        "\"presets\":${presets_summary}",
        "\"history\":${jarr(List.map(model.history, jq))}",
    ])
    backup_obj = build_backup_manifest_json(model, gp_info.text, ws_info.text)
    jobj([
        "\"app_id\":${jq(app_id)}",
        "\"message\":${jq(model.message)}",
        "\"ok\":${jbool(model.ok)}",
        "\"lines\":${jarr(List.map(model.result, jq))}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${jq(hint)}",
        "\"workspace_export\":${ws_export}",
        "\"graph_proposal\":${jq(gp_info.text)}",
        "\"backup_manifest\":${backup_obj}",
    ])
}

## Unit & Property Tests (30 genuine expects)

expect wants(init(0)) == "{}"

expect persistence_hint(init(0)) == "ephemeral"

expect snapshot(init(0)) == ""

expect restore("") == init(0)

# 5. export prefix + inline comment stripping
expect {
    m = update(init(0), 1, "add export PORT=8080 # web port")
    doc = active_doc(m)
    match List.first(doc.entries) {
        Ok(e) => m.ok and e.key == "PORT" and e.value == "8080" and e.exported == Bool.True and e.line_no == 1
        Err(_) => Bool.False
    }
}

# 6. single-quoted value preserves literal # and backslash
expect {
    m = update(init(0), 1, "add NOTE='hello # not comment \\n' # trailing")
    doc = active_doc(m)
    match List.first(doc.entries) {
        Ok(e) => m.ok and e.value == "hello # not comment \\n" and e.quoted == "single"
        Err(_) => Bool.False
    }
}

# 7. double-quoted value unescapes \n, \t, \", \\
expect {
    m = update(init(0), 1, "add MSG=\"line1\\nline2\\t\\\"ok\\\"\"")
    doc = active_doc(m)
    match List.first(doc.entries) {
        Ok(e) => m.ok and e.value == "line1\nline2\t\"ok\"" and e.quoted == "double"
        Err(_) => Bool.False
    }
}

# 8. unclosed quote fails cleanly keeping prior state
expect {
    m1 = update(init(0), 1, "add PORT=8080")
    m2 = update(m1, 1, "add BAD=\"unclosed")
    !m2.ok and List.len(active_doc(m2).entries) == 1
}

# 9. missing '=' fails cleanly
expect {
    m = update(init(0), 1, "add NO_EQUALS_HERE")
    !m.ok
}

# 10. multi-line ingestion skips comments & blank lines and tracks line numbers
expect {
    m = update(init(0), 1, "add # header\n\nHOST=localhost\nPORT=5432")
    doc = active_doc(m)
    m.ok and List.len(doc.entries) == 2 and doc.next_line == 5
}

# 11. duplicate key detection with line numbers in lint
expect {
    m1 = update(init(0), 1, "add PORT=3000\nPORT=8080")
    m2 = update(m1, 1, "lint")
    m2.ok and List.any(m2.result, |l| contains_sub(Str.to_utf8(l), Str.to_utf8("[DUP]")) and contains_sub(Str.to_utf8(l), Str.to_utf8("1, 2")))
}

# 12. invalid identifier lint catches leading digit and hyphen
expect {
    m1 = update(init(0), 1, "add 1BAD=foo\nFOO-BAR=baz")
    m2 = update(m1, 1, "lint")
    m2.ok and List.len(m2.result) == 2 and List.all(m2.result, |l| contains_sub(Str.to_utf8(l), Str.to_utf8("[LINT]")))
}

# 13. set validates identifier and replaces prior entries
expect {
    m1 = update(init(0), 1, "add PORT=3000\nPORT=4000")
    m2 = update(m1, 1, "set PORT 9000")
    m3 = update(m2, 1, "set 9BAD x")
    m2.ok and List.len(active_doc(m2).entries) == 1 and !m3.ok
}

# 14. del removes key and fails on unknown key
expect {
    m1 = update(init(0), 1, "set PORT 8080")
    m2 = update(m1, 1, "del PORT")
    m3 = update(m2, 1, "del MISSING")
    m2.ok and List.is_empty(active_doc(m2).entries) and !m3.ok
}

# 15. diff detects missing, extra, changed, and redacts secret values
expect {
    m1 = update(init(0), 1, "env dev")
    m2 = update(m1, 1, "add PORT=3000\nONLY_DEV=1\nAWS_KEY=AKIAIOSFODNN7EXAMPLE")
    m3 = update(m2, 1, "env prod")
    m4 = update(m3, 1, "add PORT=8080\nONLY_PROD=1\nAWS_KEY=AKIA1234567890ABCDEF")
    m5 = update(m4, 1, "diff dev prod")
    joined = Str.join_with(m5.result, "\n")
    jb = Str.to_utf8(joined)
    m5.ok
    and contains_sub(jb, Str.to_utf8("Missing in prod: ONLY_DEV"))
    and contains_sub(jb, Str.to_utf8("Extra in prod: ONLY_PROD"))
    and contains_sub(jb, Str.to_utf8("Changed PORT: 3000 -> 8080"))
    and contains_sub(jb, Str.to_utf8("Changed AWS_KEY: [REDACTED] -> [REDACTED]"))
    and !contains_sub(jb, Str.to_utf8("AKIAIOSFODNN7EXAMPLE"))
}

# 16. scan catches AWS access key
expect match detect_secret("AWS_ID", "AKIAIOSFODNN7EXAMPLE") {
    Found(f) => f.rule == "AWS_ACCESS_KEY"
    None => Bool.False
}

# 17. scan catches GitHub tokens (ghp_ and github_pat_)
expect {
    a = match detect_secret("GH", "ghp_1234567890abcdefghij") {
        Found(f) => f.rule == "GITHUB_TOKEN"
        None => Bool.False
    }
    b = match detect_secret("GH2", "github_pat_11ABCDEF1234567890") {
        Found(f) => f.rule == "GITHUB_TOKEN"
        None => Bool.False
    }
    a and b
}

# 18. scan catches PEM private key header
expect match detect_secret("TLS_KEY", "-----BEGIN RSA PRIVATE KEY-----") {
    Found(f) => f.rule == "PRIVATE_KEY_PEM"
    None => Bool.False
}

# 19. scan catches Slack and Stripe tokens
expect {
    a = match detect_secret("SLACK", "xoxb-1234567890-abcdef") {
        Found(f) => f.rule == "SAAS_API_TOKEN"
        None => Bool.False
    }
    b = match detect_secret("STRIPE", "sk_live_51AbCdEf1234567890") {
        Found(f) => f.rule == "SAAS_API_TOKEN"
        None => Bool.False
    }
    a and b
}

# 20. scan catches DB URL with embedded password
expect match detect_secret("DB", "postgres://admin:s3cr3tPass@db.internal:5432/prod") {
    Found(f) => f.rule == "DB_URL_PASSWORD"
    None => Bool.False
}

# 21. scan catches high-entropy secret while ignoring normal URLs & simple strings
expect {
    hi = match detect_secret("RAW_VAL", "aZ9!kL2@mN5#pQ8$rS3%tU6^") {
        Found(f) => f.rule == "HIGH_ENTROPY_SECRET"
        None => Bool.False
    }
    url_ok = match detect_secret("APP_URL", "https://api.example.com/v1/status") {
        None => Bool.True
        Found(_) => Bool.False
    }
    plain_ok = match detect_secret("APP_ENV", "production") {
        None => Bool.True
        Found(_) => Bool.False
    }
    hi and url_ok and plain_ok
}

# 22. template redacts secrets & sensitive keys while preserving non-secret keys
expect {
    m1 = update(init(0), 1, "add APP_ENV=production\nPORT=8080\nAWS_KEY=AKIAIOSFODNN7EXAMPLE\nJWT_SECRET=mysecret123")
    m2 = update(m1, 1, "template")
    jb = Str.to_utf8(Str.join_with(m2.result, "\n"))
    m2.ok
    and contains_sub(jb, Str.to_utf8("APP_ENV=production"))
    and contains_sub(jb, Str.to_utf8("PORT=8080"))
    and contains_sub(jb, Str.to_utf8("AWS_KEY=<REDACTED>"))
    and contains_sub(jb, Str.to_utf8("JWT_SECRET=<REDACTED>"))
    and !contains_sub(jb, Str.to_utf8("AKIAIOSFODNN7EXAMPLE"))
}

# 23. save / load / presets / unsave lifecycle
expect {
    m1 = update(init(0), 1, "set PORT 8080")
    m2 = update(m1, 1, "save baseline")
    m3 = update(m2, 1, "set PORT 9999")
    m4 = update(m3, 1, "load baseline")
    m5 = update(m4, 1, "presets")
    m6 = update(m5, 1, "unsave baseline")
    v = match List.first(active_doc(m4).entries) {
        Ok(e) => e.value
        Err(_) => ""
    }
    m2.ok and m4.ok and v == "8080" and List.len(m5.result) == 1 and m6.ok and List.is_empty(m6.presets)
}

# 24. pin / unpin transitions persistence_hint cleanly
expect {
    m1 = update(init(0), 1, "set PORT 8080")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "unpin")
    persistence_hint(m1) == "auto_saved"
    and persistence_hint(m2) == "pinned_permanent"
    and persistence_hint(m3) == "auto_saved"
}

# 25. history records commands and help does not bump rev
expect {
    m1 = update(init(0), 1, "set PORT 8080")
    m2 = update(m1, 1, "help")
    m3 = update(m2, 1, "history")
    m1.rev == m2.rev and List.len(m3.result) == 1
}

# 26. lossless id.workspace/v1 snapshot/restore round-trip
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "save snap1")
    m3 = update(m2, 1, "pin")
    s1 = snapshot(m3)
    m4 = restore(s1)
    s2 = snapshot(m4)
    s1 == s2 and m4.pinned and List.len(m4.presets) == 1 and m4.active_env == "prod"
}

# 27. restore fails closed on corrupt JSON and wrong app_id
expect {
    restore("{not json") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"other\"}") == init(0)
}

# 28. records emits additive workspace_schema, persistence_hint, workspace_export, graph_proposal, backup_manifest
expect {
    m = update(update(init(0), 1, "example"), 1, "save p1")
    r = records(m)
    match RocJson.decode(r) {
        Err(_) => Bool.False
        Ok(obj) => {
            ws_ok = match RocJson.get(obj, "workspace_schema") {
                Ok(v) => match RocJson.as_string(v) {
                    Ok(s) => s == "id.workspace/v1"
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            hint_ok = match RocJson.get(obj, "persistence_hint") {
                Ok(v) => match RocJson.as_string(v) {
                    Ok(s) => s == "auto_saved"
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            gp_ok = match RocJson.get(obj, "graph_proposal") {
                Ok(v) => match RocJson.as_string(v) {
                    Ok(s) => contains_sub(Str.to_utf8(s), Str.to_utf8("\"operations\""))
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            bm_ok = match RocJson.get(obj, "backup_manifest") {
                Ok(bm) => match (RocJson.get(bm, "schema"), RocJson.get(bm, "manifest_digest")) {
                    (Ok(sc), Ok(dg)) => match (RocJson.as_string(sc), RocJson.as_string(dg)) {
                        (Ok(sc_s), Ok(dg_s)) => sc_s == "id.backup/v2" and List.len(Str.to_utf8(dg_s)) == 64
                        _ => Bool.False
                    }
                    _ => Bool.False
                }
                Err(_) => Bool.False
            }
            ws_ok and hint_ok and gp_ok and bm_ok
        }
    }
}

# 29. clear empties active env without deleting other envs
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "clear")
    List.is_empty(active_doc(m2).entries) and List.len(m2.envs) >= 2
}

# 30. reset returns clean initial model
expect update(update(init(0), 1, "example"), 1, "reset") == init(0)

# 31. Regression (N1): restore recomputes secret classification even if snapshot tampers secret_rule/secret_sev
expect {
    tampered = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"env-config-audit\",\"rev\":1,\"pinned\":false,\"active_env\":\"prod\",\"envs\":[{\"name\":\"prod\",\"next_line\":2,\"entries\":[{\"key\":\"AWS_KEY\",\"value\":\"AKIAIOSFODNN7EXAMPLE\",\"line_no\":1,\"exported\":false,\"quoted\":\"\",\"secret_rule\":\"\",\"secret_sev\":\"\"}]},{\"name\":\"dev\",\"next_line\":2,\"entries\":[{\"key\":\"AWS_KEY\",\"value\":\"AKIA1234567890ABCDEF\",\"line_no\":1,\"exported\":false,\"quoted\":\"\",\"secret_rule\":\"\",\"secret_sev\":\"\"}]}],\"presets\":[],\"history\":[]}"
    m = restore(tampered)
    tpl = Str.join_with(update(m, 1, "template").result, "\n")
    dif = Str.join_with(update(m, 1, "diff dev prod").result, "\n")
    lst = Str.join_with(update(m, 1, "list").result, "\n")
    ent_ok = match List.first(active_doc(m).entries) {
        Ok(e) => e.secret_rule == "AWS_ACCESS_KEY" and e.secret_sev == "HIGH"
        Err(_) => Bool.False
    }
    ent_ok
    and !contains_sub(Str.to_utf8(tpl), Str.to_utf8("AKIAIOSFODNN7EXAMPLE"))
    and !contains_sub(Str.to_utf8(dif), Str.to_utf8("AKIAIOSFODNN7EXAMPLE"))
    and !contains_sub(Str.to_utf8(lst), Str.to_utf8("AKIAIOSFODNN7EXAMPLE"))
}

jq : Str -> Str
jq = |s| Line.json_quote(s)

## --- Challenge mode (lane UK, tranche DG) ----------------------------------
## Eight rounds over this tool's own subject matter, numbers derived from
## seed + tier + shift so campaigns vary. Three tries a round, three lives
## a campaign, hints capped at 2 a round with persistent 15-point debt,
## streaks raise awards, grades run S-F. Status: 0 idle, 1 playing, 2 won
## (tier already escalated for the rematch), 3 lost (tier already eased).
## The tool (example included) is locked while a round is live; quit and
## reset preserve seed, tier, shift, and debt, so neither rerolls nor refunds.
challenge_mod : U64, U64 -> U64
challenge_mod = |a, b| a - (a // b) * b

challenge_clamp : U64, U64, U64 -> U64
challenge_clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

challenge_lower : Str -> Str
challenge_lower = |s| Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(s)))

challenge_words : Str -> List(Str)
challenge_words = |raw| {
    spaced = List.map(Str.to_utf8(raw), |b| if RocText.is_space(b) { 32 } else { b })
    List.keep_if(Str.split_on(Str.from_utf8_lossy(spaced), " "), |w| w != "")
}

challenge_canon : Str -> Str
challenge_canon = |cmd| match cmd {
    "start" => "play"
    "again" => "play"
    "clue" => "hint"
    "stop" => "quit"
    "answer" => "guess"
    "enter" => "guess"
    "go" => "guess"
    "more" => "+"
    "less" => "-"
    "?" => "help"
    _ => cmd
}

challenge_notice : Model, Str -> Model
challenge_notice = |m, msg| { ..m, ok: Bool.False, message: msg }

challenge_extra_words : Str, List(Str) -> Bool
challenge_extra_words = |cmd, words| {
    n = List.len(words)
    if List.contains(["play", "next", "hint", "score", "quit", "+", "-", "up", "down", "help", "reset", "example", "list", "lint", "template", "presets", "history", "pin", "unpin", "clear"], cmd) {
        n > 1
    } else if List.contains(["env", "del", "save", "load", "unsave"], cmd) {
        n > 2
    } else if cmd == "diff" {
        n > 3
    } else if cmd == "scan" {
        n > 2 or (n == 2 and challenge_lower(challenge_word(words, 1)) != "all")
    } else if cmd == "guess" {
        n > 2
    } else if challenge_is_number(cmd) {
        n > 1
    } else {
        Bool.False
    }
}

challenge_variant : Model -> U64
challenge_variant = |m| challenge_mod(m.game_seed, 89) + (challenge_clamp(m.game_tier, 1, 5) - 1) * 13 + challenge_mod(m.game_shift, 17) * 29

challenge_params : U64, U64 -> { a : U64, b : U64, c : U64 }
challenge_params = |level, v| if level == 1 {
    { a: 14 + challenge_mod(v * 3, 9), b: 3 + challenge_mod(v, 4), c: 0 }
} else if level == 2 {
    { a: 3 + challenge_mod(v, 3), b: 4 + challenge_mod(v * 2, 5), c: 0 }
} else if level == 3 {
    { a: 2 + challenge_mod(v, 4), b: 3 + challenge_mod(v * 3, 3), c: 0 }
} else if level == 4 {
    { a: 128, b: 29 + challenge_mod(v * 7, 43), c: 0 }
} else if level == 5 or level == 6 {
    { a: 10 + challenge_mod(v * 2, 7), b: 7 + challenge_mod(v, 5), c: 3 + challenge_mod(v, 3) }
} else if level == 7 {
    { a: 16, b: 5 + challenge_mod(v * 3, 8), c: 0 }
} else {
    { a: 16, b: 29 + challenge_mod(v * 5, 23), c: 0 }
}

challenge_prompt : Model, U64 -> Str
challenge_prompt = |m, level| {
    p = challenge_params(level, challenge_variant(m))
    if level == 1 { "An env file has ${p.a.to_str()} lines and ${p.b.to_str()} are comments or blanks: how many entry lines?" } else if level == 2 { "${p.a.to_str()} envs hold ${p.b.to_str()} entries each: total entries across all envs?" } else if level == 3 { "A scan flags ${p.a.to_str()} secrets in each of ${p.b.to_str()} envs: total findings?" } else if level == 4 { "The entry cap is ${p.a.to_str()} and ${p.b.to_str()} are used: how many slots remain?" } else if level == 5 { "Env A has ${p.a.to_str()} keys, env B has ${p.b.to_str()}, and ${p.c.to_str()} are shared: keys only in A?" } else if level == 6 { "Same A (${p.a.to_str()} keys) and B (${p.b.to_str()} keys) with ${p.c.to_str()} shared: keys in exactly one of them?" } else if level == 7 { "The preset cap is ${p.a.to_str()} and ${p.b.to_str()} presets are saved: slots remaining?" } else if level == 8 { "History keeps the last ${p.a.to_str()} commands; after ${p.b.to_str()} commands, how many were dropped?" } else { "No round." }
}

challenge_answer : Model, U64 -> U64
challenge_answer = |m, level| {
    p = challenge_params(level, challenge_variant(m))
    if level == 1 { p.a - p.b } else if level == 2 { p.a * p.b } else if level == 3 { p.a * p.b } else if level == 4 { p.a - p.b } else if level == 5 { p.a - p.c } else if level == 6 { p.a + p.b - 2 * p.c } else if level == 7 { p.a - p.b } else if level == 8 { p.b - p.a } else { 0 }
}

challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "Subtract the non-entry lines from the total lines." } else if level == 2 { "Multiply envs by entries per env." } else if level == 3 { "Multiply findings per env by the number of envs." } else if level == 4 { "Subtract used slots from the cap." } else if level == 5 { "Subtract the shared keys from A's keys." } else if level == 6 { "Add both sides' unshared keys." } else if level == 7 { "Subtract saved presets from the cap." } else if level == 8 { "Subtract the kept cap from the commands run." } else { "No hint." }

challenge_grade : U64 -> Str
challenge_grade = |score| if score >= 1750 { "S" } else if score >= 1450 { "A" } else if score >= 1100 { "B" } else if score >= 750 { "C" } else if score >= 400 { "D" } else { "F" }

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Grade so far: ${challenge_grade(m.game_score)}  Round: ${m.game_level.to_str()}/8  Tier: ${m.game_tier.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Hints: ${m.game_hints.to_str()}/2  Debt: ${m.game_debt.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m.game_score)}  Debt: ${m.game_debt.to_str()}  Next tier: ${m.game_tier.to_str()} (harder). Type next to play the harder campaign."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m.game_score)}  Debt: ${m.game_debt.to_str()}  Next tier: ${m.game_tier.to_str()} (eased). Type next to retry."
} else {
    "No game running. Type play to start the 8-round challenge at tier ${m.game_tier.to_str()}${if m.game_debt > 0 { " (hint debt ${m.game_debt.to_str()} still owed)" } else { "" }}."
}

challenge_buttons : Model -> Str
challenge_buttons = |m| if m.game_status == 1 {
    "Buttons: guess | hint | + | - | score | quit"
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: next | score | quit"
} else {
    "Buttons: play | example | help"
}

challenge_primary : Model -> Str
challenge_primary = |m| if m.game_status == 1 { "guess" } else if m.game_status == 2 or m.game_status == 3 { "next" } else { "play" }

challenge_actions : Model -> List({ id : Str, action : Str, label : Str })
challenge_actions = |m| if m.game_status == 1 {
    [{ id: "guess", action: "guess", label: "guess" }, { id: "hint", action: "hint", label: "hint" }, { id: "plus", action: "+", label: "+" }, { id: "minus", action: "-", label: "-" }, { id: "score", action: "score", label: "score" }, { id: "quit", action: "quit", label: "quit" }]
} else if m.game_status == 2 or m.game_status == 3 {
    [{ id: "next", action: "next", label: "next" }, { id: "score", action: "score", label: "score" }, { id: "quit", action: "quit", label: "quit" }]
} else {
    [{ id: "play", action: "play", label: "play" }, { id: "example", action: "example", label: "example" }, { id: "help", action: "help", label: "help" }]
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["GOAL: clear all 8 env-audit rounds before 3 lives run out; type play to start.", challenge_buttons(m)]
} else if m.game_status == 1 {
    danger = if m.game_lives == 1 and m.game_tries == 1 { ["DANGER: last life and last try - one wrong guess ends the campaign!"] } else if m.game_lives == 1 { ["DANGER: last life - failing this round ends the campaign!"] } else if m.game_tries == 1 { ["DANGER: last try this round - a wrong guess costs a life!"] } else { [] }
    List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m, m.game_level)}", challenge_score_text(m), "Guess with guess <n> or a bare number; + / - moves the pick, guess commits it. Hints cost 15 debt each, max 2 a round; no undo."], List.concat(danger, [challenge_buttons(m)]))
} else {
    [challenge_score_text(m), challenge_buttons(m)]
}

challenge_finish : Model -> Model
challenge_finish = |m| { ..m, result: [] }

challenge_start : Model -> Model
challenge_start = |m| {
    started = { ..m, game_level: 1, game_score: 0, game_lives: 3, game_tries: 3, game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "" }
    challenge_finish({ ..started, message: "Round 1/8 at tier ${started.game_tier.to_str()}: ${challenge_prompt(started, 1)} Guess the exact whole number.${if started.game_debt > 0 { " Hint debt ${started.game_debt.to_str()} carries over and is paid from awards." } else { "" }}" })
}

challenge_reset : Model -> Model
challenge_reset = |m| {
    base = { ..init(m.game_seed), game_tier: m.game_tier, game_debt: m.game_debt, game_shift: m.game_shift }
    if m.game_status == 0 { base } else { challenge_start(base) }
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    challenge_notice(m, "No game running. Type play to start the 8-round challenge.")
} else {
    challenge_finish({ ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Left the challenge with score ${m.game_score.to_str()}. Seed, tier ${m.game_tier.to_str()}, and hint debt ${m.game_debt.to_str()} are preserved; type play to start again, or use the tool." })
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    challenge_notice(m, "No round live. Type play to start the challenge.")
} else if m.game_hints >= 2 {
    challenge_notice(m, "Hint limit reached for this round (2 max, debt ${m.game_debt.to_str()}). Guess, move the pick with + / -, or quit. Nothing changed.")
} else {
    debt = m.game_debt + 15
    challenge_finish({ ..m, game_hints: m.game_hints + 1, game_debt: debt, ok: Bool.True, message: "Hint (+15 debt, ${debt.to_str()} owed, ${(2 - (m.game_hints + 1)).to_str()} left this round): ${challenge_hint(m.game_level)}" })
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    challenge_notice(m, "No round live. Type play to start the challenge.")
} else {
    pick = if up { challenge_clamp(m.game_pick + step, 1, 999) } else if m.game_pick > step { m.game_pick - step } else { 1 }
    if pick == m.game_pick {
        challenge_notice(m, "Pick is already ${pick.to_str()} at its limit. Type guess to commit it. Nothing changed.")
    } else {
        challenge_finish({ ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." })
    }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        challenge_notice(m, "No round live. Type play to start the challenge, then guess <n>.")
    } else if guess == challenge_answer(m, m.game_level) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 10 * (challenge_clamp(m.game_tier, 1, 5) - 1)
        paid = if award > m.game_debt + 10 { award - m.game_debt } else { 10 }
        debt = if award > m.game_debt + 10 { 0 } else { m.game_debt - (award - 10) }
        score = m.game_score + paid
        if m.game_level >= 8 {
            tier = challenge_clamp(m.game_tier + 1, 1, 5)
            challenge_finish({ ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, game_debt: debt, game_tier: tier, game_shift: m.game_shift + 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. YOU WIN! Final score: ${score.to_str()}  Grade: ${challenge_grade(score)}. Type next for the harder tier ${tier.to_str()} campaign." })
        } else {
            next_level = m.game_level + 1
            advanced = { ..m, game_level: next_level, game_score: score, game_tries: 3, game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, game_debt: debt, ok: Bool.True, message: "" }
            challenge_finish({ ..advanced, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(advanced, next_level)}" })
        }
    } else {
        answer = challenge_answer(m, m.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            challenge_finish({ ..m, game_tries: tries, game_pick: guess, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." })
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            retried = { ..m, game_lives: lives, game_tries: 3, game_hints: 0, game_streak: 0, game_pick: 1, game_shift: m.game_shift + 1, ok: Bool.True, message: "" }
            challenge_finish({ ..retried, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. ${lives.to_str()} lives left; fresh numbers for round ${m.game_level.to_str()}/8: ${challenge_prompt(retried, m.game_level)}" })
        } else {
            tier = if m.game_tier > 1 { m.game_tier - 1 } else { 1 }
            challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_tier: tier, game_shift: m.game_shift + 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m.game_score)}. Type next to retry at eased tier ${tier.to_str()}." })
        }
    }
}

challenge_parse : Str -> U64
challenge_parse = |s| {
    bs = Str.to_utf8(s)
    if List.is_empty(bs) or List.len(bs) > 9 or !List.all(bs, |b| b >= 48 and b <= 57) {
        0
    } else {
        List.fold(bs, 0, |acc, b| acc * 10 + U8.to_u64(b - 48))
    }
}

challenge_is_number : Str -> Bool
challenge_is_number = |s| {
    bs = Str.to_utf8(s)
    !List.is_empty(bs) and List.all(bs, |b| b >= 48 and b <= 57)
}

challenge_word : List(Str), U64 -> Str
challenge_word = |words, i| List.get(words, i) ?? ""

challenge_route : Model, Str, List(Str) -> Model
challenge_route = |model, cmd, words| match cmd {
    "play" => if model.game_status == 1 { challenge_notice(model, "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Play does not restart or reroll a live round.") } else { challenge_start(model) }
    "next" => if model.game_status == 1 { challenge_notice(model, "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next only starts after a win or loss.") } else if model.game_status == 0 { challenge_notice(model, "No finished campaign to advance from. Type play to start.") } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "score" => { ..model, ok: Bool.True, message: challenge_score_text(model) }
    "quit" => challenge_quit(model)
    "+" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "guess" => if model.game_status != 1 {
        challenge_notice(model, "No round live. Type ${if model.game_status == 0 { "play" } else { "next" }} to start a campaign, then guess <n>.")
    } else if List.len(words) >= 2 and (!challenge_is_number(challenge_word(words, 1)) or challenge_parse(challenge_word(words, 1)) < 1 or challenge_parse(challenge_word(words, 1)) > 999) {
        challenge_notice(model, "Invalid guess '${challenge_word(words, 1)}': enter a whole number from 1 to 999, or guess alone to commit pick ${model.game_pick.to_str()}. No try used.")
    } else {
        challenge_guess(model, if List.len(words) >= 2 { challenge_parse(challenge_word(words, 1)) } else { model.game_pick })
    }
    _ => if challenge_is_number(cmd) {
        if model.game_status != 1 {
            challenge_notice(model, "No round live. Type ${if model.game_status == 0 { "play" } else { "next" }} to start a campaign before guessing.")
        } else if challenge_parse(cmd) < 1 or challenge_parse(cmd) > 999 {
            challenge_notice(model, "Invalid guess '${cmd}': enter a whole number from 1 to 999. No try used.")
        } else {
            challenge_guess(model, challenge_parse(cmd))
        }
    } else {
        challenge_notice(model, "Unknown challenge command '${cmd}'. Try guess, hint, +, -, score, or quit. Nothing changed.")
    }
}

challenge_is_cmd : Str -> Bool
challenge_is_cmd = |cmd| List.contains(["play", "next", "hint", "score", "quit", "+", "up", "-", "down", "guess"], cmd)

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: full win/lose campaigns, caps, invalid input, buttons, snapshots.
## Seed 0, tier 1, shift 0 answers by round: 11, 12, 6, 99, 7, 11, 11, 13.
expect {
    won = challenge_play(init(0), ["play", "guess 11", "guess 12", "guess 6", "guess 99", "guess 7", "guess 11", "guess 11", "guess 13"])
    won.game_status == 2 and won.game_score == 2020 and won.game_tier == 2 and won.game_shift == 1 and Str.contains(challenge_score_text(won), "Grade: S")
}
expect {
    won = challenge_play(init(0), ["play", "guess 11", "guess 12", "guess 6", "guess 99", "guess 7", "guess 11", "guess 11", "guess 13"])
    rematch = challenge_play(won, ["next", "guess 9"])
    rematch.game_status == 1 and rematch.game_level == 2 and rematch.game_score == 140 and rematch.game_tier == 2
}
expect challenge_play(init(0), ["play", "guess 999", "guess 999", "guess 999"]).game_lives == 2
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999", 9)))
    lost.game_status == 3 and lost.game_score == 0 and lost.game_tier == 1 and lost.game_shift == 3 and Str.contains(challenge_score_text(lost), "Grade: F")
}
expect {
    hinted = challenge_play(init(0), ["play", "hint", "hint", "hint"])
    paid = update(hinted, 1, "guess 11")
    hinted.game_hints == 2 and hinted.game_debt == 30 and !hinted.ok and paid.game_score == 100 and paid.game_debt == 0 and paid.game_level == 2
}
expect challenge_play(challenge_play(init(0), ["play", "guess 11"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 11", "hint"])
    restored = restore(snapshot(mid))
    restored.game_level == mid.game_level and restored.game_score == mid.game_score and restored.game_status == 1 and restored.game_hints == 1 and restored.game_debt == 15 and snapshot(restored) == snapshot(mid)
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")
expect {
    idle_view = view(init(0))
    live = challenge_play(init(0), ["play"])
    live_view = view(live)
    Str.contains(idle_view, "Buttons: play | example | help")
    and Str.contains(live_view, "Buttons: guess | hint | + | - | score | quit")
    and update(init(0), 1, "example").ok and update(init(0), 1, "help").ok
    and update(live, 1, "guess").game_tries == 2 and update(live, 1, "hint").game_hints == 1
    and update(live, 1, "+").game_pick == 2 and update(update(live, 1, "+"), 1, "-").game_pick == 1
    and update(live, 1, "score").ok and update(live, 1, "quit").game_status == 0
}
expect {
    won = challenge_play(init(0), ["play", "guess 11", "guess 12", "guess 6", "guess 99", "guess 7", "guess 11", "guess 11", "guess 13"])
    Str.contains(view(won), "Buttons: next | score | quit") and update(won, 1, "next").game_status == 1 and update(won, 1, "score").ok and update(won, 1, "quit").game_status == 0
}
expect {
    live = challenge_play(init(0), ["PlAy"])
    bad_guess = update(live, 1, "guess abc")
    extra_guess = update(live, 1, "guess 11 junk")
    locked = update(live, 1, "example")
    live.game_status == 1 and !bad_guess.ok and bad_guess.game_tries == 3 and !extra_guess.ok and extra_guess.game_tries == 3
    and !locked.ok and locked.game_status == 1 and update(live, 1, "HINT").game_hints == 1
    and update(live, 1, "clue").game_hints == 1 and update(live, 1, "Guess 11").game_level == 2
    and !update(init(0), 1, "play junk").ok and update(init(0), 1, "play junk").game_status == 0
}
expect {
    loaded = update(init(0), 1, "example")
    reset_junk = update(loaded, 1, "reset junk")
    clear_junk = update(loaded, 1, "clear junk")
    !reset_junk.ok and List.len(active_doc(reset_junk).entries) == List.len(active_doc(loaded).entries)
    and !clear_junk.ok and List.len(active_doc(clear_junk).entries) == List.len(active_doc(loaded).entries)
    and !update(loaded, 1, "scan junk").ok and !update(loaded, 1, "env dev junk").ok
}
expect {
    reset_live = challenge_play(init(7), ["play", "hint", "reset"])
    reset_live.game_status == 1 and reset_live.game_level == 1 and reset_live.game_seed == 7 and reset_live.game_tier == 1 and reset_live.game_debt == 15 and reset_live.game_score == 0
}
expect {
    seed0 = challenge_play(init(0), ["play"])
    seed1 = challenge_play(init(1), ["play", "guess 13"])
    Str.contains(view(seed0), "14 lines") and seed1.game_level == 2 and update(seed0, 1, "guess 13").game_tries == 2
}
expect {
    danger = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999", 8)))
    danger.game_lives == 1 and danger.game_tries == 1 and Str.contains(view(danger), "DANGER: last life and last try")
}
expect {
    legacy = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"env-config-audit\",\"rev\":1,\"pinned\":false,\"active_env\":\"default\",\"envs\":[{\"name\":\"default\",\"next_line\":1,\"entries\":[]}],\"presets\":[],\"history\":[],\"game\":\"2 130 3 3 1 1 1 1\"}"
    no_game = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"env-config-audit\",\"rev\":1,\"pinned\":false,\"active_env\":\"default\",\"envs\":[{\"name\":\"default\",\"next_line\":1,\"entries\":[]}],\"presets\":[],\"history\":[]}"
    restored = restore(legacy)
    restored.game_level == 2 and restored.game_score == 130 and restored.game_status == 1 and restored.game_hints == 1 and restored.game_seed == 0 and restored.game_tier == 1 and restored.game_debt == 0
    and restore(no_game).game_status == 0
}
expect {
    forged = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"env-config-audit\",\"rev\":1,\"pinned\":false,\"active_env\":\"default\",\"envs\":[{\"name\":\"default\",\"next_line\":1,\"entries\":[]}],\"presets\":[],\"history\":[],\"game\":\"8 99999 9 9 2 99 99 99999 99999 99 99999 99999\"}"
    clamped = restore(forged)
    clamped.game_status == 2 and clamped.game_level == 8 and clamped.game_score == 2340 and clamped.game_lives == 3 and clamped.game_tries == 3
    and clamped.game_hints == 2 and clamped.game_streak == 8 and clamped.game_pick == 999 and clamped.game_tier == 5 and clamped.game_debt == 240
}

challenge_state_text : Model -> Str
challenge_state_text = |m| "${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.game_seed.to_str()} ${m.game_tier.to_str()} ${m.game_debt.to_str()} ${m.game_shift.to_str()}"

challenge_apply_state : Model, Str -> Model
challenge_apply_state = |m, text| {
    words = challenge_words(text)
    valid = (List.len(words) == 8 or List.len(words) == 12) and List.all(words, |w| challenge_is_number(w) and List.len(Str.to_utf8(w)) <= 9)
    status = challenge_parse(challenge_word(words, 4))
    if !valid or status > 3 {
        m
    } else {
        level = challenge_parse(challenge_word(words, 0))
        score = challenge_clamp(challenge_parse(challenge_word(words, 1)), 0, 2340)
        lives = challenge_parse(challenge_word(words, 2))
        tries = challenge_parse(challenge_word(words, 3))
        hints = challenge_clamp(challenge_parse(challenge_word(words, 5)), 0, 2)
        streak = challenge_parse(challenge_word(words, 6))
        pick = challenge_clamp(challenge_parse(challenge_word(words, 7)), 1, 999)
        seed = challenge_clamp(challenge_parse(challenge_word(words, 8)), 0, 99999)
        tier = challenge_parse(challenge_word(words, 9))
        debt = challenge_clamp(challenge_parse(challenge_word(words, 10)), 0, 240)
        shift = challenge_clamp(challenge_parse(challenge_word(words, 11)), 0, 9999)
        base = { ..m, game_score: score, game_status: status, game_hints: hints, game_pick: pick, game_seed: seed, game_debt: debt, game_shift: shift }
        if status == 0 {
            { ..base, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_hints: 0, game_streak: 0, game_pick: 1, game_tier: challenge_clamp(tier, 1, 5) }
        } else if status == 1 {
            lvl = challenge_clamp(level, 1, 8)
            { ..base, game_level: lvl, game_lives: challenge_clamp(lives, 1, 3), game_tries: challenge_clamp(tries, 1, 3), game_streak: challenge_clamp(streak, 0, lvl - 1), game_tier: challenge_clamp(tier, 1, 5) }
        } else if status == 2 {
            { ..base, game_level: 8, game_lives: challenge_clamp(lives, 1, 3), game_tries: challenge_clamp(tries, 1, 3), game_streak: challenge_clamp(streak, 1, 8), game_tier: challenge_clamp(tier, 2, 5) }
        } else {
            { ..base, game_level: challenge_clamp(level, 1, 8), game_lives: 0, game_tries: 0, game_streak: 0, game_tier: challenge_clamp(tier, 1, 4) }
        }
    }
}

expect {
    played = challenge_play(init(0), ["play", "guess 0", "guess 999999999"])
    snapshot(restore(snapshot(played))) == snapshot(played)
}
