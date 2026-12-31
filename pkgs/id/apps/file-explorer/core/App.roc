import primitives.Primitives
import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText
import primitives.OptionalCap

## File Explorer — Composable two-pane `id-layout` explorer over the ID store
## and capability-gated (`client.file.read`) scoped local filesystem.
##
## Features:
## - Two-pane layout via `Layout.preset_side_panel` + `Layout.collect_slots`.
## - ID store items with 64-hex BLAKE3 digests, tags, MIME types, sizes, and
##   suggested viewers only. Both stores are fixtures.
## - Scoped local filesystem disabled by default (`local_granted = false`),
##   exposing zero local files and refusing reads with `missing_file_read_grant`
##   until `grant client.file.read` is issued.
## - Strict path traversal defense rejecting `../`, `..`, `%2e%2e`, `%2E%2E`,
##   leading `/`, `\`, and `escape-link` with `path_traversal_refused` and zero
##   leaked bytes.
## - Deterministic 6-round arcade challenge (`play`/`challenge`) over the
##   seeded store metadata and traversal refusal; see the challenge section
##   below. Hints and abandoning a run accrue escalating debt that survives
##   restart/quit/reset/snapshot-restore and is settled into the final
##   score, so penalties cannot be wiped by replaying a revealed layout.
##   A pristine idle explorer keeps legacy records/snapshots byte-identical.

FileItem : {
    name : Str,
    blake3 : Str,
    tags : List(Str),
    mime : Str,
    size : U64,
    content : Str,
}

## Challenge state. Status: 0 idle, 1 playing, 2 won, 3 lost.
## `debt` is unsettled penalty points (hints, restart/quit/reset charges)
## deducted from the final score; it survives restart/quit/reset/restore
## until a run finishes. `starts` counts runs begun (charges escalate with
## it) and `level` escalates on a win (2 lives from level 2) and eases on
## a loss. An idle state with debt/starts/level set is a live campaign.
ChallengeState : {
    status : U64,
    round_num : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hints : U64,
    debt : U64,
    starts : U64,
    level : U64,
}

Model : {
    store_files : List(FileItem),
    local_granted : Bool,
    selected : Str,
    tag_filter : Str,
    last_error : Str,
    last_read_ok : Bool,
    last_read_content : Str,
    last_open_app : Str,
    steps : U64,
    last_reply : Str,
    stdio_lines : List(Str),
    challenge : ChallengeState,
}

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

make_store_files : {} -> List(FileItem)
make_store_files = |_| [
    {
        name: "readme.md",
        blake3: "6a8f1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcd",
        tags: ["docs", "intro"],
        mime: "text/markdown",
        size: 128,
        content: "# Welcome to ID Store\nContent-addressed documents and workspaces.",
    },
    {
        name: "pitch.deck.md",
        blake3: "1f2e3d4c5b6a79887766554433221100fedcba9876543210abcdef1234567890",
        tags: ["decks", "slides"],
        mime: "text/markdown",
        size: 256,
        content: "# Architecture Deck\n---\n## Multi-platform Roc Apps",
    },
    {
        name: "diagram.png",
        blake3: "90ab12cd34ef5601789a23bc45de67f0123456789abcdef00fedcba987654321",
        tags: ["media", "image"],
        mime: "image/png",
        size: 4096,
        content: "[PNG binary 640x480]",
    },
    {
        name: "captions.vtt",
        blake3: "a1b2c3d4e5f60718293a4b5c6d7e8f900112233445566778899aabbccddeeff0",
        tags: ["media", "captions"],
        mime: "text/vtt",
        size: 312,
        content: "WEBVTT\n\n00:00:00.000 --> 00:00:02.500\nDeterministic captions.",
    },
    {
        name: "budget.sheet",
        blake3: "b2c3d4e5f60718293a4b5c6d7e8f90a11223344556677889900aabbccddeeff1",
        tags: ["data", "finance"],
        mime: "application/vnd.id.sheet",
        size: 184,
        content: "A1=10\nA2=20\nA3=30\nB1==sum(A1:A3)",
    },
    {
        name: "analysis.ipynb",
        blake3: "c3d4e5f60718293a4b5c6d7e8f90a1b22334455667788990011aabbccddeeff2",
        tags: ["data", "notebook"],
        mime: "application/x-ipynb+json",
        size: 512,
        content: "{\"nbformat\":4,\"nbformat_minor\":5,\"cells\":[]}",
    },
    {
        name: "report.html",
        blake3: "d4e5f60718293a4b5c6d7e8f90a1b2c33445566778899001122aabbccddeeff3",
        tags: ["web", "report"],
        mime: "text/html",
        size: 380,
        content: "<!doctype html><html><body><h1>Quarterly Report</h1></body></html>",
    },
]

make_local_files : {} -> List(FileItem)
make_local_files = |_| [
    {
        name: "notes.md",
        blake3: "e5f60718293a4b5c6d7e8f90a1b2c3d44556677889900112233aabbccddeeff4",
        tags: ["local", "notes"],
        mime: "text/markdown",
        size: 64,
        content: "# Scoped Local Note\nAccessible only with explicit client.file.read grant.",
    },
    {
        name: "local-sheet.sheet",
        blake3: "f60718293a4b5c6d7e8f90a1b2c3d4e55667788990011223344aabbccddeeff5",
        tags: ["local", "data"],
        mime: "application/vnd.id.sheet",
        size: 42,
        content: "A1=7\nA2==A1*6",
    },
]

init : U64 -> Model
init = |_seed| {
    reply = "READY file-explorer store=7 local_granted=false"
    {
        store_files: make_store_files({}),
        local_granted: Bool.False,
        selected: "readme.md",
        tag_filter: "",
        last_error: "",
        last_read_ok: Bool.True,
        last_read_content: "",
        last_open_app: "docs-viewer",
        steps: 0,
        last_reply: reply,
        stdio_lines: [reply],
        challenge: idle_challenge,
    }
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- Open-With Dispatch & Security Validation ------------------------------

open_with_for : Str -> Str
open_with_for = |name| {
    low = lower_ascii(name)
    if Str.ends_with(low, ".deck.md") {
        "decks"
    } else if Str.ends_with(low, ".md") {
        "docs-viewer"
    } else if Str.ends_with(low, ".png") {
        "image-viewer"
    } else if Str.ends_with(low, ".vtt") {
        "media-viewer"
    } else if Str.ends_with(low, ".sheet") {
        "sheets"
    } else if Str.ends_with(low, ".ipynb") {
        "notebook"
    } else if Str.ends_with(low, ".html") {
        "html-viewer"
    } else {
        "text-viewer"
    }
}

## Strict path traversal detector refusing `../`, `..`, `%2e%2e`, `%2E%2E`,
## leading `/`, `\`, NUL bytes, and `escape-link` symlink escapes.
is_path_traversal : Str -> Bool
is_path_traversal = |raw_path| {
    bytes = Str.to_utf8(raw_path)
    len = List.len(bytes)
    has_nul_or_bs = List.any(bytes, |b| b == 0 or b == 92)
    starts_slash = len > 0 and RocText.byte_at(bytes, 0) == 47
    clean = RocText.text_of(bytes)
    low = RocText.text_of(RocText.lowercase_bytes(bytes))
    has_nul_or_bs
        or starts_slash
        or clean == ".."
        or Str.contains(clean, "../")
        or Str.contains(clean, "/..")
        or Str.contains(low, "%2e%2e")
        or Str.contains(low, "%2f")
        or Str.contains(low, "%5c")
        or clean == "escape-link"
        or Str.contains(low, "escape-link")
}

visible_local : Model -> List(FileItem)
visible_local = |model| if model.local_granted { make_local_files({}) } else { [] }

filter_items : List(FileItem), Str -> List(FileItem)
filter_items = |items, tag| {
    if tag == "" {
        items
    } else {
        low_tag = lower_ascii(tag)
        List.keep_if(items, |it| List.any(it.tags, |t| lower_ascii(t) == low_tag))
    }
}

find_item : List(FileItem), Str -> Try(FileItem, [NotFound])
find_item = |items, name| match List.find_first(items, |it| it.name == name) {
    Ok(it) => Ok(it)
    Err(_) => Err(NotFound)
}

# --- Model Update Helper (explicit record construction, zero spread blowup) -

next_model : Model, List(FileItem), Bool, Str, Str, Str, Bool, Str, Str, Str, List(Str) -> Model
next_model = |m, sf, lg, sel, tf, lerr, lrok, lrcont, loapp, reply, lines| {
    store_files: sf,
    local_granted: lg,
    selected: sel,
    tag_filter: tf,
    last_error: lerr,
    last_read_ok: lrok,
    last_read_content: lrcont,
    last_open_app: loapp,
    steps: m.steps + 1,
    last_reply: reply,
    stdio_lines: lines,
    challenge: m.challenge,
}

reply_err : Model, Str -> Model
reply_err = |m, code| {
    msg = "ERR: ${code}"
    next_model(m, m.store_files, m.local_granted, m.selected, m.tag_filter, code, Bool.False, "", m.last_open_app, msg, [msg])
}

# --- Command Dispatch (WASM + stdio) ---------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        model
    } else {
        split0 = split_first_word(clean)
        cmd = lower_ascii(split0.first)
        rest_t = trim_spaces_str(split0.rest)
        arg_split = split_first_word(rest_t)
        arg1 = arg_split.first
        arg_rest = arg_split.rest
        tag_split = split_first_word(arg_rest)
        arg2 = tag_split.first
        zero_ok = rest_t == ""
        one_ok = arg1 != "" and arg_rest == ""
        match cmd {
            "" => model
            "list" => if zero_ok { apply_list(model) } else { junk(model, cmd) }
            "select" => if one_ok { access_file(model, arg1, Bool.False) } else { junk(model, cmd) }
            "read" => if one_ok { access_file(model, arg1, Bool.True) } else { junk(model, cmd) }
            "grant" => if one_ok { apply_grant(model, arg1) } else { junk(model, cmd) }
            "revoke" => if zero_ok { apply_revoke(model) } else { junk(model, cmd) }
            "tag" =>
                if arg1 != "" and arg2 != "" and tag_split.rest == "" {
                    apply_tag(model, arg1, arg2)
                } else {
                    junk(model, cmd)
                }
            "open" => if one_ok { apply_open(model, arg1) } else { junk(model, cmd) }
            "filter" => if arg_rest == "" { apply_filter(model, arg1) } else { junk(model, cmd) }
            "play" | "challenge" => if zero_ok { apply_play(model) } else { junk(model, cmd) }
            "answer" => if one_ok { apply_answer(model, arg1) } else { junk(model, cmd) }
            "hint" => if zero_ok { apply_hint(model) } else { junk(model, cmd) }
            "next" => if zero_ok { apply_next(model) } else { junk(model, cmd) }
            "restart" => if zero_ok { apply_restart(model) } else { junk(model, cmd) }
            "1" | "2" | "3" | "4" =>
                if !zero_ok {
                    junk(model, cmd)
                } else if model.challenge.status == 1 {
                    apply_answer(model, cmd)
                } else {
                    reply_err(model, "unknown_command")
                }
            "reset" | "clear" => if zero_ok { reset_model(model) } else { junk(model, cmd) }
            "quit" =>
                if !zero_ok {
                    junk(model, cmd)
                } else if model.challenge.status == 0 {
                    next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, "BYE", ["BYE"])
                } else {
                    quit_challenge(model)
                }
            "help" | "usage" => {
                if zero_ok {
                    msg = if model.challenge.status == 0 { help_text } else { challenge_help_text }
                    next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, msg, [msg])
                } else {
                    junk(model, cmd)
                }
            }
            _ => reply_err(model, "unknown_command")
        }
    }
}

## Junk input: loud ERROR, exact arity enforced, zero game/explorer change
## (only the reply/error fields move, as with every ERR reply).
junk : Model, Str -> Model
junk = |model, cmd_name| reply_err(model, "ERROR_bad_arity_${cmd_name}")

help_text : Str
help_text = "COMMANDS: list | select <name> | read <path> | grant client.file.read | revoke | tag <name> <tag> | open <name> | filter <tag> | play | reset | clear | help | quit"

apply_list : Model -> Model
apply_list = |model| {
    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)
    s_lines = List.map(s_items, |it| "STORE ${it.name} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")} blake3=${it.blake3}")
    l_lines = List.map(l_items, |it| "LOCAL ${it.name} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")} blake3=${it.blake3}")
    all_lines = List.concat(s_lines, l_lines)
    reply = "LIST store=${U64.to_str(List.len(s_items))} local=${U64.to_str(List.len(l_items))} granted=${bool_to_str(model.local_granted)}"
    out_lines = if List.is_empty(all_lines) { [reply] } else { List.concat([reply], all_lines) }
    next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, out_lines)
}

# Both commands search the store first. Never construct the local list
# for a denied request or disclose whether the requested local name exists.
access_file : Model, Str, Bool -> Model
access_file = |model, name, reading| {
    if name == "" {
        reply_err(model, if reading { "missing_path" } else { "missing_name" })
    } else if is_path_traversal(name) {
        reply_err(model, "path_traversal_refused")
    } else {
        match find_item(model.store_files, name) {
            Ok(it) => file_reply(model, it, "store", reading)
            Err(_) =>
                if !model.local_granted {
                    reply_err(model, "missing_file_read_grant")
                } else {
                    match find_item(make_local_files({}), name) {
                        Ok(it) => file_reply(model, it, "local", reading)
                        Err(_) => reply_err(model, "not_found")
                    }
                }
        }
    }
}

file_reply : Model, FileItem, Str, Bool -> Model
file_reply = |model, it, source, reading| {
    if reading {
        reply = "READ_OK ${it.name} ${Line.sanitize(it.content)}"
        next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", Bool.True, it.content, model.last_open_app, reply, [reply])
    } else {
        app_id = open_with_for(it.name)
        reply = "SELECTED ${source}:${it.name} open_with=${app_id}"
        next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_id, reply, [reply])
    }
}

apply_grant : Model, Str -> Model
apply_grant = |model, cap| {
    if cap == "client.file.read" {
        reply = "GRANTED client.file.read local_files=${U64.to_str(List.len(make_local_files({})))}"
        next_model(model, model.store_files, Bool.True, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
    } else {
        reply_err(model, "unknown_capability")
    }
}

apply_revoke : Model -> Model
apply_revoke = |model| {
    next_selected = match find_item(model.store_files, model.selected) {
        Ok(_) => model.selected
        Err(_) => "readme.md"
    }
    reply = "REVOKED client.file.read"
    next_model(model, model.store_files, Bool.False, next_selected, model.tag_filter, "", Bool.True, "", model.last_open_app, reply, [reply])
}

apply_tag : Model, Str, Str -> Model
apply_tag = |model, name, tag| {
    if name == "" or tag == "" {
        reply_err(model, "missing_tag_args")
    } else if !List.any(model.store_files, |it| it.name == name) {
        reply_err(model, "not_found")
    } else {
        updated = List.map(model.store_files, |it| {
            if it.name == name {
                {
                    name: it.name,
                    blake3: it.blake3,
                    tags: add_unique_str(it.tags, tag),
                    mime: it.mime,
                    size: it.size,
                    content: it.content,
                }
            } else {
                it
            }
        })
        reply = "TAG_OK ${name} +${tag}"
        next_model(model, updated, model.local_granted, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
    }
}

apply_open : Model, Str -> Model
apply_open = |model, name| {
    if name == "" {
        reply_err(model, "missing_name")
    } else if is_path_traversal(name) {
        reply_err(model, "path_traversal_refused")
    } else {
        all_visible = List.concat(model.store_files, visible_local(model))
        match find_item(all_visible, name) {
            Ok(it) => {
                app_name = open_with_for(it.name)
                reply = "OPEN ${it.name} -> ${app_name}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_name, reply, [reply])
            }
            Err(_) => {
                err_code = if !model.local_granted and List.any(make_local_files({}), |f| f.name == name) {
                    "missing_file_read_grant"
                } else {
                    "not_found"
                }
                reply_err(model, err_code)
            }
        }
    }
}

apply_filter : Model, Str -> Model
apply_filter = |model, raw_tag| {
    low = lower_ascii(raw_tag)
    next_tag = if low == "" or low == "all" or low == "none" { "" } else { raw_tag }
    s_cnt = List.len(filter_items(model.store_files, next_tag))
    l_cnt = List.len(filter_items(visible_local(model), next_tag))
    label = if next_tag == "" { "all" } else { next_tag }
    reply = "FILTER ${label} count=${U64.to_str(s_cnt + l_cnt)}"
    next_model(model, model.store_files, model.local_granted, model.selected, next_tag, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
}

# --- Arcade Challenge -------------------------------------------------------
# Deterministic 6-round challenge over the seeded store's own metadata:
# names/tags, MIME, sizes, open-with dispatch, combined metadata, and
# path-traversal refusal. Correct answers are 2, 3, 4, 1, 3, 4.
# GOAL: clear all 6 rounds before lives run out. A correct answer banks
# 75 + 25*round plus 10 per current streak. DANGER: a wrong answer costs
# 10 points (floor 0), resets the streak, and costs a life (3 lives at
# level 1, 2 from level 2); the round is retried until cleared or lives
# run out. Hints are capped at 3 staged hints per round and each adds
# escalating debt (20/40/60); restarting, quitting, or resetting mid-run
# adds an escalating charge (50, then +25 per extra start). Debt survives
# restart/quit/reset/snapshot-restore and is deducted from the final
# score when a run finishes, so revealed answers cannot be replayed for
# a clean score. Grades run S-F and a loss is capped at F. A win raises
# the level (fewer lives); a loss eases it back toward level 1.
# The challenge never reads files, grants/revokes access, or touches the
# selected file, filter, store, or last read: explorer commands keep
# working during play (with traversal/grant protections untouched), and
# a pristine idle explorer keeps legacy records/snapshots byte-identical.

idle_challenge : ChallengeState
idle_challenge = { status: 0, round_num: 0, score: 0, lives: 3, streak: 0, hints: 0, debt: 0, starts: 0, level: 1 }

## Verbatim state-aware buttons: every label is an exact command string
## the parser accepts in this state; invalid/spent buttons are hidden
## (no hint once spent, no play/next mid-round, grant/revoke by grant).
buttons_row : Model -> Str
buttons_row = |model| {
    ch = model.challenge
    if ch.status == 1 {
        if ch.hints >= 3 {
            "Buttons: [1] [2] [3] [4] [restart] [quit] [help]"
        } else {
            "Buttons: [1] [2] [3] [4] [hint] [restart] [quit] [help]"
        }
    } else if ch.status == 2 or ch.status == 3 {
        "Buttons: [next] [list] [quit] [help]"
    } else if model.local_granted {
        "Buttons: [play] [list] [revoke] [help] [quit]"
    } else {
        "Buttons: [play] [list] [grant client.file.read] [help] [quit]"
    }
}

challenge_help_text : Str
challenge_help_text = "COMMANDS: list | select <name> | read <path> | grant client.file.read | revoke | tag <name> <tag> | open <name> | filter <tag> | reset | clear | help | quit | CHALLENGE: play/challenge | answer <n> or bare 1-4 | hint (+20/40/60 debt, max 3 per round) | next (after win/lose) | restart/quit/reset mid-run add escalating debt that survives | final score is points minus debt, grade S-F, a loss is F"

challenge_prompt : U64 -> Str
challenge_prompt = |round_num| match round_num {
    1 => "Which seeded store file is tagged docs and intro?"
    2 => "Which seeded store file has mime image/png?"
    3 => "Which seeded store file is the largest by size?"
    4 => "pitch.deck.md opens with which app?"
    5 => "Which seeded store file is tagged data and finance, has mime application/vnd.id.sheet, and is 184 bytes?"
    _ => "After grant client.file.read, which read must still be refused with path_traversal_refused and zero leaked bytes?"
}

challenge_options : U64 -> Str
challenge_options = |round_num| match round_num {
    1 => "1) diagram.png  2) readme.md  3) budget.sheet  4) report.html"
    2 => "1) captions.vtt  2) pitch.deck.md  3) diagram.png  4) analysis.ipynb"
    3 => "1) analysis.ipynb (512)  2) report.html (380)  3) captions.vtt (312)  4) diagram.png (4096)"
    4 => "1) decks  2) docs-viewer  3) sheets  4) html-viewer"
    5 => "1) analysis.ipynb  2) report.html  3) budget.sheet  4) captions.vtt"
    _ => "1) readme.md  2) notes.md  3) budget.sheet  4) %2e%2e/outside-secret.txt"
}

challenge_answer : U64 -> U64
challenge_answer = |round_num| match round_num {
    1 => 2
    2 => 3
    3 => 4
    4 => 1
    5 => 3
    _ => 4
}

challenge_answer_text : U64 -> Str
challenge_answer_text = |round_num| match round_num {
    1 => "2) readme.md"
    2 => "3) diagram.png"
    3 => "4) diagram.png (4096)"
    4 => "1) decks"
    5 => "3) budget.sheet"
    _ => "4) %2e%2e/outside-secret.txt"
}

challenge_hint_text : U64, U64 -> Str
challenge_hint_text = |round_num, which| {
    if which == 1 {
        match round_num {
            1 => "Look for the intro tag; only one seeded file carries it."
            2 => "The mime type names the image format directly."
            3 => "Compare the size fields; one file is measured in thousands of bytes."
            4 => "The .deck.md suffix is dispatched before the plain .md suffix."
            5 => "The finance tag appears on exactly one seeded file."
            _ => "A grant opens scoped local files; it never permits escaping the scope."
        }
    } else if which == 2 {
        match round_num {
            1 => "It is a markdown file, but not the deck."
            2 => "Its name ends in .png."
            3 => "The image file dwarfs every text file in the store."
            4 => "It is not docs-viewer, despite ending in .md."
            5 => "Its name ends in .sheet, matching its mime type."
            _ => "Encoded dot-dot is still dot-dot after decoding."
        }
    } else {
        match round_num {
            1 => "Its name is the classic first document to read."
            2 => "A diagram is the store's only image."
            3 => "4096 bytes beats 512, 380, and 312."
            4 => "The viewer is named for decks and slides."
            5 => "Finance data lives in the budget file."
            _ => "The option containing %2e%2e is the traversal attempt."
        }
    }
}

challenge_grade : U64 -> Str
challenge_grade = |score|
    if score >= 1000 { "S" } else if score >= 850 { "A" } else if score >= 650 { "B" } else if score >= 400 { "C" } else if score >= 200 { "D" } else { "F" }

challenge_hud : ChallengeState -> Str
challenge_hud = |ch|
    "CHALLENGE HUD Round ${U64.to_str(ch.round_num)}/6 Level: ${U64.to_str(ch.level)} Score: ${U64.to_str(ch.score)} Debt: ${U64.to_str(ch.debt)} Lives: ${U64.to_str(ch.lives)} Streak: ${U64.to_str(ch.streak)} Hints: ${U64.to_str(ch.hints)}/3"

# HUD/prompt lines exist only during or after a challenge, never when idle.
challenge_lines : ChallengeState -> List(Str)
challenge_lines = |ch| {
    if ch.status == 1 {
        danger = if ch.lives == 1 {
            "DANGER: last life - one more wrong answer ends the challenge at grade F."
        } else {
            "DANGER: a wrong answer costs 10 points and a life; restart/quit/reset add debt that survives."
        }
        [
            challenge_hud(ch),
            "GOAL: clear all 6 rounds. Final score is points minus debt (${U64.to_str(ch.debt)} owed), grade S-F.",
            danger,
            "Round ${U64.to_str(ch.round_num)}/6: ${challenge_prompt(ch.round_num)}",
            challenge_options(ch.round_num),
            "Answer with answer <n> or bare 1-4. hint adds 20/40/60 debt (max 3 per round). quit leaves, charged.",
        ]
    } else if ch.status == 2 {
        [challenge_hud(ch), "YOU WIN! Challenge complete. Grade ${challenge_grade(ch.score)}. Next run escalates to level ${U64.to_str(ch.level)} (2 lives). Type next to play again or quit to leave."]
    } else if ch.status == 3 {
        [challenge_hud(ch), "GAME OVER. Challenge complete. Grade F (a loss is capped at F). Retry eases to level ${U64.to_str(ch.level)}. Type next to retry or quit to leave."]
    } else {
        []
    }
}

# Challenge transitions preserve every explorer field exactly; only the
# step counter, reply, stdio lines, cleared error, and challenge change.
# stdio_lines holds just the feedback line: stdio_view derives the HUD,
# prompt, and button row from challenge state, so they survive explorer
# commands and snapshot restore without being stored twice.
challenge_reply : Model, ChallengeState, Str, List(Str) -> Model
challenge_reply = |m, ch, reply, lines| {
    store_files: m.store_files,
    local_granted: m.local_granted,
    selected: m.selected,
    tag_filter: m.tag_filter,
    last_error: "",
    last_read_ok: m.last_read_ok,
    last_read_content: m.last_read_content,
    last_open_app: m.last_open_app,
    steps: m.steps + 1,
    last_reply: reply,
    stdio_lines: lines,
    challenge: ch,
}

## Escalating charge for abandoning a run mid-flight (restart, quit, or
## reset): 50 for the first start, +25 for each start after that. All
## three exits charge the same, so none is a cheaper dodge than another.
abandon_charge : ChallengeState -> U64
abandon_charge = |ch|
    if ch.starts >= 1 { 50 + 25 * (ch.starts - 1) } else { 50 }

## Idle campaign state carrying unsettled debt/starts/level forward.
campaign_idle : ChallengeState, U64 -> ChallengeState
campaign_idle = |ch, debt_in| {
    status: 0,
    round_num: 0,
    score: 0,
    lives: 3,
    streak: 0,
    hints: 0,
    debt: debt_in,
    starts: ch.starts,
    level: ch.level,
}

start_challenge : Model, Str, U64 -> Model
start_challenge = |model, prefix, debt_in| {
    level = model.challenge.level
    lives = if level >= 2 { 2 } else { 3 }
    ch = {
        status: 1,
        round_num: 1,
        score: 0,
        lives: lives,
        streak: 0,
        hints: 0,
        debt: debt_in,
        starts: model.challenge.starts + 1,
        level: level,
    }
    msg = "${prefix} Level ${U64.to_str(level)}, ${U64.to_str(lives)} lives, debt ${U64.to_str(debt_in)} owed. GOAL: clear 6 rounds; final score is points minus debt, grade S-F. DANGER: wrong answers cost a life; restart/quit/reset add debt that survives. Answer with answer <n> or bare 1-4."
    challenge_reply(model, ch, msg, [msg])
}

apply_play : Model -> Model
apply_play = |model| {
    if model.challenge.status == 1 {
        reply_err(model, "ERROR_challenge_already_running")
    } else {
        start_challenge(model, "CHALLENGE START:", model.challenge.debt)
    }
}

apply_next : Model -> Model
apply_next = |model| {
    if model.challenge.status == 1 {
        reply_err(model, "ERROR_finish_the_round_first")
    } else {
        start_challenge(model, "CHALLENGE START:", model.challenge.debt)
    }
}

apply_restart : Model -> Model
apply_restart = |model| {
    ch = model.challenge
    if ch.status == 1 {
        charge = abandon_charge(ch)
        start_challenge(model, "CHALLENGE RESTART (+${U64.to_str(charge)} debt):", ch.debt + charge)
    } else {
        start_challenge(model, "CHALLENGE RESTART:", ch.debt)
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    ch = model.challenge
    if ch.status == 1 {
        charge = abandon_charge(ch)
        debt_out = ch.debt + charge
        msg = "CHALLENGE QUIT at round ${U64.to_str(ch.round_num)}/6 with score ${U64.to_str(ch.score)} (+${U64.to_str(charge)} debt, ${U64.to_str(debt_out)} owed). Debt survives: type play to resume the campaign."
        challenge_reply(model, campaign_idle(ch, debt_out), msg, [msg])
    } else {
        msg = "CHALLENGE QUIT. Level ${U64.to_str(ch.level)} campaign kept. Type play to start again."
        challenge_reply(model, campaign_idle(ch, 0), msg, [msg])
    }
}

## Reset restores explorer defaults. A pristine idle explorer resets to
## the exact legacy init; otherwise the campaign (debt/starts/level)
## survives, charged if a run was abandoned mid-flight.
reset_model : Model -> Model
reset_model = |model| {
    ch = model.challenge
    if ch.status == 0 and ch.debt == 0 and ch.starts == 0 and ch.level == 1 {
        init(0)
    } else {
        charge = if ch.status == 1 { abandon_charge(ch) } else { 0 }
        debt_out = ch.debt + charge
        fresh = init(0)
        msg = "RESET explorer defaults; challenge debt ${U64.to_str(debt_out)} and level ${U64.to_str(ch.level)} survive. Type play to resume the campaign."
        {
            store_files: fresh.store_files,
            local_granted: fresh.local_granted,
            selected: fresh.selected,
            tag_filter: fresh.tag_filter,
            last_error: "",
            last_read_ok: fresh.last_read_ok,
            last_read_content: fresh.last_read_content,
            last_open_app: fresh.last_open_app,
            steps: fresh.steps,
            last_reply: msg,
            stdio_lines: [msg],
            challenge: campaign_idle(ch, debt_out),
        }
    }
}

apply_hint : Model -> Model
apply_hint = |model| {
    ch = model.challenge
    if ch.status != 1 {
        reply_err(model, "ERROR_no_challenge_running")
    } else if ch.hints >= 3 {
        reply_err(model, "ERROR_no_hints_left_this_round")
    } else {
        hints = ch.hints + 1
        debt_cost = 20 * hints
        debt_out = ch.debt + debt_cost
        next_ch = {
            status: ch.status,
            round_num: ch.round_num,
            score: ch.score,
            lives: ch.lives,
            streak: ch.streak,
            hints: hints,
            debt: debt_out,
            starts: ch.starts,
            level: ch.level,
        }
        msg = "HINT ${U64.to_str(hints)}/3 (+${U64.to_str(debt_cost)} debt, ${U64.to_str(debt_out)} owed): ${challenge_hint_text(ch.round_num, hints)}"
        challenge_reply(model, next_ch, msg, [msg])
    }
}

apply_answer : Model, Str -> Model
apply_answer = |model, pick_text| {
    ch = model.challenge
    if ch.status != 1 {
        reply_err(model, "ERROR_no_challenge_running")
    } else if pick_text != "1" and pick_text != "2" and pick_text != "3" and pick_text != "4" {
        reply_err(model, "ERROR_answer_must_be_1_to_4")
    } else {
        pick = if pick_text == "1" { 1 } else if pick_text == "2" { 2 } else if pick_text == "3" { 3 } else { 4 }
        settle_answer(model, pick)
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    ch = model.challenge
    if pick == challenge_answer(ch.round_num) {
        award = 75 + 25 * ch.round_num + 10 * ch.streak
        gross = ch.score + award
        streak = ch.streak + 1
        if ch.round_num >= 6 {
            net = if gross >= ch.debt { gross - ch.debt } else { 0 }
            level_up = if ch.level >= 99 { 99 } else { ch.level + 1 }
            next_ch = {
                status: 2,
                round_num: 6,
                score: net,
                lives: ch.lives,
                streak: streak,
                hints: 0,
                debt: 0,
                starts: ch.starts,
                level: level_up,
            }
            msg = "Correct! +${U64.to_str(award)} points, debt ${U64.to_str(ch.debt)} settled. YOU WIN! Final score ${U64.to_str(net)} (grade ${challenge_grade(net)}). Next run escalates to level ${U64.to_str(level_up)} with 2 lives. Type next to play again or quit to leave."
            challenge_reply(model, next_ch, msg, [msg])
        } else {
            next_ch = {
                status: 1,
                round_num: ch.round_num + 1,
                score: gross,
                lives: ch.lives,
                streak: streak,
                hints: 0,
                debt: ch.debt,
                starts: ch.starts,
                level: ch.level,
            }
            msg = "Correct! +${U64.to_str(award)} points. Streak ${U64.to_str(streak)}. Round ${U64.to_str(next_ch.round_num)}/6 is harder."
            challenge_reply(model, next_ch, msg, [msg])
        }
    } else {
        gross = if ch.score >= 10 { ch.score - 10 } else { 0 }
        lives = ch.lives - 1
        if lives == 0 {
            net = if gross >= ch.debt { gross - ch.debt } else { 0 }
            level_down = if ch.level >= 2 { ch.level - 1 } else { 1 }
            next_ch = {
                status: 3,
                round_num: ch.round_num,
                score: net,
                lives: 0,
                streak: 0,
                hints: ch.hints,
                debt: 0,
                starts: ch.starts,
                level: level_down,
            }
            msg = "Wrong. GAME OVER: out of lives. The correct answer was ${challenge_answer_text(ch.round_num)}. Debt ${U64.to_str(ch.debt)} settled. Final score ${U64.to_str(net)} (grade F). Retry eases to level ${U64.to_str(level_down)}. Type next to retry or quit to leave."
            challenge_reply(model, next_ch, msg, [msg])
        } else {
            next_ch = {
                status: 1,
                round_num: ch.round_num,
                score: gross,
                lives: lives,
                streak: 0,
                hints: ch.hints,
                debt: ch.debt,
                starts: ch.starts,
                level: ch.level,
            }
            msg = "Wrong choice. -10 points, streak reset, ${U64.to_str(lives)} lives left. Retry round ${U64.to_str(ch.round_num)}/6."
            challenge_reply(model, next_ch, msg, [msg])
        }
    }
}

# --- Composable id-layout and semantic UI ----------------------------------

# These two presets have only leaves and side panels. Each leaf gets a
# slot even at zero area. The semantic renderer positions the panes, so the
# guest needs the slot count, never a second set of pixel rectangles.
explorer_tree = |width| if width == 999999 { Layout.preset_single } else { Layout.preset_side_panel }

solve_pane_count : U64, U64 -> { count : U64, bp_str : Str }
solve_pane_count = |width, _height| {
    w_u32 = clamp_u32(width, 1280)
    bp = if w_u32 >= 200.U32 {
        Layout.breakpoint_px(w_u32)
    } else {
        Layout.breakpoint_cols(w_u32)
    }
    bp_str = match bp {
        XL => "xl"
        LG => "lg"
        MD => "md"
        SM => "sm"
    }
    tree = explorer_tree(width)
    { count: List.len(Layout.collect_slots(tree)), bp_str: bp_str }
}

view : Model -> Str
view = |model| layout(model, if model.steps == 999999 { 999999 } else { 1280 }, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    solved = solve_pane_count(width, height)

    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)

    rows = List.concat(s_items, l_items)
    tree_entries = List.map(rows, |it| {
        label = if it.name == model.selected { "Selected" } else { "Preview" }
        Ui.button("select ${it.name}", "${label} ${it.name}")
    })
    filter_label = if model.tag_filter == "" { "All tags" } else { "Tag: ${model.tag_filter}" }
    sidebar_pane = Ui.sidebar("Files", List.concat([
        Ui.heading(2, "ID Store (${U64.to_str(List.len(s_items))}) / Local (${U64.to_str(List.len(l_items))})"),
        Ui.note("Sample files only. Local access is simulated. No device files are read."),
        Ui.note(filter_label),
        Ui.button("filter all", "Show all files"),
    ], if List.is_empty(rows) { [Ui.text("No matching files.")] } else { tree_entries }))

    preview_children = match find_item(rows, model.selected) {
        Ok(it) => [
            Ui.heading(2, it.name),
            Ui.note("Fixture preview only. Suggested viewer: ${open_with_for(it.name)}. Open with is unavailable without a real file."),
            Ui.note("mime=${it.mime} size=${U64.to_str(it.size)} tags=${Str.join_with(it.tags, ",")}"),
            Ui.note("blake3=${it.blake3}"),
            Ui.text(it.content),
        ]
        Err(_) => [Ui.text("Selection outside this filter. Choose a result or show all files.")]
    }
    preview_pane = Ui.panel("Preview", preview_children)

    body = if solved.bp_str == "sm" {
        Ui.section("Explorer Compact", [sidebar_pane, preview_pane])
    } else {
        Ui.split("h", [30, 70], [sidebar_pane, preview_pane])
    }

    display_reply = if Str.starts_with(model.last_reply, "OPEN ") {
        "Preview only. No viewer launched."
    } else {
        model.last_reply
    }
    status = Ui.status_bar_text(
        "File Explorer",
        "panes=${U64.to_str(solved.count)} bp=${solved.bp_str} granted=${bool_to_str(model.local_granted)} selected=${model.selected} | ${display_reply}",
    )
    hud_nodes = List.map(challenge_lines(model.challenge), |line| Ui.text(line))
    view_help = if model.challenge.status == 0 { help_text } else { challenge_help_text }
    page_children = List.concat(
        List.concat([body, Ui.text(buttons_row(model))], hud_nodes),
        [Ui.text(view_help), status],
    )
    grant_action = if model.local_granted {
        Ui.action("revoke", "revoke", "revoke")
    } else {
        Ui.action("grant", "grant client.file.read", "Show local samples")
    }
    hint_actions = if model.challenge.hints >= 3 {
        []
    } else {
        [Ui.action("hint", "hint", "hint")]
    }
    action_list = if model.challenge.status == 1 {
        List.concat(
            [
                Ui.action("answer-1", "1", "1"),
                Ui.action("answer-2", "2", "2"),
                Ui.action("answer-3", "3", "3"),
                Ui.action("answer-4", "4", "4"),
            ],
            List.concat(hint_actions, [
                Ui.action("restart", "restart", "restart"),
                Ui.action("quit", "quit", "quit"),
                Ui.action("help", "help", "help"),
            ]),
        )
    } else if model.challenge.status == 2 or model.challenge.status == 3 {
        [
            Ui.action("next", "next", "next"),
            Ui.action("list", "list", "list"),
            Ui.action("reset", "reset", "reset"),
            Ui.action("quit", "quit", "quit"),
            Ui.action("help", "help", "help"),
        ]
    } else {
        [
            Ui.action("play", "play", "play"),
            Ui.action("list", "list", "list"),
            grant_action,
            Ui.action("reset", "reset", "reset"),
            Ui.action("help", "help", "help"),
            Ui.action("quit", "quit", "quit"),
        ]
    }
    doc = Ui.doc(
        "File Explorer",
        Ui.document([Ui.page("File Explorer", page_children)]),
        action_list,
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model|
    Line.format_lines(
        List.concat(
            List.concat(model.stdio_lines, challenge_lines(model.challenge)),
            [buttons_row(model)],
        ),
    )

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

# FE1 snapshots store the content where public records carry the viewer.
# Preserve both field orders and keep content out of the file inventory.
encode_items : List(FileItem), Bool -> List(RocJson)
encode_items = |items, saving| List.map(items, |it| {
    detail = if saving {
        { key: "content", value: RocJson.String(it.content) }
    } else {
        { key: "open_with", value: RocJson.String(open_with_for(it.name)) }
    }
    RocJson.Object([
        { key: "name", value: RocJson.String(it.name) },
        { key: "blake3", value: RocJson.String(it.blake3) },
        { key: "tags", value: RocJson.from_strings(it.tags) },
        { key: "mime", value: RocJson.String(it.mime) },
        { key: "size", value: RocJson.Number(U64.to_str(it.size)) },
        detail,
    ])
})

records : Model -> Str
records = |model| {
    solved = solve_pane_count(if model.steps == 999999 { 999999 } else { 1280 }, 800)
    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)
    base_fields = [
        { key: "app_id", value: RocJson.String("file-explorer") },
        { key: "local_granted", value: RocJson.Bool(model.local_granted) },
        { key: "selected", value: RocJson.String(model.selected) },
        { key: "tag_filter", value: RocJson.String(model.tag_filter) },
        { key: "last_error", value: RocJson.String(model.last_error) },
        { key: "last_read_ok", value: RocJson.Bool(model.last_read_ok) },
        { key: "last_read_content", value: RocJson.String(model.last_read_content) },
        { key: "last_open_app", value: RocJson.String(model.last_open_app) },
        { key: "layout_panes", value: RocJson.Number(U64.to_str(solved.count)) },
        { key: "store_files", value: RocJson.Array(encode_items(s_items, Bool.False)) },
        { key: "local_files", value: RocJson.Array(encode_items(l_items, Bool.False)) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_reply", value: RocJson.String(model.last_reply) },
    ]
    RocJson.encode_or(
        RocJson.Object(List.concat(base_fields, challenge_json_fields(model.challenge))),
    "{}")
}

challenge_json : ChallengeState -> RocJson
challenge_json = |ch| {
    RocJson.Object([
        { key: "status", value: RocJson.Number(U64.to_str(ch.status)) },
        { key: "round", value: RocJson.Number(U64.to_str(ch.round_num)) },
        { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
        { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
        { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
        { key: "hints", value: RocJson.Number(U64.to_str(ch.hints)) },
        { key: "debt", value: RocJson.Number(U64.to_str(ch.debt)) },
        { key: "starts", value: RocJson.Number(U64.to_str(ch.starts)) },
        { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
    ])
}

# Empty only for a pristine idle explorer, so its records/snapshots keep
# their legacy bytes. An idle campaign (debt/starts/level) is serialized
# too, so debt survives quit/reset plus snapshot-restore.
challenge_json_fields : ChallengeState -> List({ key : Str, value : RocJson })
challenge_json_fields = |ch|
    if ch.status == 0 and ch.debt == 0 and ch.starts == 0 and ch.level == 1 {
        []
    } else {
        [{ key: "challenge", value: challenge_json(ch) }]
    }

snapshot : Model -> Str
snapshot = |model| {
    store_j = encode_items(model.store_files, Bool.True)
    base_fields = [
        { key: "v", value: RocJson.String("FE1") },
        { key: "store_files", value: RocJson.Array(store_j) },
        { key: "local_granted", value: RocJson.Bool(model.local_granted) },
        { key: "selected", value: RocJson.String(model.selected) },
        { key: "tag_filter", value: RocJson.String(model.tag_filter) },
        { key: "last_error", value: RocJson.String(model.last_error) },
        { key: "last_read_ok", value: RocJson.Bool(model.last_read_ok) },
        { key: "last_read_content", value: RocJson.String(model.last_read_content) },
        { key: "last_open_app", value: RocJson.String(model.last_open_app) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_reply", value: RocJson.String(model.last_reply) },
        { key: "stdio_lines", value: RocJson.from_strings(model.stdio_lines) },
    ]
    RocJson.encode_or(
        RocJson.Object(List.concat(base_fields, challenge_json_fields(model.challenge))),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if RocJson.get_string_or(doc, "v", "") != "FE1" {
                init(0)
            } else {
                raw_store = json_arr_or(doc, "store_files")
                restored_store = List.map(raw_store, |it| {
                    tags = List.fold(json_arr_or(it, "tags"), [], |acc, tv| match RocJson.as_string(tv) {
                        Ok(s) => List.append(acc, s)
                        Err(_) => acc
                    })
                    {
                        name: RocJson.get_string_or(it, "name", "unnamed"),
                        blake3: RocJson.get_string_or(it, "blake3", ""),
                        tags: tags,
                        mime: RocJson.get_string_or(it, "mime", "application/octet-stream"),
                        size: RocJson.get_number_u64_or(it, "size", 0),
                        content: RocJson.get_string_or(it, "content", ""),
                    }
                })
                capped_store = if List.len(restored_store) > 64 {
                    List.sublist(restored_store, { start: 0, len: 64 })
                } else {
                    restored_store
                }
                store = if List.is_empty(capped_store) { make_store_files({}) } else { capped_store }
                reply = RocJson.get_string_or(doc, "last_reply", "RESTORED")
                raw_lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                lines = if List.len(raw_lines) > 64 {
                    List.sublist(raw_lines, { start: 0, len: 64 })
                } else {
                    raw_lines
                }
                raw_selected = RocJson.get_string_or(doc, "selected", "readme.md")
                bounded_selected = if List.len(Str.to_utf8(raw_selected)) > 256 { "readme.md" } else { raw_selected }
                raw_steps = RocJson.get_number_u64_or(doc, "steps", 0)
                bounded_steps = if raw_steps > 1000000 { 1000000 } else { raw_steps }
                {
                    store_files: store,
                    local_granted: RocJson.get_bool_or(doc, "local_granted", Bool.False),
                    selected: bounded_selected,
                    tag_filter: RocJson.get_string_or(doc, "tag_filter", ""),
                    last_error: RocJson.get_string_or(doc, "last_error", ""),
                    last_read_ok: RocJson.get_bool_or(doc, "last_read_ok", Bool.True),
                    last_read_content: RocJson.get_string_or(doc, "last_read_content", ""),
                    last_open_app: RocJson.get_string_or(doc, "last_open_app", "docs-viewer"),
                    steps: bounded_steps,
                    last_reply: reply,
                    stdio_lines: if List.is_empty(lines) { [reply] } else { lines },
                    challenge: restore_challenge(doc),
                }
            }
    }
}

## Legacy challenge objects (no debt/starts/level) restore with debt 0,
## starts derived from status, and level 1. Forged values are bounded:
## anything outside the reachable envelope restores challenge-off.
restore_challenge : RocJson -> ChallengeState
restore_challenge = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => idle_challenge
    Ok(obj) => {
        status = RocJson.get_number_u64_or(obj, "status", 999)
        round_num = RocJson.get_number_u64_or(obj, "round", 999)
        score = RocJson.get_number_u64_or(obj, "score", 999999)
        lives = RocJson.get_number_u64_or(obj, "lives", 999)
        streak = RocJson.get_number_u64_or(obj, "streak", 999)
        hints = RocJson.get_number_u64_or(obj, "hints", 999)
        debt = RocJson.get_number_u64_or(obj, "debt", 0)
        raw_starts = RocJson.get_number_u64_or(obj, "starts", 999999)
        starts = if raw_starts == 999999 {
            if status >= 1 and status <= 3 { 1 } else { 0 }
        } else {
            raw_starts
        }
        raw_level = RocJson.get_number_u64_or(obj, "level", 999999)
        level = if raw_level == 999999 { 1 } else { raw_level }
        idle_ok = status == 0 and round_num == 0 and score == 0 and streak == 0 and hints == 0
        run_ok = status >= 1 and status <= 3
            and round_num >= 1 and round_num <= 6
            and score <= 1125
            and starts >= 1
            and (status != 1 or lives >= 1)
            and (status != 2 or (round_num == 6 and lives >= 1 and debt == 0))
            and (status != 3 or (lives == 0 and debt == 0))
        valid = lives <= 3
            and streak <= 6
            and hints <= 3
            and debt <= 10000
            and starts <= 1000
            and level >= 1
            and level <= 99
            and (idle_ok or run_ok)
        if valid {
            {
                status: status,
                round_num: round_num,
                score: score,
                lives: lives,
                streak: streak,
                hints: hints,
                debt: debt,
                starts: starts,
                level: level,
            }
        } else {
            idle_challenge
        }
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

json_arr_or : RocJson, Str -> List(RocJson)
json_arr_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(xs) => xs
        Err(_) => []
    }
    Err(_) => []
}

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

add_unique_str : List(Str), Str -> List(Str)
add_unique_str = |xs, s| if List.any(xs, |x| x == s) { xs } else { List.append(xs, s) }

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = skip_non_sp(bytes, i0, len)
    first = if i1 > i0 { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_sp(bytes, i1, len)
    rest = if i2 < len { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_sp : List(U8), U64, U64 -> U64
skip_sp = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 or RocText.byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 and RocText.byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

trim_spaces_str : Str -> Str
trim_spaces_str = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = trim_sp_end(bytes, len)
    if i0 >= i1 { "" } else { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) }
}

trim_sp_end : List(U8), U64 -> U64
trim_sp_end = |bytes, end_i|
    if end_i > 0 and (RocText.byte_at(bytes, end_i - 1) == 32 or RocText.byte_at(bytes, end_i - 1) == 9) { trim_sp_end(bytes, end_i - 1) } else { end_i }

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), RocText.lower_byte))

is_hex64 : Str -> Bool
is_hex64 = |s| {
    bytes = Str.to_utf8(s)
    List.len(bytes) == 64
        and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))
}

# --- Unit Expect Tests -----------------------------------------------------

expect {
    # Compare the semantic pane count against the full rectangle solver,
    # including the one-pane sentinel and narrow windows.
    solved = solve_pane_count(1280, 800)
    solved.count == 2 and solved.bp_str == "xl"
        and List.all([0.U64, 1, 59, 60, 199, 200, 639, 640, 1024, 1280, 65536, 999999], |width| {
            tree = explorer_tree(width)
            rect = { x: 0.U32, y: 0.U32, width: clamp_u32(width, 1280), height: 800.U32 }
            solve_pane_count(width, 800).count == List.len(Layout.solve(tree, rect))
        })
}

expect {
    # ID store BLAKE3 digests (64-hex), tags, and all canonical open-with mappings
    m0 = init(0)
    all_valid = List.all(m0.store_files, |f| is_hex64(f.blake3) and !List.is_empty(f.tags))
    all_valid
        and open_with_for("readme.md") == "docs-viewer"
        and open_with_for("pitch.deck.md") == "decks"
        and open_with_for("diagram.png") == "image-viewer"
        and open_with_for("captions.vtt") == "media-viewer"
        and open_with_for("budget.sheet") == "sheets"
        and open_with_for("analysis.ipynb") == "notebook"
        and open_with_for("report.html") == "html-viewer"
}

expect {
    # Default local_granted=false hides local files & rejects read with missing_file_read_grant
    m0 = init(0)
    m_denied = update(m0, 1, "read notes.md")
    !m0.local_granted
        and List.is_empty(visible_local(m0))
        and m_denied.last_error == "missing_file_read_grant"
        and !m_denied.last_read_ok
        and m_denied.last_read_content == ""
}

expect {
    # Explicit grant client.file.read exposes notes.md and permits safe scoped read; revoke hides again
    m0 = init(0)
    m1 = update(m0, 1, "grant client.file.read")
    m2 = update(m1, 1, "read notes.md")
    m3 = update(m2, 1, "revoke")
    m4 = update(m3, 1, "read notes.md")
    m1.local_granted
        and List.len(visible_local(m1)) == 2
        and m2.last_read_ok
        and Str.contains(m2.last_read_content, "Scoped Local Note")
        and !m3.local_granted
        and m4.last_error == "missing_file_read_grant"
}

expect {
    # Strict path traversal refusal for all attack vectors with ZERO leaked bytes
    m_granted = update(init(0), 1, "grant client.file.read")
    a1 = update(m_granted, 1, "read ../outside-secret.txt")
    a2 = update(m_granted, 1, "read ../../etc/passwd")
    a3 = update(m_granted, 1, "read %2e%2e/outside-secret.txt")
    a4 = update(m_granted, 1, "read %2E%2E/secret.txt")
    a5 = update(m_granted, 1, "read /etc/passwd")
    a6 = update(m_granted, 1, "read escape-link")
    a7 = update(m_granted, 1, "read ..")
    a8 = update(m_granted, 1, "read foo\\bar")
    a1.last_error == "path_traversal_refused"
        and a2.last_error == "path_traversal_refused"
        and a3.last_error == "path_traversal_refused"
        and a4.last_error == "path_traversal_refused"
        and a5.last_error == "path_traversal_refused"
        and a6.last_error == "path_traversal_refused"
        and a7.last_error == "path_traversal_refused"
        and a8.last_error == "path_traversal_refused"
        and a1.last_read_content == ""
        and a2.last_read_content == ""
        and a3.last_read_content == ""
        and a5.last_read_content == ""
        and a6.last_read_content == ""
}

expect {
    # Tag, filter, open commands
    m0 = init(0)
    m1 = update(m0, 1, "tag readme.md pinned")
    m2 = update(m1, 1, "filter pinned")
    m3 = update(m2, 1, "open pitch.deck.md")
    m2.last_reply == "FILTER pinned count=1"
        and m3.last_open_app == "decks"
        and m3.last_reply == "OPEN pitch.deck.md -> decks"
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + 0-ESC stdio
    m0 = init(0)
    m1 = update(m0, 1, "grant client.file.read")
    m2 = update(m1, 1, "read notes.md")
    s1 = snapshot(m2)
    r1 = restore(s1)
    bad = restore("<<<malformed>>>")
    v = view(r1)
    st = stdio_view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m2)
        and view(r1) == view(m2)
        and !bad.local_granted
        and bad.steps == 0
        and Str.contains(v, "\"kind\":\"semantic\"")
        and !Line.has_escape(st)
        and wants(m2) == "{}"
}

expect {
    # UX conformance oracle: reset/clear revoke local grant and restore defaults; help/usage agree and list reset; semantic view exposes reset and help.
    m_dirty = update(update(update(update(init(0), 1, "grant client.file.read"), 1, "filter docs"), 1, "read ../secret"), 1, "select report.html")
    m_help = update(m_dirty, 1, "help")
    m_usage = update(m_dirty, 1, "usage")
    m_after = update(m_help, 1, "list")
    m_reset = update(m_dirty, 1, "reset")
    m_clear = update(m_dirty, 1, "clear")
    m_help.last_reply == help_text
    and m_usage.last_reply == help_text
    and Str.contains(help_text, "reset")
    and !Str.contains(m_after.last_reply, "COMMANDS:")
    and !m_reset.local_granted
    and m_reset.selected == "readme.md"
    and m_reset.tag_filter == ""
    and m_reset.last_error == ""
    and m_reset.last_read_content == ""
    and !m_clear.local_granted
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

expect {
    # Challenge win to completion: bare and answer forms, perfect score
    # Awards 100, 135, 170, 205, 240, 275 (base plus streak) total 1125, grade S.
    # Explorer state (grant, selection, last read) is untouched by play.
    m_ready = update(update(init(0), 1, "grant client.file.read"), 1, "read notes.md")
    m_play = update(m_ready, 1, "play")
    m_won = update(update(update(update(update(update(m_play, 1, "2"), 1, "answer 3"), 1, "4"), 1, "answer 1"), 1, "3"), 1, "answer 4")
    m_play.challenge.status == 1
        and m_play.challenge.round_num == 1
        and m_play.challenge.lives == 3
        and Str.contains(stdio_view(m_play), "CHALLENGE HUD Round 1/6")
        and Str.contains(stdio_view(m_play), "Buttons: [1] [2] [3] [4] [hint] [restart] [quit] [help]")
        and Str.contains(stdio_view(m_play), "GOAL: clear all 6 rounds")
        and Str.contains(stdio_view(m_play), "DANGER:")
        and m_won.challenge.status == 2
        and m_won.challenge.round_num == 6
        and m_won.challenge.score == 1125
        and m_won.challenge.streak == 6
        and m_won.challenge.lives == 3
        and challenge_grade(m_won.challenge.score) == "S"
        and Str.contains(m_won.last_reply, "YOU WIN!")
        and Str.contains(m_won.last_reply, "grade S")
        and Str.contains(view(m_won), "CHALLENGE HUD Round 6/6")
        and Str.contains(view(m_won), "Buttons: [next] [list] [quit] [help]")
        and m_won.challenge.debt == 0
        and m_won.challenge.starts == 1
        and m_won.challenge.level == 2
        and m_won.local_granted
        and m_won.selected == "notes.md"
        and Str.contains(m_won.last_read_content, "Scoped Local Note")
        and snapshot(restore(snapshot(m_won))) == snapshot(m_won)
}

expect {
    # Challenge loss to completion: three wrong answers cost all 3 lives,
    # DANGER shows on the last life, grade F, next restarts, quit leaves
    # but keeps the campaign (starts/level) in the snapshot.
    m_play = update(init(0), 1, "challenge")
    m_miss1 = update(m_play, 1, "answer 1")
    m_miss2 = update(m_miss1, 1, "1")
    m_lost = update(m_miss2, 1, "answer 1")
    m_again = update(m_lost, 1, "next")
    m_quit = update(m_again, 1, "quit")
    m_miss1.challenge.lives == 2
        and m_miss1.challenge.round_num == 1
        and m_miss2.challenge.lives == 1
        and Str.contains(stdio_view(m_miss2), "DANGER: last life")
        and Str.contains(view(m_miss2), "DANGER: last life")
        and m_lost.challenge.status == 3
        and m_lost.challenge.lives == 0
        and m_lost.challenge.score == 0
        and challenge_grade(m_lost.challenge.score) == "F"
        and Str.contains(m_lost.last_reply, "GAME OVER")
        and Str.contains(m_lost.last_reply, "grade F")
        and Str.contains(m_lost.last_reply, "2) readme.md")
        and Str.contains(view(m_lost), "GAME OVER")
        and snapshot(restore(snapshot(m_lost))) == snapshot(m_lost)
        and m_again.challenge.status == 1
        and m_again.challenge.round_num == 1
        and m_again.challenge.lives == 3
        and m_again.challenge.score == 0
        and m_quit.challenge.status == 0
        and m_quit.challenge.starts == 2
        and m_quit.challenge.level == 1
        and Str.contains(m_quit.last_reply, "CHALLENGE QUIT")
        and Str.contains(snapshot(m_quit), "\"challenge\"")
        and restore(snapshot(m_quit)).challenge.starts == 2
}

expect {
    # Hints add escalating debt 20/40/60 (max 3 per round, then a loud
    # ERROR with zero change), invalid answers cost no life, and the
    # mid-challenge snapshot round-trips debt included.
    m_play = update(init(0), 1, "play")
    m_hint = update(m_play, 1, "hint")
    m_bad = update(m_hint, 1, "answer 9")
    m_round2 = update(m_bad, 1, "answer 2")
    m_hinted = update(update(update(update(m_round2, 1, "hint"), 1, "hint"), 1, "hint"), 1, "hint")
    m_hint.challenge.hints == 1
        and m_hint.challenge.debt == 20
        and Str.contains(m_hint.last_reply, "HINT 1/3 (+20 debt")
        and m_bad.challenge.lives == 3
        and m_bad.challenge.round_num == 1
        and m_bad.last_error == "ERROR_answer_must_be_1_to_4"
        and m_bad.challenge.hints == 1
        and m_bad.challenge.debt == 20
        and m_round2.challenge.round_num == 2
        and m_round2.challenge.score == 100
        and m_round2.challenge.debt == 20
        and m_round2.challenge.hints == 0
        and m_hinted.challenge.hints == 3
        and m_hinted.challenge.debt == 140
        and m_hinted.last_error == "ERROR_no_hints_left_this_round"
        and !Str.contains(buttons_row(m_hinted), "[hint]")
        and snapshot(restore(snapshot(m_hinted))) == snapshot(m_hinted)
        and restore(snapshot(m_hinted)).challenge.score == 100
        and restore(snapshot(m_hinted)).challenge.debt == 140
        and restore(snapshot(m_hinted)).challenge.hints == 3
        and records(restore(snapshot(m_hinted))) == records(m_hinted)
        and Str.contains(records(m_hinted), "\"challenge\"")
}

expect {
    # Legacy idle behaviour is byte-identical: help, quit, bare digits,
    # records/snapshot carry no challenge, and a literal legacy FE1
    # snapshot restores and re-snapshots to the exact same bytes.
    legacy = "{\"v\":\"FE1\",\"store_files\":[{\"name\":\"readme.md\",\"blake3\":\"abc\",\"tags\":[\"docs\"],\"mime\":\"text/markdown\",\"size\":128,\"content\":\"hi\"}],\"local_granted\":false,\"selected\":\"readme.md\",\"tag_filter\":\"\",\"last_error\":\"\",\"last_read_ok\":true,\"last_read_content\":\"\",\"last_open_app\":\"docs-viewer\",\"steps\":0,\"last_reply\":\"READY\",\"stdio_lines\":[\"READY\"]}"
    m0 = init(0)
    update(m0, 1, "help").last_reply == help_text
        and update(m0, 1, "quit").last_reply == "BYE"
        and update(m0, 1, "2").last_error == "unknown_command"
        and !Str.contains(snapshot(m0), "\"challenge\"")
        and !Str.contains(records(m0), "\"challenge\"")
        and !Str.contains(view(m0), "CHALLENGE HUD")
        and Str.contains(view(m0), "Buttons: [play] [list] [grant client.file.read] [help] [quit]")
        and Str.contains(stdio_view(m0), "Buttons: [play]")
        and Str.contains(view(m0), "\"id\":\"play\"")
        and !Str.contains(view(m0), "\"id\":\"hint\"")
        and !Str.contains(view(m0), "\"id\":\"next\"")
        and Str.contains(view(m0), "\"id\":\"quit\"")
        and Str.contains(view(m0), "\"id\":\"help\"")
        and restore(legacy).challenge.status == 0
        and snapshot(restore(legacy)) == legacy
}

expect {
    # Traversal and grant protections are untouched during a challenge:
    # a traversal read is refused with zero leaked bytes and the round
    # survives; help during play documents the challenge commands.
    m_play = update(update(init(0), 1, "grant client.file.read"), 1, "play")
    m_attack = update(m_play, 1, "read %2e%2e/outside-secret.txt")
    m_help = update(m_attack, 1, "help")
    m_attack.last_error == "path_traversal_refused"
        and m_attack.last_read_content == ""
        and !m_attack.last_read_ok
        and m_attack.challenge.status == 1
        and m_attack.challenge.round_num == 1
        and m_attack.challenge.lives == 3
        and Str.contains(m_help.last_reply, "answer <n> or bare 1-4")
        and m_help.challenge.status == 1
}

expect {
    # Junk/invalid input: loud ERROR, exact arity, zero challenge and
    # explorer change (score/lives/round/hints/debt/selection/grant).
    m_play = update(update(init(0), 1, "grant client.file.read"), 1, "play")
    m_hint = update(m_play, 1, "hint")
    j1 = update(m_hint, 1, "answer 2 extra")
    j2 = update(m_hint, 1, "play now")
    j3 = update(m_hint, 1, "next")
    j4 = update(m_hint, 1, "hint please")
    j5 = update(m_hint, 1, "frobnicate")
    j6 = update(m_hint, 1, "list junk")
    j7 = update(m_hint, 1, "2 extra")
    m_idle = init(0)
    j8 = update(m_idle, 1, "grant client.file.read extra")
    j9 = update(update(m_idle, 1, "grant client.file.read"), 1, "reset extra")
    j10 = update(m_idle, 1, "answer 2")
    j11 = update(m_idle, 1, "hint")
    unchanged = |m| m.challenge.status == 1 and m.challenge.round_num == 1 and m.challenge.score == 0 and m.challenge.lives == 3 and m.challenge.hints == 1 and m.challenge.debt == 20 and m.selected == "readme.md" and m.local_granted
    j1.last_error == "ERROR_bad_arity_answer"
        and j2.last_error == "ERROR_bad_arity_play"
        and j3.last_error == "ERROR_finish_the_round_first"
        and j4.last_error == "ERROR_bad_arity_hint"
        and j5.last_error == "unknown_command"
        and j6.last_error == "ERROR_bad_arity_list"
        and j7.last_error == "ERROR_bad_arity_2"
        and List.all([j1, j2, j3, j4, j5, j6, j7], unchanged)
        and !j8.local_granted
        and j8.last_error == "ERROR_bad_arity_grant"
        and j9.local_granted
        and j9.last_error == "ERROR_bad_arity_reset"
        and j10.last_error == "ERROR_no_challenge_running"
        and j10.challenge.status == 0
        and j11.last_error == "ERROR_no_challenge_running"
}

expect {
    # Restart/quit/reset cannot wipe penalties: each abandonment adds an
    # escalating charge, debt survives quit + snapshot-restore + reset,
    # and the next start carries it. Explorer defaults still reset.
    m_play = update(update(init(0), 1, "grant client.file.read"), 1, "play")
    m_hint = update(m_play, 1, "hint")
    m_restart = update(m_hint, 1, "restart")
    m_quit = update(m_restart, 1, "quit")
    m_restored = restore(snapshot(m_quit))
    m_resume = update(m_restored, 1, "play")
    m_reset = update(m_resume, 1, "reset")
    m_hint.challenge.debt == 20
        and m_restart.challenge.debt == 70
        and m_restart.challenge.starts == 2
        and m_restart.challenge.round_num == 1
        and m_restart.challenge.score == 0
        and Str.contains(m_restart.last_reply, "+50 debt")
        and m_quit.challenge.status == 0
        and m_quit.challenge.debt == 145
        and Str.contains(m_quit.last_reply, "145 owed")
        and m_restored.challenge.debt == 145
        and m_restored.challenge.starts == 2
        and m_resume.challenge.status == 1
        and m_resume.challenge.debt == 145
        and m_resume.challenge.starts == 3
        and m_reset.challenge.status == 0
        and m_reset.challenge.debt == 245
        and !m_reset.local_granted
        and m_reset.selected == "readme.md"
        and restore(snapshot(m_reset)).challenge.debt == 245
}

expect {
    # Hint debt is settled into the final score; a win escalates the
    # next run to level 2 with 2 lives.
    m_play = update(init(0), 1, "play")
    m_hint = update(m_play, 1, "hint")
    m_won = update(update(update(update(update(update(m_hint, 1, "2"), 1, "3"), 1, "4"), 1, "1"), 1, "3"), 1, "4")
    m_next = update(m_won, 1, "next")
    m_won.challenge.status == 2
        and m_won.challenge.score == 1105
        and m_won.challenge.debt == 0
        and m_won.challenge.level == 2
        and Str.contains(m_won.last_reply, "debt 20 settled")
        and Str.contains(m_won.last_reply, "grade S")
        and m_next.challenge.level == 2
        and m_next.challenge.lives == 2
        and m_next.challenge.starts == 2
        and m_next.challenge.debt == 0
}

expect {
    # A loss is capped at grade F even with banked points, debt is
    # settled, and the retry eases back to level 1 with 3 lives.
    m_play = update(init(0), 1, "play")
    m_round2 = update(m_play, 1, "2")
    m_lost = update(update(update(m_round2, 1, "1"), 1, "1"), 1, "1")
    m_retry = update(m_lost, 1, "next")
    m_round2.challenge.score == 100
        and m_lost.challenge.status == 3
        and m_lost.challenge.score == 70
        and m_lost.challenge.debt == 0
        and m_lost.challenge.level == 1
        and Str.contains(m_lost.last_reply, "grade F")
        and Str.contains(view(m_lost), "Grade F (a loss is capped at F)")
        and m_retry.challenge.lives == 3
        and m_retry.challenge.level == 1
        and m_retry.challenge.score == 0
}

expect {
    # Snapshot compatibility and forged-value bounds: a legacy challenge
    # object without debt/starts/level restores with defaults, an idle
    # campaign object restores its debt, and forged debt/score restore
    # challenge-off. Buttons track the grant state.
    base = "{\"v\":\"FE1\",\"store_files\":[{\"name\":\"readme.md\",\"blake3\":\"abc\",\"tags\":[\"docs\"],\"mime\":\"text/markdown\",\"size\":128,\"content\":\"hi\"}],\"local_granted\":false,\"selected\":\"readme.md\",\"tag_filter\":\"\",\"last_error\":\"\",\"last_read_ok\":true,\"last_read_content\":\"\",\"last_open_app\":\"docs-viewer\",\"steps\":0,\"last_reply\":\"READY\",\"stdio_lines\":[\"READY\"]"
    legacy_ch = restore(Str.concat(base, ",\"challenge\":{\"status\":1,\"round\":2,\"score\":100,\"lives\":3,\"streak\":1,\"hints\":0}}"))
    campaign = restore(Str.concat(base, ",\"challenge\":{\"status\":0,\"round\":0,\"score\":0,\"lives\":3,\"streak\":0,\"hints\":0,\"debt\":145,\"starts\":2,\"level\":1}}"))
    forged_debt = restore(Str.concat(base, ",\"challenge\":{\"status\":1,\"round\":1,\"score\":0,\"lives\":3,\"streak\":0,\"hints\":0,\"debt\":999999,\"starts\":1,\"level\":1}}"))
    forged_score = restore(Str.concat(base, ",\"challenge\":{\"status\":2,\"round\":6,\"score\":9999,\"lives\":3,\"streak\":6,\"hints\":0,\"debt\":0,\"starts\":1,\"level\":2}}"))
    m_granted = update(init(0), 1, "grant client.file.read")
    legacy_ch.challenge.status == 1
        and legacy_ch.challenge.round_num == 2
        and legacy_ch.challenge.debt == 0
        and legacy_ch.challenge.starts == 1
        and legacy_ch.challenge.level == 1
        and campaign.challenge.status == 0
        and campaign.challenge.debt == 145
        and update(campaign, 1, "play").challenge.debt == 145
        and forged_debt.challenge.status == 0
        and forged_debt.challenge.debt == 0
        and forged_score.challenge.status == 0
        and Str.contains(buttons_row(m_granted), "[revoke]")
        and !Str.contains(buttons_row(m_granted), "[grant")
        and Str.contains(view(m_granted), "\"id\":\"revoke\"")
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("file-explorer", "file", id)

expect {
    u = canonical_item_uri("index")
    u == "id.file-explorer/v1:file:index"
        and Primitives.normalize_slug_or("file-explorer item", "fallback") == "file-explorer-item"
}

# Oracle: preview actions only select visible samples and never request a host effect.
expect {
    chosen = update(init(0), 1, "select analysis.ipynb")
    filtered = restore(snapshot(update(chosen, 1, "filter docs")))
    back = update(filtered, 1, "filter all")
    Str.contains(layout(chosen, 360, 640), "select analysis.ipynb")
        and Str.contains(view(chosen), "Suggested viewer: notebook")
        and Str.contains(view(filtered), "Selection outside this filter")
        and !Str.contains(view(filtered), "select analysis.ipynb")
        and !Str.contains(view(filtered), "nbformat")
        and Str.contains(view(filtered), "select readme.md")
        and back.selected == chosen.selected
        and !back.local_granted
        and wants(back) == "{}"
}
