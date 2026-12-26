import kit.Commands
import kit.Panel
import hash.Blake3
import hash.Bytes
import hash.Crc32
import hash.Md5
import hash.Sha1
import hash.Sha256
import graph.Graph
import lib.Line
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

ManifestEntry : { expected : Str, name : Str, content : Str }

BackupEntry : {
    name : Str,
    media_type : Str,
    length : U64,
    blake3 : Str,
    kind : Str,
}

## `lines` holds the last result and `command` the input line that made it.
## Workspace fields stay empty on legacy commands so plain snapshots equal `command`.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    manifest : List(ManifestEntry),
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    # Hash Challenge state. game_phase: 0 pristine, 1 active, 2 won,
    # 3 lost, 4 idle (quit, or game-command feedback before any game).
    game_phase : U64,
    game_campaign : U64,
    game_round : U64,
    game_score : U64,
    game_lives : U64,
    game_streak : U64,
    game_correct : U64,
    game_hinted : Bool,
    game_can_undo : Bool,
    game_prev_round : U64,
    game_prev_score : U64,
    game_prev_lives : U64,
    game_prev_streak : U64,
    game_prev_correct : U64,
    game_prev_hinted : Bool,
    game_seed : U64,
}

title = "Hash & Checksum Inspector"
app_id = "hash-checksum"
g_buttons_for : Model -> Str
g_buttons_for = |model| {
    if model.game_phase == 1 and model.game_round <= 2 {
        "Buttons: [1] [2] [3] [Hint] [Undo] [Quit] [Help]"
    } else if model.game_phase == 1 {
        "Buttons: [1] [2] [3] [4] [Hint] [Undo] [Quit] [Help]"
    } else if model.game_phase == 2 or model.game_phase == 3 {
        "Buttons: [Next] [Play] [Quit] [Help]"
    } else {
        "Buttons: [Play] [Example] [Help]"
    }
}

help = "Enter hash, md5, sha1, sha256, blake3, crc32, verify, verify-detail, hex, hmac, hmac-hex, manifest-add, manifest-verify, manifest-clear, save, load, presets, unsave, history, pin, unpin, or play for the Hash Challenge. Try hash abc."

limit : U64
limit = 16384

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_manifest : U64
max_manifest = 32

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    base = Panel.with_help(panel(model), "Try an example")
    Str.concat(Str.concat(base, "\n"), g_buttons_for(model))
}

stdio_view : Model -> Str
stdio_view = |model| Str.concat(Str.concat(Panel.text(panel(model)), "\n"), g_buttons_for(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    manifest: [],
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    game_phase: 0,
    game_campaign: 0,
    game_round: 0,
    game_score: 0,
    game_lives: 0,
    game_streak: 0,
    game_correct: 0,
    game_hinted: Bool.False,
    game_can_undo: Bool.False,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_lives: 0,
    game_prev_streak: 0,
    game_prev_correct: 0,
    game_prev_hinted: Bool.False,
    game_seed: seed,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 16384 UTF-8 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Hash one line at a time: the text cannot hold a line break.")
    Help => if count_words(line_of(raw)) == 1 { { ..model, ok: Bool.True, message: help_message(model) } } else { Commands.fail(model, "Enter help on its own.") }
    Reset => if count_words(line_of(raw)) == 1 { reset_model(model) } else { Commands.fail(model, "Enter reset on its own; nothing was reset.") }
    Example => if count_words(line_of(raw)) != 1 { Commands.fail(model, "Enter example on its own.") } else if model.game_phase == 1 { g_feedback(model, "Utility commands are paused during a challenge round so they cannot reveal answers. Answer, hint, or quit first.") } else { apply_plain(model, "hash abc", ["hash", "abc"]) }
    Submit(words) => apply_cmd(model, line_of(raw), words, depth)
}

normalize_cmd : Str -> Str
normalize_cmd = |token| {
    stripped = if Str.starts_with(token, "[") and Str.ends_with(token, "]") and Str.count_utf8_bytes(token) >= 2 {
        Str.from_utf8_lossy(List.drop_last(List.drop_first(Str.to_utf8(token), 1), 1))
    } else {
        token
    }
    lower(stripped)
}

count_words_bytes : List(U8) -> U64
count_words_bytes = |bytes| {
    trimmed = drop_spaces(bytes)
    if List.is_empty(trimmed) { 0 } else { 1 + count_words_bytes(drop_word(trimmed)) }
}

count_words : Str -> U64
count_words = |line| count_words_bytes(Str.to_utf8(line))

help_message : Model -> Str
help_message = |model| {
    if model.game_phase == 1 {
        "Hash Challenge: answer with 1-4 or answer <n>, hint costs 30 points (score must cover it), answers are final (undo cannot refund them), quit leaves. Utility commands are paused mid-round so they cannot reveal answers."
    } else {
        "Text is hashed as UTF-8, exactly as typed after the command and one space, spaces included. ${help}"
    }
}

reset_model : Model -> Model
reset_model = |model| {
    cleared = { ..model, lines: [], command: "", ok: Bool.True, message: "Reset: result cleared; workspace, presets, manifest and challenge preserved. Use quit, manifest-clear or unsave to clear those." }
    if model.game_phase == 1 or model.game_phase == 2 or model.game_phase == 3 {
        { ..cleared, lines: g_lines(cleared) }
    } else {
        cleared
    }
}

has_workspace_state : Model -> Bool
has_workspace_state = |model| !List.is_empty(model.presets) or model.pinned or !List.is_empty(model.manifest) or model.ws_rev > 0 or !List.is_empty(model.ws_history)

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

done_plain : Model, Str, List(Str), Str -> Model
done_plain = |model, command, result, message| {
    next = { ..model, lines: result, command, ok: Bool.True, message }
    if has_workspace_state(model) { bump_ws(next, command) } else { next }
}

done_ws : Model, Str, List(Str), Str -> Model
done_ws = |model, command, result, message| bump_ws({ ..model, lines: result, command, ok: Bool.True, message }, command)

apply_plain : Model, Str, List(Str) -> Model
apply_plain = |model, line, words| {
    text = Str.to_utf8(after_words(line, 1))
    match normalize_cmd(Commands.arg(words, 0)) {
        "hash" => done_plain(model, line, List.prepend(all(text), size_line(text)), advice)
        "md5" => one(model, line, text, Md5Algo)
        "sha1" => one(model, line, text, Sha1Algo)
        "sha256" => one(model, line, text, Sha256Algo)
        "blake3" => one(model, line, text, Blake3Algo)
        "crc32" => one(model, line, text, Crc32Algo)
        "verify" => verify(model, line, Commands.arg(words, 1))
        "hex" => from_hex(model, line, words)
        _ => Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
    }
}

apply_cmd : Model, Str, List(Str), U64 -> Model
apply_cmd = |model, line, words, depth| {
    cmd = normalize_cmd(Commands.arg(words, 0))
    if model.game_phase == 1 and !List.contains(["play", "answer", "1", "2", "3", "4", "hint", "undo", "next", "quit", "help", "reset"], cmd) {
        g_feedback(model, "Utility commands are paused during a challenge round so they cannot reveal answers. Answer, hint, or quit first.")
    } else {
        match cmd {
            "hash" | "md5" | "sha1" | "sha256" | "blake3" | "crc32" | "verify" | "hex" => apply_plain(model, line, words)
            "verify-detail" => verify_detail(model, line, Commands.arg(words, 1))
            "hmac" => run_hmac(model, line, words)
            "hmac-hex" => run_hmac_hex(model, line, words)
            "manifest-add" => manifest_add(model, line, words)
            "manifest-clear" => manifest_clear(model, words)
            "manifest-verify" => manifest_verify(model, words)
            "save" => save_preset(model, words)
            "load" => load_preset(model, words, depth)
            "presets" => list_presets(model, words)
            "unsave" => unsave_preset(model, words)
            "history" => show_history(model, words)
            "pin" => if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin") } else { Commands.fail(model, "Enter pin on its own.") }
            "unpin" => if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin") } else { Commands.fail(model, "Enter unpin on its own.") }
            "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: help_message(model) } } else { Commands.fail(model, "Enter help on its own.") }
            "reset" => if List.len(words) == 1 { reset_model(model) } else { Commands.fail(model, "Enter reset on its own; nothing was reset.") }
            "example" => if List.len(words) == 1 { apply_plain(model, "hash abc", ["hash", "abc"]) } else { Commands.fail(model, "Enter example on its own.") }
            "play" => g_play(model, line, words)
            "answer" => g_answer_cmd(model, line, words)
            "1" => if List.len(words) == 1 { g_answer(model, line, 1) } else { g_feedback(model, "Enter a bare 1, 2, 3 or 4 to answer.") }
            "2" => if List.len(words) == 1 { g_answer(model, line, 2) } else { g_feedback(model, "Enter a bare 1, 2, 3 or 4 to answer.") }
            "3" => if List.len(words) == 1 { g_answer(model, line, 3) } else { g_feedback(model, "Enter a bare 1, 2, 3 or 4 to answer.") }
            "4" => if List.len(words) == 1 { g_answer(model, line, 4) } else { g_feedback(model, "Enter a bare 1, 2, 3 or 4 to answer.") }
            "hint" => g_hint(model, line, words)
            "undo" => g_undo(model, line, words)
            "next" => g_next(model, line, words)
            "quit" => g_quit(model, line, words)
            _ => Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. ${help}")
        }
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

one : Model, Str, List(U8), Algo -> Model
one = |model, line, text, algo| done_plain(model, line, [size_line(text), digest_line(algo, text)], if weakness(algo) == "" { "Suitable for integrity checks." } else { advice })

size_line : List(U8) -> Str
size_line = |text| {
    count = List.len(text)
    if count == 0 { "Empty input, 0 bytes" } else if count == 1 { "1 byte" } else { "${count.to_str()} bytes" }
}

eq_bytes_ct : List(U8), List(U8) -> Bool
eq_bytes_ct = |a, b| {
    if List.len(a) != List.len(b) {
        Bool.False
    } else {
        diff = List.fold(List.map2(a, b, |x, y| U8.bitwise_xor(x, y)), 0.U8, |acc, v| U8.bitwise_or(acc, v))
        diff == 0.U8
    }
}

eq_hex_ct : Str, Str -> Bool
eq_hex_ct = |a, b| eq_bytes_ct(Str.to_utf8(lower(a)), Str.to_utf8(lower(b)))

first_diff_index : List(U8), List(U8), U64 -> U64
first_diff_index = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Ok(x), Ok(y)) => if x != y { i } else { first_diff_index(a, b, i + 1) }
    _ => i
}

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
        Commands.fail(model, "Enter verify, the expected value and the text, like verify CBF43926 123456789.")
    } else if !is_hex(wanted) or List.is_empty(candidates) {
        Commands.fail(model, "Give the expected value as 8 (CRC32), 32 (MD5), 40 (SHA-1) or 64 (SHA-256 or BLAKE3) hex digits.")
    } else {
        matched = List.keep_if(candidates, |algo| eq_hex_ct(digest(algo, text), wanted))
        checked = List.map(candidates, |algo| digest_line(algo, text))
        match List.first(matched) {
            Ok(algo) => done_plain(model, line, List.prepend(checked, size_line(text)), "Matches ${name(algo)}.${verdict(algo)}")
            Err(_) => done_plain(model, line, List.prepend(checked, size_line(text)), "Does not match: the text or the expected value differs.")
        }
    }
}

verify_detail : Model, Str, Str -> Model
verify_detail = |model, line, expected| {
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
        Commands.fail(model, "Enter verify-detail, expected hex and text.")
    } else if !is_hex(wanted) or List.is_empty(candidates) {
        Commands.fail(model, "Give the expected value as 8 (CRC32), 32 (MD5), 40 (SHA-1) or 64 (SHA-256 or BLAKE3) hex digits.")
    } else {
        matched = List.keep_if(candidates, |algo| eq_hex_ct(digest(algo, text), wanted))
        details = List.map(candidates, |algo| {
            actual = lower(digest(algo, text))
            if eq_hex_ct(actual, wanted) {
                "${name(algo)}: MATCH (${actual})"
            } else {
                pos = first_diff_index(Str.to_utf8(wanted), Str.to_utf8(actual), 0)
                "${name(algo)}: MISMATCH at hex char ${pos.to_str()} (byte ${(pos / 2).to_str()}) — got ${actual}"
            }
        })
        match List.first(matched) {
            Ok(algo) => done_ws(model, line, List.prepend(details, size_line(text)), "Verified ${name(algo)} (constant-time comparison).")
            Err(_) => done_ws(model, line, List.prepend(details, size_line(text)), "Digest mismatch: inspect first differing offset.")
        }
    }
}

verdict : Algo -> Str
verdict = |algo| if weakness(algo) == "" { "" } else { " ${name(algo)} can be forced to match, so it only rules out accidents." }

from_hex : Model, Str, List(Str) -> Model
from_hex = |model, line, words| {
    digits = Str.to_utf8(lower(Str.join_with(List.drop_first(words, 1), "")))
    if List.len(digits) % 2 != 0 or !is_hex(Str.from_utf8_lossy(digits)) {
        Commands.fail(model, "Give whole bytes as pairs of hex digits, like hex 616263 or hex 61 62 63.")
    } else {
        data = decode(digits, 0, [])
        done_plain(model, line, List.prepend(all(data), size_line(data)), advice)
    }
}

## ---- RFC 2104 / RFC 4231 HMAC-SHA256 ----------------------------------------

hmac_sha256 : List(U8), List(U8) -> Str
hmac_sha256 = |key, msg| {
    k0 = if List.len(key) > 64 {
        decode(Str.to_utf8(Sha256.hash_bytes(key)), 0, [])
    } else {
        key
    }
    pad_len = if List.len(k0) < 64 { 64 - List.len(k0) } else { 0 }
    k_block = List.concat(k0, List.repeat(0.U8, pad_len))
    ipad = List.map(k_block, |b| U8.bitwise_xor(b, 54.U8))
    opad = List.map(k_block, |b| U8.bitwise_xor(b, 92.U8))
    inner_hex = Sha256.hash_bytes(List.concat(ipad, msg))
    inner_bytes = decode(Str.to_utf8(inner_hex), 0, [])
    Sha256.hash_bytes(List.concat(opad, inner_bytes))
}

run_hmac : Model, Str, List(Str) -> Model
run_hmac = |model, line, words| {
    key_str = Commands.arg(words, 1)
    if List.len(words) < 3 or key_str == "" {
        Commands.fail(model, "Enter hmac <key> <message>, e.g. hmac Jefe what do ya want for nothing?")
    } else {
        key_bytes = Str.to_utf8(key_str)
        msg_bytes = Str.to_utf8(after_words(line, 2))
        mac = hmac_sha256(key_bytes, msg_bytes)
        done_ws(
            model,
            line,
            [
                "Key: ${List.len(key_bytes).to_str()} bytes, Message: ${size_line(msg_bytes)}",
                "HMAC-SHA256 ${mac}",
            ],
            "Computed RFC 2104 / RFC 4231 HMAC-SHA256.",
        )
    }
}

run_hmac_hex : Model, Str, List(Str) -> Model
run_hmac_hex = |model, line, words| {
    key_hex = lower(Commands.arg(words, 1))
    msg_hex = lower(Commands.arg(words, 2))
    if List.len(words) != 3 or key_hex == "" or !is_hex(key_hex) or !is_hex(msg_hex) or Str.count_utf8_bytes(key_hex) % 2 != 0 or Str.count_utf8_bytes(msg_hex) % 2 != 0 {
        Commands.fail(model, "Enter hmac-hex <key-hex> <msg-hex> with even-length hex strings.")
    } else {
        key_bytes = decode(Str.to_utf8(key_hex), 0, [])
        msg_bytes = decode(Str.to_utf8(msg_hex), 0, [])
        mac = hmac_sha256(key_bytes, msg_bytes)
        done_ws(
            model,
            line,
            [
                "Key: ${List.len(key_bytes).to_str()} bytes (hex), Message: ${size_line(msg_bytes)} (hex)",
                "HMAC-SHA256 ${mac}",
            ],
            "Computed RFC 2104 / RFC 4231 HMAC-SHA256 over raw hex bytes.",
        )
    }
}

## ---- Batch Checksum Manifest ------------------------------------------------

is_safe_name : Str -> Bool
is_safe_name = |text| {
    if text == "." or Str.contains(text, "..") or Str.starts_with(text, "/") or Str.ends_with(text, "/") {
        Bool.False
    } else {
        bytes = Str.to_utf8(text)
        len = List.len(bytes)
        len >= 1 and len <= 64 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
    }
}

manifest_add : Model, Str, List(Str) -> Model
manifest_add = |model, line, words| {
    expected = lower(Commands.arg(words, 1))
    entry_name = Commands.arg(words, 2)
    content = after_words(line, 3)
    if List.len(words) < 3 {
        Commands.fail(model, "Use manifest-add <64-hex> <name> <content>.")
    } else if Str.count_utf8_bytes(expected) != 64 or !is_hex(expected) {
        Commands.fail(model, "Manifest expected digest must be 64 hex digits (SHA-256 or BLAKE3).")
    } else if !is_safe_name(entry_name) {
        Commands.fail(model, "Manifest name must be 1..64 safe filename characters ([A-Za-z0-9._-], no '..').")
    } else if !List.any(model.manifest, |e| e.name == entry_name) and List.len(model.manifest) >= max_manifest {
        Commands.fail(model, "Manifest holds at most 32 entries. Use manifest-clear first.")
    } else {
        entry = { expected, name: entry_name, content }
        next_manifest = if List.any(model.manifest, |e| e.name == entry_name) {
            List.map(model.manifest, |e| if e.name == entry_name { entry } else { e })
        } else {
            List.append(model.manifest, entry)
        }
        out = List.map(next_manifest, |e| "${e.expected}  ${e.name}")
        bump_ws({ ..model, manifest: next_manifest, lines: out, ok: Bool.True, message: "Added '${entry_name}' to checksum manifest (${List.len(next_manifest).to_str()} entries)." }, line)
    }
}

manifest_clear : Model, List(Str) -> Model
manifest_clear = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter manifest-clear on its own.")
    } else {
        bump_ws({ ..model, manifest: [], lines: ["Manifest cleared."], ok: Bool.True, message: "Cleared all manifest entries." }, "manifest-clear")
    }
}

manifest_verify : Model, List(Str) -> Model
manifest_verify = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter manifest-verify on its own.")
    } else if List.is_empty(model.manifest) {
        Commands.fail(model, "Manifest is empty. Add entries with manifest-add <64-hex> <name> <content>.")
    } else {
        checked = List.map(model.manifest, |e| {
            raw_bytes = Str.to_utf8(e.content)
            sha = Sha256.hash_bytes(raw_bytes)
            b3 = Blake3.hash_bytes(raw_bytes)
            if eq_hex_ct(sha, e.expected) {
                { line: "${e.name}: OK (SHA-256)", pass: Bool.True }
            } else if eq_hex_ct(b3, e.expected) {
                { line: "${e.name}: OK (BLAKE3)", pass: Bool.True }
            } else {
                pos = first_diff_index(Str.to_utf8(e.expected), Str.to_utf8(sha), 0)
                { line: "${e.name}: FAILED (first diff at hex char ${pos.to_str()}; sha256=${sha})", pass: Bool.False }
            }
        })
        passed = List.count_if(checked, |r| r.pass)
        total = List.len(checked)
        all_ok = passed == total
        out = List.append(List.map(checked, |r| r.line), "Summary: ${passed.to_str()}/${total.to_str()} entries verified")
        bump_ws({ ..model, lines: out, ok: all_ok, message: if all_ok { "All ${total.to_str()} manifest entries verified." } else { "Manifest verification failed: ${passed.to_str()}/${total.to_str()} passed." } }, "manifest-verify")
    }
}

## ---- Presets & History ------------------------------------------------------

save_preset : Model, List(Str) -> Model
save_preset = |model, words| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 or !is_safe_name(pname) {
        Commands.fail(model, "Use save <name> with 1..64 safe name characters.")
    } else if model.command == "" {
        Commands.fail(model, "Run a hash, verify, or hmac command before saving a preset.")
    } else if !List.any(model.presets, |p| p.name == pname) and List.len(model.presets) >= max_presets {
        Commands.fail(model, "At most 16 presets can be saved. Use unsave <name> first.")
    } else {
        presets = if List.any(model.presets, |p| p.name == pname) {
            List.map(model.presets, |p| if p.name == pname { { name: pname, command: model.command } } else { p })
        } else {
            List.append(model.presets, { name: pname, command: model.command })
        }
        bump_ws({ ..model, presets, ok: Bool.True, message: "Saved preset '${pname}'." }, "save ${pname}")
    }
}

load_preset : Model, List(Str), U64 -> Model
load_preset = |model, words, depth| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use load <name> to replay a saved preset.")
    } else if depth > 0 {
        Commands.fail(model, "Nested load is not allowed.")
    } else {
        match List.find_first(model.presets, |p| p.name == pname) {
            Err(_) => Commands.fail(model, "No saved preset named '${pname}'.")
            Ok(found) => {
                replayed = run_raw(model, found.command, depth + 1)
                if replayed.ok { { ..replayed, message: "Loaded preset '${pname}': ${replayed.message}" } } else { replayed }
            }
        }
    }
}

list_presets : Model, List(Str) -> Model
list_presets = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter presets on its own.")
    } else if List.is_empty(model.presets) {
        { ..model, lines: ["No saved presets."], ok: Bool.True, message: "No saved presets yet. Use save <name>." }
    } else {
        rows = List.map(model.presets, |p| "${p.name}: ${p.command}")
        { ..model, lines: rows, ok: Bool.True, message: "Listing ${List.len(model.presets).to_str()} saved preset(s)." }
    }
}

unsave_preset : Model, List(Str) -> Model
unsave_preset = |model, words| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use unsave <name> to remove a preset.")
    } else if !List.any(model.presets, |p| p.name == pname) {
        Commands.fail(model, "No saved preset named '${pname}'.")
    } else {
        next_presets = List.keep_if(model.presets, |p| p.name != pname)
        bump_ws({ ..model, presets: next_presets, ok: Bool.True, message: "Removed preset '${pname}'." }, "unsave ${pname}")
    }
}

show_history : Model, List(Str) -> Model
show_history = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter history on its own.")
    } else {
        hist = effective_history(model)
        if List.is_empty(hist) {
            { ..model, lines: ["No command history yet."], ok: Bool.True, message: "No commands recorded yet." }
        } else {
            rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
            { ..model, lines: rows, ok: Bool.True, message: "Showing ${List.len(hist).to_str()} history entries." }
        }
    }
}

## ---- Hash Challenge: a 5-round quiz over this app's own domain -------------
## Deterministic question table (campaign 1, then a harder campaign 2 set;
## campaign 3+ replays the hard set with choices rotated by campaign, for a
## small per-answer bonus). 3 lives; a wrong answer costs a life and moves
## on; finishing round 5 with lives left (at least 3 correct) wins.

GQuestion : { prompt : Str, choices : List(Str), answer : U64, why : Str, hint : Str, points : U64 }

g_hint_cost : U64
g_hint_cost = 30

g_question : U64, U64 -> GQuestion
g_question = |campaign, round| match (campaign, round) {
    (1, 1) => { prompt: "A digest has 32 hex digits. Which algorithm made it?", choices: ["MD5", "SHA-1", "CRC32"], answer: 1, why: "MD5 is 128 bits, shown as 32 hex digits.", hint: "Each hex digit is 4 bits, so 32 digits make 128 bits.", points: 100 }
    (1, 2) => { prompt: "Which choice is safe for detecting deliberate tampering?", choices: ["MD5", "CRC32", "SHA-256"], answer: 3, why: "SHA-256 resists forgery; MD5 collisions are practical and CRC32 can be recomputed.", hint: "Rule out the two the inspector marks weak or checksum-only.", points: 120 }
    (1, 3) => { prompt: "Which choice is the SHA-256 digest of 'abc' (shortened)?", choices: ["90015098...e17f72 (32 hex)", "ba7816bf...20015ad (64 hex)", "a9993e36...cd0d89d (40 hex)", "6437b3ac...bd9d85 (64 hex)"], answer: 2, why: "SHA-256 of abc starts ba7816bf and ends 20015ad; the other 64-digit choice is BLAKE3.", hint: "Start by counting digits: SHA-256 needs 64, which narrows it to two.", points: 150 }
    (1, 4) => { prompt: "An attacker edits a file and recomputes its CRC32. A match proves what?", choices: ["Nothing about tampering", "The file is authentic", "The file is encrypted", "SHA-256 also matches"], answer: 1, why: "CRC32 only catches accidents; anyone can recompute it after editing.", hint: "Ask who can produce a matching CRC32 after changing the data.", points: 180 }
    (1, _) => { prompt: "A 64-hex digest matches BLAKE3 but not SHA-256. Best conclusion?", choices: ["The text is corrupt", "It is an MD5 digest", "Length alone cannot tell SHA-256 from BLAKE3; this one is BLAKE3", "CRC32 must also match"], answer: 3, why: "SHA-256 and BLAKE3 are both 64 hex digits, so verify tries both; the match names BLAKE3.", hint: "Two algorithms in this inspector share the 64-digit length.", points: 220 }
    (_, 1) => { prompt: "A digest has 40 hex digits. Which algorithm made it?", choices: ["MD5", "SHA-1", "BLAKE3"], answer: 2, why: "SHA-1 is 160 bits, shown as 40 hex digits.", hint: "40 hex digits at 4 bits each make 160 bits.", points: 120 }
    (_, 2) => { prompt: "You share a secret key and must prove a message came from its holder. Use?", choices: ["Plain SHA-256 of the message", "CRC32 of the message", "HMAC-SHA256 with the key"], answer: 3, why: "Anyone can recompute a plain hash; HMAC-SHA256 needs the secret key.", hint: "The proof must depend on something only the holder knows.", points: 150 }
    (_, 3) => { prompt: "Which choice is the MD5 digest of 'abc' (shortened)?", choices: ["ba7816bf...20015ad (64 hex)", "90015098...e17f72 (32 hex)", "a9993e36...cd0d89d (40 hex)", "d41d8cd9...8427e (32 hex)"], answer: 2, why: "90015098... is MD5 of abc; d41d8cd9... is MD5 of the empty input.", hint: "MD5 is 32 hex digits, which narrows it to two choices.", points: 180 }
    (_, 4) => { prompt: "MD5's practical break is mainly which failure?", choices: ["It is too slow to compute", "Collisions: two inputs, one digest", "It cannot hash empty input", "Its output is not hex"], answer: 2, why: "MD5 collisions take seconds, so two different inputs can share one digest.", hint: "Think of two different files sharing one fingerprint.", points: 220 }
    (_, _) => { prompt: "verify-detail reports a mismatch at hex char 63. Which byte is that in?", choices: ["Byte 63", "Byte 32", "Byte 31", "Byte 15"], answer: 3, why: "Each byte is two hex digits, and 63 / 2 is byte 31.", hint: "Count hex digits in pairs, starting from byte 0.", points: 260 }
}

g_rotation : GQuestion, U64, U64 -> U64
g_rotation = |question, campaign, seed| {
    base = if campaign < 3 { 0 } else { campaign % List.len(question.choices) }
    (base + seed % List.len(question.choices)) % List.len(question.choices)
}

g_choices : GQuestion, U64, U64 -> List(Str)
g_choices = |question, campaign, seed| {
    rot = g_rotation(question, campaign, seed)
    if rot == 0 { question.choices } else { List.concat(List.drop_first(question.choices, rot), List.take_first(question.choices, rot)) }
}

g_answer_index : GQuestion, U64, U64 -> U64
g_answer_index = |question, campaign, seed| {
    rot = g_rotation(question, campaign, seed)
    if question.answer > rot { question.answer - rot } else { question.answer + List.len(question.choices) - rot }
}

g_campaign_bonus : U64 -> U64
g_campaign_bonus = |campaign| if campaign < 3 { 0 } else if campaign >= 12 { 100 } else { (campaign - 2) * 10 }

g_grade : U64 -> Str
g_grade = |score| if score >= 750 { "A" } else if score >= 600 { "B" } else if score >= 450 { "C" } else { "D" }

g_score_cap : U64, U64 -> U64
g_score_cap = |campaign, correct| {
    points_cap = if correct == 0 {
        0
    } else if correct == 1 {
        if campaign >= 2 { 260 } else { 220 }
    } else if correct == 2 {
        if campaign >= 2 { 480 } else { 400 }
    } else if correct == 3 {
        if campaign >= 2 { 660 } else { 550 }
    } else if correct == 4 {
        if campaign >= 2 { 810 } else { 670 }
    } else {
        if campaign >= 2 { 930 } else { 770 }
    }
    points_cap + (if correct == 0 { 0 } else { correct * (correct - 1) / 2 * 10 }) + correct * g_campaign_bonus(campaign)
}

g_phase_name : U64 -> Str
g_phase_name = |phase| match phase {
    1 => "active"
    2 => "won"
    3 => "lost"
    _ => "idle"
}

g_lines : Model -> List(Str)
g_lines = |model| {
    header = "Hash Challenge - campaign ${model.game_campaign.to_str()}, round ${model.game_round.to_str()}/5"
    status = "Score ${model.game_score.to_str()}  Lives ${model.game_lives.to_str()}  Streak ${model.game_streak.to_str()}  Correct ${model.game_correct.to_str()}/5"
    if model.game_phase == 1 {
        question = g_question(model.game_campaign, model.game_round)
        choice_lines = List.map_with_index(g_choices(question, model.game_campaign, model.game_seed), |choice, i| "${(i + 1).to_str()}) ${choice}")
        hint_lines = if model.game_hinted { ["Hint: ${question.hint}"] } else { [] }
        danger_lines = List.concat(
            if model.game_lives == 1 { ["DANGER: last life - one more miss ends the run."] } else { [] },
            if model.game_round == 5 { ["DANGER: final round - answer carefully."] } else { [] },
        )
        goal = "Goal: finish round 5 with at least 3/5 correct and a life left to win; grade A needs 750 points. Hint costs 30 points."
        List.concat([header, status, goal, question.prompt], List.concat(choice_lines, List.concat(hint_lines, danger_lines)))
    } else if model.game_phase == 2 or model.game_phase == 3 {
        summary = if model.game_phase == 2 {
            "Challenge won: ${model.game_correct.to_str()}/5 correct."
        } else {
            "Challenge lost in round ${model.game_round.to_str()}: ${model.game_correct.to_str()}/5 correct."
        }
        [
            header,
            status,
            summary,
            "Grade ${g_grade(model.game_score)} - final score ${model.game_score.to_str()}.",
            "Enter next for a harder campaign, play to retry this campaign, or quit.",
        ]
    } else {
        ["Hash Challenge is off. Enter play to start a 5-round quiz: finish round 5 with at least 3/5 correct and a life left to win."]
    }
}

## Feedback for a refused game input: no score/lives/round change. Active or
## finished games re-render their lines; idle keeps the utility lines shown.
g_feedback : Model, Str -> Model
g_feedback = |model, message| {
    if model.game_phase == 1 or model.game_phase == 2 or model.game_phase == 3 {
        next = { ..model, ok: Bool.False, message }
        { ..next, lines: g_lines(next) }
    } else {
        { ..model, game_phase: 4, ok: Bool.False, message }
    }
}

g_render : Model, Str, Bool, Str -> Model
g_render = |model, command, ok, message| {
    next = { ..model, command, ok, message }
    { ..next, lines: g_lines(next) }
}

g_start : Model, Str, U64, Str -> Model
g_start = |model, command, campaign, message| g_render(
    {
        ..model,
        game_phase: 1,
        game_campaign: campaign,
        game_round: 1,
        game_score: 0,
        game_lives: 3,
        game_streak: 0,
        game_correct: 0,
        game_hinted: Bool.False,
        game_can_undo: Bool.False,
        game_prev_round: 0,
        game_prev_score: 0,
        game_prev_lives: 0,
        game_prev_streak: 0,
        game_prev_correct: 0,
        game_prev_hinted: Bool.False,
    },
    command,
    Bool.True,
    message,
)

g_play : Model, Str, List(Str) -> Model
g_play = |model, line, words| {
    if List.len(words) != 1 {
        g_feedback(model, "Enter play on its own to start the Hash Challenge.")
    } else if model.game_phase == 1 {
        g_feedback(model, "A challenge is already running: answer it, or quit first.")
    } else {
        start_campaign = if model.game_campaign >= 1 { model.game_campaign } else { 1 }
        g_start(model, line, start_campaign, "Challenge started (campaign ${start_campaign.to_str()}): goal is at least 3/5 correct with a life left after round 5. 5 rounds, 3 lives, hint costs 30 points. Answer with 1-4 or answer <n>.")
    }
}

g_next : Model, Str, List(Str) -> Model
g_next = |model, line, words| {
    if List.len(words) != 1 {
        g_feedback(model, "Enter next on its own after a challenge ends.")
    } else if model.game_phase == 1 {
        g_feedback(model, "Finish this challenge first: next only starts a harder campaign after a win or loss.")
    } else if model.game_phase == 2 or model.game_phase == 3 {
        g_start(model, line, model.game_campaign + 1, "Campaign ${(model.game_campaign + 1).to_str()} started: harder questions, 5 rounds, 3 lives. Goal: at least 3/5 correct with a life left; grade A needs 750 points.")
    } else {
        g_feedback(model, "No finished challenge to advance from. Enter play to start one.")
    }
}

g_quit : Model, Str, List(Str) -> Model
g_quit = |model, line, words| {
    if List.len(words) != 1 {
        g_feedback(model, "Enter quit on its own to leave the challenge.")
    } else if model.game_phase == 0 or model.game_phase == 4 {
        g_feedback(model, "No challenge is running. Enter play to start one.")
    } else {
        g_render(
            {
                ..model,
                game_phase: 4,
                game_round: 0,
                game_score: 0,
                game_lives: 0,
                game_streak: 0,
                game_correct: 0,
                game_hinted: Bool.False,
                game_can_undo: Bool.False,
            },
            line,
            Bool.True,
            "Challenge closed. The hash utility is unchanged - try hash abc.",
        )
    }
}

g_hint : Model, Str, List(Str) -> Model
g_hint = |model, line, words| {
    if List.len(words) != 1 {
        g_feedback(model, "Enter hint on its own during a challenge round.")
    } else if model.game_phase != 1 {
        g_feedback(model, "Hints only work during a challenge round. Enter play to start.")
    } else if model.game_hinted {
        g_render(model, line, Bool.True, "Hint already shown for this round; no extra cost.")
    } else if model.game_score < g_hint_cost {
        g_feedback(model, "A hint costs ${g_hint_cost.to_str()} points and your score is ${model.game_score.to_str()}; hints are never free. Answer a round correctly first.")
    } else {
        g_render(
            {
                ..model,
                game_score: model.game_score - g_hint_cost,
                game_hinted: Bool.True,
            },
            line,
            Bool.True,
            "Hint shown; it cost ${g_hint_cost.to_str()} points.",
        )
    }
}

g_undo : Model, Str, List(Str) -> Model
g_undo = |model, _line, words| {
    if List.len(words) != 1 {
        g_feedback(model, "Enter undo on its own.")
    } else {
        g_feedback(model, "Answers are final: undo cannot refund score, lives, hints or a revealed answer, and cannot resurrect a finished challenge. Use next or play after it ends, or quit.")
    }
}

g_suffix : Model -> Str
g_suffix = |model| {
    if model.game_phase == 2 {
        " You win - enter next for a harder campaign."
    } else if model.game_phase == 3 {
        " Challenge lost - enter next for a harder campaign, or play to retry this campaign."
    } else if model.game_lives == 1 and model.game_round == 5 {
        " DANGER: last life, and this is the final round."
    } else if model.game_lives == 1 {
        " DANGER: last life - one more miss ends the run."
    } else if model.game_round == 5 {
        " Final round."
    } else {
        ""
    }
}

g_answer_cmd : Model, Str, List(Str) -> Model
g_answer_cmd = |model, line, words| {
    if List.len(words) != 2 {
        g_feedback(model, "Enter answer <n> with n from 1 to 4, or just the bare number.")
    } else {
        match normalize_cmd(Commands.arg(words, 1)) {
            "1" => g_answer(model, line, 1)
            "2" => g_answer(model, line, 2)
            "3" => g_answer(model, line, 3)
            "4" => g_answer(model, line, 4)
            _ => g_feedback(model, "Answers are numbers 1 to 4, like answer 2 or a bare 2.")
        }
    }
}

g_answer : Model, Str, U64 -> Model
g_answer = |model, line, pick| {
    if model.game_phase != 1 {
        g_feedback(model, "No challenge question is open. Enter play to start the Hash Challenge.")
    } else {
        question = g_question(model.game_campaign, model.game_round)
        choices = g_choices(question, model.game_campaign, model.game_seed)
        answer_index = g_answer_index(question, model.game_campaign, model.game_seed)
        if pick < 1 or pick > List.len(choices) {
            g_feedback(model, "Choose 1 to ${List.len(choices).to_str()} for this round; no points or lives lost.")
        } else {
            correct = pick == answer_index
            gain = question.points + model.game_streak * 10 + g_campaign_bonus(model.game_campaign)
            new_score = if correct { model.game_score + gain } else { model.game_score }
            new_lives = if correct or model.game_lives == 0 { model.game_lives } else { model.game_lives - 1 }
            new_correct = if correct { model.game_correct + 1 } else { model.game_correct }
            finished = new_lives == 0 or model.game_round == 5
            new_phase = if !finished {
                1
            } else if new_lives > 0 and new_correct >= 3 {
                2
            } else {
                3
            }
            next = {
                ..model,
                game_phase: new_phase,
                game_round: if finished { model.game_round } else { model.game_round + 1 },
                game_score: new_score,
                game_lives: new_lives,
                game_streak: if correct { model.game_streak + 1 } else { 0 },
                game_correct: new_correct,
                game_hinted: if finished { model.game_hinted } else { Bool.False },
                game_can_undo: Bool.False,
                game_prev_round: 0,
                game_prev_score: 0,
                game_prev_lives: 0,
                game_prev_streak: 0,
                game_prev_correct: 0,
                game_prev_hinted: Bool.False,
            }
            answer_text = match List.get(choices, answer_index - 1) {
                Ok(text) => text
                Err(_) => ""
            }
            feedback = if correct {
                "Correct (+${gain.to_str()}). ${question.why}"
            } else {
                "Wrong - the answer was ${answer_index.to_str()}) ${answer_text}. ${question.why}"
            }
            g_render(next, line, correct, "${feedback}${g_suffix(next)}")
        }
    }
}

g_records_str : Model -> Str
g_records_str = |model| "{\"phase\":${Line.json_quote(g_phase_name(model.game_phase))},\"campaign\":${model.game_campaign.to_str()},\"round\":${model.game_round.to_str()},\"score\":${model.game_score.to_str()},\"lives\":${model.game_lives.to_str()},\"streak\":${model.game_streak.to_str()},\"correct\":${model.game_correct.to_str()},\"hinted\":${json_bool_str(model.game_hinted)},\"can_undo\":${json_bool_str(model.game_can_undo)},\"seed\":${model.game_seed.to_str()}}"


## ---- Low-Level Hex / Word Helpers -------------------------------------------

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

line_of : Str -> Str
line_of = |raw| {
    bytes = Str.to_utf8(raw)
    no_lf = if List.last(bytes) == Ok(10) { List.drop_last(bytes, 1) } else { bytes }
    Str.from_utf8_lossy(if List.last(no_lf) == Ok(13) { List.drop_last(no_lf, 1) } else { no_lf })
}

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

## ---- Records, Graph Plan & Exact id.backup/v2 NodeBackupManifest ------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

json_manifest_items : List(ManifestEntry) -> Str
json_manifest_items = |items| "[${Str.join_with(List.map(items, |m| "{\"expected\":${Line.json_quote(m.expected)},\"name\":${Line.json_quote(m.name)},\"content\":${Line.json_quote(m.content)}}"), ",")}]"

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
    } else if model.command == "" and List.is_empty(model.presets) and List.is_empty(model.manifest) and List.is_empty(model.ws_history) {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

workspace_export_str : Model -> Str
workspace_export_str = |model| {
    hist = effective_history(model)
    "{\"schema\":\"id.workspace/v1\",\"app_id\":${Line.json_quote(app_id)},\"rev\":${effective_rev(model).to_str()},\"pinned\":${json_bool_str(model.pinned)},\"preset_count\":${List.len(model.presets).to_str()},\"history_count\":${List.len(hist).to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(hist)}}"
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

u64_le : U64 -> List(U8)
u64_le = |n| [
    (n % 256).to_u8_wrap(),
    ((n / 256) % 256).to_u8_wrap(),
    ((n / 65536) % 256).to_u8_wrap(),
    ((n / 16777216) % 256).to_u8_wrap(),
    ((n / 4294967296) % 256).to_u8_wrap(),
    ((n / 1099511627776) % 256).to_u8_wrap(),
    ((n / 281474976710656) % 256).to_u8_wrap(),
    ((n / 72057594037927936) % 256).to_u8_wrap(),
]

len_prefixed_str : Str -> List(U8)
len_prefixed_str = |s| {
    bytes = Str.to_utf8(s)
    List.concat(u64_le(List.len(bytes)), bytes)
}

str_slice_bytes : List(Str) -> List(U8)
str_slice_bytes = |items| List.fold(items, u64_le(List.len(items)), |acc, item| List.concat(acc, len_prefixed_str(item)))

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, i| match (List.get(a, i), List.get(b, i)) {
    (Ok(x), Ok(y)) => if x < y { Bool.True } else if x > y { Bool.False } else { bytes_lt(a, b, i + 1) }
    (Err(_), Ok(_)) => Bool.True
    _ => Bool.False
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

insert_backup_entry : List(BackupEntry), BackupEntry -> List(BackupEntry)
insert_backup_entry = |sorted, item| {
    if List.any(sorted, |e| e.name == item.name) {
        sorted
    } else {
        split = List.fold(sorted, { before: [], after: [], placed: Bool.False }, |acc, cur| {
            if !acc.placed and str_lt(item.name, cur.name) {
                { before: List.append(acc.before, item), after: List.append(acc.after, cur), placed: Bool.True }
            } else if acc.placed {
                { ..acc, after: List.append(acc.after, cur) }
            } else {
                { ..acc, before: List.append(acc.before, cur) }
            }
        })
        if split.placed { List.concat(split.before, split.after) } else { List.append(split.before, item) }
    }
}

concat_all : List(List(U8)) -> List(U8)
concat_all = |chunks| List.fold(chunks, [], |acc, c| List.concat(acc, c))

backup_manifest_str : Model -> Str
backup_manifest_str = |model| {
    schema = "id.backup/v2"
    node_id = "local-node"
    backup_id = "${app_id}-rev-${effective_rev(model).to_str()}"
    ws_bytes = Str.to_utf8(workspace_export_str(model))
    ws_entry : BackupEntry
    ws_entry = {
        name: "instances/${app_id}/workspace.json",
        media_type: "application/json",
        length: List.len(ws_bytes),
        blake3: Blake3.hash_bytes(ws_bytes),
        kind: "instance_artifact",
    }
    item_entries = List.map(model.manifest, |m| {
        cbytes = Str.to_utf8(m.content)
        {
            name: "instances/${app_id}/manifest/${m.name}",
            media_type: "text/plain",
            length: List.len(cbytes),
            blake3: Blake3.hash_bytes(cbytes),
            kind: "instance_artifact",
        }
    })
    entries = List.fold(List.prepend(item_entries, ws_entry), [], insert_backup_entry)
    domain = List.append(Str.to_utf8("developing-today/id/node-backup-manifest/v2"), 0.U8)
    head = concat_all([
        domain,
        len_prefixed_str(schema),
        len_prefixed_str(node_id),
        len_prefixed_str(backup_id),
        u64_le(0),
        str_slice_bytes([]),
        str_slice_bytes([]),
        str_slice_bytes([app_id]),
        u64_le(List.len(entries)),
    ])
    full_buf = List.fold(entries, head, |acc, e| {
        List.concat(
            acc,
            concat_all([
                len_prefixed_str(e.name),
                len_prefixed_str(e.media_type),
                u64_le(e.length),
                len_prefixed_str(e.blake3),
                len_prefixed_str(e.kind),
            ]),
        )
    })
    manifest_digest = Blake3.hash_bytes(full_buf)
    entries_json = "[${Str.join_with(List.map(entries, |e| "{\"name\":${Line.json_quote(e.name)},\"media_type\":${Line.json_quote(e.media_type)},\"length\":${e.length.to_str()},\"blake3\":${Line.json_quote(e.blake3)},\"kind\":${Line.json_quote(e.kind)}}"), ",")}]"
    "{\"schema\":${Line.json_quote(schema)},\"node_id\":${Line.json_quote(node_id)},\"backup_id\":${Line.json_quote(backup_id)},\"created_at_ms\":0,\"stores\":[],\"worlds\":[],\"instances\":[${Line.json_quote(app_id)}],\"entries\":${entries_json},\"manifest_digest\":${Line.json_quote(manifest_digest)}}"
}

records : Model -> Str
records = |model| {
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(model.lines)},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))},\"backup_manifest\":${backup_manifest_str(model)},\"game\":${g_records_str(model)}}"
}

## ---- Dual-Mode Snapshot / Restore -------------------------------------------

snapshot : Model -> Str
snapshot = |model| {
    if !has_workspace_state(model) and model.game_phase == 0 {
        model.command
    } else {
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"command\":${Line.json_quote(model.command)},\"lines\":${json_str_list(model.lines)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"manifest\":${json_manifest_items(model.manifest)},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)},\"game_phase\":${model.game_phase.to_str()},\"game_campaign\":${model.game_campaign.to_str()},\"game_round\":${model.game_round.to_str()},\"game_score\":${model.game_score.to_str()},\"game_lives\":${model.game_lives.to_str()},\"game_streak\":${model.game_streak.to_str()},\"game_correct\":${model.game_correct.to_str()},\"game_hinted\":${json_bool_str(model.game_hinted)},\"game_can_undo\":${json_bool_str(model.game_can_undo)},\"game_prev_round\":${model.game_prev_round.to_str()},\"game_prev_score\":${model.game_prev_score.to_str()},\"game_prev_lives\":${model.game_prev_lives.to_str()},\"game_prev_streak\":${model.game_prev_streak.to_str()},\"game_prev_correct\":${model.game_prev_correct.to_str()},\"game_prev_hinted\":${json_bool_str(model.game_prev_hinted)},\"game_seed\":${model.game_seed.to_str()}}"
    }
}

json_str : RocJson, Str -> Str
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

json_arr : RocJson, Str -> List(RocJson)
json_arr = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

json_str_items : RocJson, Str, U64 -> List(Str)
json_str_items = |doc, key, cap| List.fold(List.take_first(json_arr(doc, key), cap), [], |acc, item| match RocJson.as_string(item) {
    Ok(s) if Str.count_utf8_bytes(s) <= limit => List.append(acc, s)
    _ => acc
})

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, cap| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) if n <= cap => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

json_bool : RocJson, Str -> Bool
json_bool = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.False }
    Err(_) => Bool.False
}

restore_json : Str -> Model
restore_json = |text| match RocJson.decode_bounded(text, 65536) {
    Err(_) => init(0)
    Ok(doc) => {
        if json_str(doc, "schema") != "id.workspace/v1" or json_str(doc, "app_id") != app_id {
            init(0)
        } else {
            command = json_str(doc, "command")
            restored_lines = json_str_items(doc, "lines", 64)
            msg = json_str(doc, "message")
            ok_val = match RocJson.get(doc, "ok") {
                Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.True }
                Err(_) => Bool.True
            }
            pinned = match RocJson.get(doc, "pinned") {
                Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.False }
                Err(_) => Bool.False
            }
            ws_rev = match RocJson.get(doc, "ws_rev") {
                Ok(v) => match RocJson.as_number(v) {
                    Ok(s) => match U64.from_str(s) {
                        Ok(n) if n <= 999999999999999999 => n
                        _ => 0
                    }
                    Err(_) => 0
                }
                Err(_) => 0
            }
            manifest = List.fold(List.take_first(json_arr(doc, "manifest"), max_manifest), [], |acc, item| {
                exp = lower(json_str(item, "expected"))
                mname = json_str(item, "name")
                content = json_str(item, "content")
                if Str.count_utf8_bytes(exp) == 64 and is_hex(exp) and is_safe_name(mname) and Str.count_utf8_bytes(content) <= limit and !List.any(acc, |e| e.name == mname) {
                    List.append(acc, { expected: exp, name: mname, content })
                } else {
                    acc
                }
            })
            presets = List.fold(List.take_first(json_arr(doc, "presets"), max_presets), [], |acc, item| {
                pname = json_str(item, "name")
                pcmd = json_str(item, "command")
                if is_safe_name(pname) and pcmd != "" and Str.count_utf8_bytes(pcmd) <= limit and !List.any(acc, |p| p.name == pname) {
                    List.append(acc, { name: pname, command: pcmd })
                } else {
                    acc
                }
            })
            ws_history = json_str_items(doc, "history", max_history)
            g_phase_raw = json_u64(doc, "game_phase", 4)
            g_campaign_raw = json_u64(doc, "game_campaign", 999999)
            g_round_raw = json_u64(doc, "game_round", 5)
            g_score_raw = json_u64(doc, "game_score", 100000)
            g_streak_raw = json_u64(doc, "game_streak", 5)
            g_correct_raw = json_u64(doc, "game_correct", 5)
            g_hinted_raw = json_bool(doc, "game_hinted")
            g_seed_raw = json_u64(doc, "game_seed", 18446744073709551615)
            # Clamp/validate to reachable states only: inconsistent or forged
            # game fields downgrade to idle or are re-derived (lives follow
            # from round+correct, score is capped by correct answers, undo
            # state is never restored since answers are final).
            g_prelim_correct = if g_round_raw >= 1 and g_correct_raw > g_round_raw - 1 { g_round_raw - 1 } else { g_correct_raw }
            g_active_wrong = if g_round_raw >= 1 { (g_round_raw - 1) - g_prelim_correct } else { 99 }
            g_active_valid = g_phase_raw == 1 and g_campaign_raw >= 1 and g_round_raw >= 1 and g_round_raw <= 5 and g_active_wrong <= 2
            g_finished_valid = g_campaign_raw >= 1 and ((g_phase_raw == 2 and g_round_raw == 5) or (g_phase_raw == 3 and g_round_raw >= 3 and g_round_raw <= 5))
            g_phase = if g_phase_raw == 0 or g_phase_raw == 4 {
                g_phase_raw
            } else if g_active_valid or g_finished_valid {
                g_phase_raw
            } else {
                4
            }
            g_campaign = if g_phase == 0 {
                0
            } else if g_phase_raw == 4 or g_phase == g_phase_raw {
                g_campaign_raw
            } else {
                0
            }
            g_round = if g_phase == 1 or g_phase == 2 or g_phase == 3 { g_round_raw } else { 0 }
            g_correct = if g_phase == 1 {
                g_prelim_correct
            } else if g_phase == 2 {
                if g_correct_raw < 3 { 3 } else { g_correct_raw }
            } else if g_phase == 3 {
                g_round - 3
            } else {
                0
            }
            g_wrong = if g_phase == 1 { (g_round - 1) - g_correct } else { 0 }
            g_lives = if g_phase == 1 {
                3 - g_wrong
            } else if g_phase == 2 {
                g_correct - 2
            } else {
                0
            }
            g_streak = if g_phase == 2 and g_correct == 5 {
                5
            } else if g_phase == 1 and g_wrong == 0 {
                g_correct
            } else if g_phase == 1 or g_phase == 2 {
                if g_streak_raw > g_correct { g_correct } else { g_streak_raw }
            } else {
                0
            }
            g_score_cap_val = g_score_cap(g_campaign, g_correct)
            g_score = if g_phase == 1 or g_phase == 2 or g_phase == 3 {
                if g_score_raw > g_score_cap_val { g_score_cap_val } else { g_score_raw }
            } else {
                0
            }
            restored_model = {
                lines: restored_lines,
                command,
                message: if msg == "" { help } else { msg },
                ok: ok_val,
                manifest,
                presets,
                pinned,
                ws_rev,
                ws_history,
                game_phase: g_phase,
                game_campaign: g_campaign,
                game_round: g_round,
                game_score: g_score,
                game_lives: g_lives,
                game_streak: g_streak,
                game_correct: g_correct,
                game_hinted: if g_phase == 1 or g_phase == 2 or g_phase == 3 { g_hinted_raw } else { Bool.False },
                game_can_undo: Bool.False,
                game_prev_round: 0,
                game_prev_score: 0,
                game_prev_lives: 0,
                game_prev_streak: 0,
                game_prev_correct: 0,
                game_prev_hinted: Bool.False,
                game_seed: g_seed_raw,
            }
            if g_phase == 1 or g_phase == 2 or g_phase == 3 {
                { ..restored_model, lines: g_lines(restored_model) }
            } else {
                restored_model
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
    } else {
        match Commands.read(text, limit) {
            Submit(words) => {
                restored = apply_plain(init(0), line_of(text), words)
                if restored.ok and restored.command == text { restored } else { init(0) }
            }
            _ => init(0)
        }
    }
}

## ---- Existing Oracles (All 12 Preserved 100%) -------------------------------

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
expect lines(update(init(0), 1, "sha256")) == ["Empty input, 0 bytes", "SHA-256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"]
expect lines(update(init(0), 1, "md5 ")) == ["Empty input, 0 bytes", "MD5 d41d8cd98f00b204e9800998ecf8427e (weak: collisions take seconds)"]
expect lines(update(init(0), 1, "sha1  abc")) == ["4 bytes", "SHA-1 3a2d0af63d31343a13054b9758c00398c772c5fd (weak: collisions shown in 2017)"]

expect {
    checked = update(init(0), 1, "verify CBF43926 123456789")
    checked.ok and checked.message == "Matches CRC32. CRC32 can be forced to match, so it only rules out accidents."
}

expect update(init(0), 1, "verify BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD abc").message == "Matches SHA-256."
expect update(init(0), 1, "verify 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85 abc").message == "Matches BLAKE3."
expect update(init(0), 1, "verify 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85 abd").message == "Does not match: the text or the expected value differs."
expect lines(update(init(0), 1, "hex 61 62 63")) == lines(update(init(0), 1, "hash abc"))

expect {
    shown = update(init(0), 1, "hash abc")
    List.all(["verify", "verify 123 abc", "verify zzzzzzzz abc", "hex 6", "hex 6g", "whirlpool abc", ""], |command| {
        after = update(shown, 1, command)
        !after.ok and lines(after) == lines(shown) and after.command == shown.command
    })
}

expect {
    shown = update(init(0), 1, "sha256 hello   world ")
    restore(snapshot(shown)) == shown
    and lines(shown) == ["14 bytes", "SHA-256 a6de22698afb0e0cec3fe16ac7451eebcd37b422c784cab5f39870fe1f9d3db3"]
}

## ---- Hardened M4 Oracles: RFC 4231 HMAC-SHA256 Test Cases 1-3 ---------------

expect hmac_sha256(List.repeat(11.U8, 20), Str.to_utf8("Hi There")) == "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
expect hmac_sha256(Str.to_utf8("Jefe"), Str.to_utf8("what do ya want for nothing?")) == "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
expect List.contains(lines(update(init(0), 1, "hmac Jefe what do ya want for nothing?")), "HMAC-SHA256 5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")
expect hmac_sha256(List.repeat(170.U8, 20), List.repeat(221.U8, 50)) == "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
expect List.contains(lines(update(init(0), 1, "hmac-hex 0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b 4869205468657265")), "HMAC-SHA256 b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7")

expect eq_bytes_ct(Str.to_utf8("abc"), Str.to_utf8("abc")) and !eq_bytes_ct(Str.to_utf8("abc"), Str.to_utf8("abd"))
expect {
    d = update(init(0), 1, "verify-detail ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ae abc")
    d.ok and List.contains(lines(d), "SHA-256: MISMATCH at hex char 63 (byte 31) — got ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
}

expect {
    m1 = update(init(0), 1, "manifest-add ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad a.txt abc")
    m2 = update(m1, 1, "manifest-add 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85 b.txt abc")
    m3 = update(m2, 1, "manifest-verify")
    m4 = update(m3, 1, "pin")
    rec = records(m4)
    snap = snapshot(m4)
    restored = restore(snap)
    m3.ok
    and List.contains(lines(m3), "a.txt: OK (SHA-256)")
    and List.contains(lines(m3), "b.txt: OK (BLAKE3)")
    and Str.starts_with(snap, "{")
    and restored == m4
    and Str.contains(rec, "\"schema\":\"id.backup/v2\"")
    and Str.contains(rec, "\"manifest_digest\":\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and snapshot(update(init(0), 1, "hash abc")) == "hash abc"
    and restore("{broken") == init(0)
}

# Regression (F4): manifest-add rejects "." so IDBUNDLE/2 never emits unsafe entry path.
expect !update(init(0), 1, "manifest-add ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad . abc").ok

# Regression (M3): RFC 4231 Test Case 6 (131-byte key > 64-byte SHA-256 block size).
expect hmac_sha256(List.repeat(170.U8, 131), Str.to_utf8("Test Using Larger Than Block-Size Key - Hash Key First")) == "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"\",\"lines\":[],\"message\":\"\",\"ok\":true,\"manifest\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    after.ok and after.pinned
}

## ---- Hash Challenge Oracles -------------------------------------------------
## Campaign 1 answers: 1, 3, 2, 1, 3 (100+130+170+210+260 = 870 with streaks).
## Campaign 2 answers: 2, 3, 2, 2, 3 (120+160+200+250+300 = 1030).

expect {
    won = List.fold(["play", "1", "answer 3", "2", "answer 1", "3"], init(0), |m, c| update(m, 1, c))
    won.game_phase == 2
    and won.game_score == 870
    and won.game_lives == 3
    and won.game_correct == 5
    and List.contains(lines(won), "Challenge won: 5/5 correct.")
    and List.contains(lines(won), "Grade A - final score 870.")
    and Str.contains(view(won), "Buttons: [Next] [Play] [Quit] [Help]")
}

expect {
    hurt = List.fold(["play", "2", "1"], init(0), |m, c| update(m, 1, c))
    lost = update(hurt, 1, "1")
    hurt.game_lives == 1
    and List.contains(lines(hurt), "DANGER: last life - one more miss ends the run.")
    and lost.game_phase == 3
    and lost.game_round == 3
    and lost.game_lives == 0
    and lost.game_correct == 0
    and !lost.ok
    and List.contains(lines(lost), "Challenge lost in round 3: 0/5 correct.")
}

expect {
    hinted = List.fold(["play", "1", "hint"], init(0), |m, c| update(m, 1, c))
    again = update(hinted, 1, "hint")
    hinted.game_score == 70
    and hinted.game_hinted
    and List.contains(lines(hinted), "Hint: Rule out the two the inspector marks weak or checksum-only.")
    and again.game_score == 70
    and again.ok
}

expect {
    missed = List.fold(["play", "1", "answer 1"], init(0), |m, c| update(m, 1, c))
    undone = update(missed, 1, "undo")
    twice = update(undone, 1, "undo")
    missed.game_lives == 2 and missed.game_round == 3 and missed.game_streak == 0
    and !undone.ok
    and undone.game_phase == 1
    and undone.game_round == 3
    and undone.game_score == 100
    and undone.game_lives == 2
    and undone.game_streak == 0
    and undone.game_correct == 1
    and !undone.game_can_undo
    and Str.contains(undone.message, "Answers are final")
    and !twice.ok and twice.game_score == 100 and twice.game_round == 3
}

expect {
    won = List.fold(["play", "1", "3", "2", "1", "3"], init(0), |m, c| update(m, 1, c))
    back = update(won, 1, "undo")
    harder = update(back, 1, "next")
    !back.ok and back.game_phase == 2 and back.game_round == 5 and back.game_score == 870 and back.game_correct == 5
    and harder.game_phase == 1 and harder.game_campaign == 2 and harder.game_round == 1
}

expect {
    lost = List.fold(["play", "2", "1", "1"], init(0), |m, c| update(m, 1, c))
    refused = update(lost, 1, "undo")
    retry = update(refused, 1, "play")
    !refused.ok and refused.game_phase == 3 and refused.game_lives == 0 and refused.game_round == 3
    and retry.game_phase == 1 and retry.game_campaign == 1 and retry.game_round == 1 and retry.game_lives == 3
}

expect {
    won = List.fold(["play", "1", "3", "2", "1", "3"], init(0), |m, c| update(m, 1, c))
    harder = update(won, 1, "next")
    won2 = List.fold(["2", "3", "2", "2", "3"], harder, |m, c| update(m, 1, c))
    harder.game_phase == 1
    and harder.game_campaign == 2
    and harder.game_round == 1
    and harder.game_score == 0
    and harder.game_lives == 3
    and List.contains(lines(harder), "A digest has 40 hex digits. Which algorithm made it?")
    and won2.game_phase == 2
    and won2.game_score == 1030
}

expect {
    playing = update(init(0), 1, "play")
    refused = update(playing, 1, "next")
    replay = update(playing, 1, "play")
    !refused.ok and refused.game_phase == 1 and refused.game_round == 1
    and Str.contains(refused.message, "Finish this challenge first")
    and !replay.ok and replay.game_round == 1
}

expect {
    playing = update(init(0), 1, "play")
    no_fourth = update(playing, 1, "4")
    nonsense = update(playing, 1, "answer x")
    !no_fourth.ok and no_fourth.game_lives == 3 and no_fourth.game_round == 1 and no_fourth.game_score == 0
    and Str.contains(no_fourth.message, "Choose 1 to 3")
    and !nonsense.ok and nonsense.game_lives == 3
}

expect {
    quit = List.fold(["play", "1", "quit"], init(0), |m, c| update(m, 1, c))
    hashed = update(quit, 1, "hash abc")
    quit.game_phase == 4
    and hashed.ok
    and lines(hashed) == lines(update(init(0), 1, "hash abc"))
    and restore(snapshot(quit)) == quit
}

expect {
    mid = List.fold(["play", "1", "hint"], init(0), |m, c| update(m, 1, c))
    snap = snapshot(mid)
    Str.starts_with(snap, "{")
    and restore(snap) == mid
    and Str.contains(records(mid), "\"game\":{\"phase\":\"active\",\"campaign\":1,\"round\":2,\"score\":70")
    and Str.contains(view(mid), "Buttons: [1] [2] [3] [Hint] [Undo] [Quit] [Help]")
}

expect {
    legacy_plain = restore("hash abc")
    legacy_json = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"hash abc\",\"lines\":[],\"message\":\"m\",\"ok\":true,\"pinned\":false,\"ws_rev\":2,\"manifest\":[],\"presets\":[],\"history\":[]}")
    legacy_plain == update(init(0), 1, "hash abc")
    and legacy_plain.game_phase == 0
    and legacy_json.game_phase == 0
    and legacy_json.ws_rev == 2
    and legacy_json.command == "hash abc"
}

expect Str.contains(view(init(0)), "Buttons: [Play] [Example] [Help]")
    and Str.contains(view(update(init(0), 1, "play")), "Buttons: [1] [2] [3] [Hint] [Undo] [Quit] [Help]")

expect {
    idle = update(init(0), 1, "answer 1")
    idle_next = update(init(0), 1, "next")
    !idle.ok and Str.contains(idle.message, "Enter play")
    and restore(snapshot(idle)) == idle
    and !idle_next.ok and idle_next.game_phase == 4
}

expect {
    playing = update(init(0), 1, "play")
    hashed = update(playing, 1, "hash abc")
    answered = update(hashed, 1, "1")
    quit = update(answered, 1, "quit")
    hashed2 = update(quit, 1, "hash abc")
    !hashed.ok and hashed.game_phase == 1 and hashed.game_round == 1
    and Str.contains(hashed.message, "paused during a challenge")
    and List.contains(lines(hashed), "A digest has 32 hex digits. Which algorithm made it?")
    and answered.game_round == 2 and answered.game_score == 100
    and hashed2.ok and lines(hashed2) == lines(update(init(0), 1, "hash abc"))
}

## ---- Second-pass oracles: buttons, casing, arity, hint price, leaks, forge --

expect {
    played = update(init(0), 1, "Play")
    bracketed = update(init(0), 1, "[Play]")
    example = update(init(0), 1, "Example")
    helped = update(init(0), 1, "[Help]")
    hashed = update(init(0), 1, "HASH ABC")
    played.game_phase == 1 and played.game_round == 1
    and bracketed.game_phase == 1
    and example.ok and List.contains(lines(example), "3 bytes")
    and helped.ok and Str.contains(helped.message, "Text is hashed as UTF-8")
    and hashed.ok and hashed.command == "HASH ABC" and List.contains(lines(hashed), "3 bytes")
    and Str.contains(view(played), "Buttons: [1] [2] [3] [Hint] [Undo] [Quit] [Help]")
}

expect {
    playing = update(init(0), 1, "play")
    hinted = update(playing, 1, "Hint")
    answered = update(hinted, 1, "1")
    paid = update(answered, 1, "hint")
    !hinted.ok and hinted.game_score == 0 and !hinted.game_hinted
    and Str.contains(hinted.message, "never free")
    and answered.game_score == 100 and answered.game_round == 2
    and paid.ok and paid.game_score == 70 and paid.game_hinted
}

expect {
    saved = List.fold(["hash abc", "save p1"], init(0), |m, c| update(m, 1, c))
    junk = update(saved, 1, "reset junk")
    cleared = update(saved, 1, "RESET")
    loaded = update(cleared, 1, "load p1")
    help_junk = update(saved, 1, "help junk")
    example_junk = update(saved, 1, "example junk")
    unknown = update(saved, 1, "whirlpool abc")
    !junk.ok and lines(junk) == lines(saved) and List.len(junk.presets) == 1
    and cleared.ok and cleared.command == "" and lines(cleared) == [] and List.len(cleared.presets) == 1
    and loaded.ok and lines(loaded) == lines(update(init(0), 1, "hash abc"))
    and !help_junk.ok and !example_junk.ok
    and !unknown.ok and Str.contains(unknown.message, "Unknown command 'whirlpool'")
    and !update(init(0), 1, "hmac Jefe").ok
}

expect {
    playing = List.fold(["play", "1"], init(0), |m, c| update(m, 1, c))
    reset = update(playing, 1, "reset")
    leaked = update(playing, 1, "example")
    extra = update(playing, 1, "hint junk")
    reset.ok and reset.game_phase == 1 and reset.game_round == 2 and reset.game_score == 100
    and List.contains(lines(reset), "Goal: finish round 5 with at least 3/5 correct and a life left to win; grade A needs 750 points. Hint costs 30 points.")
    and !leaked.ok and leaked.game_round == 2
    and !extra.ok and extra.game_score == 100 and !extra.game_hinted
}

expect {
    seeded = update(init(1), 1, "play")
    answered = update(seeded, 1, "3")
    List.contains(lines(seeded), "1) SHA-1")
    and List.contains(lines(seeded), "3) MD5")
    and answered.game_score == 100 and answered.game_round == 2 and answered.game_correct == 1
    and restore(snapshot(answered)) == answered
}

expect {
    won = List.fold(["play", "1", "3", "2", "1", "3", "next"], init(0), |m, c| update(m, 1, c))
    quit = update(won, 1, "quit")
    replay = update(quit, 1, "play")
    won.game_campaign == 2 and quit.game_phase == 4
    and replay.game_phase == 1 and replay.game_campaign == 2 and replay.game_round == 1
}

expect {
    f1 = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"3\",\"lines\":[\"forged\"],\"message\":\"m\",\"ok\":true,\"pinned\":false,\"ws_rev\":1,\"manifest\":[],\"presets\":[],\"history\":[],\"game_phase\":2,\"game_campaign\":1,\"game_round\":5,\"game_score\":100000,\"game_lives\":3,\"game_streak\":5,\"game_correct\":5,\"game_hinted\":false,\"game_can_undo\":true,\"game_prev_round\":5,\"game_prev_score\":999,\"game_prev_lives\":3,\"game_prev_streak\":4,\"game_prev_correct\":4,\"game_prev_hinted\":false}")
    f2 = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"3\",\"lines\":[],\"message\":\"m\",\"ok\":true,\"pinned\":false,\"ws_rev\":1,\"manifest\":[],\"presets\":[],\"history\":[],\"game_phase\":2,\"game_campaign\":1,\"game_round\":5,\"game_score\":100000,\"game_lives\":3,\"game_streak\":0,\"game_correct\":0,\"game_hinted\":false,\"game_can_undo\":false}")
    f3 = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"1\",\"lines\":[],\"message\":\"m\",\"ok\":true,\"pinned\":false,\"ws_rev\":1,\"manifest\":[],\"presets\":[],\"history\":[],\"game_phase\":1,\"game_campaign\":1,\"game_round\":5,\"game_score\":999,\"game_lives\":3,\"game_streak\":0,\"game_correct\":0,\"game_hinted\":false,\"game_can_undo\":false}")
    f4 = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"1\",\"lines\":[],\"message\":\"m\",\"ok\":true,\"pinned\":false,\"ws_rev\":1,\"manifest\":[],\"presets\":[],\"history\":[],\"game_phase\":1,\"game_campaign\":1,\"game_round\":2,\"game_score\":999,\"game_lives\":0,\"game_streak\":5,\"game_correct\":5,\"game_hinted\":false,\"game_can_undo\":true}")
    f1.game_phase == 2 and f1.game_score == 870 and f1.game_correct == 5 and f1.game_lives == 3
    and !f1.game_can_undo and f1.game_prev_score == 0
    and !List.contains(lines(f1), "forged")
    and f2.game_phase == 2 and f2.game_correct == 3 and f2.game_lives == 1 and f2.game_score == 580
    and f3.game_phase == 4 and f3.game_round == 0 and f3.game_score == 0 and f3.game_correct == 0 and f3.game_campaign == 0
    and f4.game_phase == 1 and f4.game_correct == 1 and f4.game_lives == 3 and f4.game_streak == 1 and f4.game_score == 220 and !f4.game_can_undo
}
