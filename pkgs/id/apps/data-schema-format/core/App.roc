# ABI.md drift audit (Run 116, 2026-12-27T01:11:27Z, base_sha a3412fa9720c): verified
# `program` 8-callback record (`init`, `update`, `view`, `layout`, `records`,
# `wants`, `snapshot`, `restore`) against `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-web-wasm/ABI.md`, and `stdio_program` 3-callback record
# (`init`, `update`, `view`) against `pkgs/id/examples/roc-stdio/platform.roc`; zero drift.
# Refs #20792, Refs #20785
import kit.Commands
import kit.Panel
import graph.Graph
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

## A parsed document. Numbers keep their exact text, so nothing is rounded.
Value := [Null, Bool(Bool), Num(Str), Text(Str), Arr(List(Value)), Obj(List({ key : Str, value : Value }))]

## A KDL node: name, arguments, properties, children and whether it had a
## children block (an empty block is kept as `{}`).
KNode := [Node(Str, List(Value), List({ key : Str, value : Value }), List(KNode), Bool)]

## The first problem found, at a byte offset of the document.
Problem : { at : U64, msg : Str }

## `syntax` is 0 for JSON, 1 for TOML and 2 for KDL. `lines` is the document
## being edited. `action` is the last successful operation: "" shows the
## draft, "format", "minify" and "check" show their result, and "from json"
## (or toml, kdl) shows a document converted from that syntax.
## Challenge fields are all zero/false/empty while idle, so idle snapshots
## and records stay byte-identical. `chal_state` is 0 off, 1 playing,
## 2 won and 3 lost; `chal_saved_*` holds the pre-challenge view for quit.
Model : { syntax : U64, lines : List(Str), action : Str, output : List(Str), rev : U64, pinned : Bool, message : Str, ok : Bool, chal_state : U64, chal_level : U64, chal_round : U64, chal_score : U64, chal_banked : U64, chal_lives : U64, chal_streak : U64, chal_hint : Bool, chal_seed : U64, chal_debt : U64, chal_saved_output : List(Str), chal_saved_message : Str, chal_saved_ok : Bool }

title = "JSON, KDL & TOML Formatter"
app_id = "data-schema-format"
help = "Enter json, toml or kdl and a one-line document, or add more lines with add. Then enter format, minify or check, convert with to json, to toml or to kdl, or pin/unpin. Enter challenge for the arcade counting game, or status for its banked score and level."

max_line : U64
max_line = 1000

max_lines : U64
max_lines = 200

max_bytes : U64
max_bytes = 16000

max_depth : U64
max_depth = 64

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| {
    hud = if model.chal_state == 0 { [] } else { [chal_hud(model)] }
    buttons =
        if model.chal_state == 0 {
            "Buttons: [Challenge] [Example] [Format] [Minify] [Check] [Help]"
        } else if model.chal_state == 1 {
            "Buttons: [Hint] [Reset] [Status] [Quit] [Help]"
        } else {
            "Buttons: [Next] [Challenge] [Reset] [Status] [Quit] [Help]"
        }
    { app_id, title, lines: List.concat(model.output, List.concat(hud, [buttons])), message: model.message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

init : U64 -> Model
init = |seed| { syntax: 0, lines: [], action: "", output: [], rev: 0, pinned: Bool.False, message: help, ok: Bool.True, chal_state: 0, chal_level: 0, chal_round: 0, chal_score: 0, chal_banked: 0, chal_lives: 0, chal_streak: 0, chal_hint: Bool.False, chal_seed: seed % 100000, chal_debt: 0, chal_saved_output: [], chal_saved_message: "", chal_saved_ok: Bool.True }

example : Model -> Model
example = |model| {
    loaded = apply(model, "json {\"name\":\"id\",\"tags\":[\"roc\",\"kdl\"],\"size\":{\"w\":3,\"h\":2}}")
    apply(loaded, "format")
}

## Button labels and terminals may send "Help"/"Reset"/"Example"; the kit
## reader only matches lowercase, so canonicalize a whole-line verb first.
## Document payloads are untouched: only a lone verb word is rewritten.
canonical_line : Str -> Str
canonical_line = |raw| {
    parts = split_command(raw)
    if parts.rest == "" and List.contains(["help", "reset", "example"], parts.command) {
        parts.command
    } else {
        raw
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw_input| {
    raw = canonical_line(raw_input)
    match Commands.read(raw, max_line) {
        TooLong => Commands.fail(model, "Use at most ${max_line.to_str()} UTF-8 bytes on one line. Add longer documents line by line with add.")
        Multiline => Commands.fail(model, "Enter one line at a time. Add each line of a longer document with add.")
        Help =>
            if model.chal_state == 0 {
                { ..model, ok: Bool.True, message: help }
            } else {
                chal_present(model, "Challenge help: answer <n> or a bare number answers, hint costs ${chal_hint_cost_for(model.chal_level).to_str()} points (on credit if your score cannot pay yet), next banks a finished run into a harder level, quit/off restores your document.", Bool.True)
            }
        Reset =>
            if model.chal_state == 1 {
                # Restart the same level; document, saved view and banked stay.
                chal_begin(model, model.chal_level, model.chal_banked, model.chal_seed + 1)
            } else if model.chal_state == 0 {
                { ..init(model.chal_seed), chal_banked: model.chal_banked, chal_level: model.chal_level, pinned: model.pinned, rev: model.rev + 1 }
            } else {
                chal_begin(model, model.chal_level, model.chal_banked + model.chal_score, model.chal_seed + 1)
            }
        Example =>
            if model.chal_state == 0 {
                example(model)
            } else {
                chal_present(model, "DANGER: a challenge is in progress, so the example is paused. Answer, enter next after finishing, or quit/off first.", Bool.False)
            }
        Submit(_words) => apply(model, raw)
    }
}

syntax_name : U64 -> Str
syntax_name = |syntax| if syntax == 1 { "TOML" } else if syntax == 2 { "KDL" } else { "JSON" }

syntax_word : U64 -> Str
syntax_word = |syntax| if syntax == 1 { "toml" } else if syntax == 2 { "kdl" } else { "json" }

syntax_of : Str -> U64
syntax_of = |word| if word == "json" { 0 } else if word == "toml" { 1 } else if word == "kdl" { 2 } else { 3 }

## The command word and the rest of the line, with its spacing kept.
split_command : Str -> { command : Str, rest : Str, rest_bad_ctl : Bool }
split_command = |raw| {
    bytes = drop_trailing_space(drop_leading_space(Str.to_utf8(raw)))
    word = List.take_first(bytes, first_space(bytes, 0))
    rest = drop_leading_space(List.drop_first(bytes, List.len(word)))
    {
        command: lower_ascii(bytes_to_str(word)),
        rest: bytes_to_str(rest),
        rest_bad_ctl: List.any(rest, |b| b < 32 and b != 9),
    }
}

first_space : List(U8), U64 -> U64
first_space = |bytes, i| {
    c = byte(bytes, i)
    if i >= List.len(bytes) or c == 32 or c == 9 { i } else { first_space(bytes, i + 1) }
}

is_space = |c| c == 32 or c == 9 or c == 10 or c == 13

drop_leading_space : List(U8) -> List(U8)
drop_leading_space = |bytes| if is_space(List.first(bytes) ?? 0) and List.len(bytes) > 0 { drop_leading_space(List.drop_first(bytes, 1)) } else { bytes }

drop_trailing_space : List(U8) -> List(U8)
drop_trailing_space = |bytes| if is_space(List.last(bytes) ?? 0) and List.len(bytes) > 0 { drop_trailing_space(List.drop_last(bytes, 1)) } else { bytes }

apply : Model, Str -> Model
apply = |model, raw| {
    parts = split_command(raw)
    command = chal_alias(parts.command)
    rest = parts.rest
    chosen = syntax_of(command)
    if command == "" and rest == "" {
        if model.chal_state == 0 {
            { ..model, ok: Bool.True, message: help }
        } else {
            chal_present(model, "Status: ${chal_hud(model)}", Bool.True)
        }
    } else if command == "status" and rest == "" {
        if model.chal_state == 0 {
            { ..model, ok: Bool.True, message: "No challenge is running. Banked: ${model.chal_banked.to_str()}. Enter challenge to play at level ${U64.to_str(if model.chal_level == 0 { 1 } else { model.chal_level })}." }
        } else {
            chal_present(model, "Status: ${chal_hud(model)}", Bool.True)
        }
    } else if command == "challenge" and rest == "" {
        chal_start(model)
    } else if (command == "quit" or command == "off") and rest == "" {
        if model.chal_state == 0 {
            Commands.fail(model, "No challenge is running. Enter challenge to start one.")
        } else {
            chal_quit(model)
        }
    } else if command == "hint" and rest == "" {
        if model.chal_state == 1 {
            chal_use_hint(model)
        } else if model.chal_state == 0 {
            Commands.fail(model, "No challenge is running. Enter challenge to start one.")
        } else {
            chal_present(model, "This run is finished. Enter next for a harder run that banks your score, or quit/off.", Bool.False)
        }
    } else if command == "next" and rest == "" {
        if model.chal_state == 0 {
            chal_start(model)
        } else if model.chal_state == 1 {
            chal_present(model, "Finish this run first: answer the round, or quit/off to abandon it. Next banks a finished run into a harder level.", Bool.False)
        } else {
            chal_next(model)
        }
    } else if command == "answer" or (rest == "" and chal_is_number(command)) {
        guess = if command == "answer" { rest } else { command }
        if model.chal_state == 0 {
            Commands.fail(model, "No challenge is running. Enter challenge to start one.")
        } else if model.chal_state != 1 {
            chal_present(model, "This run is finished. Enter next for a harder run that banks your score, or quit/off.", Bool.False)
        } else {
            match parse_u64_str(guess) {
                Ok(n) => chal_answer(model, n)
                Err(_) => chal_present(model, "Answer with a whole number, like answer 5 or just 5. No life lost.", Bool.False)
            }
        }
    } else if command == "help" and rest == "" {
        if model.chal_state == 0 {
            { ..model, ok: Bool.True, message: help }
        } else {
            chal_present(model, "Challenge help: answer <n> or a bare number answers, hint costs ${chal_hint_cost_for(model.chal_level).to_str()} points (on credit if your score cannot pay yet), next banks a finished run into a harder level, quit/off restores your document.", Bool.True)
        }
    } else if rest != "" and List.contains(["challenge", "quit", "off", "hint", "next", "help", "example", "reset", "undo", "clear", "pin", "unpin", "format", "minify", "check", "status"], command) {
        if model.chal_state == 0 {
            Commands.fail(model, "${command} takes no extra words. Enter ${command} on its own.")
        } else {
            chal_present(model, "${command} takes no extra words. Enter ${command} on its own.", Bool.False)
        }
    } else if model.chal_state != 0 {
        chal_present(model, "DANGER: challenge mode pauses document commands and leaves your document untouched. Answer, use hint, or quit/off to restore it.", Bool.False)
    } else if chosen < 3 {
        if rest == "" {
            settled(model, { ..model, syntax: chosen, action: "" })
        } else if parts.rest_bad_ctl {
            Commands.fail(model, "Control characters other than tabs are not allowed in a document line.")
        } else {
            settled(model, { ..model, syntax: chosen, lines: [rest], action: "" })
        }
    } else if command == "add" {
        total = List.fold(model.lines, Str.count_utf8_bytes(rest), |sum, line| sum + Str.count_utf8_bytes(line) + 1)
        if parts.rest_bad_ctl {
            Commands.fail(model, "Control characters other than tabs are not allowed in a document line.")
        } else if List.len(model.lines) >= max_lines or total > max_bytes {
            Commands.fail(model, "A document holds at most ${max_lines.to_str()} lines and ${max_bytes.to_str()} bytes.")
        } else {
            settled(model, { ..model, lines: List.append(model.lines, rest), action: "" })
        }
    } else if command == "undo" and rest == "" {
        if List.is_empty(model.lines) {
            Commands.fail(model, "There is no line to remove.")
        } else {
            settled(model, { ..model, lines: List.drop_last(model.lines, 1), action: "" })
        }
    } else if command == "pin" and rest == "" {
        { ..model, pinned: Bool.True, rev: model.rev + 1, ok: Bool.True, message: "Workspace pinned (persistence_hint: pinned_permanent)." }
    } else if command == "unpin" and rest == "" {
        { ..model, pinned: Bool.False, rev: model.rev + 1, ok: Bool.True, message: "Workspace unpinned (persistence_hint: auto_saved)." }
    } else if command == "clear" and rest == "" {
        settled(model, { ..model, lines: [], action: "" })
    } else if (command == "format" or command == "minify" or command == "check") and rest == "" {
        settled(model, { ..model, action: command })
    } else if command == "to" {
        target = syntax_of(lower_ascii(rest))
        if target >= 3 {
            Commands.fail(model, "Convert with to json, to toml or to kdl.")
        } else if target == model.syntax {
            Commands.fail(model, "The document is already ${syntax_name(target)}. Enter format to tidy it.")
        } else {
            match convert(model.syntax, target, model.lines) {
                Ok(lines) =>
                    if List.len(lines) > max_lines or doc_total_bytes(lines) > max_bytes or List.any(lines, |l| Str.count_utf8_bytes(l) > max_line) {
                        Commands.fail(model, "Converted document exceeds the ${max_lines.to_str()}-line, ${max_line.to_str()}-byte/line, or ${max_bytes.to_str()}-byte document limit.")
                    } else {
                        settled(model, { ..model, syntax: target, lines, action: "from ${syntax_word(model.syntax)}" })
                    }
                Err(message) => Commands.fail(model, message)
            }
        }
    } else {
        Commands.fail(model, "Unknown command. Enter help to see the commands.")
    }
}

# --- arcade challenge ---------------------------------------------------------
## Five escalating rounds derived from the app's own logic: JSON value
## counting, TOML formatting, KDL node counting, JSON minifying and
## JSON-to-KDL conversion. `next` banks a finished run and raises the
## level, which enlarges every document. The document is never touched.

chal_rounds : U64
chal_rounds = 5

## Hint price rises with level so it never becomes pocket change, and
## lives drop at level 10: escalation is more than bigger documents.
chal_hint_cost_for : U64 -> U64
chal_hint_cost_for = |level| 30 + 10 * (if level > 0 { level - 1 } else { 0 })

chal_lives_for : U64 -> U64
chal_lives_for = |level| if level >= 10 { 2 } else { 3 }

## Case is already folded by split_command; aliases fold to the one
## canonical verb, so buttons, text box and terminal agree.
chal_alias : Str -> Str
chal_alias = |command|
    if command == "play" or command == "start" {
        "challenge"
    } else if command == "exit" or command == "stop" {
        "quit"
    } else if command == "continue" {
        "next"
    } else if command == "clue" {
        "hint"
    } else if command == "guess" {
        "answer"
    } else if command == "score" {
        "status"
    } else if command == "fmt" {
        "format"
    } else if command == "validate" {
        "check"
    } else {
        command
    }

chal_max_level : U64
chal_max_level = 20

chal_is_number : Str -> Bool
chal_is_number = |text| {
    bytes = Str.to_utf8(text)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

chal_hud : Model -> Str
chal_hud = |model| {
    debt = if model.chal_debt > 0 { " | Hint debt: ${model.chal_debt.to_str()}" } else { "" }
    "HUD Goal: clear ${chal_rounds.to_str()} rounds | Level ${model.chal_level.to_str()} Round ${model.chal_round.to_str()}/${chal_rounds.to_str()} | Score: ${model.chal_score.to_str()} Banked: ${model.chal_banked.to_str()} | Lives: ${model.chal_lives.to_str()} | Streak: ${model.chal_streak.to_str()}${debt}"
}

chal_grade : Model -> Str
chal_grade = |model| {
    lift = 250 * (if model.chal_level > 0 { model.chal_level - 1 } else { 0 })
    if model.chal_score >= 900 + lift {
        "S"
    } else if model.chal_score >= 700 + lift {
        "A"
    } else if model.chal_score >= 500 + lift {
        "B"
    } else if model.chal_score >= 300 + lift {
        "C"
    } else {
        "D"
    }
}

ChalQuestion : { label : Str, doc : List(Str), ask : Str, hint : Str, answer : U64 }

chal_nums : U64, Str -> Str
chal_nums = |k, sep| Str.join_with(List.map_with_index(List.repeat(0, k), |_, i| U64.to_str(i + 1)), sep)

## The seed rotates which syntax each round asks about and shifts every
## document size, so a memorised answer table (or a reset after a loss
## revealed an answer) does not replay: each new run advances the seed.
chal_question : U64, U64, U64 -> ChalQuestion
chal_question = |level, round, seed| {
    k = level + round + seed % 3
    kind = (round - 1 + seed % 5) % 5 + 1
    if kind == 1 {
        doc = "{\"a\": [${chal_nums(k, ", ")}], \"b\": true}"
        answer = match parse_value(0, [doc]) {
            Ok(value) => value_count(value)
            Err(_) => 0
        }
        { label: "JSON value count", doc: [doc], ask: "How many values does check count, containers included?", hint: "Count the object, the array, every element and true.", answer }
    } else if kind == 2 {
        lines = List.concat(
            List.map_with_index(List.repeat(0, k), |_, i| "k${U64.to_str(i + 1)} = ${U64.to_str(i + 1)}"),
            ["[owner]", "name = \"id\""],
        )
        answer = match formatted(1, lines) {
            Ok(out) => List.len(out)
            Err(_) => 0
        }
        { label: "TOML format", doc: lines, ask: "How many lines does format produce for this TOML?", hint: "Plain keys stay first, then a blank line, the [owner] header and its key.", answer }
    } else if kind == 3 {
        kids = Str.join_with(List.map_with_index(List.repeat(0, k), |_, i| "n${U64.to_str(i + 1)} ${U64.to_str(i + 1)}"), "; ")
        doc = "root { ${kids} }"
        answer = match kdl_document(document([doc])) {
            Ok(nodes) => List.fold(nodes, 0, |sum, node| sum + kdl_count(node))
            Err(_) => 0
        }
        { label: "KDL node count", doc: [doc], ask: "How many nodes does check count, the root included?", hint: "Count root plus every child node inside its braces.", answer }
    } else if kind == 4 {
        xs = Str.join_with(List.repeat("x", k), "")
        doc = "{ \"a\" : [ ${chal_nums(k, " , ")} ] , \"b\" : \"${xs}\" }"
        answer = match minified(0, [doc]) {
            Ok(text) => Str.count_utf8_bytes(text)
            Err(_) => 0
        }
        { label: "JSON minify", doc: [doc], ask: "How many bytes does minify produce?", hint: "Minify strips every space; count quotes, brackets, commas and digits.", answer }
    } else {
        fields = Str.join_with(List.map_with_index(List.repeat(0, k), |_, i| "\"a${U64.to_str(i + 1)}\":{\"x\":${U64.to_str(i + 1)}}"), ",")
        doc = "{${fields}}"
        answer = match convert(0, 2, [doc]) {
            Ok(out) => List.len(out)
            Err(_) => 0
        }
        { label: "JSON to KDL conversion", doc: [doc], ask: "How many lines does to kdl produce?", hint: "Each nested object becomes a node header, its child line and a closing brace.", answer }
    }
}

chal_present : Model, Str, Bool -> Model
chal_present = |model, note, ok| {
    if model.chal_state == 1 {
        q = chal_question(model.chal_level, model.chal_round, model.chal_seed)
        lines = List.concat(
            [note, "Level ${model.chal_level.to_str()} round ${model.chal_round.to_str()}/${chal_rounds.to_str()} - ${q.label}:"],
            List.concat(q.doc, [q.ask, "Answer with answer <n> or just <n>. hint costs ${chal_hint_cost_for(model.chal_level).to_str()} points (on credit if needed); quit/off restores your document but abandons this run score."]),
        )
        { ..model, output: lines, message: "${note} ${chal_hud(model)}", ok }
    } else {
        verdict = if model.chal_state == 2 { "You win" } else { "Game over" }
        lines = [note, "${verdict}! Final score ${model.chal_score.to_str()} (banked ${model.chal_banked.to_str()}), grade ${chal_grade(model)}.", "Enter next for a harder run that banks your score, or quit/off to bank it and restore your document."]
        { ..model, output: lines, message: "${note} ${chal_hud(model)} Grade ${chal_grade(model)}.", ok }
    }
}

chal_begin : Model, U64, U64, U64 -> Model
chal_begin = |model, level, banked, seed| {
    fresh = {
        ..model,
        chal_state: 1,
        chal_level: level,
        chal_round: 1,
        chal_score: 0,
        chal_banked: banked,
        chal_lives: chal_lives_for(level),
        chal_streak: 0,
        chal_hint: Bool.False,
        chal_seed: seed % 100000,
        chal_debt: 0,
        rev: model.rev + 1,
    }
    chal_present(fresh, "DANGER: challenge mode pauses document commands and leaves your document untouched; ${chal_lives_for(level).to_str()} wrong answers end the run and quit/off restores your view. Clear ${chal_rounds.to_str()} rounds!", Bool.True)
}

chal_start : Model -> Model
chal_start = |model|
    if model.chal_state == 1 {
        chal_present(model, "A challenge is already running. Answer the round, use hint, or quit/off.", Bool.False)
    } else if model.chal_state == 0 {
        saved = { ..model, chal_saved_output: model.output, chal_saved_message: model.message, chal_saved_ok: model.ok }
        # Resume at the level quit/reset preserved; dropping back to
        # level 1 would make farming the easiest documents optimal.
        chal_begin(saved, if model.chal_level == 0 { 1 } else { model.chal_level }, model.chal_banked, model.chal_seed)
    } else {
        # Restarting a finished run banks its score and keeps its level.
        chal_begin(model, model.chal_level, model.chal_banked + model.chal_score, model.chal_seed + 1)
    }

chal_next : Model -> Model
chal_next = |model|
    if model.chal_level >= chal_max_level {
        # Top level: bank the score and replay the hardest level.
        chal_begin(model, chal_max_level, model.chal_banked + model.chal_score, model.chal_seed + 1)
    } else {
        chal_begin(model, model.chal_level + 1, model.chal_banked + model.chal_score, model.chal_seed + 1)
    }

chal_quit : Model -> Model
chal_quit = |model| {
    ..model,
    chal_banked: if model.chal_state == 2 or model.chal_state == 3 { model.chal_banked + model.chal_score } else { model.chal_banked },
    chal_state: 0,
    chal_round: 0,
    chal_score: 0,
    chal_lives: 0,
    chal_streak: 0,
    chal_hint: Bool.False,
    chal_seed: (model.chal_seed + 1) % 100000,
    chal_debt: 0,
    chal_saved_output: [],
    chal_saved_message: "",
    chal_saved_ok: Bool.True,
    output: model.chal_saved_output,
    message: model.chal_saved_message,
    ok: model.chal_saved_ok,
    rev: model.rev + 1,
}

chal_use_hint : Model -> Model
chal_use_hint = |model| {
    q = chal_question(model.chal_level, model.chal_round, model.chal_seed)
    cost = chal_hint_cost_for(model.chal_level)
    if model.chal_hint {
        # A repeat hint is free, but it must not claim a credit-bought
        # hint was paid while its debt is still outstanding.
        note = if model.chal_debt > 0 {
            "Hint (already bought, ${model.chal_debt.to_str()} on credit against your next correct answer): ${q.hint}"
        } else {
            "Hint (already paid): ${q.hint}"
        }
        chal_present(model, note, Bool.True)
    } else {
        # Never a dead control and never free: pay what the score can
        # cover now and carry the rest as debt against the next points.
        paid_now = if model.chal_score < cost { model.chal_score } else { cost }
        debt = cost - paid_now
        bought = { ..model, chal_hint: Bool.True, chal_score: model.chal_score - paid_now, chal_debt: model.chal_debt + debt, rev: model.rev + 1 }
        note = if debt > 0 {
            "Hint (-${cost.to_str()} points, ${debt.to_str()} on credit against your next correct answer): ${q.hint}"
        } else {
            "Hint (-${cost.to_str()} points): ${q.hint}"
        }
        chal_present(bought, note, Bool.True)
    }
}

chal_answer : Model, U64 -> Model
chal_answer = |model, guess| {
    q = chal_question(model.chal_level, model.chal_round, model.chal_seed)
    if guess == q.answer {
        gross = 100 + 25 * (model.chal_round - 1) + 50 * (model.chal_level - 1) + 10 * model.chal_streak
        repaid = if model.chal_debt < gross { model.chal_debt } else { gross }
        points = gross - repaid
        scored = { ..model, chal_score: model.chal_score + points, chal_streak: model.chal_streak + 1, chal_hint: Bool.False, chal_debt: model.chal_debt - repaid, rev: model.rev + 1 }
        debt_note = if repaid > 0 { " (hint debt repaid)" } else { "" }
        if model.chal_round >= chal_rounds {
            bonus = 50 * model.chal_lives
            won = { ..scored, chal_state: 2, chal_score: scored.chal_score + bonus }
            chal_present(won, "Correct (+${points.to_str()} points${debt_note}, +${bonus.to_str()} lives bonus)!", Bool.True)
        } else {
            advanced = { ..scored, chal_round: model.chal_round + 1 }
            chal_present(advanced, "Correct (+${points.to_str()} points${debt_note})!", Bool.True)
        }
    } else if model.chal_lives > 1 {
        hurt = { ..model, chal_lives: model.chal_lives - 1, chal_streak: 0, rev: model.rev + 1 }
        lives_word = if model.chal_lives - 1 == 1 { "life" } else { "lives" }
        chal_present(hurt, "Wrong - that was not ${guess.to_str()}. ${U64.to_str(model.chal_lives - 1)} ${lives_word} left; streak reset. Try the same round again.", Bool.False)
    } else {
        lost = { ..model, chal_state: 3, chal_lives: 0, chal_streak: 0, rev: model.rev + 1 }
        chal_present(lost, "Wrong - the answer was ${q.answer.to_str()}. No lives left.", Bool.False)
    }
}

## Accept a new document state only if its action can be shown; otherwise
## keep the previous state and report the problem.
settled : Model, Model -> Model
settled = |previous, next| match settle(next) {
    Ok(model) => { ..model, rev: previous.rev + 1 }
    Err(message) => Commands.fail(previous, message)
}

## The output and message depend only on the syntax, the lines and the
## action, so a restored snapshot reads exactly like the session that made it.
settle : Model -> Try(Model, Str)
settle = |model| {
    name = syntax_name(model.syntax)
    count = List.len(model.lines)
    if model.action == "" {
        message = if count == 0 { help } else { "${plural(count, "line")} of ${name} ready. Enter format, minify, check or a to command." }
        Ok({ ..model, output: model.lines, message, ok: Bool.True })
    } else if model.action == "format" {
        match formatted(model.syntax, model.lines) {
            Ok(lines) => Ok({ ..model, output: lines, message: "Formatted ${name}: ${plural(List.len(lines), "line")}.", ok: Bool.True })
            Err(message) => Err(message)
        }
    } else if model.action == "minify" {
        match minified(model.syntax, model.lines) {
            Ok(text) => Ok({ ..model, output: [text], message: "Minified ${name}: ${plural(Str.count_utf8_bytes(text), "byte")}.", ok: Bool.True })
            Err(message) => Err(message)
        }
    } else if model.action == "check" {
        match checked(model.syntax, model.lines) {
            Ok(summary) => Ok({ ..model, output: [], message: summary, ok: Bool.True })
            Err(message) => Err(message)
        }
    } else {
        from = from_syntax(model.action)
        if from < 3 and from != model.syntax {
            match formatted(model.syntax, model.lines) {
                Ok(lines) =>
                    if lines == model.lines {
                        Ok({ ..model, output: lines, message: "Converted ${syntax_name(from)} to ${name}: ${plural(List.len(lines), "line")}.", ok: Bool.True })
                    } else {
                        Err("The converted document is not in canonical form.")
                    }
                Err(message) => Err(message)
            }
        } else {
            Err("Unknown action.")
        }
    }
}

## The source syntax of a "from json" style action, or 3 for anything else.
from_syntax : Str -> U64
from_syntax = |action| if action == "from json" { 0 } else if action == "from toml" { 1 } else if action == "from kdl" { 2 } else { 3 }

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

# --- operations ---------------------------------------------------------------

document : List(Str) -> List(U8)
document = |lines| Str.to_utf8(Str.join_with(lines, "\n"))

## Parse errors name the line and column of the first problem.
located : List(U8), Problem -> Str
located = |bytes, problem| {
    before = List.take_first(bytes, problem.at)
    line = List.count_if(before, |c| c == 10) + 1
    tail = List.fold(before, [], |acc, c| if c == 10 { [] } else { List.append(acc, c) })
    column = List.count_if(tail, |c| c < 128 or c >= 192) + 1
    "Line ${line.to_str()}, column ${column.to_str()}: ${problem.msg}."
}

parse_value : U64, List(Str) -> Try(Value, Str)
parse_value = |syntax, lines| {
    bytes = document(lines)
    if syntax == 2 {
        match kdl_document(bytes) {
            Ok(nodes) => kdl_to_value(nodes)
            Err(problem) => Err(located(bytes, problem))
        }
    } else {
        parsed = if syntax == 1 { toml_document(bytes) } else { json_document(bytes) }
        match parsed {
            Ok(value) => Ok(value)
            Err(problem) => Err(located(bytes, problem))
        }
    }
}

formatted : U64, List(Str) -> Try(List(Str), Str)
formatted = |syntax, lines| {
    bytes = document(lines)
    if syntax == 2 {
        match kdl_document(bytes) {
            Ok(nodes) => Ok(List.join_map(nodes, |node| kdl_lines(node, "")))
            Err(problem) => Err(located(bytes, problem))
        }
    } else {
        match parse_value(syntax, lines) {
            Ok(value) =>
                if syntax == 1 {
                    toml_out(value)
                } else {
                    Ok(Str.split_on(json_pretty(value, ""), "\n"))
                }
            Err(message) => Err(message)
        }
    }
}

minified : U64, List(Str) -> Try(Str, Str)
minified = |syntax, lines| {
    bytes = document(lines)
    if syntax == 1 {
        Err("TOML has no one-line form for tables. Enter format instead.")
    } else if syntax == 2 {
        match kdl_document(bytes) {
            Ok(nodes) => Ok(Str.join_with(List.map(nodes, kdl_min), "; "))
            Err(problem) => Err(located(bytes, problem))
        }
    } else {
        match parse_value(0, lines) {
            Ok(value) => Ok(json_min(value))
            Err(message) => Err(message)
        }
    }
}

checked : U64, List(Str) -> Try(Str, Str)
checked = |syntax, lines| {
    bytes = document(lines)
    if syntax == 2 {
        match kdl_document(bytes) {
            Ok(nodes) => {
                total = List.fold(nodes, 0, |sum, node| sum + kdl_count(node))
                deepest = List.fold(nodes, 0, |most, node| max_u64(most, kdl_depth(node)))
                Ok("Valid KDL: ${plural(total, "node")}, nested ${plural(deepest, "level")} deep.")
            }
            Err(problem) => Err(located(bytes, problem))
        }
    } else {
        match parse_value(syntax, lines) {
            Ok(value) => Ok("Valid ${syntax_name(syntax)}: ${plural(value_count(value), "value")}, nested ${plural(value_depth(value), "level")} deep.")
            Err(message) => Err(message)
        }
    }
}

convert : U64, U64, List(Str) -> Try(List(Str), Str)
convert = |from, target, lines| match parse_value(from, lines) {
    Ok(value) =>
        if target == 1 {
            toml_out(value)
        } else if target == 2 {
            match value_to_kdl(value) {
                Ok(nodes) => Ok(List.join_map(nodes, |node| kdl_lines(node, "")))
                Err(message) => Err(message)
            }
        } else {
            Ok(Str.split_on(json_pretty(value, ""), "\n"))
        }
    Err(message) => Err(message)
}

value_count : Value -> U64
value_count = |value| match value {
    Value.Arr(items) => List.fold(items, 1, |sum, item| sum + value_count(item))
    Value.Obj(fields) => List.fold(fields, 1, |sum, f| sum + value_count(f.value))
    _ => 1
}

value_depth : Value -> U64
value_depth = |value| match value {
    Value.Arr(items) => 1 + List.fold(items, 0, |most, item| max_u64(most, value_depth(item)))
    Value.Obj(fields) => 1 + List.fold(fields, 0, |most, f| max_u64(most, value_depth(f.value)))
    _ => 0
}

# --- JSON -----------------------------------------------------------------------

json_document : List(U8) -> Try(Value, Problem)
json_document = |b| {
    start = json_ws(b, 0)
    if start >= List.len(b) {
        Err({ at: start, msg: "the document is empty" })
    } else {
        match json_value(b, start, 0) {
            Ok(parsed) => {
                end = json_ws(b, parsed.next)
                if end < List.len(b) { Err({ at: end, msg: "unexpected text after the document" }) } else { Ok(parsed.value) }
            }
            Err(problem) => Err(problem)
        }
    }
}

json_ws : List(U8), U64 -> U64
json_ws = |b, i| if i < List.len(b) and is_space(byte(b, i)) { json_ws(b, i + 1) } else { i }

json_value : List(U8), U64, U64 -> Try({ value : Value, next : U64 }, Problem)
json_value = |b, i, depth| {
    c = byte(b, i)
    if i >= List.len(b) {
        Err({ at: i, msg: "unexpected end of input, expected a value" })
    } else if depth >= max_depth {
        Err({ at: i, msg: "nesting is deeper than ${max_depth.to_str()} levels" })
    } else if c == 123 {
        j = json_ws(b, i + 1)
        if byte(b, j) == 125 { Ok({ value: Value.Obj([]), next: j + 1 }) } else { json_members(b, j, depth, []) }
    } else if c == 91 {
        j = json_ws(b, i + 1)
        if byte(b, j) == 93 { Ok({ value: Value.Arr([]), next: j + 1 }) } else { json_items(b, j, depth, []) }
    } else if c == 34 {
        match quoted(b, i, 0) {
            Ok(text) => Ok({ value: Value.Text(text.value), next: text.next })
            Err(problem) => Err(problem)
        }
    } else if c == 45 or is_digit(c) {
        match decimal(b, i) {
            Ok(end) => Ok({ value: Value.Num(bytes_to_str(List.sublist(b, { start: i, len: end - i }))), next: end })
            Err(problem) => Err(problem)
        }
    } else if word_at(b, i, "true") {
        Ok({ value: Value.Bool(Bool.True), next: i + 4 })
    } else if word_at(b, i, "false") {
        Ok({ value: Value.Bool(Bool.False), next: i + 5 })
    } else if word_at(b, i, "null") {
        Ok({ value: Value.Null, next: i + 4 })
    } else {
        Err({ at: i, msg: "expected a value" })
    }
}

json_members : List(U8), U64, U64, List({ key : Str, value : Value }) -> Try({ value : Value, next : U64 }, Problem)
json_members = |b, i, depth, acc| {
    if byte(b, i) != 34 {
        Err({ at: i, msg: "expected a key in double quotes" })
    } else {
        match quoted(b, i, 0) {
            Ok(key) => {
                colon = json_ws(b, key.next)
                if byte(b, colon) != 58 {
                    Err({ at: colon, msg: "expected ':' after the key" })
                } else {
                    match json_value(b, json_ws(b, colon + 1), depth + 1) {
                        Ok(parsed) => {
                            fields = List.append(acc, { key: key.value, value: parsed.value })
                            j = json_ws(b, parsed.next)
                            c = byte(b, j)
                            if c == 44 {
                                json_members(b, json_ws(b, j + 1), depth, fields)
                            } else if c == 125 {
                                Ok({ value: Value.Obj(fields), next: j + 1 })
                            } else {
                                Err({ at: j, msg: "expected ',' or '}' after a value" })
                            }
                        }
                        Err(problem) => Err(problem)
                    }
                }
            }
            Err(problem) => Err(problem)
        }
    }
}

json_items : List(U8), U64, U64, List(Value) -> Try({ value : Value, next : U64 }, Problem)
json_items = |b, i, depth, acc| match json_value(b, i, depth + 1) {
    Ok(parsed) => {
        items = List.append(acc, parsed.value)
        j = json_ws(b, parsed.next)
        c = byte(b, j)
        if c == 44 {
            json_items(b, json_ws(b, j + 1), depth, items)
        } else if c == 93 {
            Ok({ value: Value.Arr(items), next: j + 1 })
        } else {
            Err({ at: j, msg: "expected ',' or ']' after a value" })
        }
    }
    Err(problem) => Err(problem)
}

json_pretty : Value, Str -> Str
json_pretty = |value, indent| {
    inner = Str.concat(indent, "  ")
    match value {
        Value.Arr(items) =>
            if List.is_empty(items) {
                "[]"
            } else {
                body = Str.join_with(List.map(items, |item| Str.concat(inner, json_pretty(item, inner))), ",\n")
                "[\n${body}\n${indent}]"
            }
        Value.Obj(fields) =>
            if List.is_empty(fields) {
                "{}"
            } else {
                body = Str.join_with(List.map(fields, |f| "${inner}${json_quote(f.key)}: ${json_pretty(f.value, inner)}"), ",\n")
                "{\n${body}\n${indent}}"
            }
        _ => json_min(value)
    }
}

json_min : Value -> Str
json_min = |value| match value {
    Value.Null => "null"
    Value.Bool(flag) => if flag { "true" } else { "false" }
    Value.Num(text) => text
    Value.Text(text) => json_quote(text)
    Value.Arr(items) => "[${Str.join_with(List.map(items, json_min), ",")}]"
    Value.Obj(fields) => "{${Str.join_with(List.map(fields, |f| "${json_quote(f.key)}:${json_min(f.value)}"), ",")}}"
}

json_quote : Str -> Str
json_quote = |text| {
    body = List.join_map(Str.to_utf8(text), |c|
        if c == 34 {
            [92, 34]
        } else if c == 92 {
            [92, 92]
        } else if c == 10 {
            [92, 110]
        } else if c == 13 {
            [92, 114]
        } else if c == 9 {
            [92, 116]
        } else if c == 8 {
            [92, 98]
        } else if c == 12 {
            [92, 102]
        } else if c < 32 {
            List.concat([92, 117, 48, 48], [hex_char(c / 16), hex_char(c % 16)])
        } else {
            [c]
        })
    "\"${bytes_to_str(body)}\""
}

# --- strings and numbers shared by the three syntaxes --------------------------

## Read a double-quoted string starting at its opening quote. JSON allows
## \uXXXX, TOML also \UXXXXXXXX, and KDL \u{X..}; KDL strings may span lines.
quoted : List(U8), U64, U8 -> Try({ value : Str, next : U64 }, Problem)
quoted = |b, i, flavor| quoted_loop(b, i + 1, i, flavor, [])

quoted_loop : List(U8), U64, U64, U8, List(U8) -> Try({ value : Str, next : U64 }, Problem)
quoted_loop = |b, j, start, flavor, acc| {
    c = byte(b, j)
    multiline = flavor == 2
    if j >= List.len(b) {
        Err({ at: start, msg: "this string is never closed" })
    } else if c == 34 {
        Ok({ value: bytes_to_str(acc), next: j + 1 })
    } else if c == 92 {
        e = byte(b, j + 1)
        simple = if e == 34 { 34 } else if e == 92 { 92 } else if e == 110 { 10 } else if e == 116 { 9 } else if e == 114 { 13 } else if e == 98 { 8 } else if e == 102 { 12 } else if e == 47 and flavor != 1 { 47 } else { 0 }
        if simple != 0 {
            quoted_loop(b, j + 2, start, flavor, List.append(acc, simple))
        } else if e == 117 or (e == 85 and flavor == 1) {
            width = if e == 85 { 8 } else { 4 }
            escape = if flavor == 2 { braced_hex(b, j + 2) } else { fixed_hex(b, j + 2, width) }
            if escape.ok and flavor == 0 and escape.code >= 55296 and escape.code <= 56319 {
                low = fixed_hex(b, escape.next + 2, 4)
                if byte(b, escape.next) == 92 and byte(b, escape.next + 1) == 117 and low.ok and low.code >= 56320 and low.code <= 57343 {
                    code = 65536 + (escape.code - 55296) * 1024 + (low.code - 56320)
                    quoted_loop(b, low.next, start, flavor, List.concat(acc, utf8(code)))
                } else {
                    Err({ at: j, msg: "a high surrogate must be followed by a low surrogate" })
                }
            } else if escape.ok and escape.code <= 1114111 and (escape.code < 55296 or escape.code > 57343) {
                quoted_loop(b, escape.next, start, flavor, List.concat(acc, utf8(escape.code)))
            } else {
                Err({ at: j, msg: "invalid unicode escape" })
            }
        } else {
            Err({ at: j, msg: "invalid escape sequence" })
        }
    } else if (c == 10 or c == 13) and multiline {
        quoted_loop(b, j + 1, start, flavor, List.append(acc, c))
    } else if c == 10 or c == 13 {
        Err({ at: j, msg: "a string cannot run past the end of the line" })
    } else if c < 32 and !(c == 9 and flavor != 0) {
        Err({ at: j, msg: "control characters in strings must be escaped" })
    } else {
        quoted_loop(b, j + 1, start, flavor, List.append(acc, c))
    }
}

fixed_hex : List(U8), U64, U64 -> { ok : Bool, code : U64, next : U64 }
fixed_hex = |b, i, count| {
    digits = List.map(List.sublist(b, { start: i, len: count }), hex_value)
    ok = List.len(digits) == count and List.all(digits, |d| d < 16)
    { ok, code: List.fold(digits, 0, |acc, d| acc * 16 + d), next: i + count }
}

braced_hex : List(U8), U64 -> { ok : Bool, code : U64, next : U64 }
braced_hex = |b, i| {
    if byte(b, i) != 123 {
        { ok: Bool.False, code: 0, next: i }
    } else {
        count = hex_run(b, i + 1, 0)
        inner = fixed_hex(b, i + 1, count)
        ok = count >= 1 and count <= 6 and byte(b, i + 1 + count) == 125
        { ok: ok and inner.ok, code: inner.code, next: i + count + 2 }
    }
}

hex_run : List(U8), U64, U64 -> U64
hex_run = |b, i, n| if hex_value(byte(b, i)) < 16 and n < 7 { hex_run(b, i + 1, n + 1) } else { n }

hex_value : U8 -> U64
hex_value = |c|
    if c >= 48 and c <= 57 {
        (c - 48).to_u64()
    } else if c >= 97 and c <= 102 {
        (c - 87).to_u64()
    } else if c >= 65 and c <= 70 {
        (c - 55).to_u64()
    } else {
        16
    }

hex_char : U8 -> U8
hex_char = |n| if n < 10 { 48 + n } else { 87 + n }

utf8 : U64 -> List(U8)
utf8 = |code|
    if code < 128 {
        [code.to_u8_wrap()]
    } else if code < 2048 {
        [(192 + code / 64).to_u8_wrap(), (128 + code % 64).to_u8_wrap()]
    } else if code < 65536 {
        [(224 + code / 4096).to_u8_wrap(), (128 + (code / 64) % 64).to_u8_wrap(), (128 + code % 64).to_u8_wrap()]
    } else {
        [(240 + code / 262144).to_u8_wrap(), (128 + (code / 4096) % 64).to_u8_wrap(), (128 + (code / 64) % 64).to_u8_wrap(), (128 + code % 64).to_u8_wrap()]
    }

## A plain decimal number: an optional minus, an integer part without
## leading zeros, an optional fraction and an optional exponent. Returns the
## offset just past it.
decimal : List(U8), U64 -> Try(U64, Problem)
decimal = |b, i| {
    j = if byte(b, i) == 45 { i + 1 } else { i }
    whole = if byte(b, j) == 48 { j + 1 } else { digit_run(b, j) }
    if whole == j {
        Err({ at: j, msg: "expected a digit" })
    } else if byte(b, j) == 48 and is_digit(byte(b, whole)) {
        Err({ at: j, msg: "numbers cannot have leading zeros" })
    } else {
        fraction = if byte(b, whole) == 46 { digit_run(b, whole + 1) } else { whole }
        if byte(b, whole) == 46 and fraction == whole + 1 {
            Err({ at: fraction, msg: "expected a digit after the decimal point" })
        } else {
            e = byte(b, fraction)
            if e == 101 or e == 69 {
                sign = byte(b, fraction + 1)
                start = if sign == 43 or sign == 45 { fraction + 2 } else { fraction + 1 }
                end = digit_run(b, start)
                if end == start { Err({ at: start, msg: "expected a digit in the exponent" }) } else { Ok(end) }
            } else {
                Ok(fraction)
            }
        }
    }
}

digit_run : List(U8), U64 -> U64
digit_run = |b, i| if is_digit(byte(b, i)) { digit_run(b, i + 1) } else { i }

is_digit = |c| c >= 48 and c <= 57

## TOML and KDL numbers must also be plain decimals that JSON can hold.
plain_number : List(U8), U64 -> Try({ value : Value, next : U64 }, Problem)
plain_number = |b, i| {
    unsigned = if byte(b, i) == 45 { i + 1 } else { i }
    digit_end = digit_run(b, unsigned)
    after = byte(b, digit_end)
    if (after == 45 or after == 58) and digit_end >= i + 2 {
        Err({ at: i, msg: "dates and times are not supported" })
    } else {
        match decimal(b, i) {
            Ok(end) =>
                if is_word_byte(byte(b, end)) or byte(b, end) == 46 {
                    Err({ at: i, msg: "only plain decimal numbers are supported" })
                } else {
                    Ok({ value: Value.Num(bytes_to_str(List.sublist(b, { start: i, len: end - i }))), next: end })
                }
            Err(problem) => Err(problem)
        }
    }
}

is_word_byte = |c| (c >= 65 and c <= 90) or (c >= 97 and c <= 122) or is_digit(c) or c == 95

word_at : List(U8), U64, Str -> Bool
word_at = |b, i, word| {
    want = Str.to_utf8(word)
    List.sublist(b, { start: i, len: List.len(want) }) == want and !is_word_byte(byte(b, i + List.len(want)))
}

# --- TOML -----------------------------------------------------------------------

TomlState : { root : Value, current : List(Str), defined : List(Str) }

toml_document : List(U8) -> Try(Value, Problem)
toml_document = |b| toml_statements(b, 0, { root: Value.Obj([]), current: [], defined: [] })

toml_space : List(U8), U64 -> U64
toml_space = |b, i| {
    c = byte(b, i)
    if i < List.len(b) and (c == 32 or c == 9) { toml_space(b, i + 1) } else { i }
}

## Skip blank lines, spaces and comments.
toml_blank : List(U8), U64 -> U64
toml_blank = |b, i| {
    c = byte(b, i)
    if i >= List.len(b) {
        i
    } else if is_space(c) {
        toml_blank(b, i + 1)
    } else if c == 35 {
        toml_blank(b, line_end(b, i))
    } else {
        i
    }
}

line_end : List(U8), U64 -> U64
line_end = |b, i| if i >= List.len(b) or byte(b, i) == 10 { i } else { line_end(b, i + 1) }

toml_eol : List(U8), U64 -> Try(U64, Problem)
toml_eol = |b, i| {
    j = toml_space(b, i)
    k = if byte(b, j) == 35 { line_end(b, j) } else { j }
    c = byte(b, k)
    if k >= List.len(b) {
        Ok(k)
    } else if c == 10 {
        Ok(k + 1)
    } else if c == 13 and byte(b, k + 1) == 10 {
        Ok(k + 2)
    } else {
        Err({ at: k, msg: "expected the end of the line" })
    }
}

toml_statements : List(U8), U64, TomlState -> Try(Value, Problem)
toml_statements = |b, i, state| {
    j = toml_blank(b, i)
    if j >= List.len(b) {
        Ok(state.root)
    } else if byte(b, j) == 91 and byte(b, j + 1) == 91 {
        match toml_key(b, toml_space(b, j + 2)) {
            Ok(key) => {
                close = toml_space(b, key.next)
                if byte(b, close) != 93 or byte(b, close + 1) != 93 {
                    Err({ at: close, msg: "expected ']]' to close the table header" })
                } else {
                    match toml_eol(b, close + 2) {
                        Ok(next) => {
                            name = Str.join_with(key.value, ".")
                            parent = List.drop_last(key.value, 1)
                            leaf = List.last(key.value) ?? ""
                            match modify(state.root, parent, |table| push_table(table, leaf)) {
                                Ok(root) => toml_statements(b, next, { root, current: key.value, defined: List.keep_if(state.defined, |d| !Str.starts_with(d, "${name}.")) })
                                Err(message) => Err({ at: j, msg: message })
                            }
                        }
                        Err(problem) => Err(problem)
                    }
                }
            }
            Err(problem) => Err(problem)
        }
    } else if byte(b, j) == 91 {
        match toml_key(b, toml_space(b, j + 1)) {
            Ok(key) => {
                close = toml_space(b, key.next)
                if byte(b, close) != 93 {
                    Err({ at: close, msg: "expected ']' to close the table header" })
                } else {
                    match toml_eol(b, close + 1) {
                        Ok(next) => {
                            name = Str.join_with(key.value, ".")
                            if List.contains(state.defined, name) {
                                Err({ at: j, msg: "the table [${name}] is defined twice" })
                            } else {
                                match modify(state.root, key.value, |table| Ok(table)) {
                                    Ok(root) => toml_statements(b, next, { root, current: key.value, defined: List.append(state.defined, name) })
                                    Err(message) => Err({ at: j, msg: message })
                                }
                            }
                        }
                        Err(problem) => Err(problem)
                    }
                }
            }
            Err(problem) => Err(problem)
        }
    } else {
        match toml_keyval(b, j, 0) {
            Ok(pair) =>
                match toml_eol(b, pair.next) {
                    Ok(next) => {
                        path = List.concat(state.current, List.drop_last(pair.key, 1))
                        leaf = List.last(pair.key) ?? ""
                        match modify(state.root, path, |table| add_key(table, leaf, pair.value)) {
                            Ok(root) => toml_statements(b, next, { ..state, root })
                            Err(message) => Err({ at: j, msg: message })
                        }
                    }
                    Err(problem) => Err(problem)
                }
            Err(problem) => Err(problem)
        }
    }
}

## A dotted key: simple keys separated by dots.
toml_key : List(U8), U64 -> Try({ value : List(Str), next : U64 }, Problem)
toml_key = |b, i| toml_key_parts(b, i, [])

toml_key_parts : List(U8), U64, List(Str) -> Try({ value : List(Str), next : U64 }, Problem)
toml_key_parts = |b, i, acc| match toml_simple_key(b, i) {
    Ok(part) => {
        parts = List.append(acc, part.value)
        j = toml_space(b, part.next)
        if byte(b, j) == 46 { toml_key_parts(b, toml_space(b, j + 1), parts) } else { Ok({ value: parts, next: part.next }) }
    }
    Err(problem) => Err(problem)
}

toml_simple_key : List(U8), U64 -> Try({ value : Str, next : U64 }, Problem)
toml_simple_key = |b, i| {
    c = byte(b, i)
    if c == 34 {
        quoted(b, i, 1)
    } else if c == 39 {
        literal(b, i)
    } else {
        end = bare_run(b, i)
        if end == i { Err({ at: i, msg: "expected a key" }) } else { Ok({ value: bytes_to_str(List.sublist(b, { start: i, len: end - i })), next: end }) }
    }
}

bare_run : List(U8), U64 -> U64
bare_run = |b, i| {
    c = byte(b, i)
    if is_word_byte(c) or c == 45 { bare_run(b, i + 1) } else { i }
}

literal : List(U8), U64 -> Try({ value : Str, next : U64 }, Problem)
literal = |b, i| {
    end = literal_end(b, i + 1)
    c = byte(b, end)
    if end >= List.len(b) or c == 10 or c == 13 {
        Err({ at: i, msg: "this string is never closed" })
    } else {
        Ok({ value: bytes_to_str(List.sublist(b, { start: i + 1, len: end - i - 1 })), next: end + 1 })
    }
}

literal_end : List(U8), U64 -> U64
literal_end = |b, i| {
    c = byte(b, i)
    if i >= List.len(b) or c == 39 or c == 10 or c == 13 { i } else { literal_end(b, i + 1) }
}

toml_keyval : List(U8), U64, U64 -> Try({ key : List(Str), value : Value, next : U64 }, Problem)
toml_keyval = |b, i, depth| match toml_key(b, i) {
    Ok(key) => {
        eq = toml_space(b, key.next)
        if byte(b, eq) != 61 {
            Err({ at: eq, msg: "expected '=' after the key" })
        } else {
            match toml_value(b, toml_space(b, eq + 1), depth) {
                Ok(parsed) => Ok({ key: key.value, value: parsed.value, next: parsed.next })
                Err(problem) => Err(problem)
            }
        }
    }
    Err(problem) => Err(problem)
}

toml_value : List(U8), U64, U64 -> Try({ value : Value, next : U64 }, Problem)
toml_value = |b, i, depth| {
    c = byte(b, i)
    if i >= List.len(b) or c == 10 or c == 13 {
        Err({ at: i, msg: "expected a value" })
    } else if depth >= max_depth {
        Err({ at: i, msg: "nesting is deeper than ${max_depth.to_str()} levels" })
    } else if c == 34 {
        if byte(b, i + 1) == 34 and byte(b, i + 2) == 34 {
            Err({ at: i, msg: "multi-line strings are not supported" })
        } else {
            match quoted(b, i, 1) {
                Ok(text) => Ok({ value: Value.Text(text.value), next: text.next })
                Err(problem) => Err(problem)
            }
        }
    } else if c == 39 {
        if byte(b, i + 1) == 39 and byte(b, i + 2) == 39 {
            Err({ at: i, msg: "multi-line strings are not supported" })
        } else {
            match literal(b, i) {
                Ok(text) => Ok({ value: Value.Text(text.value), next: text.next })
                Err(problem) => Err(problem)
            }
        }
    } else if word_at(b, i, "true") {
        Ok({ value: Value.Bool(Bool.True), next: i + 4 })
    } else if word_at(b, i, "false") {
        Ok({ value: Value.Bool(Bool.False), next: i + 5 })
    } else if c == 91 {
        j = toml_blank(b, i + 1)
        if byte(b, j) == 93 { Ok({ value: Value.Arr([]), next: j + 1 }) } else { toml_items(b, j, depth, []) }
    } else if c == 123 {
        j = toml_space(b, i + 1)
        if byte(b, j) == 125 { Ok({ value: Value.Obj([]), next: j + 1 }) } else { toml_inline(b, j, depth, Value.Obj([])) }
    } else if c == 45 or is_digit(c) {
        plain_number(b, i)
    } else if c == 43 or word_at(b, i, "inf") or word_at(b, i, "nan") {
        Err({ at: i, msg: "only plain decimal numbers are supported" })
    } else {
        Err({ at: i, msg: "expected a value" })
    }
}

toml_items : List(U8), U64, U64, List(Value) -> Try({ value : Value, next : U64 }, Problem)
toml_items = |b, i, depth, acc| match toml_value(b, i, depth + 1) {
    Ok(parsed) => {
        items = List.append(acc, parsed.value)
        j = toml_blank(b, parsed.next)
        c = byte(b, j)
        if c == 44 {
            k = toml_blank(b, j + 1)
            if byte(b, k) == 93 { Ok({ value: Value.Arr(items), next: k + 1 }) } else { toml_items(b, k, depth, items) }
        } else if c == 93 {
            Ok({ value: Value.Arr(items), next: j + 1 })
        } else {
            Err({ at: j, msg: "expected ',' or ']' in an array" })
        }
    }
    Err(problem) => Err(problem)
}

toml_inline : List(U8), U64, U64, Value -> Try({ value : Value, next : U64 }, Problem)
toml_inline = |b, i, depth, table| match toml_keyval(b, i, depth + 1) {
    Ok(pair) =>
        match modify(table, List.drop_last(pair.key, 1), |t| add_key(t, List.last(pair.key) ?? "", pair.value)) {
            Ok(next_table) => {
                j = toml_space(b, pair.next)
                c = byte(b, j)
                if c == 44 {
                    toml_inline(b, toml_space(b, j + 1), depth, next_table)
                } else if c == 125 {
                    Ok({ value: next_table, next: j + 1 })
                } else {
                    Err({ at: j, msg: "expected ',' or '}' in an inline table" })
                }
            }
            Err(message) => Err({ at: i, msg: message })
        }
    Err(problem) => Err(problem)
}

## Walk to the table at `path`, creating missing tables and stepping into the
## last table of an array of tables, then apply `change` to it.
modify : Value, List(Str), (Value -> Try(Value, Str)) -> Try(Value, Str)
modify = |node, path, change| match List.first(path) {
    Err(_) => change(node)
    Ok(head) =>
        match node {
            Value.Obj(fields) => {
                rest = List.drop_first(path, 1)
                match lookup(fields, head) {
                    Ok(existing) =>
                        match step_into(existing, head, rest, change) {
                            Ok(updated) => Ok(Value.Obj(replace_field(fields, head, updated)))
                            Err(message) => Err(message)
                        }
                    Err(_) =>
                        match modify(Value.Obj([]), rest, change) {
                            Ok(created) => Ok(Value.Obj(List.append(fields, { key: head, value: created })))
                            Err(message) => Err(message)
                        }
                }
            }
            _ => Err("'${head}' is not inside a table")
        }
}

step_into : Value, Str, List(Str), (Value -> Try(Value, Str)) -> Try(Value, Str)
step_into = |existing, head, rest, change| match existing {
    Value.Obj(_) => modify(existing, rest, change)
    Value.Arr(items) =>
        match List.last(items) {
            Ok(last) =>
                match last {
                    Value.Obj(_) =>
                        match modify(last, rest, change) {
                            Ok(updated) => Ok(Value.Arr(List.append(List.drop_last(items, 1), updated)))
                            Err(message) => Err(message)
                        }
                    _ => Err("'${head}' is not a table")
                }
            Err(_) => Err("'${head}' is not a table")
        }
    _ => Err("'${head}' is not a table")
}

add_key : Value, Str, Value -> Try(Value, Str)
add_key = |table, key, value| match table {
    Value.Obj(fields) =>
        match lookup(fields, key) {
            Ok(_) => Err("the key '${key}' is already set")
            Err(_) => Ok(Value.Obj(List.append(fields, { key, value })))
        }
    _ => Err("'${key}' is not inside a table")
}

push_table : Value, Str -> Try(Value, Str)
push_table = |table, key| match table {
    Value.Obj(fields) =>
        match lookup(fields, key) {
            Ok(existing) =>
                match existing {
                    Value.Arr(items) => Ok(Value.Obj(replace_field(fields, key, Value.Arr(List.append(items, Value.Obj([]))))))
                    _ => Err("'${key}' is not an array of tables")
                }
            Err(_) => Ok(Value.Obj(List.append(fields, { key, value: Value.Arr([Value.Obj([])]) })))
        }
    _ => Err("'${key}' is not inside a table")
}

lookup : List({ key : Str, value : Value }), Str -> Try(Value, [Missing])
lookup = |fields, key| match List.find_first(fields, |f| f.key == key) {
    Ok(found) => Ok(found.value)
    Err(_) => Err(Missing)
}

replace_field : List({ key : Str, value : Value }), Str, Value -> List({ key : Str, value : Value })
replace_field = |fields, key, value| List.map(fields, |f| if f.key == key { { key, value } } else { f })

## TOML output: plain keys first, then each sub-table under its own header.
## Arrays, including arrays of tables, are written inline.
toml_out : Value -> Try(List(Str), Str)
toml_out = |value| match value {
    Value.Obj(fields) =>
        if has_null(value) {
            Err("TOML has no null value, so this document cannot be converted without loss.")
        } else {
            Ok(drop_leading_blank(toml_table([], fields)))
        }
    _ => Err("TOML needs a table at the top level.")
}

drop_leading_blank : List(Str) -> List(Str)
drop_leading_blank = |lines| if !List.is_empty(lines) and (List.first(lines) ?? "x") == "" { drop_leading_blank(List.drop_first(lines, 1)) } else { lines }

toml_table : List(Str), List({ key : Str, value : Value }) -> List(Str)
toml_table = |path, fields| {
    header = if List.is_empty(path) { [] } else { ["[${Str.join_with(List.map(path, toml_key_text), ".")}]"] }
    plain = List.map(List.keep_if(fields, |f| !is_object(f.value)), |f| "${toml_key_text(f.key)} = ${toml_inline_text(f.value)}")
    List.fold(List.keep_if(fields, |f| is_object(f.value)), List.concat(header, plain), |acc, f|
        List.concat(List.append(acc, ""), toml_table(List.append(path, f.key), object_fields(f.value))))
}

is_object : Value -> Bool
is_object = |value| match value {
    Value.Obj(_) => Bool.True
    _ => Bool.False
}

object_fields : Value -> List({ key : Str, value : Value })
object_fields = |value| match value {
    Value.Obj(fields) => fields
    _ => []
}

has_null : Value -> Bool
has_null = |value| match value {
    Value.Null => Bool.True
    Value.Arr(items) => List.any(items, has_null)
    Value.Obj(fields) => List.any(fields, |f| has_null(f.value))
    _ => Bool.False
}

toml_inline_text : Value -> Str
toml_inline_text = |value| match value {
    Value.Null => "null"
    Value.Bool(flag) => if flag { "true" } else { "false" }
    Value.Num(text) => text
    Value.Text(text) => json_quote(text)
    Value.Arr(items) => "[${Str.join_with(List.map(items, toml_inline_text), ", ")}]"
    Value.Obj(fields) =>
        if List.is_empty(fields) {
            "{}"
        } else {
            "{ ${Str.join_with(List.map(fields, |f| "${toml_key_text(f.key)} = ${toml_inline_text(f.value)}"), ", ")} }"
        }
}

toml_key_text : Str -> Str
toml_key_text = |key| {
    bytes = Str.to_utf8(key)
    if !List.is_empty(bytes) and List.all(bytes, |c| is_word_byte(c) or c == 45) { bytes_to_str(bytes) } else { json_quote(bytes_to_str(bytes)) }
}

# --- KDL ------------------------------------------------------------------------

kdl_document : List(U8) -> Try(List(KNode), Problem)
kdl_document = |b| match kdl_nodes(b, 0, 0, Bool.False, []) {
    Ok(parsed) => Ok(parsed.value)
    Err(problem) => Err(problem)
}

## Skip spaces, tabs and comments on the current line.
kdl_space : List(U8), U64 -> U64
kdl_space = |b, i| {
    c = byte(b, i)
    if i < List.len(b) and (c == 32 or c == 9) {
        kdl_space(b, i + 1)
    } else if c == 47 and byte(b, i + 1) == 42 {
        kdl_space(b, block_comment_end(b, i + 2))
    } else if c == 92 and i < List.len(b) {
        # A backslash continues the node on the next line.
        j = kdl_space(b, i + 1)
        k = if byte(b, j) == 47 and byte(b, j + 1) == 47 { line_end(b, j) } else { j }
        if byte(b, k) == 10 { kdl_space(b, k + 1) } else { i }
    } else {
        i
    }
}

block_comment_end : List(U8), U64 -> U64
block_comment_end = |b, i|
    if i >= List.len(b) {
        i
    } else if byte(b, i) == 42 and byte(b, i + 1) == 47 {
        i + 2
    } else {
        block_comment_end(b, i + 1)
    }

## Skip everything between nodes: blank space, line breaks, semicolons and comments.
kdl_gap : List(U8), U64 -> U64
kdl_gap = |b, i| {
    j = kdl_space(b, i)
    c = byte(b, j)
    if j >= List.len(b) {
        j
    } else if c == 10 or c == 13 or c == 59 {
        kdl_gap(b, j + 1)
    } else if c == 47 and byte(b, j + 1) == 47 {
        kdl_gap(b, line_end(b, j))
    } else {
        j
    }
}

kdl_nodes : List(U8), U64, U64, Bool, List(KNode) -> Try({ value : List(KNode), next : U64 }, Problem)
kdl_nodes = |b, i, depth, nested, acc| {
    j = kdl_gap(b, i)
    c = byte(b, j)
    if j >= List.len(b) {
        if nested { Err({ at: j, msg: "expected '}' to close the children block" }) } else { Ok({ value: acc, next: j }) }
    } else if c == 125 {
        if nested { Ok({ value: acc, next: j }) } else { Err({ at: j, msg: "unexpected '}'" }) }
    } else {
        match kdl_name(b, j) {
            Ok(name) =>
                match kdl_entries(b, name.next, depth, name.value, [], []) {
                    Ok(node) => kdl_nodes(b, node.next, depth, nested, List.append(acc, node.value))
                    Err(problem) => Err(problem)
                }
            Err(problem) => Err(problem)
        }
    }
}

kdl_entries : List(U8), U64, U64, Str, List(Value), List({ key : Str, value : Value }) -> Try({ value : KNode, next : U64 }, Problem)
kdl_entries = |b, i, depth, name, args, props| {
    j = kdl_space(b, i)
    c = byte(b, j)
    if j >= List.len(b) or c == 10 or c == 13 or c == 59 or c == 125 or (c == 47 and byte(b, j + 1) == 47) {
        Ok({ value: KNode.Node(name, args, props, [], Bool.False), next: j })
    } else if c == 123 {
        if depth + 1 >= max_depth {
            Err({ at: j, msg: "nesting is deeper than ${max_depth.to_str()} levels" })
        } else {
            match kdl_nodes(b, j + 1, depth + 1, Bool.True, []) {
                Ok(kids) => {
                    after = kdl_space(b, kids.next + 1)
                    d = byte(b, after)
                    if after >= List.len(b) or d == 10 or d == 13 or d == 59 or d == 125 or (d == 47 and byte(b, after + 1) == 47) {
                        Ok({ value: KNode.Node(name, args, props, kids.value, Bool.True), next: after })
                    } else {
                        Err({ at: after, msg: "expected the end of the node after its children" })
                    }
                }
                Err(problem) => Err(problem)
            }
        }
    } else if j == i {
        Err({ at: j, msg: "expected a space before the next value" })
    } else if c == 34 or kdl_ident_start(b, j) {
        match kdl_name(b, j) {
            Ok(word) =>
                if byte(b, word.next) == 61 {
                    match kdl_value(b, word.next + 1) {
                        Ok(parsed) => kdl_entries(b, parsed.next, depth, name, args, List.append(props, { key: word.value, value: parsed.value }))
                        Err(problem) => Err(problem)
                    }
                } else {
                    match kdl_value(b, j) {
                        Ok(parsed) => kdl_entries(b, parsed.next, depth, name, List.append(args, parsed.value), props)
                        Err(problem) => Err(problem)
                    }
                }
            Err(problem) => Err(problem)
        }
    } else {
        match kdl_value(b, j) {
            Ok(parsed) => kdl_entries(b, parsed.next, depth, name, List.append(args, parsed.value), props)
            Err(problem) => Err(problem)
        }
    }
}

kdl_value : List(U8), U64 -> Try({ value : Value, next : U64 }, Problem)
kdl_value = |b, i| {
    c = byte(b, i)
    if c == 34 {
        match quoted(b, i, 2) {
            Ok(text) => Ok({ value: Value.Text(text.value), next: text.next })
            Err(problem) => Err(problem)
        }
    } else if keyword_at(b, i, "true") or keyword_at(b, i, "#true") {
        Ok({ value: Value.Bool(Bool.True), next: i + kw_len(c, 4) })
    } else if keyword_at(b, i, "false") or keyword_at(b, i, "#false") {
        Ok({ value: Value.Bool(Bool.False), next: i + kw_len(c, 5) })
    } else if keyword_at(b, i, "null") or keyword_at(b, i, "#null") {
        Ok({ value: Value.Null, next: i + kw_len(c, 4) })
    } else if c == 45 or is_digit(c) {
        plain_number(b, i)
    } else if c == 43 or c == 35 {
        Err({ at: i, msg: "only plain decimal numbers, strings, true, false and null are supported" })
    } else if c == 114 and (byte(b, i + 1) == 34 or byte(b, i + 1) == 35) {
        Err({ at: i, msg: "raw strings are not supported" })
    } else if kdl_ident_start(b, i) {
        Err({ at: i, msg: "a bare word is not a value here; put it in double quotes" })
    } else {
        Err({ at: i, msg: "expected a value" })
    }
}

## A keyword is one byte longer when it is written with KDL 2's leading '#'.
kw_len : U8, U64 -> U64
kw_len = |first, n| if first == 35 { n + 1 } else { n }

keyword_at : List(U8), U64, Str -> Bool
keyword_at = |b, i, word| {
    want = Str.to_utf8(word)
    List.sublist(b, { start: i, len: List.len(want) }) == want and !kdl_ident_byte(byte(b, i + List.len(want)))
}

kdl_name : List(U8), U64 -> Try({ value : Str, next : U64 }, Problem)
kdl_name = |b, i|
    if byte(b, i) == 34 {
        quoted(b, i, 2)
    } else if kdl_ident_start(b, i) {
        end = kdl_ident_run(b, i)
        Ok({ value: bytes_to_str(List.sublist(b, { start: i, len: end - i })), next: end })
    } else {
        Err({ at: i, msg: "expected a node name" })
    }

kdl_ident_byte : U8 -> Bool
kdl_ident_byte = |c| c > 32 and !List.contains([92, 47, 40, 41, 123, 125, 60, 62, 59, 91, 93, 61, 44, 34, 35], c)

kdl_ident_start : List(U8), U64 -> Bool
kdl_ident_start = |b, i| {
    c = byte(b, i)
    signed = (c == 45 or c == 43) and is_digit(byte(b, i + 1))
    kdl_ident_byte(c) and !is_digit(c) and !signed and !(c == 114 and byte(b, i + 1) == 34)
}

kdl_ident_run : List(U8), U64 -> U64
kdl_ident_run = |b, i| if kdl_ident_byte(byte(b, i)) and i < List.len(b) { kdl_ident_run(b, i + 1) } else { i }

kdl_lines : KNode, Str -> List(Str)
kdl_lines = |node, indent| match node {
    KNode.Node(name, args, props, kids, block) => {
        head = "${indent}${kdl_head(name, args, props)}"
        if !block {
            [head]
        } else if List.is_empty(kids) {
            ["${head} {}"]
        } else {
            inner = Str.concat(indent, "    ")
            List.append(List.concat(["${head} {"], List.join_map(kids, |kid| kdl_lines(kid, inner))), "${indent}}")
        }
    }
}

kdl_min : KNode -> Str
kdl_min = |node| match node {
    KNode.Node(name, args, props, kids, block) => {
        head = kdl_head(name, args, props)
        if !block {
            head
        } else if List.is_empty(kids) {
            "${head} {}"
        } else {
            "${head} { ${Str.join_with(List.map(kids, kdl_min), "; ")} }"
        }
    }
}

kdl_head : Str, List(Value), List({ key : Str, value : Value }) -> Str
kdl_head = |name, args, props| {
    with_args = List.fold(args, kdl_name_text(name), |text, arg| "${text} ${kdl_value_text(arg)}")
    List.fold(props, with_args, |text, prop| "${text} ${kdl_name_text(prop.key)}=${kdl_value_text(prop.value)}")
}

kdl_value_text : Value -> Str
kdl_value_text = |value| match value {
    Value.Null => "null"
    Value.Bool(flag) => if flag { "true" } else { "false" }
    Value.Num(text) => text
    Value.Text(text) => kdl_quote(text)
    _ => "null"
}

## KDL strings escape like JSON, except that code points use \u{...}.
kdl_quote : Str -> Str
kdl_quote = |text| {
    body = List.join_map(Str.to_utf8(text), |c|
        if c == 34 {
            [92, 34]
        } else if c == 92 {
            [92, 92]
        } else if c == 10 {
            [92, 110]
        } else if c == 13 {
            [92, 114]
        } else if c == 9 {
            [92, 116]
        } else if c == 8 {
            [92, 98]
        } else if c == 12 {
            [92, 102]
        } else if c < 32 {
            [92, 117, 123, hex_char(c / 16), hex_char(c % 16), 125]
        } else {
            [c]
        })
    "\"${bytes_to_str(body)}\""
}

## Names are written bare when they read back as the same identifier.
kdl_name_text : Str -> Str
kdl_name_text = |name| {
    reserved = name == "true" or name == "false" or name == "null"
    bytes = Str.to_utf8(name)
    if !List.is_empty(bytes) and !reserved and kdl_ident_start(bytes, 0) and kdl_ident_run(bytes, 0) == List.len(bytes) { bytes_to_str(bytes) } else { kdl_quote(bytes_to_str(bytes)) }
}

kdl_count : KNode -> U64
kdl_count = |node| match node {
    KNode.Node(_, _, _, kids, _) => List.fold(kids, 1, |sum, kid| sum + kdl_count(kid))
}

kdl_depth : KNode -> U64
kdl_depth = |node| match node {
    KNode.Node(_, _, _, kids, _) => 1 + List.fold(kids, 0, |most, kid| max_u64(most, kdl_depth(kid)))
}

## The data mapping between KDL and JSON or TOML values. A node with one
## argument is that value, with several arguments a list, with properties an
## object, and with children an object, or a list when every child is named
## `-`. The mapping refuses anything it could not turn back the same way.
kdl_to_value : List(KNode) -> Try(Value, Str)
kdl_to_value = |nodes| match kdl_fields(nodes) {
    Ok(fields) => Ok(Value.Obj(fields))
    Err(message) => Err(message)
}

kdl_fields : List(KNode) -> Try(List({ key : Str, value : Value }), Str)
kdl_fields = |nodes| List.fold(nodes, Ok([]), |acc, node| match acc {
    Ok(fields) =>
        match node {
            KNode.Node(name, _, _, _, _) =>
                if List.any(fields, |f| f.key == name) {
                    Err("The node '${name}' appears twice at one level, which JSON and TOML cannot hold without loss.")
                } else {
                    match node_value(node) {
                        Ok(value) => Ok(List.append(fields, { key: name, value }))
                        Err(message) => Err(message)
                    }
                }
        }
    Err(message) => Err(message)
})

node_value : KNode -> Try(Value, Str)
node_value = |node| match node {
    KNode.Node(name, args, props, kids, block) =>
        if !List.is_empty(props) {
            if !List.is_empty(args) or block {
                Err("The node '${name}' mixes properties with arguments or children.")
            } else if List.len(List.map(props, |p| p.key)) != List.len(dedupe(List.map(props, |p| p.key))) {
                Err("The node '${name}' repeats a property.")
            } else {
                Ok(Value.Obj(props))
            }
        } else if block {
            if !List.is_empty(args) {
                Err("The node '${name}' mixes arguments with children.")
            } else if !List.is_empty(kids) and List.all(kids, |kid| kdl_node_name(kid) == "-") {
                map_items(List.fold(kids, Ok([]), |acc, kid| match acc {
                    Ok(items) => match node_value(kid) {
                        Ok(value) => Ok(List.append(items, value))
                        Err(message) => Err(message)
                    }
                    Err(message) => Err(message)
                }))
            } else {
                match kdl_fields(kids) {
                    Ok(fields) => Ok(Value.Obj(fields))
                    Err(message) => Err(message)
                }
            }
        } else if List.len(args) == 1 {
            Ok(List.first(args) ?? Value.Null)
        } else if List.len(args) >= 2 {
            Ok(Value.Arr(args))
        } else {
            Err("The node '${name}' has no value.")
        }
}

map_items : Try(List(Value), Str) -> Try(Value, Str)
map_items = |result| match result {
    Ok(items) => Ok(Value.Arr(items))
    Err(message) => Err(message)
}

kdl_node_name : KNode -> Str
kdl_node_name = |node| match node {
    KNode.Node(name, _, _, _, _) => name
}

dedupe : List(Str) -> List(Str)
dedupe = |items| List.fold(items, [], |acc, item| if List.contains(acc, item) { acc } else { List.append(acc, item) })

value_to_kdl : Value -> Try(List(KNode), Str)
value_to_kdl = |value| match value {
    Value.Obj(fields) => fields_to_kdl(fields)
    _ => Err("KDL needs an object at the top level.")
}

fields_to_kdl : List({ key : Str, value : Value }) -> Try(List(KNode), Str)
fields_to_kdl = |fields| List.fold(fields, Ok([]), |acc, f| match acc {
    Ok(nodes) =>
        if List.any(nodes, |n| kdl_node_name(n) == f.key) {
            Err("The key '${f.key}' appears twice.")
        } else {
            match value_node(f.key, f.value) {
                Ok(node) => Ok(List.append(nodes, node))
                Err(message) => Err(message)
            }
        }
    Err(message) => Err(message)
})

value_node : Str, Value -> Try(KNode, Str)
value_node = |name, value| match value {
    Value.Obj(fields) =>
        if !List.is_empty(fields) and List.all(fields, |f| f.key == "-") {
            Err("The object '${name}' has only keys named '-', which KDL would read back as a list.")
        } else {
            match fields_to_kdl(fields) {
                Ok(kids) => Ok(KNode.Node(name, [], [], kids, Bool.True))
                Err(message) => Err(message)
            }
        }
    Value.Arr(items) =>
        if List.is_empty(items) {
            Err("KDL has no form for the empty list '${name}'.")
        } else if List.len(items) >= 2 and List.all(items, is_scalar) {
            Ok(KNode.Node(name, items, [], [], Bool.False))
        } else {
            kids = List.fold(items, Ok([]), |acc, item| match acc {
                Ok(nodes) => match value_node("-", item) {
                    Ok(node) => Ok(List.append(nodes, node))
                    Err(message) => Err(message)
                }
                Err(message) => Err(message)
            })
            match kids {
                Ok(nodes) => Ok(KNode.Node(name, [], [], nodes, Bool.True))
                Err(message) => Err(message)
            }
        }
    _ => Ok(KNode.Node(name, [value], [], [], Bool.False))
}

is_scalar : Value -> Bool
is_scalar = |value| match value {
    Value.Arr(_) => Bool.False
    Value.Obj(_) => Bool.False
    _ => Bool.True
}

# --- snapshots ------------------------------------------------------------------

persistence_hint : Model -> Str
persistence_hint = |model|
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or !List.is_empty(model.lines) {
        "auto_saved"
    } else {
        "ephemeral"
    }

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jobj : List(Str) -> Str
jobj = |pairs| "{${Str.join_with(pairs, ",")}}"

## Challenge state rides along only once a run exists (or a banked score
## survives quitting); idle snapshots stay byte-identical to before, and
## legacy snapshots without the key restore with the challenge off.
chal_snapshot_pair : Model -> Str
chal_snapshot_pair = |model| {
    ## Idle challenge state restores from the workspace and deliberately
    ## discards the old challenge view. Serialize that same canonical base,
    ## retaining only challenge progress that the idle restore path keeps.
    saved = if model.chal_state == 0 {
        match settle_restored(model.syntax, model.lines, model.action, model.rev, model.pinned) {
            Ok(base) => { ..base, chal_banked: model.chal_banked, chal_level: model.chal_level, chal_seed: model.chal_seed }
            Err(_) => model
        }
    } else {
        model
    }
    "\"chal\":${jobj([
        "\"state\":${saved.chal_state.to_str()}",
        "\"level\":${saved.chal_level.to_str()}",
        "\"round\":${saved.chal_round.to_str()}",
        "\"score\":${saved.chal_score.to_str()}",
        "\"banked\":${saved.chal_banked.to_str()}",
        "\"lives\":${saved.chal_lives.to_str()}",
        "\"streak\":${saved.chal_streak.to_str()}",
        "\"hint\":${jbool(saved.chal_hint)}",
        "\"seed\":${saved.chal_seed.to_str()}",
        "\"debt\":${saved.chal_debt.to_str()}",
        "\"ok\":${jbool(saved.ok)}",
        "\"message\":${jq(saved.message)}",
        "\"output\":${jarr(List.map(saved.output, jq))}",
        "\"saved_message\":${jq(saved.chal_saved_message)}",
        "\"saved_output\":${jarr(List.map(saved.chal_saved_output, jq))}",
        "\"saved_ok\":${jbool(saved.chal_saved_ok)}",
    ])}"
}

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj(List.concat([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"syntax\":${jq(syntax_word(model.syntax))}",
    "\"action\":${jq(model.action)}",
    "\"lines\":${jarr(List.map(model.lines, jq))}",
], if model.chal_state != 0 or model.chal_banked > 0 or model.chal_level > 0 or model.chal_seed > 0 { [chal_snapshot_pair(model)] } else { [] }))

## A snapshot holds id.workspace/v1 metadata plus syntax, lines, and last action.
snapshot : Model -> Str
snapshot = |model| workspace_snapshot_json(model)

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

has_key : Value, Str -> Bool
has_key = |v, k| match v {
    Value.Obj(fields) => List.any(fields, |f| f.key == k)
    _ => Bool.False
}

v_get : Value, Str -> Try(Value, [Bad])
v_get = |v, k| match v {
    Value.Obj(fields) => {
        matches = List.keep_if(fields, |f| f.key == k)
        match matches {
            [only] => Ok(only.value)
            _ => Err(Bad)
        }
    }
    _ => Err(Bad)
}

j_str : Value, Str -> Try(Str, [Bad])
j_str = |j, k| match v_get(j, k) {
    Ok(Value.Text(s)) => Ok(s)
    _ => Err(Bad)
}

j_u64 : Value, Str -> Try(U64, [Bad])
j_u64 = |j, k| match v_get(j, k) {
    Ok(Value.Num(ns)) => parse_u64_str(ns)
    _ => Err(Bad)
}

## Additive fields (seed, debt) are absent in older challenge snapshots.
j_u64_opt : Value, Str -> Try(U64, [Bad])
j_u64_opt = |j, k| if has_key(j, k) { j_u64(j, k) } else { Ok(0) }

j_bool : Value, Str -> Try(Bool, [Bad])
j_bool = |j, k| match v_get(j, k) {
    Ok(Value.Bool(b)) => Ok(b)
    _ => Err(Bad)
}

j_arr : Value, Str -> Try(List(Value), [Bad])
j_arr = |j, k| match v_get(j, k) {
    Ok(Value.Arr(arr)) => Ok(arr)
    _ => Err(Bad)
}

decode_doc_lines : List(Value) -> Try(List(Str), [Bad])
decode_doc_lines = |arr| decode_text_lines(arr, max_lines, max_line)

## Bounded text lines for challenge views, whose formatted output can run
## longer than the document limits; the snapshot byte cap still applies.
decode_text_lines : List(Value), U64, U64 -> Try(List(Str), [Bad])
decode_text_lines = |arr, most, longest|
    if List.len(arr) > most {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(out) => match item {
                Value.Text(s) => {
                    bs = Str.to_utf8(s)
                    if List.len(bs) <= longest and !List.any(bs, |b| b < 32 and b != 9) {
                        Ok(List.append(out, bytes_to_str(bs)))
                    } else {
                        Err(Bad)
                    }
                }
                _ => Err(Bad)
            }
        })
    }

chal_text_ok : Str -> Bool
chal_text_ok = |text| {
    bs = Str.to_utf8(text)
    List.len(bs) <= 4096 and !List.any(bs, |b| b < 32 and b != 9)
}

doc_total_bytes : List(Str) -> U64
doc_total_bytes = |lines|
    List.fold(lines, { sum: 0, idx: 0 }, |acc, line| {
        sep : U64
        sep = if acc.idx == 0 { 0 } else { 1 }
        { sum: acc.sum + Str.count_utf8_bytes(line) + sep, idx: acc.idx + 1 }
    }).sum

settle_restored : U64, List(Str), Str, U64, Bool -> Try(Model, [Bad])
settle_restored = |syntax, lines, action, rev, pinned| {
    actions = ["", "format", "minify", "check", "from json", "from toml", "from kdl"]
    if syntax >= 3 or List.len(lines) > max_lines or doc_total_bytes(lines) > max_bytes or !List.contains(actions, action) {
        Err(Bad)
    } else {
        base = { ..init(0), syntax, lines, action, rev, pinned }
        match settle(base) {
            Ok(model) =>
                if pinned {
                    Ok({ ..model, message: "Workspace pinned (persistence_hint: pinned_permanent)." })
                } else {
                    Ok(model)
                }
            Err(_) => Err(Bad)
        }
    }
}

## Overlay a snapshot's challenge state on the restored document. Absent
## (idle or legacy) means challenge off; present but malformed, out of
## range or unreachable fails closed. Snapshots are unsigned, so this
## cannot stop a forger claiming a merely plausible score, but it caps
## every field at what play can actually reach: score at the maximum
## earnable by that round/level (plus the lives bonus on a win), banked
## at a lifetime bound, debt at one hint with an empty score, and the
## stored view must be exactly the view those fields regenerate (the
## pre-seed footer wording is also accepted), so a forged snapshot
## cannot inject a fake question, answer or verdict. A quit run keeps
## only its banked score, preserved level and next seed.
chal_max_score : U64, U64, U64 -> U64
chal_max_score = |level, round, state| {
    completed = if state == 2 { chal_rounds } else if round > 0 { round - 1 } else { 0 }
    gross = List.fold(List.map_with_index(List.repeat(0, completed), |_, i| i + 1), 0, |sum, r| sum + 100 + 25 * (r - 1) + 50 * (if level > 0 { level - 1 } else { 0 }) + 10 * (r - 1))
    if state == 2 { gross + 50 * chal_lives_for(level) } else { gross }
}

chal_view_ok : Model -> Bool
chal_view_ok = |model| {
    note = List.first(model.output) ?? ""
    expected = chal_present(model, note, model.ok)
    legacy_footer = "Answer with answer <n> or just <n>. hint costs 30 points; quit/off restores your document but abandons this run score."
    legacy_output = List.append(List.drop_last(expected.output, 1), legacy_footer)
    expected.message == model.message and (expected.output == model.output or (model.chal_state == 1 and model.output == legacy_output))
}

chal_restored : Value, Model -> Try(Model, [Bad])
chal_restored = |root, base|
    if !has_key(root, "chal") {
        Ok(base)
    } else {
        match v_get(root, "chal") {
            Err(_) => Err(Bad)
            Ok(chal) =>
                match (j_u64(chal, "state"), j_u64(chal, "level"), j_u64(chal, "round"), j_u64(chal, "score"), j_u64(chal, "banked"), j_u64(chal, "lives"), j_u64(chal, "streak"), j_bool(chal, "hint"), j_u64_opt(chal, "seed"), j_u64_opt(chal, "debt"), j_bool(chal, "ok"), j_str(chal, "message"), j_arr(chal, "output"), j_str(chal, "saved_message"), j_arr(chal, "saved_output"), j_bool(chal, "saved_ok")) {
                    (Ok(state), Ok(level), Ok(round), Ok(score), Ok(banked), Ok(lives), Ok(streak), Ok(hint), Ok(seed), Ok(debt), Ok(ok), Ok(message), Ok(out_arr), Ok(saved_message), Ok(saved_arr), Ok(saved_ok)) =>
                        match (decode_text_lines(out_arr, 2000, 4096), decode_text_lines(saved_arr, 2000, 4096)) {
                            (Ok(output), Ok(saved_output)) =>
                                if banked > 1000000 or seed >= 100000 or score % 5 != 0 or score > chal_max_score(level, round, state) or !chal_text_ok(message) or !chal_text_ok(saved_message) {
                                    Err(Bad)
                                } else if state == 0 and level <= chal_max_level and round == 0 and score == 0 and lives == 0 and streak == 0 and !hint and debt == 0 and List.is_empty(saved_output) and saved_message == "" and saved_ok {
                                    Ok({ ..base, chal_banked: banked, chal_level: level, chal_seed: seed })
                                } else if state >= 1 and state <= 3 and level >= 1 and level <= chal_max_level and round >= 1 and round <= chal_rounds and lives <= chal_lives_for(level) and streak <= (if state == 2 { chal_rounds } else { round - 1 }) and (state != 1 or lives >= 1) and (state != 2 or (round == chal_rounds and lives >= 1 and streak >= 1 and !hint and debt == 0)) and (state != 3 or (lives == 0 and streak == 0)) and (debt == 0 or (hint and score == 0 and debt <= chal_hint_cost_for(level))) and saved_output == base.output {
                                    candidate = {
                                        ..base,
                                        chal_state: state,
                                        chal_level: level,
                                        chal_round: round,
                                        chal_score: score,
                                        chal_banked: banked,
                                        chal_lives: lives,
                                        chal_streak: streak,
                                        chal_hint: hint,
                                        chal_seed: seed,
                                        chal_debt: debt,
                                        chal_saved_output: saved_output,
                                        chal_saved_message: saved_message,
                                        chal_saved_ok: saved_ok,
                                        output,
                                        message,
                                        ok,
                                    }
                                    if chal_view_ok(candidate) { Ok(candidate) } else { Err(Bad) }
                                } else {
                                    Err(Bad)
                                }
                            _ => Err(Bad)
                        }
                    _ => Err(Bad)
                }
        }
    }

restore : Str -> Model
restore = |raw| {
    bytes = Str.to_utf8(raw)
    n = List.len(bytes)
    if n == 0 or n > max_snapshot_bytes {
        init(0)
    } else {
        match json_document(bytes) {
            Err(_) => init(0)
            Ok(root) =>
                if has_key(root, "schema") {
                    match (j_str(root, "schema"), j_u64(root, "v"), j_str(root, "app_id"), j_u64(root, "rev"), j_bool(root, "pinned"), j_str(root, "syntax"), j_str(root, "action"), j_arr(root, "lines")) {
                        (Ok(sc), Ok(ver), Ok(aid), Ok(rev), Ok(pinned), Ok(syn_s), Ok(action), Ok(l_arr)) if sc == "id.workspace/v1" and ver == 1 and aid == app_id =>
                            match decode_doc_lines(l_arr) {
                                Ok(lines) =>
                                    match settle_restored(syntax_of(syn_s), lines, action, rev, pinned) {
                                        Ok(base) =>
                                            match chal_restored(root, base) {
                                                Ok(model) => model
                                                Err(_) => init(0)
                                            }
                                        Err(_) => init(0)
                                    }
                                Err(_) => init(0)
                            }
                        _ => init(0)
                    }
                } else {
                    # Legacy v1 JSON migration (only when "schema" key is truly absent)
                    match (j_u64(root, "v"), j_str(root, "syntax"), j_str(root, "action"), j_arr(root, "lines")) {
                        (Ok(ver), Ok(syn_s), Ok(action), Ok(l_arr)) if ver == 1 =>
                            # Legacy snapshots always restore with the challenge off.
                            match decode_doc_lines(l_arr) {
                                Ok(lines) =>
                                    match settle_restored(syntax_of(syn_s), lines, action, 0, Bool.False) {
                                        Ok(model) => model
                                        Err(_) => init(0)
                                    }
                                Err(_) => init(0)
                            }
                        _ => init(0)
                    }
                }
        }
    }
}

build_graph_proposal : Model, Str -> Str
build_graph_proposal = |model, ws_json| {
    hint = persistence_hint(model)
    ops = [
        Document("id.workspace/v1:${app_id}:workspace", ws_json),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", app_id),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", U64.to_i64_wrap(model.rev)),
        BoolProperty("$0", "pinned", model.pinned),
        TextProperty("$0", "syntax", syntax_word(model.syntax)),
    ]
    match Graph.plan_with_limits(ops, { operations: 64, bytes: 65536 }) {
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
    gp_str = build_graph_proposal(model, ws_json)
    hint = persistence_hint(model)
    ws_export = jobj([
        "\"schema\":\"id.workspace/v1\"",
        "\"app_id\":${jq(app_id)}",
        "\"rev\":${U64.to_str(model.rev)}",
        "\"pinned\":${jbool(model.pinned)}",
        "\"syntax\":${jq(syntax_word(model.syntax))}",
        "\"action\":${jq(model.action)}",
        "\"line_count\":${U64.to_str(List.len(model.lines))}",
    ])
    backup_obj = build_backup_manifest_json(model, gp_str, ws_json)
    chal_pair = "\"challenge\":${jobj([
        "\"state\":${model.chal_state.to_str()}",
        "\"level\":${model.chal_level.to_str()}",
        "\"round\":${model.chal_round.to_str()}",
        "\"score\":${model.chal_score.to_str()}",
        "\"banked\":${model.chal_banked.to_str()}",
        "\"lives\":${model.chal_lives.to_str()}",
        "\"streak\":${model.chal_streak.to_str()}",
        "\"seed\":${model.chal_seed.to_str()}",
        "\"debt\":${model.chal_debt.to_str()}",
    ])}"
    jobj(List.concat([
        "\"app_id\":${jq(app_id)}",
        "\"message\":${jq(model.message)}",
        "\"ok\":${jbool(model.ok)}",
        "\"lines\":${jarr(List.map(model.output, jq))}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${jq(hint)}",
        "\"workspace_export\":${ws_export}",
        "\"graph_proposal\":${jq(gp_str)}",
        "\"backup_manifest\":${backup_obj}",
    ], if model.chal_state != 0 or model.chal_banked > 0 or model.chal_level > 0 or model.chal_seed > 0 { [chal_pair] } else { [] }))
}

# --- small helpers -------------------------------------------------------------

byte : List(U8), U64 -> U8
byte = |bytes, i| List.get(bytes, i) ?? 0

max_u64 = |a, b| if a > b { a } else { b }

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => ""
}

lower_ascii : Str -> Str
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c }))

# --- fixtures -------------------------------------------------------------------

run : List(Str) -> Model
run = |commands| List.fold(commands, init(0), |m, cmd| update(m, 1, cmd))

# The worked examples.
expect {
    m = run(["json {\"a\":1}", "format"])
    m.ok and m.output == ["{", "  \"a\": 1", "}"] and m.message == "Formatted JSON: 3 lines."
}
expect {
    m = run(["json {\"a\":[1,2]}", "to toml"])
    m.ok and m.syntax == 1 and m.lines == ["a = [1, 2]"] and m.output == ["a = [1, 2]"] and m.message == "Converted JSON to TOML: 1 line."
}
expect {
    m = run(["json { \"a\" : [ 1 , 2 ] , \"b\" : { } }", "minify"])
    m.output == ["{\"a\":[1,2],\"b\":{}}"] and m.message == "Minified JSON: 18 bytes."
}

# Errors name the line and column and leave the document as it was.
expect {
    loaded = run(["json {\"a\" 1}"])
    m = update(loaded, 1, "check")
    !m.ok and m.message == "Line 1, column 6: expected ':' after the key." and m.lines == loaded.lines and m.output == loaded.output
}
expect run(["check"]).message == "Line 1, column 1: the document is empty."
expect run(["json [01]", "check"]).message == "Line 1, column 2: numbers cannot have leading zeros."
expect run(["json [1.]", "check"]).message == "Line 1, column 4: expected a digit after the decimal point."
expect run(["json [1,]", "check"]).message == "Line 1, column 4: expected a value."
expect run(["json {\"a\":1} x", "check"]).message == "Line 1, column 9: unexpected text after the document."
expect run(["json \"tab\there\"", "check"]).message == "Line 1, column 5: control characters in strings must be escaped."
expect run(["json [\"\\ud83d\"]", "check"]).message == "Line 1, column 3: a high surrogate must be followed by a low surrogate."
expect run(["json [\"\\u00e9\\ud83d\\ude00\"]", "minify"]).output == ["[\"é😀\"]"]
expect run(["json [true,false,null,-0.5e+3]", "check"]).message == "Valid JSON: 5 values, nested 1 level deep."

# TOML tables, arrays of tables and their errors.
toml_session : List(Str)
toml_session = ["toml title = \"x\" # a comment", "add", "add [owner]", "add name = 'Tom'", "add [[items]]", "add id = 1", "add [[items]]", "add id = 2"]

expect {
    m = run(List.append(toml_session, "to json"))
    m.ok and m.syntax == 0 and m.output == [
        "{", "  \"title\": \"x\",", "  \"owner\": {", "    \"name\": \"Tom\"", "  },", "  \"items\": [",
        "    {", "      \"id\": 1", "    },", "    {", "      \"id\": 2", "    }", "  ]", "}",
    ]
}
expect run(List.append(toml_session, "format")).output == ["title = \"x\"", "items = [{ id = 1 }, { id = 2 }]", "", "[owner]", "name = \"Tom\""]
expect run(["toml a.b = 1", "add a.c = [\"x\", 'y',", "add   2, ]", "format"]).output == ["[a]", "b = 1", "c = [\"x\", \"y\", 2]"]
expect run(["toml p = { x = 1, y = { z = true } }", "format"]).output == ["[p]", "x = 1", "", "[p.y]", "z = true"]
expect run(["toml q = [{ x = 1 }, {}]", "format"]).output == ["q = [{ x = 1 }, {}]"]
expect run(["toml a = 1", "add a = 2", "check"]).message == "Line 2, column 1: the key 'a' is already set."
expect run(["toml [t]", "add [t]", "check"]).message == "Line 2, column 1: the table [t] is defined twice."
expect run(["toml d = 1979-05-27", "check"]).message == "Line 1, column 5: dates and times are not supported."
expect run(["toml n = 0x10", "check"]).message == "Line 1, column 5: only plain decimal numbers are supported."
expect run(["toml n = +1", "check"]).message == "Line 1, column 5: only plain decimal numbers are supported."
expect run(["toml s = \"\"\"long\"\"\"", "check"]).message == "Line 1, column 5: multi-line strings are not supported."
expect run(["toml a = 1 b = 2", "check"]).message == "Line 1, column 7: expected the end of the line."
expect run(["toml a 1", "check"]).message == "Line 1, column 3: expected '=' after the key."
expect run(["toml x = 1", "minify"]).message == "TOML has no one-line form for tables. Enter format instead."

# KDL nodes, formatting and conversion.
expect {
    m = run(["kdl node 1 2 key=\"v\" { child true; other #null }", "format"])
    m.output == ["node 1 2 key=\"v\" {", "    child true", "    other null", "}"]
}
expect run(["kdl a /* note */ 1 // tail", "add b \"two words\" { }", "minify"]).output == ["a 1; b \"two words\" {}"]
expect run(["json {\"k\":\"\\u0001\\n\"}", "to kdl"]).lines == ["k \"\\u{01}\\n\""]
expect run(["json {\"k\":\"\\u0001\\n\"}", "to kdl", "to json"]).lines == ["{", "  \"k\": \"\\u0001\\n\"", "}"]
expect run(["kdl a b", "check"]).message == "Line 1, column 3: a bare word is not a value here; put it in double quotes."
expect run(["kdl a {", "add   b 1", "check"]).message == "Line 2, column 4: expected '}' to close the children block."
expect run(["kdl a 1", "add }", "check"]).message == "Line 2, column 1: unexpected '}'."
expect run(["kdl a {", "add   b { c 1 }", "add }", "check"]).message == "Valid KDL: 3 nodes, nested 3 levels deep."

mixed : Str
mixed = "json {\"name\":\"id\",\"tags\":[\"roc\",\"kdl\"],\"size\":{\"w\":3,\"h\":2},\"one\":[5],\"two words\":\"ok\"}"

expect {
    m = run([mixed, "to kdl"])
    m.ok and m.syntax == 2 and m.lines == ["name \"id\"", "tags \"roc\" \"kdl\"", "size {", "    w 3", "    h 2", "}", "one {", "    - 5", "}", "\"two words\" \"ok\""]
}
expect {
    round = run([mixed, "to kdl", "to json"])
    round.output == run([mixed, "format"]).output
}
expect {
    round = run([mixed, "to toml", "to kdl", "to json"])
    round.output == ["{", "  \"name\": \"id\",", "  \"tags\": [", "    \"roc\",", "    \"kdl\"", "  ],", "  \"one\": [", "    5", "  ],", "  \"two words\": \"ok\",", "  \"size\": {", "    \"w\": 3,", "    \"h\": 2", "  }", "}"]
}
expect run(["json {\"a\":null}", "to toml"]).message == "TOML has no null value, so this document cannot be converted without loss."
expect run(["json [1]", "to toml"]).message == "TOML needs a table at the top level."
expect run(["json {\"e\":[]}", "to kdl"]).message == "KDL has no form for the empty list 'e'."
expect run(["json {\"o\":{\"-\":1}}", "to kdl"]).message == "The object 'o' has only keys named '-', which KDL would read back as a list."
expect run(["kdl a 1", "add a 2", "to json"]).message == "The node 'a' appears twice at one level, which JSON and TOML cannot hold without loss."
expect run(["kdl a 1 x=2", "to json"]).message == "The node 'a' mixes properties with arguments or children."
expect run(["kdl a x=1 y=\"z\"", "to json"]).output == ["{", "  \"a\": {", "    \"x\": 1,", "    \"y\": \"z\"", "  }", "}"]
expect run(["json {}", "to json"]).message == "The document is already JSON. Enter format to tidy it."

# Editing, limits and commands.
expect run(["json [1]", "add ,2]", "undo", "undo", "undo"]).message == "There is no line to remove."
expect run(["kdl a 1", "clear"]).lines == [] and run(["toml", "add x = 1"]).syntax == 1
expect run(["fly away"]).message == "Unknown command. Enter help to see the commands."
expect run(["to yaml"]).message == "Convert with to json, to toml or to kdl."
expect List.len(run(List.repeat("add [1]", 205)).lines) == max_lines

# Snapshots restore the same state and view.
expect {
    states = [
        init(0), run(["json {\"a\":1}"]), run(["json {\"a\":1}", "format"]), run(["json {\"a\":1}", "minify"]),
        run(List.append(toml_session, "check")), run([mixed, "to kdl"]), run([mixed, "to toml"]), example(init(0)),
    ]
    List.all(states, |m| restore(snapshot(m)) == m and view(restore(snapshot(m))) == view(m))
}
expect snapshot(run(["json {\"a\":1}", "format"])) == "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":2,\"pinned\":false,\"syntax\":\"json\",\"action\":\"format\",\"lines\":[\"{\\\"a\\\":1}\"]}"
expect restore("not json") == init(0)
expect restore("{\"v\":1,\"syntax\":\"json\",\"action\":\"format\",\"lines\":[\"{oops\"]}") == init(0)
expect restore("{\"v\":1,\"syntax\":\"toml\",\"action\":\"from json\",\"lines\":[\"b = 1\",\"a = 1\"]}") != init(0)
expect restore("{\"v\":2,\"syntax\":\"json\",\"action\":\"\",\"lines\":[]}") == init(0)
expect Str.contains(records(example(init(0))), "Formatted JSON")

# R24-M4 persistence parity: wants, persistence_hint, id.workspace/v1, id.backup/v2 BLAKE3 digest, bounded tamper-reject restore
expect wants(init(0)) == "{}"
expect {
    m0 = init(0)
    m_edit = run(["json {\"a\":1}"])
    m1 = run(["json {\"a\":1}", "format", "pin"])
    m2 = update(m1, 1, "unpin")
    persistence_hint(m0) == "ephemeral"
    and persistence_hint(m_edit) == "auto_saved"
    and persistence_hint(m1) == "pinned_permanent"
    and persistence_hint(m2) == "auto_saved"
    and restore(snapshot(m1)) == m1
}
expect {
    restore("{corrupt") == init(0)
    and restore("{\"schema\":\"id.workspace/v99\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":0,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"other-app\",\"rev\":0,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[\"a\\u0000b\"]}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[\"a\\u001bb\"]}") == init(0)
    and restore(Str.from_utf8_lossy(List.repeat(120, 65537))) == init(0)
}
expect {
    m = run(["json {\"a\":1}", "format", "pin"])
    r = records(m)
    Str.contains(r, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(r, "\"persistence_hint\":\"pinned_permanent\"")
    and (match json_document(Str.to_utf8(r)) {
        Err(_) => Bool.False
        Ok(obj) => {
            gp_ok = match j_str(obj, "graph_proposal") {
                Ok(gp) => Str.contains(gp, "\"operations\"")
                Err(_) => Bool.False
            }
            bm_ok = match v_get(obj, "backup_manifest") {
                Err(_) => Bool.False
                Ok(bm) => match (j_str(bm, "schema"), j_str(bm, "manifest_digest"), j_arr(bm, "entries")) {
                    (Ok(sc), Ok(dg), Ok(ents)) => sc == "id.backup/v2" and List.len(Str.to_utf8(dg)) == 64 and List.len(ents) == 2
                    _ => Bool.False
                }
            }
            gp_ok and bm_ok
        }
    })
}

# Iter 3 regressions: duplicate "schema" fails closed, live control bytes refused, restored >16 KB raw doc fails closed
expect {
    dup_v99 = "{\"schema\":\"id.workspace/v99\",\"schema\":\"evil\",\"v\":1,\"app_id\":\"other-app\",\"syntax\":\"json\",\"action\":\"\",\"lines\":[\"{\\\"pwned\\\":1}\"]}"
    dup_v1_v99 = "{\"schema\":\"id.workspace/v1\",\"schema\":\"id.workspace/v99\",\"v\":1,\"app_id\":\"other\",\"syntax\":\"json\",\"action\":\"\",\"lines\":[\"{\\\"a\\\":1}\"]}"
    dup_both_v99 = "{\"schema\":\"id.workspace/v99\",\"schema\":\"id.workspace/v99\",\"v\":1,\"app_id\":\"other\",\"rev\":99,\"pinned\":true,\"syntax\":\"json\",\"action\":\"\",\"lines\":[\"{\\\"hijack\\\":true}\"]}"
    restore(dup_v99) == init(0)
    and restore(dup_v1_v99) == init(0)
    and restore(dup_both_v99) == init(0)
}
expect {
    base = run(["json {\"a\":1}"])
    ctl_add_soh = update(base, 1, Str.from_utf8_lossy([97, 100, 100, 32, 97, 1, 98]))
    ctl_add_esc = update(base, 1, Str.from_utf8_lossy([97, 100, 100, 32, 97, 27, 98]))
    ctl_json_soh = update(base, 1, Str.from_utf8_lossy([106, 115, 111, 110, 32, 34, 97, 1, 98, 34]))
    ctl_json_esc = update(base, 1, Str.from_utf8_lossy([106, 115, 111, 110, 32, 34, 97, 27, 98, 34]))
    !ctl_add_soh.ok and ctl_add_soh.lines == base.lines
    and !ctl_add_esc.ok and ctl_add_esc.lines == base.lines
    and !ctl_json_soh.ok and ctl_json_soh.lines == base.lines
    and !ctl_json_esc.ok and ctl_json_esc.lines == base.lines
}
expect {
    bs_900 = Str.from_utf8_lossy(List.repeat(92, 1800))
    arr_items = Str.join_with(List.repeat("\"${bs_900}\"", 20), ",")
    over_16k = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[${arr_items}]}"
    Str.count_utf8_bytes(over_16k) < max_snapshot_bytes and restore(over_16k) == init(0)
}

# Iter 4 regressions (rev2 Finding 1): convert() enforces max_lines, max_line, and max_bytes before settled()
expect {
    hdr = "toml [${Str.join_with(List.repeat("a", 40), ".")}]"
    x90 = Str.from_utf8_lossy(List.repeat(120, 90))
    adds = List.map_with_index(List.repeat(0, 100), |_, i| "add k${i.to_str()}=\"${x90}\"")
    loaded = run(List.concat([hdr], adds))
    res = update(loaded, 1, "to json")
    loaded.ok
    and !res.ok
    and Str.contains(res.message, "Converted document exceeds")
    and res.syntax == loaded.syntax
    and res.lines == loaded.lines
    and res.action == loaded.action
    and res.output == loaded.output
    and res.rev == loaded.rev
    and restore(snapshot(res)) == loaded
}
expect {
    hdr = "json ${Str.join_with(List.repeat("{\"a\":", 40), "")}{"
    x90 = Str.from_utf8_lossy(List.repeat(120, 90))
    adds = List.map_with_index(List.repeat(0, 100), |_, i| if i < 99 { "add \"k${i.to_str()}\":\"${x90}\"," } else { "add \"k${i.to_str()}\":\"${x90}\"" })
    close = "add ${Str.from_utf8_lossy(List.repeat(125, 41))}"
    loaded = run(List.concat([hdr], List.concat(adds, [close])))
    res = update(loaded, 1, "to kdl")
    loaded.ok
    and !res.ok
    and Str.contains(res.message, "Converted document exceeds")
    and res.syntax == loaded.syntax
    and res.lines == loaded.lines
    and res.action == loaded.action
    and res.output == loaded.output
    and res.rev == loaded.rev
    and restore(snapshot(res)) == loaded
}
expect {
    hdr = "toml [${Str.join_with(List.repeat("a", 40), ".")}]"
    x90 = Str.from_utf8_lossy(List.repeat(120, 90))
    adds = List.map_with_index(List.repeat(0, 65), |_, i| "add k${i.to_str()}=\"${x90}\"")
    loaded = run(List.concat([hdr], adds))
    res = update(loaded, 1, "to json")
    loaded.ok
    and res.ok
    and res.syntax == 0
    and doc_total_bytes(res.lines) <= max_bytes
    and List.len(res.lines) <= max_lines
    and restore(snapshot(res)) == res
}
expect {
    nums = Str.join_with(List.map_with_index(List.repeat(0, 205), |_, i| i.to_str()), ",")
    loaded = run(["toml a=[${nums}]"])
    res = update(loaded, 1, "to json")
    loaded.ok
    and !res.ok
    and Str.contains(res.message, "Converted document exceeds")
    and res.syntax == loaded.syntax
    and res.lines == loaded.lines
    and res.action == loaded.action
    and res.output == loaded.output
    and res.rev == loaded.rev
    and restore(snapshot(res)) == loaded
}
expect {
    s60 = Str.from_utf8_lossy(List.repeat(120, 60))
    items = List.map_with_index(List.repeat(0, 20), |_, i| if i < 19 { "add \"${s60}\"," } else { "add \"${s60}\"" })
    loaded = run(List.concat(["json {\"a\":["], List.concat(items, ["add ]}"])))
    res = update(loaded, 1, "to toml")
    loaded.ok
    and !res.ok
    and Str.contains(res.message, "Converted document exceeds")
    and res.syntax == loaded.syntax
    and res.lines == loaded.lines
    and res.action == loaded.action
    and res.output == loaded.output
    and res.rev == loaded.rev
    and restore(snapshot(res)) == loaded
}

# Arcade challenge: win a full run (answers derived from check/format/
# minify/convert on each round's document), then bank it with next.
expect {
    started = run(["json {\"a\":1}", "format", "challenge"])
    won = run(["json {\"a\":1}", "format", "challenge", "answer 5", "6", "answer 5", "29", "answer 18"])
    banked = update(won, 1, "next")
    level_two = update(banked, 1, "answer 7")
    started.chal_state == 1
    and started.lines == ["{\"a\":1}"]
    and Str.contains(started.message, "DANGER")
    and Str.contains(view(started), "Buttons: [Hint] [Reset] [Status] [Quit] [Help]")
    and Str.contains(view(started), "HUD Goal: clear 5 rounds")
    and won.chal_state == 2
    and won.chal_score == 1000
    and won.chal_lives == 3
    and won.chal_streak == 5
    and Str.contains(won.message, "Grade S")
    and restore(snapshot(won)) == won
    and banked.chal_state == 1
    and banked.chal_level == 2
    and banked.chal_banked == 1000
    and banked.chal_score == 0
    and banked.chal_lives == 3
    and level_two.chal_round == 2
    and level_two.chal_score == 150
}

# Arcade challenge: hint cost, wrong answers, streak reset and losing.
expect {
    hinted = run(["challenge", "answer 5", "hint", "hint"])
    hurt = update(hinted, 1, "answer 999")
    lost = run(["challenge", "answer 1", "1", "answer 1"])
    restarted = update(lost, 1, "next")
    hinted.chal_score == 70
    and hinted.chal_hint
    and hurt.chal_lives == 2
    and hurt.chal_streak == 0
    and hurt.chal_round == 2
    and lost.chal_state == 3
    and lost.chal_lives == 0
    and lost.chal_score == 0
    and Str.contains(lost.message, "the answer was 5")
    and Str.contains(lost.message, "Grade D")
    and restore(snapshot(lost)) == lost
    and restarted.chal_state == 1
    and restarted.chal_level == 2
    and restarted.chal_lives == 3
}

# Arcade challenge: document commands pause, quit restores the exact view,
# mid-run snapshots round-trip, and idle/legacy state stays challenge-off.
expect {
    before = run(["json {\"a\":1}", "format"])
    playing = update(before, 1, "challenge")
    blocked = update(playing, 1, "json {\"x\":9}")
    invalid = update(playing, 1, "answer x")
    quit = update(playing, 1, "quit")
    idle = run(["json {\"a\":1}", "format"])
    blocked.lines == before.lines
    and blocked.chal_state == 1
    and Str.contains(blocked.message, "DANGER")
    and invalid.chal_lives == 3
    and quit.chal_state == 0
    and quit.output == before.output
    and quit.message == before.message
    and quit.lines == before.lines
    and restore(snapshot(playing)) == playing
    and restore(snapshot(blocked)) == blocked
    and !Str.contains(snapshot(idle), "\"chal\"")
    and !Str.contains(records(idle), "\"challenge\"")
    and restore("{\"v\":1,\"syntax\":\"toml\",\"action\":\"from json\",\"lines\":[\"b = 1\",\"a = 1\"]}").chal_state == 0
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":9,\"level\":1,\"round\":1,\"score\":0,\"banked\":0,\"lives\":3,\"streak\":0,\"hint\":false,\"ok\":true,\"message\":\"x\",\"output\":[],\"saved_message\":\"\",\"saved_output\":[],\"saved_ok\":true}}") == init(0)
}

# Once a challenge is quit, later document commands must still produce a
# snapshot whose restored snapshot is byte-identical. The idle restore path
# rebuilds document output and deliberately ignores the old challenge view.
expect {
    idle_help = run(["challenge", "quit", "help"])
    idle_refusal = run(["challenge", "quit", "unknown command"])
    help_snapshot = snapshot(idle_help)
    refusal_snapshot = snapshot(idle_refusal)
    idle_help.chal_state == 0
    and snapshot(restore(help_snapshot)) == help_snapshot
    and snapshot(restore(refusal_snapshot)) == refusal_snapshot
}

# Second pass: capitalized buttons, no free hint, reset/quit banking,
# bare-number and extra-word refusals, tampered-score rejection.
expect {
    capped = run(["CHALLENGE", "Hint", "ANSWER 5", "HINT"])
    capped_help = update(capped, 1, "Help")
    capped.chal_score == 40
    and capped.chal_hint
    and Str.contains(capped_help.message, "Challenge help")
    and run(["Example"]).ok
    and run(["5"]).message == "No challenge is running. Enter challenge to start one."
    and run(["challenge", "hint"]).chal_score == 0
    and run(["challenge", "hint"]).ok
    and run(["challenge", "hint"]).chal_hint
    and run(["challenge", "hint"]).chal_debt == 30
    and run(["hint please"]).message == "hint takes no extra words. Enter hint on its own."
    and Str.contains(view(init(0)), "Buttons: [Challenge] [Example] [Format] [Minify] [Check] [Help]")
}
expect {
    won = run(["challenge", "answer 5", "6", "answer 5", "29", "answer 18"])
    quit_won = update(won, 1, "Quit")
    reset_won = update(won, 1, "Reset")
    mid = run(["json {\"a\":1}", "challenge", "answer 5"])
    reset_mid = update(mid, 1, "reset")
    lost = run(["challenge", "answer 1", "1", "answer 1"])
    quit_won.chal_state == 0
    and quit_won.chal_banked == 1000
    and Str.contains(view(won), "Buttons: [Next] [Challenge] [Reset] [Status] [Quit] [Help]")
    and reset_won.chal_state == 1
    and reset_won.chal_level == 1
    and reset_won.chal_banked == 1000
    and reset_mid.chal_state == 1
    and reset_mid.chal_round == 1
    and reset_mid.lines == ["{\"a\":1}"]
    and update(lost, 1, "7").chal_state == 3
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":2,\"level\":1,\"round\":5,\"score\":99999,\"banked\":0,\"lives\":3,\"streak\":5,\"hint\":false,\"ok\":true,\"message\":\"x\",\"output\":[],\"saved_message\":\"\",\"saved_output\":[],\"saved_ok\":true}}") == init(0)
}

# Second pass 2: the seed rotates questions, so a memorised table does
# not replay; a seeded win still reaches grade S and round-trips.
expect {
    seeded = List.fold(["challenge", "answer 6", "5", "answer 29", "18", "answer 10"], init(1), |m, cmd| update(m, 1, cmd))
    seeded.chal_state == 2
    and seeded.chal_score == 1000
    and seeded.chal_seed == 1
    and Str.contains(seeded.message, "Grade S")
    and restore(snapshot(seeded)) == seeded
    and restore(snapshot(init(5))) == init(5)
}

# Second pass 2: hint is never dead in round 1 and never free; debt is
# repaid from the next correct answer and cleared by losing/next.
expect {
    on_credit = run(["challenge", "hint", "hint"])
    repaid = update(on_credit, 1, "answer 5")
    lost_in_debt = run(["challenge", "hint", "answer 1", "1", "answer 1"])
    on_credit.chal_debt == 30
    and on_credit.chal_score == 0
    and Str.contains(on_credit.message, "on credit")
    and repaid.chal_score == 70
    and repaid.chal_debt == 0
    and lost_in_debt.chal_state == 3
    and lost_in_debt.chal_debt == 30
    and update(lost_in_debt, 1, "next").chal_debt == 0
    and restore(snapshot(on_credit)) == on_credit
}

# Second pass 2: quit/challenge/reset preserve the reached level and
# advance the seed instead of dropping back to memorised level 1.
expect {
    won_one = run(["challenge", "answer 5", "6", "answer 5", "29", "answer 18"])
    won_two = List.fold(["next", "answer 7", "6", "answer 32", "21", "answer 11"], won_one, |m, cmd| update(m, 1, cmd))
    quit_two = update(won_two, 1, "quit")
    resumed = update(quit_two, 1, "challenge")
    reset_mid = run(["json {\"a\":1}", "challenge", "answer 1", "reset"])
    won_two.chal_state == 2
    and won_two.chal_level == 2
    and won_two.chal_score == 1250
    and quit_two.chal_banked == 2250
    and quit_two.chal_level == 2
    and resumed.chal_level == 2
    and resumed.chal_seed == 2
    and reset_mid.chal_seed == 1
    and reset_mid.chal_lives == 3
    and reset_mid.chal_score == 0
    and reset_mid.lines == ["{\"a\":1}"]
    and restore(snapshot(quit_two)) == quit_two
}

# Second pass 2: aliases, status, empty input and every declared button
# verbatim typed (capitalised) work in their state.
expect {
    aliased = run(["Play", "Clue", "Guess 5", "Status"])
    won = run(["challenge", "answer 5", "6", "answer 5", "29", "answer 18"])
    playing = run(["challenge"])
    aliased.chal_round == 2
    and aliased.chal_score == 70
    and aliased.ok
    and run(["challenge", "Exit"]).chal_state == 0
    and run([""]).ok
    and update(playing, 1, "").chal_state == 1
    and update(playing, 1, "Hint").chal_hint
    and update(playing, 1, "Reset").chal_seed == 1
    and update(playing, 1, "Status").ok
    and update(playing, 1, "Quit").chal_state == 0
    and update(playing, 1, "Help").ok
    and update(won, 1, "Next").chal_level == 2
    and update(won, 1, "Challenge").chal_level == 1
    and update(won, 1, "Reset").chal_banked == 1000
    and update(won, 1, "Status").ok
    and update(won, 1, "Quit").chal_banked == 1000
    and update(won, 1, "Help").ok
    and !run(["status please"]).ok
}

# Second pass 2: legacy challenge snapshots (no seed/debt, old footer)
# restore; forged views, unreachable scores and banked totals fail closed.
expect {
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":1,\"level\":1,\"round\":1,\"score\":0,\"banked\":0,\"lives\":3,\"streak\":0,\"hint\":false,\"ok\":true,\"message\":\"DANGER: challenge mode pauses document commands and leaves your document untouched; 3 wrong answers end the run and quit/off restores your view. Clear 5 rounds! HUD Goal: clear 5 rounds | Level 1 Round 1/5 | Score: 0 Banked: 0 | Lives: 3 | Streak: 0\",\"output\":[\"DANGER: challenge mode pauses document commands and leaves your document untouched; 3 wrong answers end the run and quit/off restores your view. Clear 5 rounds!\",\"Level 1 round 1/5 - JSON value count:\",\"{\\\"a\\\": [1, 2], \\\"b\\\": true}\",\"How many values does check count, containers included?\",\"Answer with answer <n> or just <n>. hint costs 30 points; quit/off restores your document but abandons this run score.\"],\"saved_message\":\"Enter json, toml or kdl and a one-line document, or add more lines with add. Then enter format, minify or check, convert with to json, to toml or to kdl, or pin/unpin. Enter challenge for the arcade counting game.\",\"saved_output\":[],\"saved_ok\":true}}")
    legacy.chal_state == 1
    and legacy.chal_seed == 0
    and legacy.chal_debt == 0
    and legacy.chal_level == 1
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":1,\"level\":1,\"round\":1,\"score\":0,\"banked\":0,\"lives\":3,\"streak\":0,\"hint\":false,\"ok\":true,\"message\":\"the answer is 5\",\"output\":[\"the answer is 5\"],\"saved_message\":\"Enter json, toml or kdl and a one-line document, or add more lines with add. Then enter format, minify or check, convert with to json, to toml or to kdl, or pin/unpin. Enter challenge for the arcade counting game.\",\"saved_output\":[],\"saved_ok\":true}}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":6,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":2,\"level\":1,\"round\":5,\"score\":1005,\"banked\":0,\"lives\":3,\"streak\":5,\"hint\":false,\"seed\":0,\"debt\":0,\"ok\":true,\"message\":\"Correct (+240 points, +150 lives bonus)! HUD Goal: clear 5 rounds | Level 1 Round 5/5 | Score: 1005 Banked: 0 | Lives: 3 | Streak: 5 Grade S.\",\"output\":[\"Correct (+240 points, +150 lives bonus)!\",\"You win! Final score 1005 (banked 0), grade S.\",\"Enter next for a harder run that banks your score, or quit/off to bank it and restore your document.\"],\"saved_message\":\"Enter json, toml or kdl and a one-line document, or add more lines with add. Then enter format, minify or check, convert with to json, to toml or to kdl, or pin/unpin. Enter challenge for the arcade counting game.\",\"saved_output\":[],\"saved_ok\":true}}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"data-schema-format\",\"rev\":1,\"pinned\":false,\"syntax\":\"json\",\"action\":\"\",\"lines\":[],\"chal\":{\"state\":0,\"level\":0,\"round\":0,\"score\":0,\"banked\":2000000,\"lives\":0,\"streak\":0,\"hint\":false,\"seed\":0,\"debt\":0,\"ok\":true,\"message\":\"Enter json, toml or kdl and a one-line document, or add more lines with add. Then enter format, minify or check, convert with to json, to toml or to kdl, or pin/unpin. Enter challenge for the arcade counting game.\",\"output\":[],\"saved_message\":\"\",\"saved_output\":[],\"saved_ok\":true}}") == init(0)
}

jq : Str -> Str
jq = |s| json_quote(s)

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"
