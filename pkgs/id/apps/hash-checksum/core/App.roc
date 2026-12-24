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
}

title = "Hash & Checksum Inspector"
app_id = "hash-checksum"
help = "Enter hash, md5, sha1, sha256, blake3, crc32, verify, verify-detail, hex, hmac, hmac-hex, manifest-add, manifest-verify, manifest-clear, save, load, presets, unsave, history, pin or unpin. Try hash abc."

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
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |_seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    manifest: [],
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 16384 UTF-8 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Hash one line at a time: the text cannot hold a line break.")
    Help => { ..model, ok: Bool.True, message: "Text is hashed as UTF-8, exactly as typed after the command and one space, spaces included. ${help}" }
    Reset => init(0)
    Example => apply_plain(model, "hash abc", ["hash", "abc"])
    Submit(words) => apply_cmd(model, line_of(raw), words, depth)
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
    match Commands.arg(words, 0) {
        "hash" => done_plain(model, line, List.prepend(all(text), size_line(text)), advice)
        "md5" => one(model, line, text, Md5Algo)
        "sha1" => one(model, line, text, Sha1Algo)
        "sha256" => one(model, line, text, Sha256Algo)
        "blake3" => one(model, line, text, Blake3Algo)
        "crc32" => one(model, line, text, Crc32Algo)
        "verify" => verify(model, line, Commands.arg(words, 1))
        "hex" => from_hex(model, line, words)
        _ => Commands.fail(model, help)
    }
}

apply_cmd : Model, Str, List(Str), U64 -> Model
apply_cmd = |model, line, words, depth| match Commands.arg(words, 0) {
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
    _ => Commands.fail(model, help)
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
    if List.len(words) < 2 or key_str == "" {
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
    Graph.workspace_proposal({ app_id, snapshot: snapshot_body(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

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
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(model.lines)},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))},\"backup_manifest\":${backup_manifest_str(model)}}"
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
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"command\":${Line.json_quote(model.command)},\"lines\":${json_str_list(model.lines)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"manifest\":${json_manifest_items(model.manifest)},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)}}"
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
            {
                lines: restored_lines,
                command,
                message: if msg == "" { help } else { msg },
                ok: ok_val,
                manifest,
                presets,
                pinned,
                ws_rev,
                ws_history,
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
    restore_body(snapshot_body(shown)) == shown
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
    snap = snapshot_body(m4)
    restored = restore_body(snap)
    m3.ok
    and List.contains(lines(m3), "a.txt: OK (SHA-256)")
    and List.contains(lines(m3), "b.txt: OK (BLAKE3)")
    and Str.starts_with(snap, "{")
    and restored == m4
    and Str.contains(rec, "\"schema\":\"id.backup/v2\"")
    and Str.contains(rec, "\"manifest_digest\":\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and snapshot_body(update(init(0), 1, "hash abc")) == "hash abc"
    and restore_body("{broken") == init(0)
}

# Regression (F4): manifest-add rejects "." so IDBUNDLE/2 never emits unsafe entry path.
expect !update(init(0), 1, "manifest-add ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad . abc").ok

# Regression (M3): RFC 4231 Test Case 6 (131-byte key > 64-byte SHA-256 block size).
expect hmac_sha256(List.repeat(170.U8, 131), Str.to_utf8("Test Using Larger Than Block-Size Key - Hash Key First")) == "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore_body("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"hash-checksum\",\"command\":\"\",\"lines\":[],\"message\":\"\",\"ok\":true,\"manifest\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    after.ok and after.pinned
}
