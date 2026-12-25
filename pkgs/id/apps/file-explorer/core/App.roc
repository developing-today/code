import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText

## File Explorer — Composable two-pane `id-layout` explorer over the ID store
## and capability-gated (`client.file.read`) scoped local filesystem.
##
## Features:
## - Two-pane layout solved via `Layout.preset_side_panel` + `Layout.solve`.
## - ID store items with 64-hex BLAKE3 digests, tags, MIME types, sizes, and
##   canonical `open_with` viewer dispatch.
## - Scoped local filesystem disabled by default (`local_granted = false`),
##   exposing zero local files and refusing reads with `missing_file_read_grant`
##   until `grant client.file.read` is issued.
## - Strict path traversal defense rejecting `../`, `..`, `%2e%2e`, `%2E%2E`,
##   leading `/`, `\`, and `escape-link` with `path_traversal_refused` and zero
##   leaked bytes.
## - Deterministic 6-round arcade challenge (`play`/`challenge`) over the
##   seeded store metadata and traversal refusal; see the challenge section
##   below. Idle behaviour, replies, records, and snapshots are unchanged
##   from the legacy explorer (the view only gains the button row/actions).

FileItem : {
    name : Str,
    blake3 : Str,
    tags : List(Str),
    mime : Str,
    size : U64,
    content : Str,
}

## Challenge state. Status: 0 idle, 1 playing, 2 won, 3 lost.
ChallengeState : {
    status : U64,
    round_num : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hints : U64,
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
wants = |_model| "{}"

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
    starts_slash = len > 0 and byte_at(bytes, 0) == 47
    clean = RocText.text_of(bytes)
    low = RocText.text_of(lowercase_bytes(bytes))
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
        match cmd {
            "" => model
            "list" => apply_list(model)
            "select" => apply_select(model, split_first_word(split0.rest).first)
            "read" => apply_read(model, trim_spaces_str(split0.rest))
            "grant" => apply_grant(model, split_first_word(split0.rest).first)
            "revoke" => apply_revoke(model)
            "tag" => {
                split1 = split_first_word(split0.rest)
                apply_tag(model, split1.first, split_first_word(split1.rest).first)
            }
            "open" => apply_open(model, split_first_word(split0.rest).first)
            "filter" => apply_filter(model, split_first_word(split0.rest).first)
            "play" | "challenge" => apply_play(model)
            "answer" => apply_answer(model, split_first_word(split0.rest).first)
            "hint" => apply_hint(model)
            "next" => apply_next(model)
            "restart" => start_challenge(model, "CHALLENGE RESTART: 6 rounds, 3 lives. Answer with answer <n> or bare 1-4.")
            "1" | "2" | "3" | "4" =>
                if model.challenge.status == 1 {
                    apply_answer(model, cmd)
                } else {
                    reply_err(model, "unknown_command")
                }
            "reset" | "clear" => init(0)
            "quit" =>
                if model.challenge.status == 0 {
                    next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, "BYE", ["BYE"])
                } else {
                    quit_challenge(model)
                }
            "help" | "usage" => {
                msg = if model.challenge.status == 0 { help_text } else { challenge_help_text }
                next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, msg, [msg])
            }
            _ => reply_err(model, "unknown_command")
        }
    }
}

help_text : Str
help_text = "COMMANDS: list | select <name> | read <path> | grant client.file.read | revoke | tag <name> <tag> | open <name> | filter <tag> | reset | clear | help | quit"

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

apply_select : Model, Str -> Model
apply_select = |model, name| {
    if name == "" {
        reply_err(model, "missing_name")
    } else if is_path_traversal(name) {
        reply_err(model, "path_traversal_refused")
    } else {
        match find_item(model.store_files, name) {
            Ok(it) => {
                app_id = open_with_for(it.name)
                reply = "SELECTED store:${it.name} open_with=${app_id}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_id, reply, [reply])
            }
            Err(_) =>
                if !model.local_granted {
                    reply_err(model, "missing_file_read_grant")
                } else {
                    match find_item(make_local_files({}), name) {
                        Ok(it) => {
                            app_id = open_with_for(it.name)
                            reply = "SELECTED local:${it.name} open_with=${app_id}"
                            next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_id, reply, [reply])
                        }
                        Err(_) => reply_err(model, "not_found")
                    }
                }
        }
    }
}

apply_read : Model, Str -> Model
apply_read = |model, path| {
    if path == "" {
        reply_err(model, "missing_path")
    } else if is_path_traversal(path) {
        reply_err(model, "path_traversal_refused")
    } else {
        match find_item(model.store_files, path) {
            Ok(it) => {
                reply = "READ_OK ${it.name} ${Line.sanitize(it.content)}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", Bool.True, it.content, model.last_open_app, reply, [reply])
            }
            Err(_) =>
                if !model.local_granted {
                    reply_err(model, "missing_file_read_grant")
                } else {
                    match find_item(make_local_files({}), path) {
                        Ok(it) => {
                            reply = "READ_OK ${it.name} ${Line.sanitize(it.content)}"
                            next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", Bool.True, it.content, model.last_open_app, reply, [reply])
                        }
                        Err(_) => reply_err(model, "not_found")
                    }
                }
        }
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
# A correct answer banks 75 + 25*round, plus 10 per current streak, minus
# 20 per hint used this round (max 3 staged hints per round). A wrong
# answer costs 10 points (floor 0), resets the streak, and costs one of
# 3 lives; the round is retried until cleared or lives run out.
# The challenge never reads files, grants/revokes access, or touches the
# selected file, filter, store, or last read: explorer commands keep
# working during play (with traversal/grant protections untouched), and
# idle replies/records/snapshots stay byte-identical to the legacy app.

idle_challenge : ChallengeState
idle_challenge = { status: 0, round_num: 0, score: 0, lives: 3, streak: 0, hints: 0 }

button_row : Str
button_row = "[Play] [Hint] [Next] [Quit] [Help]"

challenge_help_text : Str
challenge_help_text = "COMMANDS: list | select <name> | read <path> | grant client.file.read | revoke | tag <name> <tag> | open <name> | filter <tag> | reset | clear | help | quit | CHALLENGE: play/challenge | answer <n> or bare 1-4 | hint (-20 award, max 3 per round) | next (restart after win/lose) | restart | quit leaves the challenge"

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
    if score >= 1000 { "S" } else if score >= 850 { "A" } else if score >= 650 { "B" } else if score >= 400 { "C" } else { "D" }

challenge_hud : ChallengeState -> Str
challenge_hud = |ch|
    "CHALLENGE HUD Round ${U64.to_str(ch.round_num)}/6 Score: ${U64.to_str(ch.score)} Lives: ${U64.to_str(ch.lives)} Streak: ${U64.to_str(ch.streak)} Hints: ${U64.to_str(ch.hints)}/3"

# HUD/prompt lines exist only during or after a challenge, never when idle.
challenge_lines : ChallengeState -> List(Str)
challenge_lines = |ch| {
    if ch.status == 1 {
        head = if ch.lives == 1 {
            [challenge_hud(ch), "DANGER: last life - one more wrong answer ends the challenge."]
        } else {
            [challenge_hud(ch)]
        }
        List.concat(head, [
            "Round ${U64.to_str(ch.round_num)}/6: ${challenge_prompt(ch.round_num)}",
            challenge_options(ch.round_num),
            "Answer with answer <n> or bare 1-4. hint costs 20 off this round award. quit leaves the challenge.",
        ])
    } else if ch.status == 2 {
        [challenge_hud(ch), "YOU WIN! Challenge complete. Grade ${challenge_grade(ch.score)}. Type next to play again or quit to leave."]
    } else if ch.status == 3 {
        [challenge_hud(ch), "GAME OVER. Challenge complete. Grade ${challenge_grade(ch.score)}. Type next to retry or quit to leave."]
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

start_challenge : Model, Str -> Model
start_challenge = |model, msg| {
    ch = { status: 1, round_num: 1, score: 0, lives: 3, streak: 0, hints: 0 }
    challenge_reply(model, ch, msg, [msg])
}

challenge_reminder : Model, Str -> Model
challenge_reminder = |model, msg|
    challenge_reply(model, model.challenge, msg, [msg])

apply_play : Model -> Model
apply_play = |model| {
    if model.challenge.status == 1 {
        challenge_reminder(model, "CHALLENGE already running at round ${U64.to_str(model.challenge.round_num)}/6. Answer, hint, restart, or quit.")
    } else {
        start_challenge(model, "CHALLENGE START: 6 rounds, 3 lives. Answer with answer <n> or bare 1-4.")
    }
}

apply_next : Model -> Model
apply_next = |model| {
    if model.challenge.status == 1 {
        challenge_reminder(model, "Finish round ${U64.to_str(model.challenge.round_num)}/6 first: answer, hint, restart, or quit. next restarts after a win or loss.")
    } else if model.challenge.status == 0 {
        start_challenge(model, "CHALLENGE START: 6 rounds, 3 lives. Answer with answer <n> or bare 1-4.")
    } else {
        start_challenge(model, "CHALLENGE RESTART: 6 rounds, 3 lives. Answer with answer <n> or bare 1-4.")
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    msg = "CHALLENGE QUIT at round ${U64.to_str(model.challenge.round_num)}/6 with score ${U64.to_str(model.challenge.score)}. Type play to start again."
    challenge_reply(model, idle_challenge, msg, [msg])
}

apply_hint : Model -> Model
apply_hint = |model| {
    ch = model.challenge
    if ch.status != 1 {
        msg = "No challenge running. Type play to start, then hint during a round."
        challenge_reply(model, ch, msg, [msg])
    } else if ch.hints >= 3 {
        msg = "HINT 3/3: ${challenge_hint_text(ch.round_num, 3)} No hints left this round; no extra cost."
        challenge_reply(model, ch, msg, [msg])
    } else {
        hints = ch.hints + 1
        next_ch = { status: ch.status, round_num: ch.round_num, score: ch.score, lives: ch.lives, streak: ch.streak, hints: hints }
        msg = "HINT ${U64.to_str(hints)}/3 (-20 award): ${challenge_hint_text(ch.round_num, hints)}"
        challenge_reply(model, next_ch, msg, [msg])
    }
}

apply_answer : Model, Str -> Model
apply_answer = |model, pick_text| {
    ch = model.challenge
    if ch.status != 1 {
        msg = "No challenge running. Type play to start, then answer <n> or bare 1-4."
        challenge_reply(model, ch, msg, [msg])
    } else if pick_text != "1" and pick_text != "2" and pick_text != "3" and pick_text != "4" {
        msg = "Invalid answer: use answer <n> or bare 1-4. No life lost."
        challenge_reply(model, ch, msg, [msg])
    } else {
        pick = if pick_text == "1" { 1 } else if pick_text == "2" { 2 } else if pick_text == "3" { 3 } else { 4 }
        settle_answer(model, pick)
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    ch = model.challenge
    if pick == challenge_answer(ch.round_num) {
        award = 75 + 25 * ch.round_num + 10 * ch.streak - 20 * ch.hints
        score = ch.score + award
        streak = ch.streak + 1
        if ch.round_num >= 6 {
            next_ch = { status: 2, round_num: 6, score: score, lives: ch.lives, streak: streak, hints: 0 }
            msg = "Correct! +${U64.to_str(award)} points. YOU WIN! Final score ${U64.to_str(score)} (grade ${challenge_grade(score)}). Type next to play again or quit to leave."
            challenge_reply(model, next_ch, msg, [msg])
        } else {
            next_ch = { status: 1, round_num: ch.round_num + 1, score: score, lives: ch.lives, streak: streak, hints: 0 }
            msg = "Correct! +${U64.to_str(award)} points. Streak ${U64.to_str(streak)}. Round ${U64.to_str(next_ch.round_num)}/6 is harder."
            challenge_reply(model, next_ch, msg, [msg])
        }
    } else {
        score = if ch.score >= 10 { ch.score - 10 } else { 0 }
        lives = ch.lives - 1
        if lives == 0 {
            next_ch = { status: 3, round_num: ch.round_num, score: score, lives: 0, streak: 0, hints: ch.hints }
            msg = "Wrong. GAME OVER: out of lives. The correct answer was ${challenge_answer_text(ch.round_num)}. Final score ${U64.to_str(score)} (grade ${challenge_grade(score)}). Type next to retry or quit to leave."
            challenge_reply(model, next_ch, msg, [msg])
        } else {
            next_ch = { status: 1, round_num: ch.round_num, score: score, lives: lives, streak: 0, hints: ch.hints }
            msg = "Wrong choice. -10 points, streak reset, ${U64.to_str(lives)} lives left. Retry round ${U64.to_str(ch.round_num)}/6."
            challenge_reply(model, next_ch, msg, [msg])
        }
    }
}

# --- Composable id-layout (preset_side_panel + solve) & Semantic UI --------

explorer_tree = |seed_dim| {
    # Dynamic branch prevents Roc nightly's wasm32 specializer from exponentially
    # unrolling recursive `Layout.solve` over a compile-time constant `LayoutNode`.
    name = if seed_dim == 999999 { "single" } else { "side_panel" }
    match Layout.preset(name) {
        Ok(node) => node
        Err(_) => Layout.preset_side_panel
    }
}

solve_pane_count : U64, U64 -> { count : U64, bp_str : Str }
solve_pane_count = |width, height| {
    w_u32 = clamp_u32(width, 1280)
    h_u32 = clamp_u32(height, 800)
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
    solved = Layout.solve(tree, { x: 0.U32, y: 0.U32, width: w_u32, height: h_u32 })
    { count: List.len(solved), bp_str: bp_str }
}

view : Model -> Str
view = |model| layout(model, if model.steps == 999999 { 999999 } else { 1280 }, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    solved = solve_pane_count(width, height)

    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)

    tree_entries = List.concat(
        List.map(s_items, |it| {
            mark = if it.name == model.selected { "* " } else { "  " }
            Ui.item_text("${mark}[store] ${it.name} -> ${open_with_for(it.name)}")
        }),
        List.map(l_items, |it| {
            mark = if it.name == model.selected { "* " } else { "  " }
            Ui.item_text("${mark}[local] ${it.name} -> ${open_with_for(it.name)}")
        }),
    )
    sidebar_pane = Ui.sidebar("Files", [
        Ui.heading(2, "ID Store (${U64.to_str(List.len(s_items))}) / Local (${U64.to_str(List.len(l_items))})"),
        Ui.list("unordered", if List.is_empty(tree_entries) { [Ui.item_text("(no matching files)")] } else { tree_entries }),
    ])

    all_vis = List.concat(model.store_files, visible_local(model))
    preview_children = match find_item(all_vis, model.selected) {
        Ok(it) => [
            Ui.heading(2, it.name),
            Ui.note("mime=${it.mime} size=${U64.to_str(it.size)} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")}"),
            Ui.note("blake3=${it.blake3}"),
            Ui.text(it.content),
        ]
        Err(_) => [Ui.text("Select a file to preview.")]
    }
    preview_pane = Ui.panel("Preview", preview_children)

    body = if solved.bp_str == "sm" {
        Ui.section("Explorer Compact", [sidebar_pane, preview_pane])
    } else {
        Ui.split("h", [30, 70], [sidebar_pane, preview_pane])
    }

    status = Ui.status_bar_text(
        "File Explorer",
        "panes=${U64.to_str(solved.count)} bp=${solved.bp_str} granted=${bool_to_str(model.local_granted)} selected=${model.selected} | ${model.last_reply}",
    )
    hud_nodes = List.map(challenge_lines(model.challenge), |line| Ui.text(line))
    view_help = if model.challenge.status == 0 { help_text } else { challenge_help_text }
    page_children = List.concat(
        List.concat([body, Ui.text(button_row)], hud_nodes),
        [Ui.text(view_help), status],
    )
    doc = Ui.doc(
        "File Explorer",
        Ui.document([Ui.page("File Explorer", page_children)]),
        [
            Ui.action("play", "play", "Play"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
            Ui.action("list", "list", "List Files"),
            Ui.action("grant", "grant client.file.read", "Grant Local Read"),
            Ui.action("revoke", "revoke", "Revoke Local Read"),
            Ui.action("reset", "reset", "Reset Explorer"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| {
    if model.challenge.status == 0 {
        Line.format_lines(model.stdio_lines)
    } else {
        Line.format_lines(List.concat(model.stdio_lines, List.append(challenge_lines(model.challenge), button_row)))
    }
}

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

encode_file_item : FileItem -> RocJson
encode_file_item = |it| {
    RocJson.Object([
        { key: "name", value: RocJson.String(it.name) },
        { key: "blake3", value: RocJson.String(it.blake3) },
        { key: "tags", value: RocJson.from_strings(it.tags) },
        { key: "mime", value: RocJson.String(it.mime) },
        { key: "size", value: RocJson.Number(U64.to_str(it.size)) },
        { key: "open_with", value: RocJson.String(open_with_for(it.name)) },
    ])
}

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
        { key: "store_files", value: RocJson.Array(List.map(s_items, encode_file_item)) },
        { key: "local_files", value: RocJson.Array(List.map(l_items, encode_file_item)) },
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
    ])
}

# Empty when idle, so idle records/snapshots keep their legacy bytes.
challenge_json_fields : ChallengeState -> List({ key : Str, value : RocJson })
challenge_json_fields = |ch|
    if ch.status == 0 { [] } else { [{ key: "challenge", value: challenge_json(ch) }] }

snapshot : Model -> Str
snapshot = |model| {
    store_j = List.map(model.store_files, |it| {
        RocJson.Object([
            { key: "name", value: RocJson.String(it.name) },
            { key: "blake3", value: RocJson.String(it.blake3) },
            { key: "tags", value: RocJson.from_strings(it.tags) },
            { key: "mime", value: RocJson.String(it.mime) },
            { key: "size", value: RocJson.Number(U64.to_str(it.size)) },
            { key: "content", value: RocJson.String(it.content) },
        ])
    })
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
                store = if List.is_empty(restored_store) { make_store_files({}) } else { restored_store }
                reply = RocJson.get_string_or(doc, "last_reply", "RESTORED")
                lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                {
                    store_files: store,
                    local_granted: RocJson.get_bool_or(doc, "local_granted", Bool.False),
                    selected: RocJson.get_string_or(doc, "selected", "readme.md"),
                    tag_filter: RocJson.get_string_or(doc, "tag_filter", ""),
                    last_error: RocJson.get_string_or(doc, "last_error", ""),
                    last_read_ok: RocJson.get_bool_or(doc, "last_read_ok", Bool.True),
                    last_read_content: RocJson.get_string_or(doc, "last_read_content", ""),
                    last_open_app: RocJson.get_string_or(doc, "last_open_app", "docs-viewer"),
                    steps: RocJson.get_number_u64_or(doc, "steps", 0),
                    last_reply: reply,
                    stdio_lines: if List.is_empty(lines) { [reply] } else { lines },
                    challenge: restore_challenge(doc),
                }
            }
    }
}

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
        valid = status >= 1 and status <= 3
            and round_num >= 1 and round_num <= 6
            and score <= 1125
            and lives <= 3
            and streak <= 6
            and hints <= 3
            and (status != 1 or lives >= 1)
            and (status != 2 or (round_num == 6 and lives >= 1))
            and (status != 3 or lives == 0)
        if valid {
            { status: status, round_num: round_num, score: score, lives: lives, streak: streak, hints: hints }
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
    if idx >= len { len } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 and byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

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
    if end_i > 0 and (byte_at(bytes, end_i - 1) == 32 or byte_at(bytes, end_i - 1) == 9) { trim_sp_end(bytes, end_i - 1) } else { end_i }

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), lower_byte))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bs| List.map(bs, lower_byte)

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

is_hex64 : Str -> Bool
is_hex64 = |s| {
    bytes = Str.to_utf8(s)
    List.len(bytes) == 64
        and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))
}

# --- Unit Expect Tests -----------------------------------------------------

expect {
    # Composable id-layout preset_side_panel two-pane solve
    solved = solve_pane_count(1280, 800)
    solved.count == 2 and solved.bp_str == "xl"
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
        and Str.contains(stdio_view(m_play), "[Play] [Hint] [Next] [Quit] [Help]")
        and m_won.challenge.status == 2
        and m_won.challenge.round_num == 6
        and m_won.challenge.score == 1125
        and m_won.challenge.streak == 6
        and m_won.challenge.lives == 3
        and challenge_grade(m_won.challenge.score) == "S"
        and Str.contains(m_won.last_reply, "YOU WIN!")
        and Str.contains(m_won.last_reply, "grade S")
        and Str.contains(view(m_won), "CHALLENGE HUD Round 6/6")
        and Str.contains(view(m_won), "[Play] [Hint] [Next] [Quit] [Help]")
        and m_won.local_granted
        and m_won.selected == "notes.md"
        and Str.contains(m_won.last_read_content, "Scoped Local Note")
        and snapshot(restore(snapshot(m_won))) == snapshot(m_won)
}

expect {
    # Challenge loss to completion: three wrong answers cost all 3 lives,
    # DANGER shows on the last life, grade D, next restarts, quit leaves.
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
        and challenge_grade(m_lost.challenge.score) == "D"
        and Str.contains(m_lost.last_reply, "GAME OVER")
        and Str.contains(m_lost.last_reply, "grade D")
        and Str.contains(m_lost.last_reply, "2) readme.md")
        and Str.contains(view(m_lost), "GAME OVER")
        and snapshot(restore(snapshot(m_lost))) == snapshot(m_lost)
        and m_again.challenge.status == 1
        and m_again.challenge.round_num == 1
        and m_again.challenge.lives == 3
        and m_again.challenge.score == 0
        and m_quit.challenge.status == 0
        and Str.contains(m_quit.last_reply, "CHALLENGE QUIT")
        and !Str.contains(snapshot(m_quit), "\"challenge\"")
}

expect {
    # Hints cost 20 award each (max 3 per round, then free repeats),
    # invalid answers cost no life, and mid-challenge snapshot round-trips.
    m_play = update(init(0), 1, "play")
    m_hint = update(m_play, 1, "hint")
    m_bad = update(m_hint, 1, "answer 9")
    m_round2 = update(m_bad, 1, "answer 2")
    m_hinted = update(update(update(update(m_round2, 1, "hint"), 1, "hint"), 1, "hint"), 1, "hint")
    m_hint.challenge.hints == 1
        and Str.contains(m_hint.last_reply, "HINT 1/3 (-20 award)")
        and m_bad.challenge.lives == 3
        and m_bad.challenge.round_num == 1
        and Str.contains(m_bad.last_reply, "No life lost")
        and m_round2.challenge.round_num == 2
        and m_round2.challenge.score == 80
        and m_round2.challenge.hints == 0
        and m_hinted.challenge.hints == 3
        and Str.contains(m_hinted.last_reply, "No hints left")
        and snapshot(restore(snapshot(m_hinted))) == snapshot(m_hinted)
        and restore(snapshot(m_hinted)).challenge.score == 80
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
        and Str.contains(view(m0), "[Play] [Hint] [Next] [Quit] [Help]")
        and Str.contains(view(m0), "\"id\":\"play\"")
        and Str.contains(view(m0), "\"id\":\"hint\"")
        and Str.contains(view(m0), "\"id\":\"next\"")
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
