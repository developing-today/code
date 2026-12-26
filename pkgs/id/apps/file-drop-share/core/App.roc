import kit.Commands
import kit.Panel
import qr.Qr
import graph.Graph
import lib.Line
import lib.RocJson
import Blake3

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

## One shared file. A fixture drop holds `size` bytes in the BLAKE3 test
## vector pattern (byte i is i mod 251); a text drop holds `text`.
Drop : {
    name : Str,
    size : U64,
    fixture : Bool,
    text : Str,
    digest : Str,
    created : U64,
    ttl : U64,
    limit : U64,
    downloads : U64,
    revoked : Bool,
}

Preset : { name : Str, command : Str }

BackupEntry : {
    name : Str,
    media_type : Str,
    length : U64,
    blake3 : Str,
    kind : Str,
}

## `clock` counts seconds since the session started; `wait` moves it on.
Model : {
    drops : List(Drop),
    clock : U64,
    seed : U64,
    lines : List(Str),
    message : Str,
    ok : Bool,
    bundle : List(Str),
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
}

title = "File Drop"
app_id = "file-drop-share"
help = "Enter drop and a file name, its size and optionally a lifetime and a download limit, like drop report.bin 1MB 1h 3, or text and a name and the words to share. Then use get with the ticket, wait, revoke, list, qr, bundle-add, bundle-list, bundle-clear, save, load, presets, unsave, history, pin or unpin. Type challenge for arcade Ticket Rush."
challenge_help = "Arcade Ticket Rush: challenge starts 5 escalating rounds about drop sizes, lifetimes and download limits, answer <n> (or just <n>) guesses, 3 tries per round, hint costs 25 points once per round, next banks a finished set and starts a harder one, again does whichever fits, quit forfeits the current set and keeps banked points. Tool commands are paused mid-round so they cannot reveal an answer. Reach 300 points to win."
help_message = "Each drop gets a ticket, a BLAKE3 digest of its bytes, a lifetime from 1 minute to 7 days (1h by default) and a download limit from 1 to 100 (3 by default). Every download hashes the bytes again and must match the ticket. Transfers are modelled on this device; nothing is sent. ${help} ${challenge_help}"
button_row = "[Challenge] [Hint] [Next] [Example] [Help] [Reset]"
challenge_goal : I64
challenge_goal = 300

max_size : U64
max_size = 1048576

max_drops : U64
max_drops = 50

max_clock : U64
max_clock = 31536000

max_command_bytes : U64
max_command_bytes = 4096

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_bundle : U64
max_bundle = 32

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat([button_row, hud_line(model)], model.lines), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |seed| {
    drops: [],
    clock: 0,
    seed: seed % 1000000,
    lines: [],
    message: help,
    ok: Bool.True,
    bundle: [],
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
}

has_workspace_state : Model -> Bool
has_workspace_state = |model| !List.is_empty(model.bundle) or !List.is_empty(model.presets) or model.pinned or model.ws_rev > 0 or !List.is_empty(model.ws_history)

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| match Commands.read(raw, max_command_bytes) {
    TooLong => Commands.fail(model, "Use at most 4096 UTF-8 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help_message }
    Reset => init(model.seed)
    Example => if model.challenge_active { challenge_blocked(model) } else { example(model) }
    Submit(words) => apply_cmd(model, words, depth)
}

example : Model -> Model
example = |model| apply_cmd(model, ["drop", "report.bin", "1MB", "1h", "3"], 0)

show : Model, List(Str), Str -> Model
show = |model, result, message| { ..model, lines: result, ok: Bool.True, message }

## Only the command word is case-folded, so the declared capitalised
## buttons ([Challenge] [Hint] [Next] [Example] [Help] [Reset]) work
## exactly like their lowercase forms while file names, text and preset
## names keep their case. While a Ticket Rush round is active, ordinary
## tool commands are paused: drop/wait/get/list would otherwise print
## the very byte counts, remaining lifetimes and download counts the
## round asks about. Help, reset and quit stay available.
apply_cmd : Model, List(Str), U64 -> Model
apply_cmd = |model, words, depth| {
    cmd = lower_ascii(Commands.arg(words, 0))
    if model.challenge_active and !is_challenge_cmd(cmd) and cmd != "pin" and cmd != "unpin" and !(List.len(words) == 1 and parse_u64(cmd).ok) {
        challenge_blocked(model)
    } else {
        match cmd {
            "drop" => drop_fixture(model, words)
            "text" => drop_text(model, words)
            "get" => get(model, words)
            "wait" => wait(model, words)
            "revoke" => revoke(model, words)
            "list" => if List.len(words) == 1 { show(model, list_lines(model), list_message(model)) } else { Commands.fail(model, "Enter list on its own.") }
            "qr" => show_qr(model, words)
            "bundle-add" => bundle_add(model, words)
            "bundle-list" => bundle_list(model, words)
            "bundle-clear" => bundle_clear(model, words)
            "save" => save_preset(model, words)
            "load" => load_preset(model, words, depth)
            "presets" => list_presets(model, words)
            "unsave" => unsave_preset(model, words)
            "history" => show_history(model, words)
            "pin" => if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin") } else { Commands.fail(model, "Enter pin on its own.") }
            "unpin" => if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin") } else { Commands.fail(model, "Enter unpin on its own.") }
            "challenge" => start_challenge(model, words)
            "answer" => handle_answer(model, words)
            "hint" => handle_hint(model, words)
            "next" => handle_next(model, words)
            "again" => handle_again(model, words)
            "quit" => handle_quit(model, words)
            "example" => if List.len(words) == 1 { example(model) } else { Commands.fail(model, "Enter example on its own.") }
            "help" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: help_message } } else { Commands.fail(model, "Enter help on its own.") }
            "reset" => if List.len(words) == 1 { init(model.seed) } else { Commands.fail(model, "Enter reset on its own.") }
            _ => apply_unknown(model, words)
        }
    }
}

is_challenge_cmd : Str -> Bool
is_challenge_cmd = |cmd| cmd == "challenge" or cmd == "answer" or cmd == "hint" or cmd == "next" or cmd == "again" or cmd == "quit" or cmd == "help" or cmd == "reset"

challenge_blocked : Model -> Model
challenge_blocked = |model| {
    ..model,
    lines: challenge_lines(model),
    ok: Bool.False,
    message: "Tool commands are paused during Ticket Rush so drop, wait and get cannot reveal the answer. Answer or hint, quit to forfeit this set and use the tool again, or reset to clear the session.",
}

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

drop_fixture : Model, List(Str) -> Model
drop_fixture = |model, words| {
    count = List.len(words)
    size = parse_size(Commands.arg(words, 2))
    ttl = if count >= 4 { parse_duration(Commands.arg(words, 3)) } else { Ok(3600) }
    limit = if count == 5 { parse_count(Commands.arg(words, 4)) } else { Ok(3) }
    if count < 3 or count > 5 {
        Commands.fail(model, "Enter drop, a file name and its size, then optionally a lifetime and a download limit, like drop report.bin 1MB 1h 3.")
    } else {
        match size {
            Err(_) => Commands.fail(model, "Give the size in bytes from 0 to 1 MiB, like 2048, 64KB, 1MB or 1MiB.")
            Ok(bytes) => match ttl {
                Err(_) => Commands.fail(model, "Give a lifetime from 1m to 7d, like 30m, 1h or 2d.")
                Ok(seconds) => match limit {
                    Err(_) => Commands.fail(model, "Give a download limit from 1 to 100.")
                    Ok(most) => add_drop(model, Commands.arg(words, 1), bytes, "", seconds, most)
                }
            }
        }
    }
}

drop_text : Model, List(Str) -> Model
drop_text = |model, words| {
    if List.len(words) < 3 {
        Commands.fail(model, "Enter text, a file name and the words to share, like text note.txt meet at noon.")
    } else {
        add_drop(model, Commands.arg(words, 1), 0, Str.join_with(List.drop_first(words, 2), " "), 3600, 3)
    }
}

is_name_byte : U8 -> Bool
is_name_byte = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46

has_dotdot : List(U8), U64, Bool -> Bool
has_dotdot = |bs, i, prev_dot| match List.get(bs, i) {
    Err(_) => Bool.False
    Ok(46) => if prev_dot { Bool.True } else { has_dotdot(bs, i + 1, Bool.True) }
    Ok(_) => has_dotdot(bs, i + 1, Bool.False)
}

is_safe_drop_name : Str -> Bool
is_safe_drop_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 64 and bytes != [46] and !has_dotdot(bytes, 0, Bool.False) and !List.any(bytes, |b| b == 47 or b == 92)
}

add_drop : Model, Str, U64, Str, U64, U64 -> Model
add_drop = |model, name, size, text, ttl, limit| {
    name_bytes = Str.count_utf8_bytes(name)
    if name_bytes == 0 or name_bytes > 64 {
        Commands.fail(model, "Use a file name of 1 to 64 bytes.")
    } else if !is_safe_drop_name(name) {
        Commands.fail(model, "File name must not be '.', '..' or contain '..', '/' or '\\'.")
    } else if List.len(model.drops) >= max_drops {
        Commands.fail(model, "This session holds at most 50 drops. Enter reset to start again.")
    } else {
        fixture = text == ""
        bytes = if fixture { size } else { Str.count_utf8_bytes(text) }
        item = {
            name,
            size: bytes,
            fixture,
            text,
            digest: content_digest(fixture, bytes, text),
            created: model.clock,
            ttl,
            limit,
            downloads: 0,
            revoked: Bool.False,
        }
        index = List.len(model.drops) + 1
        ticket = ticket_of(index, item)
        dropped = { ..model, drops: List.append(model.drops, item) }
        shown = show(
            dropped,
            [
                "Ticket ${ticket} for ${name}, ${bytes_text(bytes)}",
                "BLAKE3 ${item.digest}",
                "Open for ${duration(ttl)}, ${downloads_text(limit)} allowed",
            ],
            "Share the ticket, or enter qr ${ticket} for a QR code. Transfers are modelled on this device; nothing is sent.",
        )
        if has_workspace_state(model) { bump_ws(shown, drop_command(item)) } else { shown }
    }
}

drop_command : Drop -> Str
drop_command = |item| {
    if item.fixture {
        "drop ${item.name} ${item.size.to_str()} ${duration_compact(item.ttl)} ${item.limit.to_str()}"
    } else {
        "text ${item.name} ${item.text}"
    }
}

duration_compact : U64 -> Str
duration_compact = |s| {
    if s % 86400 == 0 {
        "${(s / 86400).to_str()}d"
    } else if s % 3600 == 0 {
        "${(s / 3600).to_str()}h"
    } else if s % 60 == 0 {
        "${(s / 60).to_str()}m"
    } else {
        "${s.to_str()}s"
    }
}

## ---- Multi-File Bundle Collection & Workspace Commands ----------------------

bundle_add : Model, List(Str) -> Model
bundle_add = |model, words| {
    ticket = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use bundle-add <ticket> to add a drop to the backup bundle.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => Commands.fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(_) => {
                if List.any(model.bundle, |t| t == ticket) {
                    bump_ws(show(model, bundle_lines(model), "Ticket ${ticket} is already in the bundle."), "bundle-add ${ticket}")
                } else if List.len(model.bundle) >= max_bundle {
                    Commands.fail(model, "Bundle holds at most 32 drops. Use bundle-clear first.")
                } else {
                    next = { ..model, bundle: List.append(model.bundle, ticket) }
                    bump_ws(show(next, bundle_lines(next), "Added ${ticket} to bundle (${List.len(next.bundle).to_str()} drop(s))."), "bundle-add ${ticket}")
                }
            }
        }
    }
}

bundle_list : Model, List(Str) -> Model
bundle_list = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter bundle-list on its own.")
    } else if List.is_empty(model.bundle) {
        show(model, ["Bundle is empty."], "Use bundle-add <ticket> to collect drops into an IDBUNDLE/2 manifest.")
    } else {
        show(model, bundle_lines(model), "Bundle contains ${List.len(model.bundle).to_str()} drop(s).")
    }
}

bundle_clear : Model, List(Str) -> Model
bundle_clear = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter bundle-clear on its own.")
    } else {
        next = { ..model, bundle: [] }
        bump_ws(show(next, ["Bundle cleared."], "Cleared bundle collection; drops remain in session."), "bundle-clear")
    }
}

bundle_lines : Model -> List(Str)
bundle_lines = |model| {
    rows = List.fold(model.bundle, [], |acc, ticket| match find(model, ticket) {
        Ok(found) => List.append(acc, "${ticket} ${found.item.name} (${bytes_text(found.item.size)}) BLAKE3 ${found.item.digest}")
        Err(_) => acc
    })
    total = List.fold(model.bundle, 0, |acc, ticket| match find(model, ticket) {
        Ok(found) => acc + found.item.size
        Err(_) => acc
    })
    List.prepend(rows, "Bundle: ${List.len(rows).to_str()} drop(s), ${bytes_text(total)}")
}

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 40 and bytes != [46] and !has_dotdot(bytes, 0, Bool.False) and List.all(bytes, is_name_byte)
}

save_preset : Model, List(Str) -> Model
save_preset = |model, words| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 or !is_valid_name(pname) {
        Commands.fail(model, "Use save <name> with 1 to 40 letters, digits, -, _ or ..")
    } else {
        match List.last(model.drops) {
            Err(_) => Commands.fail(model, "Create a drop before saving a preset.")
            Ok(last_drop) => {
                cmd = drop_command(last_drop)
                if !List.any(model.presets, |p| p.name == pname) and List.len(model.presets) >= max_presets {
                    Commands.fail(model, "At most 16 presets can be saved. Use unsave <name> first.")
                } else {
                    presets = if List.any(model.presets, |p| p.name == pname) {
                        List.map(model.presets, |p| if p.name == pname { { name: pname, command: cmd } } else { p })
                    } else {
                        List.append(model.presets, { name: pname, command: cmd })
                    }
                    bump_ws({ ..model, presets, ok: Bool.True, message: "Saved preset '${pname}'." }, "save ${pname}")
                }
            }
        }
    }
}

load_preset : Model, List(Str), U64 -> Model
load_preset = |model, words, depth| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use load <name> to replay a saved drop preset.")
    } else if depth > 0 {
        Commands.fail(model, "Nested load is not allowed.")
    } else {
        match List.find_first(model.presets, |p| p.name == pname) {
            Err(_) => Commands.fail(model, "No saved preset named '${pname}'.")
            Ok(found) if !is_preset_command(found.command) => Commands.fail(model, "Preset '${pname}' is not a saved drop preset.")
            Ok(found) => {
                replayed = run_raw(model, found.command, depth + 1)
                if replayed.ok { { ..replayed, message: "Loaded preset '${pname}': ${replayed.message}" } } else { replayed }
            }
        }
    }
}

## A preset is only ever a saved drop/text command; anything else in a
## restored workspace (answer, challenge, reset, ...) is not replayed.
is_preset_command : Str -> Bool
is_preset_command = |command| Str.starts_with(command, "drop ") or Str.starts_with(command, "text ")

list_presets : Model, List(Str) -> Model
list_presets = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter presets on its own.")
    } else if List.is_empty(model.presets) {
        show(model, ["No saved presets."], "No saved presets yet. Use save <name>.")
    } else {
        rows = List.map(model.presets, |p| "${p.name}: ${p.command}")
        show(model, rows, "Listing ${List.len(model.presets).to_str()} saved preset(s).")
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
            show(model, ["No command history yet."], "No commands recorded yet.")
        } else {
            rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
            show(model, rows, "Showing ${List.len(hist).to_str()} history entries.")
        }
    }
}

## ---- Core Drop Operations ---------------------------------------------------

## The BLAKE3 digest of the drop's bytes, hashed from the content itself.
content_digest : Bool, U64, Str -> Str
content_digest = |fixture, size, text| {
    if fixture { Blake3.hash(size, fixture_byte) } else { Blake3.hash_bytes(Str.to_utf8(text)) }
}

fixture_byte : U64 -> U8
fixture_byte = |i| (i % 251).to_u8_wrap()

## A ticket names the drop's place in the session and the first eight hex
## digits of its digest, so a stale or mistyped ticket cannot match.
ticket_of : U64, Drop -> Str
ticket_of = |index, item| "d${index.to_str()}-${Str.from_utf8_lossy(List.take_first(Str.to_utf8(item.digest), 8))}"

## The drop that `ticket` names, with its place in the list.
find : Model, Str -> Try({ index : U64, item : Drop }, [NoTicket])
find = |model, ticket| {
    bytes = Str.to_utf8(ticket)
    digits = List.take_first(List.drop_first(bytes, 1), dash_at(bytes, 1) - 1)
    match U64.from_str(Str.from_utf8_lossy(digits)) {
        Ok(place) if place >= 1 and List.first(bytes) == Ok(100) => match List.get(model.drops, place - 1) {
            Ok(item) if ticket_of(place, item) == ticket => Ok({ index: place - 1, item })
            _ => Err(NoTicket)
        }
        _ => Err(NoTicket)
    }
}

dash_at : List(U8), U64 -> U64
dash_at = |bytes, i| match List.get(bytes, i) {
    Ok(45) => i
    Ok(_) => dash_at(bytes, i + 1)
    Err(_) => i
}

## Why the drop cannot be downloaded now, if it cannot.
refusal : Model, Str, Drop -> Try(Str, [Open])
refusal = |model, ticket, item| {
    if item.revoked {
        Ok("Ticket ${ticket} was revoked, so it is refused.")
    } else if model.clock >= item.created + item.ttl {
        Ok("Ticket ${ticket} expired ${duration(item.ttl)} after it was dropped, so it is refused.")
    } else if item.downloads >= item.limit {
        Ok("Ticket ${ticket} has used all ${downloads_text(item.limit)}, so it is refused.")
    } else {
        Err(Open)
    }
}

get : Model, List(Str) -> Model
get = |model, words| {
    ticket = Commands.arg(words, 1)
    expected = Commands.arg(words, 2)
    if List.len(words) < 2 or List.len(words) > 3 {
        Commands.fail(model, "Enter get and a ticket, optionally followed by the BLAKE3 digest you expect, like get d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => Commands.fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => match refusal(model, ticket, found.item) {
                Ok(reason) => Commands.fail(model, reason)
                Err(Open) => {
                    item = found.item
                    received = content_digest(item.fixture, item.size, item.text)
                    if received != item.digest {
                        Commands.fail(model, "The received bytes do not match the ticket's BLAKE3 digest, so the download is refused.")
                    } else if expected != "" and expected != received {
                        Commands.fail(model, "The bytes hash to ${received}, not the digest you gave, so the download is refused.")
                    } else {
                        used = item.downloads + 1
                        drops = List.set(model.drops, found.index, { ..item, downloads: used }) ?? model.drops
                        left = item.limit - used
                        status = if left == 0 {
                            "${used.to_str()} of ${downloads_text(item.limit)} used; the drop is now closed"
                        } else {
                            "${used.to_str()} of ${downloads_text(item.limit)} used, ${left.to_str()} left, open for ${duration(item.created + item.ttl - model.clock)} more"
                        }
                        show(
                            { ..model, drops },
                            ["Downloaded ${item.name}, ${bytes_text(item.size)}, with ticket ${ticket}", "BLAKE3 verified ${received}", status],
                            "The digest of the received bytes matches the ticket.",
                        )
                    }
                }
            }
        }
    }
}

wait : Model, List(Str) -> Model
wait = |model, words| {
    if List.len(words) != 2 {
        Commands.fail(model, "Enter wait and a time, like wait 30m.")
    } else {
        match parse_span(Commands.arg(words, 1)) {
            Ok(seconds) if model.clock + seconds <= max_clock => {
                moved = { ..model, clock: model.clock + seconds }
                show(moved, list_lines(moved), "Session time is now ${duration_or_zero(moved.clock)}.")
            }
            Ok(_) => Commands.fail(model, "A session can run for at most 365 days.")
            Err(_) => Commands.fail(model, "Give a time from 1s to 365d, like 45s, 30m, 1h or 2d.")
        }
    }
}

revoke : Model, List(Str) -> Model
revoke = |model, words| {
    ticket = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Enter revoke and a ticket, like revoke d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => Commands.fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => {
                item = found.item
                if item.revoked {
                    Commands.fail(model, "Ticket ${ticket} is already revoked.")
                } else {
                    revoked = { ..model, drops: List.set(model.drops, found.index, { ..item, revoked: Bool.True }) ?? model.drops }
                    show(revoked, list_lines(revoked), "Ticket ${ticket} is revoked; later downloads are refused.")
                }
            }
        }
    }
}

show_qr : Model, List(Str) -> Model
show_qr = |model, words| {
    ticket = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Enter qr and a ticket, like qr d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => Commands.fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => {
                item = found.item
                uri = "id://drop/${ticket}?blake3=${item.digest}"
                match Qr.encode(uri, M) {
                    Ok(matrix) => show(model, List.append(Str.split_on(Qr.to_halfblock(matrix), "\n"), uri), "Scan the code to receive ${item.name}.")
                    Err(_) => Commands.fail(model, "The ticket could not be drawn as a QR code.")
                }
            }
        }
    }
}

list_message : Model -> Str
list_message = |model| if List.is_empty(model.drops) { "No drops yet. ${help}" } else { "Session time ${duration_or_zero(model.clock)}." }

list_lines : Model -> List(Str)
list_lines = |model| List.map_with_index(model.drops, |item, i| {
    ticket = ticket_of(i + 1, item)
    state = match refusal(model, ticket, item) {
        Err(Open) => "${(item.limit - item.downloads).to_str()} of ${downloads_text(item.limit)} left, open for ${duration(item.created + item.ttl - model.clock)} more"
        Ok(_) if item.revoked => "revoked"
        Ok(_) if item.downloads >= item.limit => "closed after ${downloads_text(item.limit)}"
        Ok(_) => "expired"
    }
    "${ticket} ${item.name}: ${state}"
})

## Sizes like 2048, 64KB, 1MB, 1KiB or 1MiB, up to 1 MiB.
parse_size : Str -> Try(U64, [BadSize])
parse_size = |text| {
    bytes = Str.to_utf8(text)
    split = digits_end(bytes, 0)
    unit = match Str.from_utf8_lossy(List.drop_first(bytes, split)) {
        "" | "B" | "b" => Ok(1)
        "KB" | "kB" | "kb" => Ok(1000)
        "MB" | "mb" => Ok(1000000)
        "KiB" | "kib" => Ok(1024)
        "MiB" | "mib" => Ok(1048576)
        _ => Err(BadSize)
    }
    match unit {
        Ok(scale) => match number(bytes, split) {
            Ok(n) if n <= max_size / scale => Ok(n * scale)
            _ => Err(BadSize)
        }
        Err(_) => Err(BadSize)
    }
}

## Lifetimes from 1 minute to 7 days.
parse_duration : Str -> Try(U64, [BadDuration])
parse_duration = |text| match parse_span(text) {
    Ok(seconds) if seconds >= 60 and seconds <= 604800 => Ok(seconds)
    _ => Err(BadDuration)
}

## Spans like 45s, 30m, 2h or 3d, from 1 second to 365 days.
parse_span : Str -> Try(U64, [BadDuration])
parse_span = |text| {
    bytes = Str.to_utf8(text)
    split = digits_end(bytes, 0)
    unit = match Str.from_utf8_lossy(List.drop_first(bytes, split)) {
        "s" => Ok(1)
        "m" => Ok(60)
        "h" => Ok(3600)
        "d" => Ok(86400)
        _ => Err(BadDuration)
    }
    match unit {
        Ok(scale) => match number(bytes, split) {
            Ok(n) if n >= 1 and n <= max_clock / scale => Ok(n * scale)
            _ => Err(BadDuration)
        }
        Err(_) => Err(BadDuration)
    }
}

parse_count : Str -> Try(U64, [BadCount])
parse_count = |text| match number(Str.to_utf8(text), Str.count_utf8_bytes(text)) {
    Ok(n) if n >= 1 and n <= 100 => Ok(n)
    _ => Err(BadCount)
}

## The whole number in the first `split` bytes: one to seven digits.
number : List(U8), U64 -> Try(U64, [BadNumber])
number = |bytes, split| {
    if split == 0 or split > 7 or digits_end(bytes, 0) < split {
        Err(BadNumber)
    } else {
        match U64.from_str(Str.from_utf8_lossy(List.take_first(bytes, split))) {
            Ok(n) => Ok(n)
            Err(_) => Err(BadNumber)
        }
    }
}

digits_end : List(U8), U64 -> U64
digits_end = |bytes, i| match List.get(bytes, i) {
    Ok(b) if b >= 48 and b <= 57 => digits_end(bytes, i + 1)
    _ => i
}

bytes_text : U64 -> Str
bytes_text = |n| if n == 1 { "1 byte" } else { "${grouped(n)} bytes" }

grouped : U64 -> Str
grouped = |n| {
    if n < 1000 {
        n.to_str()
    } else {
        rest = n % 1000
        pad = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${grouped(n / 1000)},${pad}${rest.to_str()}"
    }
}

downloads_text : U64 -> Str
downloads_text = |n| if n == 1 { "1 download" } else { "${n.to_str()} downloads" }

## A positive span as its two largest units, like 1h, 59m 30s or 2d 3h.
duration : U64 -> Str
duration = |s| {
    days = s / 86400
    hours = s % 86400 / 3600
    minutes = s % 3600 / 60
    seconds = s % 60
    if days > 0 {
        join_units(days, "d", hours, "h")
    } else if hours > 0 {
        join_units(hours, "h", minutes, "m")
    } else if minutes > 0 {
        join_units(minutes, "m", seconds, "s")
    } else {
        "${seconds.to_str()}s"
    }
}

duration_or_zero : U64 -> Str
duration_or_zero = |s| if s == 0 { "0s" } else { duration(s) }

join_units : U64, Str, U64, Str -> Str
join_units = |big, big_unit, minor, small_unit| {
    if minor == 0 { "${big.to_str()}${big_unit}" } else { "${big.to_str()}${big_unit} ${minor.to_str()}${small_unit}" }
}

## ---- Arcade Challenge: Ticket Rush ------------------------------------------
## 5 escalating rounds per set about the tool's own mechanics: size units
## (KB vs KiB, MB vs MiB), lifetimes and download limits. Answers are
## computed with parse_size/parse_span, the same parsers drop/wait use, so
## the game can never disagree with the tool. Scoring is 100/60/30 by try
## plus a streak bonus; hint costs 25 once per round; reaching the
## 300-point goal by the end of round 5 wins. Tool commands keep working
## during a challenge and leave the challenge state untouched.

hud_line : Model -> Str
hud_line = |model| "Goal: ${challenge_goal.to_str()} | Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Round: ${model.challenge_round.to_str()}/5 | Tries: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()}"

size_of : Str -> U64
size_of = |text| parse_size(text) ?? 0

span_of : Str -> U64
span_of = |text| parse_span(text) ?? 0

## Seed 0 sets 1-3 are the original fixed tables. Any other seed, and
## every set from 4 on, generates its numbers from the seed and set, so
## a memorised answer sheet (or replaying set 3 forever) stops working;
## answers still come from parse_size/parse_span.
challenge_question : U64, U64, U64 -> { prompt : Str, answer : U64, step : Str }
challenge_question = |seed, set, round| {
    if seed != 0 or set > 3 {
        generated_question(seed, set, round)
    } else {
    if set == 1 and round == 1 {
        { prompt: "You run: drop vault.bin 64KB 1h 3. How many bytes does the drop hold?", answer: size_of("64KB"), step: "KB counts 1,000 bytes each here, unlike KiB" }
    } else if set == 1 and round == 2 {
        { prompt: "You run: drop vault.bin 4KiB 1h 3. How many bytes does the drop hold?", answer: size_of("4KiB"), step: "KiB counts 1,024 bytes each" }
    } else if set == 1 and round == 3 {
        { prompt: "A drop lives for 2h and you wait 90m. How many minutes of life are left?", answer: (span_of("2h") - span_of("90m")) / 60, step: "turn 2h into minutes first, then take away the wait" }
    } else if set == 1 and round == 4 {
        { prompt: "A drop allows 9 downloads and 4 get commands succeed. How many downloads are left?", answer: 9 - 4, step: "take the successful downloads away from the limit" }
    } else if set == 1 {
        { prompt: "How many more bytes are in 1MiB than in 1MB?", answer: size_of("1MiB") - size_of("1MB"), step: "1MiB is 1,048,576 bytes and 1MB is 1,000,000 bytes; subtract" }
    } else if set == 2 and round == 1 {
        { prompt: "You run: drop vault.bin 64KiB 1h 3. How many bytes does the drop hold?", answer: size_of("64KiB"), step: "multiply 64 by the 1,024 bytes in each KiB" }
    } else if set == 2 and round == 2 {
        { prompt: "A drop lives for 2d and you wait 37h. How many hours of life are left?", answer: (span_of("2d") - span_of("37h")) / 3600, step: "turn 2d into hours first, then take away the wait" }
    } else if set == 2 and round == 3 {
        { prompt: "A drop allows 100 downloads and 37 get commands succeed. How many downloads are left?", answer: 100 - 37, step: "take the successful downloads away from the limit" }
    } else if set == 2 and round == 4 {
        { prompt: "You run: drop vault.bin 512KiB 1h 3. How many bytes does the drop hold?", answer: size_of("512KiB"), step: "512 KiB is half of 1MiB, which is 1,048,576 bytes" }
    } else if set == 2 {
        { prompt: "How many more bytes are in 1MiB than in 512KB?", answer: size_of("1MiB") - size_of("512KB"), step: "512KB is 512,000 bytes; take it away from 1,048,576" }
    } else if round == 1 {
        { prompt: "You run: drop vault.bin 384KiB 1h 3. How many bytes does the drop hold?", answer: size_of("384KiB"), step: "multiply 384 by the 1,024 bytes in each KiB" }
    } else if round == 2 {
        { prompt: "A drop lives for 7d; you wait 5d and then 9h more. How many hours of life are left?", answer: (span_of("7d") - span_of("5d") - span_of("9h")) / 3600, step: "7d is 168 hours; take away both waits in hours" }
    } else if round == 3 {
        { prompt: "A drop is made at session time 30m with a lifetime of 2h. At what session minute does it expire?", answer: (span_of("30m") + span_of("2h")) / 60, step: "add the lifetime in minutes to the minute it was made" }
    } else if round == 4 {
        { prompt: "You run: drop vault.bin 768KiB 1h 3. How many bytes does the drop hold?", answer: size_of("768KiB"), step: "768 KiB is three quarters of 1MiB, which is 1,048,576 bytes" }
    } else {
        { prompt: "How many more bytes are in 1MiB than in 768KB?", answer: size_of("1MiB") - size_of("768KB"), step: "768KB is 768,000 bytes; take it away from 1,048,576" }
    }
    }
}

generated_question : U64, U64, U64 -> { prompt : Str, answer : U64, step : Str }
generated_question = |seed, set, round| {
    vary = seed + set * 97
    if round == 1 {
        kib = 16 * (3 + (vary + 11) % 40)
        { prompt: "You run: drop vault.bin ${kib.to_str()}KiB 1h 3. How many bytes does the drop hold?", answer: size_of("${kib.to_str()}KiB"), step: "multiply the KiB count by the 1,024 bytes in each KiB" }
    } else if round == 2 {
        wait_h = 13 + (vary + 7) % 50
        { prompt: "A drop lives for 3d and you wait ${wait_h.to_str()}h. How many hours of life are left?", answer: (span_of("3d") - span_of("${wait_h.to_str()}h")) / 3600, step: "turn 3d into hours first, then take away the wait" }
    } else if round == 3 {
        limit = 40 + (vary + 13) % 60
        used = 11 + (vary + 29) % 29
        { prompt: "A drop allows ${limit.to_str()} downloads and ${used.to_str()} get commands succeed. How many downloads are left?", answer: limit - used, step: "take the successful downloads away from the limit" }
    } else if round == 4 {
        kib = 16 * (8 + (vary + 31) % 48)
        { prompt: "You run: drop vault.bin ${kib.to_str()}KiB 1h 3. How many bytes does the drop hold?", answer: size_of("${kib.to_str()}KiB"), step: "multiply the KiB count by the 1,024 bytes in each KiB" }
    } else {
        kb = 16 * (8 + (vary + 43) % 48)
        { prompt: "How many more bytes are in 1MiB than in ${kb.to_str()}KB?", answer: size_of("1MiB") - size_of("${kb.to_str()}KB"), step: "turn both sizes into bytes (1MiB is 1,048,576; KB counts 1,000 each), then subtract" }
    }
}

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.seed, model.challenge_set, model.challenge_round)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${low.to_str()} and ${high.to_str()}; first step: ${question.step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You reached the ${challenge_goal.to_str()}-point goal!" } else { "LOSE - round 5 finished below the ${challenge_goal.to_str()}-point goal." }

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_round == 0 {
        [
            "Ticket Rush set ${model.challenge_set.to_str()} forfeited - banked ${model.challenge_banked.to_str()} points kept.",
            "Type next to start a harder set, challenge to restart fresh, or use the drop and get tool commands.",
        ]
    } else if model.challenge_active {
        question = challenge_question(model.seed, model.challenge_set, model.challenge_round)
        base = [
            "Ticket Rush set ${model.challenge_set.to_str()} - round ${model.challenge_round.to_str()}/5 - goal ${challenge_goal.to_str()}",
            question.prompt,
            "Answer with answer <n> (or just <n>). Score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Tries left: ${model.challenge_tries.to_str()} | Streak: ${model.challenge_streak.to_str()}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${(challenge_goal - model.challenge_score).to_str()} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${model.challenge_score.to_str()} | Banked: ${model.challenge_banked.to_str()} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank ${model.challenge_score.to_str()} points and start a harder set, or challenge to restart.",
        ]
    }
}

start_challenge : Model, List(Str) -> Model
start_challenge = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter challenge on its own.")
    } else if model.challenge_active {
        show(model, challenge_lines(model), "Ticket Rush is already in round ${model.challenge_round.to_str()}/5 with score ${model.challenge_score.to_str()} - progress kept, not restarted. Answer, hint, or quit to forfeit this set.")
    } else {
        next = { ..model, challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False }
        show(next, challenge_lines(next), "Challenge started! Reach ${challenge_goal.to_str()} points in 5 rounds. Round 1/5 is below; answer with answer <n>.")
    }
}

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    streak_text = if streak >= 3 { " Streak x${streak.to_str()}!" } else { "" }
    if model.challenge_round < 5 {
        next = { ..model, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False }
        show(next, challenge_lines(next), "Correct! +${points.to_str()} points (score ${score.to_str()}).${streak_text} Round ${(model.challenge_round + 1).to_str()}/5 is below.")
    } else {
        next = { ..model, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak }
        show(next, challenge_lines(next), "Correct! +${points.to_str()} points.${streak_text} ${finish_banner(score)} Final score ${score.to_str()}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set, or again.")
    }
}

wrong_answer : Model, U64 -> Model
wrong_answer = |model, guess| {
    tries = model.challenge_tries - 1
    answer = challenge_question(model.seed, model.challenge_set, model.challenge_round).answer
    direction = if guess < answer { "too low" } else { "too high" }
    if tries > 0 {
        next = { ..model, challenge_tries: tries }
        message = if tries == 1 { "Wrong - ${direction}. DANGER: last try! One try left in round ${model.challenge_round.to_str()}/5." } else { "Wrong - ${direction}. ${tries.to_str()} tries left in round ${model.challenge_round.to_str()}/5." }
        show(next, challenge_lines(next), message)
    } else if model.challenge_round < 5 {
        next = { ..model, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False }
        show(next, challenge_lines(next), "Wrong - ${direction}. Out of tries - the answer was ${answer.to_str()}. Round ${(model.challenge_round + 1).to_str()}/5 is below.")
    } else {
        next = { ..model, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0 }
        show(next, challenge_lines(next), "Wrong - ${direction}. Out of tries - the answer was ${answer.to_str()}. ${finish_banner(model.challenge_score)} Final score ${model.challenge_score.to_str()}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set, or again.")
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    parsed = parse_u64(Commands.arg(words, 1))
    if !model.challenge_active {
        Commands.fail(model, "No challenge round is active. Type challenge to start.")
    } else if List.len(words) != 2 or !parsed.ok {
        { ..model, lines: challenge_lines(model), ok: Bool.False, message: "Answer with a whole number, like answer 64000. No try used." }
    } else if parsed.value == challenge_question(model.seed, model.challenge_set, model.challenge_round).answer {
        correct_answer(model)
    } else {
        wrong_answer(model, parsed.value)
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter hint on its own.")
    } else if !model.challenge_active {
        Commands.fail(model, "No hint available - no challenge round is active. Type challenge to start.")
    } else if model.challenge_hint_used {
        show(model, challenge_lines(model), "Hint already used this round: ${challenge_hint_text(model)}")
    } else {
        score = model.challenge_score - 25
        next = { ..model, challenge_score: score, challenge_hint_used: Bool.True }
        show(next, challenge_lines(next), "Hint (-25 points, score ${score.to_str()}): ${challenge_hint_text(model)}")
    }
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter next on its own.")
    } else if model.challenge_active {
        { ..model, lines: challenge_lines(model), ok: Bool.False, message: "Finish this set first - round ${model.challenge_round.to_str()}/5 is still in play, or quit to forfeit it." }
    } else if model.challenge_set == 0 {
        Commands.fail(model, "No finished challenge to bank. Type challenge to start.")
    } else if model.challenge_set >= 1000 {
        { ..model, lines: challenge_lines(model), ok: Bool.False, message: "Set 1000 is the last Ticket Rush set. Type challenge to restart fresh." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        next = { ..model, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False }
        show(next, challenge_lines(next), "Banked ${model.challenge_score.to_str()} points (banked total ${banked.to_str()}). Harder set ${set.to_str()}: round 1/5, goal ${challenge_goal.to_str()}.")
    }
}

handle_again : Model, List(Str) -> Model
handle_again = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter again on its own.")
    } else if model.challenge_active {
        show(model, challenge_lines(model), "Ticket Rush is already in round ${model.challenge_round.to_str()}/5 with score ${model.challenge_score.to_str()} - progress kept. Answer, hint, or quit to forfeit this set.")
    } else if model.challenge_set > 0 {
        handle_next(model, words)
    } else {
        start_challenge(model, ["challenge"])
    }
}

## Forfeiting ends the current set without touching drops or banked
## points, so pausing the tool mid-round is never a dead end. The
## forfeited state is round 0 in the snapshot row; next then starts
## the following set banking the forfeited 0.
handle_quit : Model, List(Str) -> Model
handle_quit = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter quit on its own.")
    } else if !model.challenge_active {
        Commands.fail(model, "No challenge round is active to quit. Type challenge to start.")
    } else {
        next = { ..model, challenge_active: Bool.False, challenge_round: 0, challenge_score: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False }
        show(next, challenge_lines(next), "Ticket Rush set ${model.challenge_set.to_str()} forfeited; banked ${model.challenge_banked.to_str()} points kept and tool commands work again. Type next for a harder set or challenge to restart fresh.")
    }
}

## A bare number during a challenge is an answer; anything else unknown
## keeps the old help failure, with the drops and lines untouched.
apply_unknown : Model, List(Str) -> Model
apply_unknown = |model, words| {
    parsed = parse_u64(Commands.arg(words, 0))
    if model.challenge_active and List.len(words) == 1 and parsed.ok {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else {
        Commands.fail(model, help)
    }
}

digit_u64 : U8 -> U64
digit_u64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_u64 : Str -> { value : U64, ok : Bool }
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_u64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64_digits : List(U8) -> { value : I64, ok : Bool }
parse_i64_digits = |bytes| {
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64 : Str -> { value : I64, ok : Bool }
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        parsed = parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
        { value: 0 - parsed.value, ok: parsed.ok }
    } else {
        parse_i64_digits(Str.to_utf8(text))
    }
}

## The additive snapshot row written by legacy_snapshot once a challenge
## has started. Legacy snapshots have no such row and restore idle; the
## exact re-serialisation check in restore_legacy rejects any
## non-canonical or duplicated row, and the score/banked bounds below
## reject rows no real run could have produced. Round 0 is a quit.
restore_challenge_row : Model, List(Str) -> Try(Model, [BadSnapshot])
restore_challenge_row = |model, words| {
    set = parse_u64(Commands.arg(words, 1))
    round = parse_u64(Commands.arg(words, 2))
    score = parse_i64(Commands.arg(words, 3))
    banked = parse_i64(Commands.arg(words, 4))
    tries = parse_u64(Commands.arg(words, 5))
    streak = parse_u64(Commands.arg(words, 6))
    hint_used = Commands.arg(words, 7)
    active = Commands.arg(words, 8)
    completed = if active == "1" and round.value >= 1 { round.value - 1 } else if round.value == 5 { 5 } else { 0 }
    hint_cost : I64
    hint_cost = if hint_used == "1" and (active == "1" or round.value == 5) { 25 } else { 0 }
    set_capped = if set.value >= 1 and set.value <= 1000 { set.value } else { 1 }
    streak_bound = if round.value >= 1 { round.value - 1 } else { 0 }
    shape = (active == "1" and round.value >= 1 and round.value <= 5 and tries.value >= 1 and tries.value <= 3 and streak.value <= streak_bound)
        or (active == "0" and round.value == 5 and ((tries.value == 0 and streak.value == 0) or (tries.value >= 1 and tries.value <= 3 and streak.value >= 1 and streak.value <= 5)))
        or (active == "0" and round.value == 0 and score.value == 0 and tries.value == 3 and streak.value == 0 and hint_used == "0")
    valid = List.len(words) == 9 and set.ok and round.ok and score.ok and banked.ok and tries.ok and streak.ok
        and set.value >= 1 and set.value <= 1000 and round.value <= 5 and tries.value <= 3 and streak.value <= 5
        and (hint_used == "0" or hint_used == "1") and (active == "0" or active == "1") and shape
        and score.value % 5 == 0 and banked.value % 5 == 0
        and score.value >= 0 - 25 * completed.to_i64_wrap() - hint_cost
        and score.value <= max_completed_score(completed) - hint_cost
        and banked.value >= 0 - 125 * (set_capped - 1).to_i64_wrap()
        and banked.value <= 600 * (set_capped - 1).to_i64_wrap()
    if valid {
        Ok({ ..model, challenge_active: active == "1", challenge_set: set.value, challenge_round: round.value, challenge_score: score.value, challenge_banked: banked.value, challenge_tries: tries.value, challenge_streak: streak.value, challenge_hint_used: hint_used == "1" })
    } else {
        Err(BadSnapshot)
    }
}

## Best score after that many finished rounds: 100, then the streak
## bonus grows it to 110/120/130/140. A snapshot claiming more (or a
## banked total no finished sets could have produced) is forged.
max_completed_score : U64 -> I64
max_completed_score = |completed| match completed {
    0 => 0
    1 => 100
    2 => 210
    3 => 330
    4 => 460
    _ => 600
}


## ---- Records, Graph Plan & Exact id.backup/v2 NodeBackupManifest ------------

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else { List.len(model.drops) }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else {
        List.map(model.drops, drop_command)
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if List.is_empty(model.drops) and List.is_empty(model.presets) and List.is_empty(model.bundle) and List.is_empty(model.ws_history) {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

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

sanitize_segment : Str -> Str
sanitize_segment = |raw| {
    cleaned = List.map(Str.to_utf8(raw), |b| if is_name_byte(b) { b } else { 95.U8 })
    if List.is_empty(cleaned) or cleaned == [46] or has_dotdot(cleaned, 0, Bool.False) { "drop.bin" } else { Str.from_utf8_lossy(cleaned) }
}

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
    drop_entries = List.map_with_index(model.drops, |item, i| {
        safe = sanitize_segment(item.name)
        {
            name: "instances/${app_id}/drops/d${(i + 1).to_str()}-${safe}",
            media_type: if item.fixture { "application/octet-stream" } else { "text/plain" },
            length: item.size,
            blake3: item.digest,
            kind: "instance_artifact",
        }
    })
    entries = List.fold(List.prepend(drop_entries, ws_entry), [], insert_backup_entry)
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
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(List.concat([button_row, hud_line(model)], model.lines))},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))},\"backup_manifest\":${backup_manifest_str(model)}}"
}

## ---- Dual-Mode Snapshot / Restore -------------------------------------------

legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    drops = List.map(model.drops, |item| {
        common = "${item.created.to_str()} ${item.ttl.to_str()} ${item.limit.to_str()} ${item.downloads.to_str()} ${flag(item.revoked)} ${item.digest}"
        if item.fixture { "drop ${item.name} ${item.size.to_str()} ${common}" } else { "text ${item.name} ${common} ${item.text}" }
    })
    view_lines = List.map(model.lines, |line| "line ${line}")
    head = if model.seed == 0 { ["file-drop-share 1", "clock ${model.clock.to_str()}"] } else { ["file-drop-share 1", "clock ${model.clock.to_str()}", "seed ${model.seed.to_str()}"] }
    challenge_rows = if model.challenge_set == 0 { [] } else { ["challenge ${model.challenge_set.to_str()} ${model.challenge_round.to_str()} ${model.challenge_score.to_str()} ${model.challenge_banked.to_str()} ${model.challenge_tries.to_str()} ${model.challenge_streak.to_str()} ${flag(model.challenge_hint_used)} ${flag(model.challenge_active)}"] }
    tail = List.concat(List.concat(["ok ${flag(model.ok)}", "message ${model.message}"], view_lines), challenge_rows)
    Str.join_with(List.concat(List.concat(head, drops), tail), "\n")
}

snapshot : Model -> Str
snapshot = |model| {
    if !has_workspace_state(model) {
        legacy_snapshot(model)
    } else {
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"legacy\":${Line.json_quote(legacy_snapshot(model))},\"bundle\":${json_str_list(model.bundle)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)}}"
    }
}

flag : Bool -> Str
flag = |b| if b { "1" } else { "0" }

json_str : RocJson, Str -> Str
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) { Ok(s) => s, Err(_) => "" }
    Err(_) => ""
}

json_bool : RocJson, Str -> Bool
json_bool = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.False }
    Err(_) => Bool.False
}

json_u64 : RocJson, Str -> U64
json_u64 = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) if n <= 999999999999999999 => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

json_array : RocJson, Str -> List(RocJson)
json_array = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) { Ok(items) => items, Err(_) => [] }
    Err(_) => []
}

restore_legacy : Str -> Try(Model, [BadSnapshot])
restore_legacy = |text| {
    rows = Str.split_on(text, "\n")
    if Str.count_utf8_bytes(text) > 65536 or List.first(rows) != Ok("file-drop-share 1") {
        Err(BadSnapshot)
    } else {
        parsed = List.fold(List.drop_first(rows, 1), Ok({ ..init(0), lines: [] }), |acc, row| match acc {
            Ok(model) => restore_row(model, row)
            Err(e) => Err(e)
        })
        match parsed {
            Ok(model) if legacy_snapshot(model) == text => Ok(model)
            _ => Err(BadSnapshot)
        }
    }
}

restore_json : Str -> Model
restore_json = |text| match RocJson.decode_bounded(text, 65536) {
    Err(_) => init(0)
    Ok(doc) => {
        if json_str(doc, "schema") != "id.workspace/v1" or json_str(doc, "app_id") != app_id {
            init(0)
        } else {
            match restore_legacy(json_str(doc, "legacy")) {
                Err(_) => init(0)
                Ok(base) => {
                    pinned = json_bool(doc, "pinned")
                    ws_rev = json_u64(doc, "ws_rev")
                    bundle = List.fold(List.take_first(json_array(doc, "bundle"), max_bundle), [], |acc, item| match RocJson.as_string(item) {
                        Ok(ticket) => match find(base, ticket) {
                            Ok(_) if !List.any(acc, |t| t == ticket) => List.append(acc, ticket)
                            _ => acc
                        }
                        Err(_) => acc
                    })
                    presets = List.fold(List.take_first(json_array(doc, "presets"), max_presets), [], |acc, item| {
                        pname = json_str(item, "name")
                        pcmd = json_str(item, "command")
                        if is_valid_name(pname) and is_preset_command(pcmd) and Str.count_utf8_bytes(pcmd) <= max_command_bytes and !List.any(acc, |p| p.name == pname) {
                            List.append(acc, { name: pname, command: pcmd })
                        } else {
                            acc
                        }
                    })
                    ws_history = List.fold(List.take_first(json_array(doc, "history"), max_history), [], |acc, item| match RocJson.as_string(item) {
                        Ok(s) if s != "" and Str.count_utf8_bytes(s) <= max_command_bytes => List.append(acc, s)
                        _ => acc
                    })
                    { ..base, bundle, presets, pinned, ws_rev, ws_history }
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
    } else {
        match restore_legacy(text) {
            Ok(model) => model
            Err(_) => init(0)
        }
    }
}

restore_row : Model, Str -> Try(Model, [BadSnapshot])
restore_row = |model, row| {
    words = Str.split_on(row, " ")
    rest = Str.join_with(List.drop_first(words, 1), " ")
    match Commands.arg(words, 0) {
        "clock" => match U64.from_str(rest) {
            Ok(n) if n <= max_clock => Ok({ ..model, clock: n })
            _ => Err(BadSnapshot)
        }
        "seed" => match U64.from_str(rest) {
            Ok(n) if n < 1000000 => Ok({ ..model, seed: n })
            _ => Err(BadSnapshot)
        }
        "drop" => restore_drop(model, Commands.arg(words, 1), Commands.arg(words, 2), List.drop_first(words, 3), "")
        "text" => restore_drop(model, Commands.arg(words, 1), "0", List.take_first(List.drop_first(words, 2), 6), Str.join_with(List.drop_first(words, 8), " "))
        "ok" => Ok({ ..model, ok: rest == "1" })
        "message" => Ok({ ..model, message: rest })
        "line" => Ok({ ..model, lines: List.append(model.lines, rest) })
        "challenge" => restore_challenge_row(model, words)
        _ => Err(BadSnapshot)
    }
}

restore_drop : Model, Str, Str, List(Str), Str -> Try(Model, [BadSnapshot])
restore_drop = |model, name, size_text, fields, text| {
    fixture = text == ""
    values = List.map(List.take_first(fields, 4), |f| U64.from_str(f) ?? (max_clock + 1))
    created = List.get(values, 0) ?? (max_clock + 1)
    ttl = List.get(values, 1) ?? 0
    limit = List.get(values, 2) ?? 0
    downloads = List.get(values, 3) ?? max_clock
    size = if fixture { U64.from_str(size_text) ?? (max_size + 1) } else { Str.count_utf8_bytes(text) }
    digest = Commands.arg(fields, 5)
    sane = List.len(fields) == 6 and created <= model.clock and ttl >= 60 and ttl <= 604800 and limit >= 1 and limit <= 100 and downloads <= limit and size <= max_size
    if !sane or !is_safe_drop_name(name) or List.len(model.drops) >= max_drops or content_digest(fixture, size, text) != digest {
        Err(BadSnapshot)
    } else {
        item = { name, size, fixture, text, digest, created, ttl, limit, downloads, revoked: Commands.arg(fields, 4) == "1" }
        Ok({ ..model, drops: List.append(model.drops, item) })
    }
}

## ---- Existing Oracles (All Preserved 100%) ----------------------------------

golden = "5e82c663d164c54e4fcdfcd70e3ca464662228bdbad45cce2e0c2bff999064ef"

expect {
    dropped = example(init(0))
    lines(dropped) == ["Ticket d1-5e82c663 for report.bin, 1,000,000 bytes", "BLAKE3 ${golden}", "Open for 1h, 3 downloads allowed"]
}

expect {
    one = update(example(init(0)), 1, "get d1-5e82c663")
    two = update(one, 1, "get d1-5e82c663 ${golden}")
    restored = restore(snapshot(two))
    third = update(restored, 1, "get d1-5e82c663")
    fourth = update(third, 1, "get d1-5e82c663")
    lines(two) == ["Downloaded report.bin, 1,000,000 bytes, with ticket d1-5e82c663", "BLAKE3 verified ${golden}", "2 of 3 downloads used, 1 left, open for 1h more"]
    and restored == two
    and lines(third) == ["Downloaded report.bin, 1,000,000 bytes, with ticket d1-5e82c663", "BLAKE3 verified ${golden}", "3 of 3 downloads used; the drop is now closed"]
    and !fourth.ok
    and fourth.message == "Ticket d1-5e82c663 has used all 3 downloads, so it is refused."
    and lines(fourth) == lines(third)
}

small : Model
small = update(init(0), 1, "drop report.bin 4KiB")

vector_4096 = "015094013f57a5277b59d8475c0501042c0b642e531b0a1c8f58d2163229e969"

expect lines(small) == ["Ticket d1-01509401 for report.bin, 4,096 bytes", "BLAKE3 ${vector_4096}", "Open for 1h, 3 downloads allowed"]

expect {
    dropped = small
    almost = update(dropped, 1, "wait 59m")
    late = update(update(almost, 1, "wait 1m"), 1, "get d1-01509401")
    lines(update(almost, 1, "get d1-01509401")) == ["Downloaded report.bin, 4,096 bytes, with ticket d1-01509401", "BLAKE3 verified ${vector_4096}", "1 of 3 downloads used, 2 left, open for 1m more"]
    and late.message == "Ticket d1-01509401 expired 1h after it was dropped, so it is refused."
}

expect {
    empty = update(init(0), 1, "drop empty.txt 0 10m 1")
    lines(empty) == ["Ticket d1-af1349b9 for empty.txt, 0 bytes", "BLAKE3 af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262", "Open for 10m, 1 download allowed"]
}

expect lines(update(init(0), 1, "text note.txt abc")) == ["Ticket d1-6437b3ac for note.txt, 3 bytes", "BLAKE3 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85", "Open for 1h, 3 downloads allowed"]

expect {
    dropped = small
    bad = [
        "drop big.bin 2MB",
        "drop big.bin 1048577",
        "drop a.bin 1MB 30s",
        "drop a.bin 1MB 8d",
        "drop a.bin 1MB 1h 0",
        "drop a.bin 1MB 1h 101",
        "drop a.bin 1.5MB",
        "drop a.bin",
        "get d1-00000000",
        "get d2-5e82c663",
        "get 1",
        "get d1-01509401 af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
        "revoke d9-5e82c663",
        "wait 366d",
        "wait soon",
        "",
        "fly",
    ]
    List.all(bad, |command| {
        after = update(dropped, 1, command)
        !after.ok and after.drops == dropped.drops and lines(after) == lines(dropped)
    })
}

expect {
    revoked = update(small, 1, "revoke d1-01509401")
    lines(revoked) == ["d1-01509401 report.bin: revoked"]
    and update(revoked, 1, "get d1-01509401").message == "Ticket d1-01509401 was revoked, so it is refused."
}

expect {
    shown = update(small, 1, "qr d1-01509401")
    List.last(lines(shown)) == Ok("id://drop/d1-01509401?blake3=${vector_4096}") and List.len(lines(shown)) > 20
}

expect {
    saved = snapshot(update(init(0), 1, "text note.txt abc"))
    restore(Str.join_with(Str.split_on(saved, " abc\n"), " abd\n")) == init(0)
    and restore(saved) == update(init(0), 1, "text note.txt abc")
}

## ---- Hardened M4 Oracles ----------------------------------------------------

expect {
    m1 = update(small, 1, "text note.txt hello backup bundle")
    m2 = update(m1, 1, "bundle-add d1-01509401")
    m3 = update(m2, 1, "save latest")
    m4 = update(m3, 1, "pin")
    rec = records(m4)
    snap = snapshot(m4)
    restored = restore(snap)
    m2.ok
    and List.len(m4.bundle) == 1
    and Str.starts_with(snap, "{")
    and restored == m4
    and Str.contains(rec, "\"schema\":\"id.backup/v2\"")
    and Str.contains(rec, "\"manifest_digest\":\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and Str.contains(records(small), "\"persistence_hint\":\"auto_saved\"")
    and restore("{broken") == init(0)
}

# Regression (Challenge 3): path-traversal filenames and preset names are rejected upfront.
expect {
    bad_cmds = ["drop . 100", "drop .. 100", "drop ../etc/passwd 100", "drop a/b 100", "drop a\\b 100", "text .. secret", "text a/b secret", "save .", "save .."]
    List.all(bad_cmds, |cmd| !update(small, 1, cmd).ok)
}

# Regression (Challenge 3 / M5): restore rejects traversal drop names in both legacy and id.workspace/v1 snapshots.
expect {
    bad_names = ["../etc/passwd", ".", "..", "a/b", "a\\b", "a..b"]
    List.all(bad_names, |bad| {
        legacy = "file-drop-share 1\nclock 0\ndrop ${bad} 0 0 3600 3 0 0 af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262\nok 1\nmessage ok"
        wrapped = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"file-drop-share\",\"legacy\":${Line.json_quote(legacy)},\"bundle\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}"
        restore(legacy) == init(0) and restore(wrapped) == init(0)
    })
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    snap = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"file-drop-share\",\"legacy\":${Line.json_quote(legacy_snapshot(init(0)))},\"bundle\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}"
    m = restore(snap)
    after = update(m, 1, "pin")
    m.ws_rev == 0
    and after.ok
    and after.pinned
    and after.ws_rev == 1
    and bump_ws({ ..m, ws_rev: 18446744073709551615 }, "pin").ws_rev == 18446744073709551615
}

## ---- Ticket Rush Oracles ----------------------------------------------------

## Declared button row and goal/score/round HUD are in the view, the
## stdio view and the records; help names the arcade commands.
expect Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
    and Str.count_utf8_bytes(button_row) <= 78
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
    and Str.contains(records(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
    and Str.contains(update(init(0), 1, "help").message, "Ticket Rush")
    and Str.contains(update(init(0), 1, "help").message, "answer <n>")

## Set 1 answers from the tool's own parsers (64KB, 4KiB, 2h-90m in
## minutes, 9-4 downloads, 1MiB-1MB), all first-try, so scoring is
## 100+110+120+130+140 with the streak bonus = 600, WIN, grade S; next
## banks the 600 and starts the harder set 2, whose first answer is
## 64KiB in bytes.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "answer 4096")
    c4 = update(c3, 1, "answer 30")
    c5 = update(c4, 1, "answer 5")
    c6 = update(c5, 1, "answer 48576")
    n1 = update(c6, 1, "next")
    n2 = update(n1, 1, "answer 65536")
    c1.challenge_active and c1.challenge_round == 1
        and c2.challenge_score == 100 and c3.challenge_score == 210
        and c4.challenge_score == 330 and c5.challenge_score == 460
        and c6.challenge_score == 600 and !c6.challenge_active
        and List.any(lines(c6), |l| Str.contains(l, "WIN"))
        and List.any(lines(c6), |l| Str.contains(l, "Grade: S"))
        and Str.contains(c6.message, "WIN")
        and restore(snapshot(c6)) == c6
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
        and n1.challenge_score == 0 and n1.challenge_banked == 600
        and n2.challenge_score == 100 and n2.challenge_round == 2
}

## Second-try scores 60, third-try scores 30 plus the 10-point streak
## bonus, wrong answers say too low/high, and the last try raises DANGER
## in both the message and the lines. A bare number also answers, and a
## non-number answer uses no try.
expect {
    c1 = update(init(0), 1, "challenge")
    bad = update(c1, 1, "answer soon")
    w1 = update(c1, 1, "answer 1")
    a1 = update(w1, 1, "64000")
    w2 = update(a1, 1, "answer 999999")
    w3 = update(w2, 1, "answer 1")
    a2 = update(w3, 1, "answer 4096")
    bad.challenge_tries == 3 and bad.challenge_score == 0
        and w1.challenge_tries == 2 and Str.contains(w1.message, "too low")
        and a1.challenge_score == 60 and a1.challenge_streak == 1
        and Str.contains(w2.message, "too high")
        and w3.challenge_tries == 1
        and List.any(lines(w3), |l| Str.contains(l, "DANGER"))
        and Str.contains(w3.message, "DANGER")
        and a2.challenge_score == 100 and a2.challenge_round == 3
}

## Hint costs 25 once per round (even from zero), gives a range and a
## first step rather than the answer, and uses no try.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "hint")
    a1 = update(h2, 1, "answer 64000")
    h1.challenge_score == -25 and h1.challenge_hint_used and h1.challenge_tries == 3
        and Str.contains(h1.message, "between 42665 and 85335")
        and List.any(lines(h1), |l| Str.contains(l, "Hint:"))
        and h2.challenge_score == -25
        and a1.challenge_score == 75 and a1.challenge_round == 2
        and !update(init(0), 1, "hint").ok
}

## Losing every round (3 wrong answers each) shows the final-round
## DANGER, ends below the goal after round 5 with the LOSE banner and
## grade D, and next still banks the score and starts set 2. Next
## before any challenge fails; next mid-set does not advance.
expect {
    c1 = update(init(0), 1, "challenge")
    mid = update(c1, 1, "next")
    w12 = List.fold(["answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"], c1, |m, cmd| update(m, 1, cmd))
    w15 = List.fold(["answer 1", "answer 1", "answer 1"], w12, |m, cmd| update(m, 1, cmd))
    n1 = update(w15, 1, "next")
    mid.challenge_active and mid.challenge_round == 1
        and !update(init(0), 1, "next").ok
        and w12.challenge_round == 5 and w12.challenge_score == 0
        and List.any(lines(w12), |l| Str.contains(l, "DANGER: final round"))
        and !w15.challenge_active and w15.challenge_round == 5 and w15.challenge_score == 0
        and List.any(lines(w15), |l| Str.contains(l, "LOSE"))
        and List.any(lines(w15), |l| Str.contains(l, "Grade: D"))
        and restore(snapshot(w15)) == w15
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

## A mid-challenge snapshot carries the additive challenge row and
## round-trips exactly, including inside the workspace JSON snapshot;
## legacy snapshots have no challenge row and restore unchanged and idle.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    Str.contains(snapshot(c4), "\nchallenge 1 2 75 0 2 1 1 1")
        and restore(snapshot(c4)) == c4
        and Str.starts_with(snapshot(pinned), "{")
        and restore(snapshot(pinned)) == pinned
        and !Str.contains(snapshot(small), "\nchallenge ")
        and restore(snapshot(small)) == small
        and restore(snapshot(small)).challenge_set == 0
        and restore("file-drop-share 1\nclock 0\nok 1\nmessage ok") == { ..init(0), message: "ok" }
        and restore("file-drop-share 1\nclock 0\nok 1\nmessage ok\nchallenge 1 9 0 0 3 0 0 1") == init(0)
}

## Tool commands are paused during a challenge so they cannot reveal
## the answer (drop would print the byte count round 1 asks about),
## and the pause changes nothing but the message. Quit forfeits the
## set, keeps drops and banked points, and unpauses the tool; again
## banks a finished set like next, challenge/again mid-round keep
## progress instead of wiping it, and reset clears the challenge.
expect {
    c1 = update(init(0), 1, "challenge")
    blocked = update(c1, 1, "drop vault.bin 64KB 1h 3")
    blocked_wait = update(c1, 1, "wait 90m")
    a1 = update(blocked, 1, "answer 64000")
    restarted = update(a1, 1, "challenge")
    again_mid = update(a1, 1, "again")
    quit = update(a1, 1, "quit")
    dropped = update(quit, 1, "drop report.bin 4KiB")
    won = List.fold(["answer 64000", "answer 4096", "answer 30", "answer 5", "answer 48576"], update(init(0), 1, "challenge"), |m, cmd| update(m, 1, cmd))
    again = update(won, 1, "again")
    !blocked.ok and List.is_empty(blocked.drops) and blocked.challenge_active and blocked.challenge_round == 1 and blocked.challenge_score == 0
        and !blocked_wait.ok and blocked_wait.clock == 0
        and a1.challenge_score == 100 and a1.challenge_round == 2
        and restarted.challenge_score == 100 and restarted.challenge_round == 2
        and again_mid.challenge_score == 100 and again_mid.challenge_round == 2
        and !quit.challenge_active and quit.challenge_round == 0 and quit.challenge_score == 0
        and restore(snapshot(quit)) == quit
        and dropped.ok and List.len(dropped.drops) == 1
        and again.challenge_active and again.challenge_set == 2 and again.challenge_banked == 600
        and update(a1, 1, "reset") == init(0)
        and !update(init(0), 1, "challenge now").ok
        and !update(init(0), 1, "answer 64000").ok
        and !update(init(0), 1, "quit").ok
}

## The declared capitalised buttons work verbatim, and only the
## command word is case-folded. Example is paused mid-round like every
## other tool command; Help still answers and Reset still clears.
expect {
    c1 = update(init(0), 1, "Challenge")
    h1 = update(c1, 1, "Hint")
    a1 = update(h1, 1, "ANSWER 64000")
    n1 = update(a1, 1, "Next")
    e1 = update(a1, 1, "Example")
    help_shown = update(a1, 1, "Help")
    ex = update(init(0), 1, "Example")
    c1.challenge_active and c1.challenge_round == 1
        and h1.challenge_score == -25
        and a1.challenge_score == 75 and a1.challenge_round == 2
        and !n1.ok and n1.challenge_round == 2 and n1.challenge_score == 75
        and !e1.ok and List.is_empty(e1.drops) and e1.challenge_round == 2
        and help_shown.ok and Str.contains(help_shown.message, "Ticket Rush")
        and update(a1, 1, "Reset") == init(0)
        and ex.ok and List.len(ex.drops) == 1
        and !update(c1, 1, "answer soon").ok
        and update(c1, 1, "answer soon").challenge_tries == 3
}

## A nonzero seed generates different numbers (seed 1 set 1 asks
## 512KiB, 3d-18h, 91-22 downloads, 656KiB, 1MiB-848KB), the seed
## round-trips in the snapshot, and both a win and a loss work there.
## Set 4 no longer repeats set 3: it asks 672KiB first.
expect {
    won = List.fold(["answer 524288", "answer 54", "answer 69", "answer 671744", "answer 200576"], update(init(1), 1, "challenge"), |m, cmd| update(m, 1, cmd))
    lost = List.fold(["answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"], update(init(1), 1, "challenge"), |m, cmd| update(m, 1, cmd))
    set4 = restore("file-drop-share 1\nclock 0\nok 1\nmessage ok\nchallenge 4 1 0 0 3 0 0 1")
    won.challenge_score == 600 and !won.challenge_active
        and List.any(lines(won), |l| Str.contains(l, "WIN"))
        and restore(snapshot(won)) == won
        and Str.contains(snapshot(init(1)), "\nseed 1")
        and restore(snapshot(init(1))) == init(1)
        and !lost.challenge_active and lost.challenge_score == 0
        and List.any(lines(lost), |l| Str.contains(l, "LOSE"))
        and restore(snapshot(lost)) == lost
        and List.any(challenge_lines(set4), |l| Str.contains(l, "672KiB"))
        and update(set4, 1, "answer 688128").challenge_score == 100
}

## Forged challenge rows are refused whole: an inflated score or
## banked total, a score no finished rounds could have produced, an
## impossible streak/tries shape, and a quit row carrying a score.
## A restored preset that is not a drop/text command is dropped, so
## load can never replay answer/challenge/reset from a workspace.
expect {
    forged = [
        "challenge 1 5 999999 0 3 4 0 1",
        "challenge 1 1 0 600 3 0 0 1",
        "challenge 1 2 140 0 3 1 0 1",
        "challenge 1 5 0 0 0 3 0 0",
        "challenge 1 0 100 0 3 0 0 0",
        "challenge 1001 1 0 600000 3 0 0 1",
    ]
    wrapped = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"file-drop-share\",\"legacy\":${Line.json_quote(legacy_snapshot(init(0)))},\"bundle\":[],\"pinned\":false,\"ws_rev\":1,\"presets\":[{\"name\":\"evil\",\"command\":\"answer 64000\"}],\"history\":[]}"
    List.all(forged, |row| restore("file-drop-share 1\nclock 0\nok 1\nmessage ok\n${row}") == init(0))
        and List.is_empty(restore(wrapped).presets)
        and restore("file-drop-share 1\nclock 0\nok 1\nmessage ok\nchallenge 2 0 0 600 3 0 0 0").challenge_banked == 600
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    Str.contains(snapshot(c4), "\nchallenge 1 2 75 0 2 1 1 1")
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    restore(snapshot(c4)) == c4
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    Str.starts_with(snapshot(pinned), "{") and restore(snapshot(pinned)) == pinned
}

expect {
    small = update(init(0), 1, "drop report.bin 4KiB")
    !Str.contains(snapshot(small), "\nchallenge ") and restore(snapshot(small)) == small and restore(snapshot(small)).challenge_set == 0
}

expect restore("file-drop-share 1\nclock 0\nok 1\nmessage ok") == { ..init(0), message: "ok" }
expect restore("file-drop-share 1\nclock 0\nok 1\nmessage ok\nchallenge 1 9 0 0 3 0 0 1") == init(0)

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    r = restore(snapshot(pinned))
    r.pinned and r.ws_rev == pinned.ws_rev and r.ws_history == pinned.ws_history
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    r = restore(snapshot(pinned))
    r.message == pinned.message and r.lines == pinned.lines and r.ok == pinned.ok
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    r = restore(snapshot(pinned))
    r.challenge_set == pinned.challenge_set and r.challenge_round == pinned.challenge_round and r.challenge_score == pinned.challenge_score and r.challenge_banked == pinned.challenge_banked and r.challenge_tries == pinned.challenge_tries and r.challenge_streak == pinned.challenge_streak and r.challenge_hint_used == pinned.challenge_hint_used and r.challenge_active == pinned.challenge_active
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    r = restore(snapshot(pinned))
    r.drops == pinned.drops and r.clock == pinned.clock and r.seed == pinned.seed and r.bundle == pinned.bundle and r.presets == pinned.presets
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    match restore_legacy(legacy_snapshot(pinned)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    restore(snapshot(pinned)).pinned
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    restore(snapshot(pinned)).ws_rev == pinned.ws_rev
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    restore(snapshot(pinned)).ws_history == pinned.ws_history
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    pinned.ws_history == ["pin"] and pinned.ws_rev == 1
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    pinned.pinned
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    Str.contains(snapshot(pinned), "\"pinned\":true")
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    pinned.ws_history == ["pin"]
}

expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 64000")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 1")
    pinned = update(c4, 1, "pin")
    pinned.ws_rev == 1
}
