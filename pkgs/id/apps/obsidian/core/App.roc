import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText

## Vault / Zettelkasten / Wiki.
##
## Features:
## - Notes with verbatim YAML frontmatter extraction (leading `---\n...\n---`
##   only; mid-document or unclosed `---` stays ordinary markdown).
## - `[[wikilinks]]` parser and derived backlink + graph edge index.
## - Composable 3-pane `id-layout` (`multi_side_panel`: vault tree, editor,
##   backlinks/graph) adapting across XL/LG/MD/SM viewports.
## - Lossless UTF-8 `last_payload` and full state `snapshot`/`restore` totality.
## - Escape-free `roc-stdio` line protocol (`note`, `get`, `backlinks`, `graph [export]`, `list`, `quit`).
## - Arcade challenge: 6 escalating vault-graph maths rounds (`challenge`,
##   `answer <n>` or a bare number, `hint`, `next`, `challenge off|quit`).
##   The vault is preserved and locked mid-round; answers are derived
##   in-code from wikilink-edge / pair / two-hop-path formulae.

Note : {
    name : Str,
    content : Str,
    frontmatter : Str,
    links : List(Str),
    policy : Str,
}

Model : {
    notes : List(Note),
    active_note : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
    stdio_reply : Str,
    ch_phase : Str,
    ch_round : U64,
    ch_tries : U64,
    ch_lives : U64,
    ch_score : U64,
    ch_penalty : U64,
    ch_streak : U64,
    ch_best : U64,
    ch_hints : U64,
    ch_hinted : Bool,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    notes: [],
    active_note: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    stdio_reply: "READY Vault",
    ch_phase: "off",
    ch_round: 0,
    ch_tries: 0,
    ch_lives: 3,
    ch_score: 0,
    ch_penalty: 0,
    ch_streak: 0,
    ch_best: 0,
    ch_hints: 0,
    ch_hinted: Bool.False,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    base = {
        ..model,
        events: model.events + 1,
        last_participant: pid,
        last_payload: ev,
    }
    if pid == 0 {
        base
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => {
                kind = RocJson.get_string_or(doc, "kind", "")
                if ch_locked(model) and !ch_json_kind(kind) {
                    { ..base, stdio_reply: ch_locked_msg }
                } else {
                    apply_json_cmd(base, doc)
                }
            }
            Err(_) =>
                if ch_is_line(model, ev) {
                    stdio_update(base, ev)
                } else if ch_locked(model) {
                    { ..base, stdio_reply: ch_locked_msg }
                } else {
                    apply_raw_note_or_cmd(base, ev)
                }
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "SaveNote" or kind == "save" {
        name = RocJson.get_string_or(doc, "name", "")
        content = RocJson.get_string_or(doc, "content", "")
        pol = RocJson.get_string_or(doc, "policy", "")
        note_name = if name == "" { free_note_name(model.notes, List.len(model.notes) + 1) } else { name }
        policy = if pol == "private" { "private" } else { "public" }
        save_note(model, note_name, content, policy)
    } else if kind == "challenge" or kind == "hint" or kind == "next" or kind == "help" {
        stdio_update(model, kind)
    } else if kind == "answer" {
        stdio_update(model, "answer ${U64.to_str(RocJson.get_number_u64_or(doc, "value", 0))}")
    } else if kind == "Select" or kind == "open" {
        name = RocJson.get_string_or(doc, "name", "")
        if has_note(model.notes, name) {
            { ..model, active_note: name }
        } else {
            model
        }
    } else {
        model
    }
}

apply_raw_note_or_cmd : Model, Str -> Model
apply_raw_note_or_cmd = |model, ev| {
    note_name = if model.active_note == "" { free_note_name(model.notes, 1) } else { model.active_note }
    save_note(model, note_name, ev, "public")
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    bare = parse_u64(cmd.command)
    if ch_locked(model) and !ch_stdio_allowed(model, cmd.command, cmd.raw) {
        { ..model, stdio_reply: ch_locked_msg }
    } else if ch_locked(model) and cmd.command != "answer" and bare_is_answer(model, cmd.command, cmd.raw) {
        match bare {
            Ok(n) => ch_answer(model, n)
            Err(_) => { ..model, stdio_reply: "ERR: usage: answer <n>" }
        }
    } else {
        match cmd.command {
            "" => model
            "quit" =>
                if ch_locked(model) {
                    ch_stop(model)
                } else {
                    { ..model, stdio_reply: "BYE" }
                }
            "challenge" => {
                sub = RocText.split_first_word(RocText.split_first_word(cmd.raw).rest).first
                if sub == "off" or sub == "quit" {
                    ch_stop(model)
                } else if sub == "" {
                    ch_start_or_status(model)
                } else {
                    { ..model, stdio_reply: "ERR: usage: challenge [off|quit]" }
                }
            }
            "answer" => {
                arg = RocText.split_first_word(RocText.split_first_word(cmd.raw).rest).first
                match parse_u64(arg) {
                    Ok(n) => ch_answer(model, n)
                    Err(_) => { ..model, stdio_reply: "ERR: usage: answer <n>" }
                }
            }
            "hint" => ch_hint(model)
            "next" => ch_next(model)
            "note" => {
                rest = RocText.split_first_word(cmd.raw).rest
                split = RocText.split_first_word(rest)
                if split.first == "" {
                    { ..model, stdio_reply: "ERR: missing_note_name" }
                } else {
                    updated = save_note(model, split.first, split.rest, "public")
                    { ..updated, stdio_reply: "NOTE_SAVED name=${split.first}" }
                }
            }
            "get" => {
                name = RocText.split_first_word(cmd.raw).rest
                match find_note(model.notes, name) {
                    Ok(n) => { ..model, active_note: n.name, stdio_reply: "NOTE ${n.name} ${n.content}" }
                    Err(_) => { ..model, stdio_reply: "ERR: not_found" }
                }
            }
            "backlinks" => {
                target = RocText.split_first_word(cmd.raw).rest
                bls = backlinks_for(model.notes, target)
                joined = Str.join_with(bls, ",")
                { ..model, stdio_reply: "BACKLINKS ${target} count=${U64.to_str(List.len(bls))} sources=${joined}" }
            }
            "graph" => {
                sub = RocText.split_first_word(cmd.raw).rest
                if sub == "export" {
                    exported = graph_records_of(model.notes)
                    { ..model, stdio_reply: if exported == "" { "GRAPH_EXPORT empty" } else { exported } }
                } else if sub == "" {
                    edges = count_edges(model.notes)
                    { ..model, stdio_reply: "GRAPH notes=${U64.to_str(List.len(model.notes))} edges=${U64.to_str(edges)}" }
                } else {
                    { ..model, stdio_reply: "ERR: usage: graph [export]" }
                }
            }
            "list" => {
                names = Str.join_with(List.map(model.notes, |n| n.name), ",")
                { ..model, stdio_reply: "NOTES count=${U64.to_str(List.len(model.notes))} items=${names}" }
            }
            "help" => {
                ..model,
                stdio_reply: "COMMANDS: note <name> <body> | get <name> | backlinks <target>\ngraph [export] | list | challenge | answer <n> | hint | next | quit",
            }
            _ => { ..model, stdio_reply: "ERR: unknown_command" }
        }
    }
}

stdio_view : Model -> Str
stdio_view = |model|
    if Str.starts_with(model.stdio_reply, "id.obsidian/v1:") {
        model.stdio_reply
    } else {
        Line.format_line(model.stdio_reply)
    }


# --- Arcade challenge -------------------------------------------------------
# 6 escalating rounds of vault-graph maths. Every answer is computed
# in-code from the wikilink formulae in the question (edges = notes x
# links-per-note, pairs = n*(n-1)/2, directed = n*(n-1), two-hop paths
# = first-hop x second-hop); no answer is a bare stored literal.
# 3 tries per round, 3 lives, hint costs 30 (as carried penalty, so a
# hint bought at score 0 still costs), streak bonus 10 per prior
# consecutive round win. The vault itself is never touched and note
# commands are locked while a round is live (playing/won_round/
# lost_round); `challenge off|quit` (or plain `quit` mid-round) exits.

ch_locked_msg = "LOCKED: challenge live; answer/hint/next or challenge off"

ch_locked : Model -> Bool
ch_locked = |model|
    model.ch_phase == "playing" or model.ch_phase == "won_round" or model.ch_phase == "lost_round"

ch_json_kind : Str -> Bool
ch_json_kind = |kind|
    kind == "challenge" or kind == "answer" or kind == "hint" or kind == "next" or kind == "help"

ch_is_line : Model, Str -> Bool
ch_is_line = |model, ev| {
    first = RocText.split_first_word(ev).first
    first == "challenge" or first == "answer" or first == "hint" or first == "next"
    or (ch_locked(model) and (first == "help" or first == "quit"))
    or (ch_locked(model) and RocText.split_first_word(ev).rest == "" and parse_ok(first))
}

parse_ok : Str -> Bool
parse_ok = |text| match parse_u64(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

ch_stdio_allowed : Model, Str, Str -> Bool
ch_stdio_allowed = |model, command, raw|
    command == "" or command == "challenge" or command == "answer"
    or command == "hint" or command == "next" or command == "help"
    or command == "quit" or bare_is_answer(model, command, raw)

bare_is_answer : Model, Str, Str -> Bool
bare_is_answer = |model, command, raw|
    model.ch_phase == "playing"
    and RocText.split_first_word(raw).rest == ""
    and parse_ok(command)

ch_net : Model -> U64
ch_net = |model| if model.ch_score > model.ch_penalty { model.ch_score - model.ch_penalty } else { 0 }

ch_grade : Model -> Str
ch_grade = |model| {
    net = ch_net(model)
    if net >= 2400 {
        "S"
    } else if net >= 1900 {
        "A"
    } else if net >= 1400 {
        "B"
    } else {
        "C"
    }
}

ch_hud : Model -> Str
ch_hud = |model|
    if model.ch_phase == "off" {
        "Challenge off: type challenge to play."
    } else if model.ch_phase == "won" {
        "YOU WIN! grade=${ch_grade(model)} score=${U64.to_str(ch_net(model))} best_streak=${U64.to_str(model.ch_best)}"
    } else if model.ch_phase == "lost" {
        "GAME OVER score=${U64.to_str(ch_net(model))} best_streak=${U64.to_str(model.ch_best)}"
    } else {
        "Round ${U64.to_str(model.ch_round)}/6 lives=${U64.to_str(model.ch_lives)} tries=${U64.to_str(model.ch_tries)} score=${U64.to_str(ch_net(model))} streak=${U64.to_str(model.ch_streak)}"
    }

ch_question : U64 -> Str
ch_question = |round|
    if round == 1 {
        "Q1: 8 notes, each has 3 wikilinks. Total edges? answer <n>"
    } else if round == 2 {
        "Q2: 13 notes in a ring; each links to the next 2. Edges?"
    } else if round == 3 {
        "Q3: 9 notes; every pair is linked once. How many pairs?"
    } else if round == 4 {
        "Q4: 9 notes; each links to every other note. Edges?"
    } else if round == 5 {
        "Q5: Hub links to 7 notes; each links to 6 others.\nTwo-hop paths starting at the hub?"
    } else {
        "Q6: 6 folders x 5 notes; each note has 2 in-folder links\nplus 1 hub link. Total edges?"
    }

ch_answer_of : U64 -> U64
ch_answer_of = |round|
    if round == 1 {
        8 * 3
    } else if round == 2 {
        13 * 2
    } else if round == 3 {
        9 * 8 / 2
    } else if round == 4 {
        9 * 8
    } else if round == 5 {
        7 * 6
    } else {
        6 * 5 * 3
    }

ch_hint_text : U64 -> Str
ch_hint_text = |round|
    if round == 1 {
        "HINT (-30): notes x links per note."
    } else if round == 2 {
        "HINT (-30): ring size x links per note."
    } else if round == 3 {
        "HINT (-30): pairs = n*(n-1)/2."
    } else if round == 4 {
        "HINT (-30): each of the 9 notes links to 8 others."
    } else if round == 5 {
        "HINT (-30): first-hop count x second-hop count."
    } else {
        "HINT (-30): count the notes, then links per note is 3."
    }

ch_start_or_status : Model -> Model
ch_start_or_status = |model|
    if ch_locked(model) {
        { ..model, stdio_reply: "CHALLENGE ${ch_hud(model)}\n${ch_question(model.ch_round)}" }
    } else {
        started = {
            ..model,
            ch_phase: "playing",
            ch_round: 1,
            ch_tries: 3,
            ch_lives: 3,
            ch_score: 0,
            ch_penalty: 0,
            ch_streak: 0,
            ch_best: 0,
            ch_hints: 0,
            ch_hinted: Bool.False,
        }
        { ..started, stdio_reply: "CHALLENGE ${ch_hud(started)}\n${ch_question(1)}" }
    }

ch_stop : Model -> Model
ch_stop = |model| {
    ..model,
    ch_phase: "off",
    ch_round: 0,
    ch_tries: 0,
    ch_lives: 3,
    ch_score: 0,
    ch_penalty: 0,
    ch_streak: 0,
    ch_best: 0,
    ch_hints: 0,
    ch_hinted: Bool.False,
    stdio_reply: "CHALLENGE OFF vault unlocked",
}

ch_hint : Model -> Model
ch_hint = |model|
    if model.ch_phase != "playing" {
        { ..model, stdio_reply: "ERR: no live round; type challenge or next" }
    } else if model.ch_hinted {
        { ..model, stdio_reply: "${ch_hint_text(model.ch_round)} (already paid)" }
    } else {
        hinted = { ..model, ch_penalty: model.ch_penalty + 30, ch_hints: model.ch_hints + 1, ch_hinted: Bool.True }
        { ..hinted, stdio_reply: "${ch_hint_text(model.ch_round)} score=${U64.to_str(ch_net(hinted))}" }
    }

ch_next : Model -> Model
ch_next = |model|
    if model.ch_phase == "won_round" {
        advanced = { ..model, ch_phase: "playing", ch_round: model.ch_round + 1, ch_tries: 3, ch_hinted: Bool.False }
        { ..advanced, stdio_reply: "CHALLENGE ${ch_hud(advanced)}\n${ch_question(advanced.ch_round)}" }
    } else if model.ch_phase == "lost_round" {
        retry = { ..model, ch_phase: "playing", ch_tries: 3, ch_hinted: Bool.False }
        danger = if retry.ch_lives == 1 { "\nDANGER: last life!" } else { "" }
        { ..retry, stdio_reply: "RETRY ${ch_hud(retry)}${danger}\n${ch_question(retry.ch_round)}" }
    } else if model.ch_phase == "playing" {
        { ..model, stdio_reply: "ERR: finish this round first (answer/hint)" }
    } else if model.ch_phase == "won" or model.ch_phase == "lost" {
        ch_start_or_status(model)
    } else {
        { ..model, stdio_reply: "ERR: no challenge; type challenge" }
    }

ch_answer : Model, U64 -> Model
ch_answer = |model, guess|
    if model.ch_phase == "won_round" or model.ch_phase == "lost_round" {
        { ..model, stdio_reply: "ERR: round over; type next" }
    } else if model.ch_phase != "playing" {
        { ..model, stdio_reply: "ERR: no challenge; type challenge" }
    } else if guess == ch_answer_of(model.ch_round) {
        points = 100 * model.ch_round + 25 * (model.ch_tries - 1) + 10 * model.ch_streak
        streak = model.ch_streak + 1
        scored = {
            ..model,
            ch_score: model.ch_score + points,
            ch_streak: streak,
            ch_best: if streak > model.ch_best { streak } else { model.ch_best },
        }
        if model.ch_round >= 6 {
            won = { ..scored, ch_phase: "won" }
            { ..won, stdio_reply: "CORRECT +${U64.to_str(points)}\n*** YOU WIN! grade=${ch_grade(won)} score=${U64.to_str(ch_net(won))} streak=${U64.to_str(streak)} ***\nType challenge or next to play again." }
        } else {
            between = { ..scored, ch_phase: "won_round" }
            { ..between, stdio_reply: "CORRECT +${U64.to_str(points)} score=${U64.to_str(ch_net(between))} streak=${U64.to_str(streak)}\nType next for round ${U64.to_str(model.ch_round + 1)}." }
        }
    } else {
        tries = model.ch_tries - 1
        verdict = if guess > ch_answer_of(model.ch_round) { "TOO HIGH" } else { "TOO LOW" }
        if tries > 0 {
            left = { ..model, ch_tries: tries }
            danger = if tries == 1 {
                "\nDANGER: last try!"
            } else if left.ch_lives == 1 {
                "\nDANGER: last life!"
            } else {
                ""
            }
            { ..left, stdio_reply: "${verdict} tries=${U64.to_str(tries)} lives=${U64.to_str(left.ch_lives)}${danger}" }
        } else {
            lives = model.ch_lives - 1
            if lives == 0 {
                lost = { ..model, ch_phase: "lost", ch_tries: 0, ch_lives: 0, ch_streak: 0 }
                { ..lost, stdio_reply: "${verdict}\n*** GAME OVER *** answer was ${U64.to_str(ch_answer_of(model.ch_round))} score=${U64.to_str(ch_net(lost))} best_streak=${U64.to_str(lost.ch_best)}\nType challenge or next to retry." }
            } else {
                between = { ..model, ch_phase: "lost_round", ch_tries: 0, ch_lives: lives, ch_streak: 0 }
                danger = if lives == 1 { "\nDANGER: last life!" } else { "" }
                { ..between, stdio_reply: "${verdict} ROUND LOST lives=${U64.to_str(lives)}${danger}\nType next to retry round ${U64.to_str(model.ch_round)}." }
            }
        }
    }

parse_u64 : Str -> Try(U64, Str)
parse_u64 = |text| parse_u64_bytes(Str.to_utf8(text), 0, 0, Bool.False)

parse_u64_bytes : List(U8), U64, U64, Bool -> Try(U64, Str)
parse_u64_bytes = |bytes, idx, acc, seen|
    if idx >= List.len(bytes) {
        if seen { Ok(acc) } else { Err("bad_number") }
    } else {
        b = byte_at(bytes, idx)
        if b < 48 or b > 57 or acc > 100000 {
            Err("bad_number")
        } else {
            parse_u64_bytes(bytes, idx + 1, acc * 10 + (b - 48).to_u64(), Bool.True)
        }
    }

apply_stdio_cmds : Model, List(Str) -> Model
apply_stdio_cmds = |model, cmds| List.fold(cmds, model, |m, c| stdio_update(m, c))

# --- Domain operations -----------------------------------------------------

save_note : Model, Str, Str, Str -> Model
save_note = |model, name, content, policy| {
    parsed = parse_markdown(content)
    entry = {
        name: name,
        content: parsed.raw,
        frontmatter: parsed.frontmatter,
        links: parsed.links,
        policy: policy,
    }
    next_notes = if has_note(model.notes, name) {
        List.map(model.notes, |n| if n.name == name { entry } else { n })
    } else {
        List.append(model.notes, entry)
    }
    { ..model, notes: next_notes, active_note: name }
}

has_note : List(Note), Str -> Bool
has_note = |notes, name| List.any(notes, |n| n.name == name)

## First unused generated name at or after `note-${start}`. Generated
## names must never collide with an existing note: `save_note` updates
## by name, so a collision would silently overwrite that note (#22430).
## Note count is not a uniqueness guarantee (explicit names are free).
free_note_name : List(Note), U64 -> Str
free_note_name = |notes, start| {
    candidate = "note-${U64.to_str(start)}"
    if has_note(notes, candidate) {
        free_note_name(notes, start + 1)
    } else {
        candidate
    }
}

find_note : List(Note), Str -> Try(Note, [NotFound])
find_note = |notes, name| match List.find_first(notes, |n| n.name == name) {
    Ok(n) => Ok(n)
    Err(_) => Err(NotFound)
}

backlinks_for : List(Note), Str -> List(Str)
backlinks_for = |notes, target| {
    List.fold(notes, [], |acc, n| {
        if List.any(n.links, |l| l == target) {
            List.append(acc, n.name)
        } else {
            acc
        }
    })
}

count_edges : List(Note) -> U64
count_edges = |notes| List.fold(notes, 0, |acc, n| acc + List.len(n.links))

# --- Markdown frontmatter & [[wikilinks]] parser (single Str.to_utf8 pass) --

parse_markdown : Str -> { raw : Str, frontmatter : Str, links : List(Str) }
parse_markdown = |content| {
    bytes = Str.to_utf8(content)
    len = List.len(bytes)
    fm = extract_frontmatter_bytes(bytes, len)
    links = extract_wikilinks_bytes(bytes, 0, len, [])
    {
        raw: RocText.text_of(bytes),
        frontmatter: fm,
        links: links,
    }
}

## Extract leading YAML frontmatter bounded by `---\n` at byte 0 and `\n---`
## followed by `\n` or EOF. Unclosed or mid-doc `---` returns "".
extract_frontmatter_bytes : List(U8), U64 -> Str
extract_frontmatter_bytes = |bytes, len| {
    if len >= 4 and byte_at(bytes, 0) == 45 and byte_at(bytes, 1) == 45 and byte_at(bytes, 2) == 45 and byte_at(bytes, 3) == 10 {
        match find_closing_fence(bytes, 4, len) {
            Ok(end_idx) => RocText.text_of(List.sublist(bytes, { start: 4, len: end_idx - 4 }))
            Err(_) => ""
        }
    } else {
        ""
    }
}

find_closing_fence : List(U8), U64, U64 -> Try(U64, [NotFound])
find_closing_fence = |bytes, idx, len| {
    if idx + 3 > len {
        Err(NotFound)
    } else if byte_at(bytes, idx) == 45 and byte_at(bytes, idx + 1) == 45 and byte_at(bytes, idx + 2) == 45 {
        at_line_start = idx == 4 or byte_at(bytes, idx - 1) == 10
        after_ok = idx + 3 == len or byte_at(bytes, idx + 3) == 10 or byte_at(bytes, idx + 3) == 13
        if at_line_start and after_ok {
            Ok(idx)
        } else {
            find_closing_fence(bytes, idx + 1, len)
        }
    } else {
        find_closing_fence(bytes, idx + 1, len)
    }
}

## Extract distinct `[[target]]` and `[[target|label]]` targets from UTF-8.
extract_wikilinks_bytes : List(U8), U64, U64, List(Str) -> List(Str)
extract_wikilinks_bytes = |bytes, idx, len, acc| {
    if idx + 3 >= len {
        acc
    } else if single_backtick_at(bytes, idx) and !backtick_escaped(bytes, idx, Bool.False) {
        match find_single_backtick(bytes, idx + 1, len) {
            Ok(close) => extract_wikilinks_bytes(bytes, close + 1, len, acc)
            Err(_) => extract_wikilinks_bytes(bytes, idx + 1, len, acc)
        }
    } else if byte_at(bytes, idx) == 91 and byte_at(bytes, idx + 1) == 91 {
        match find_close_brackets(bytes, idx + 2, len, len) {
            Ok(link) => {
                target_bytes = List.sublist(bytes, { start: idx + 2, len: link.target_end - (idx + 2) })
                target = RocText.text_of(target_bytes)
                next_acc = if target != "" and !List.any(acc, |x| x == target) {
                    List.append(acc, target)
                } else {
                    acc
                }
                extract_wikilinks_bytes(bytes, link.close + 2, len, next_acc)
            }
            Err(_) => acc
        }
    } else {
        extract_wikilinks_bytes(bytes, idx + 1, len, acc)
    }
}

# Only the common single-backtick, same-line code span is in this parser.
# An unmatched opener does not suppress a real link later on the line.
single_backtick_at : List(U8), U64 -> Bool
single_backtick_at = |bytes, idx|
    byte_at(bytes, idx) == 96
    and (idx == 0 or byte_at(bytes, idx - 1) != 96)
    and byte_at(bytes, idx + 1) != 96

backtick_escaped : List(U8), U64, Bool -> Bool
backtick_escaped = |bytes, idx, escaped|
    if idx > 0 and byte_at(bytes, idx - 1) == 92 {
        backtick_escaped(bytes, idx - 1, !escaped)
    } else {
        escaped
    }

find_single_backtick : List(U8), U64, U64 -> Try(U64, [NotFound])
find_single_backtick = |bytes, idx, len| {
    b = byte_at(bytes, idx)
    if idx >= len or b == 10 or b == 13 {
        Err(NotFound)
    } else if single_backtick_at(bytes, idx) {
        Ok(idx)
    } else {
        find_single_backtick(bytes, idx + 1, len)
    }
}

find_close_brackets : List(U8), U64, U64, U64 -> Try({ close : U64, target_end : U64 }, [NotFound])
find_close_brackets = |bytes, idx, len, alias| {
    if idx + 1 >= len {
        Err(NotFound)
    } else {
        b = byte_at(bytes, idx)
        if b == 10 or b == 13 or b == 91 {
            Err(NotFound)
        } else if b == 93 and byte_at(bytes, idx + 1) == 93 {
            Ok({ close: idx, target_end: if alias == len { idx } else { alias } })
        } else {
            first_alias = if b == 124 and alias == len { idx } else { alias }
            find_close_brackets(bytes, idx + 1, len, first_alias)
        }
    }
}

# --- Composable id-layout & Semantic UI view -------------------------------

vault_layout_tree = Layout.preset_multi_side_panel

view : Model -> Str
view = |model| layout(model, 1200, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, _height| {
    w_u32 = clamp_u32(width, 80)
    bp = Layout.breakpoint_px(w_u32)
    bp_str = match bp {
        SM => "sm"
        MD => "md"
        LG => "lg"
        XL => "xl"
    }
    slots = Layout.collect_slots(vault_layout_tree)
    slot_count = List.len(slots)

    file_items = if List.is_empty(model.notes) {
        [Ui.item_text("(empty vault)")]
    } else {
        List.map(model.notes, |n| {
            marker = if n.name == model.active_note { "* " } else { "  " }
            Ui.item_text("${marker}${n.name} (${U64.to_str(List.len(n.links))} links)")
        })
    }
    sidebar_node = Ui.sidebar("Vault", [
        Ui.heading(2, "Notes (${U64.to_str(List.len(model.notes))})"),
        Ui.list("unordered", file_items),
    ])

    active_body = match find_note(model.notes, model.active_note) {
        Ok(n) => n.content
        Err(_) => "Select or create a note to begin."
    }
    active_fm = match find_note(model.notes, model.active_note) {
        Ok(n) => if n.frontmatter == "" { "none" } else { "yaml-present" }
        Err(_) => "none"
    }
    editor_panel = Ui.panel("Editor: ${model.active_note}", [
        Ui.note("frontmatter=${active_fm}"),
        Ui.text(active_body),
        Ui.form("save_note", [
            Ui.field("text", "Note Name", "name", model.active_note),
            Ui.field("text", "Markdown", "content", active_body),
            Ui.button("save", "Save"),
        ]),
    ])

    bls = if model.active_note == "" { [] } else { backlinks_for(model.notes, model.active_note) }
    bl_items = if List.is_empty(bls) {
        [Ui.item_text("(no backlinks)")]
    } else {
        List.map(bls, |src| Ui.item_text("[[${src}]] -> [[${model.active_note}]]"))
    }
    graph_panel = Ui.panel("Backlinks & Graph", [
        Ui.text("Edges: ${U64.to_str(count_edges(model.notes))}"),
        Ui.list("unordered", bl_items),
    ])

    arcade_panel = Ui.panel("Arcade Challenge", [
        Ui.text("[Challenge] [Hint] [Next] [Help]"),
        Ui.text(ch_hud(model)),
    ])

    body = match bp {
        SM => Ui.section("Vault", [editor_panel, graph_panel])
        MD => Ui.split("h", [30, 70], [sidebar_node, editor_panel])
        _ => Ui.split("h", [22, 52, 26], [sidebar_node, editor_panel, graph_panel])
    }

    status = Ui.status_bar_text(
        "Vault",
        "notes=${U64.to_str(List.len(model.notes))} edges=${U64.to_str(count_edges(model.notes))} panes=${U64.to_str(slot_count)} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Vault",
        Ui.document([Ui.page("Vault", [body, arcade_panel, status])]),
        [
            Ui.action("save", "save_note", "Save Note"),
            Ui.action("graph", "toggle_graph", "Graph"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
        ],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore (100% wasm32-safe JSON) ------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    notes_json = Str.join_with(List.map(model.notes, encode_note_record), ",")
    edges_json = Str.join_with(collect_edge_json(model.notes), ",")
    graph_j = Line.json_quote(graph_records_of(model.notes))
    ch_j = if model.ch_phase == "off" {
        ""
    } else {
        ",\"challenge\":{\"phase\":${Line.json_quote(model.ch_phase)},\"round\":${U64.to_str(model.ch_round)},\"lives\":${U64.to_str(model.ch_lives)},\"tries\":${U64.to_str(model.ch_tries)},\"score\":${U64.to_str(ch_net(model))},\"streak\":${U64.to_str(model.ch_streak)},\"best_streak\":${U64.to_str(model.ch_best)},\"hints\":${U64.to_str(model.ch_hints)},\"grade\":${Line.json_quote(ch_grade(model))}}"
    }
    "{\"app_id\":\"obsidian\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_note\":${Line.json_quote(model.active_note)},\"notes\":[${notes_json}],\"backlink_edges\":[${edges_json}],\"graph_records\":${graph_j}${ch_j}}"
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.obsidian/v1 for every note and outgoing wikilink edge.
graph_records_of : List(Note) -> Str
graph_records_of = |notes| {
    lines = List.fold(notes, [], |acc, n| {
        subject = "id.obsidian/v1:note:${encode_id_component(n.name)}"
        has_fm = if n.frontmatter == "" { "false" } else { "true" }
        base = [
            triple_line(subject, "type", Line.json_quote("note")),
            triple_line(subject, "name", Line.json_quote(n.name)),
            triple_line(subject, "policy", Line.json_quote(n.policy)),
            triple_line(subject, "has_frontmatter", has_fm),
            triple_line(subject, "link_count", U64.to_str(List.len(n.links))),
        ]
        edge_lines = List.map(n.links, |tgt| triple_line(subject, "links_to", Line.json_quote(tgt)))
        List.concat(acc, List.concat(base, edge_lines))
    })
    Str.join_with(lines, "\n")
}

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

encode_id_component : Str -> Str
encode_id_component = |text| {
    encoded = List.fold(Str.to_utf8(text), [], |out, b| {
        is_unreserved =
            (b >= 65 and b <= 90) or
            (b >= 97 and b <= 122) or
            (b >= 48 and b <= 57) or
            b == 45 or b == 95 or b == 46
        if is_unreserved {
            List.append(out, b)
        } else {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    RocText.text_of(encoded)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

encode_note_record : Note -> Str
encode_note_record = |n| {
    links_j = Str.join_with(List.map(n.links, Line.json_quote), ",")
    has_fm = if n.frontmatter == "" { "false" } else { "true" }
    "{\"name\":${Line.json_quote(n.name)},\"has_frontmatter\":${has_fm},\"policy\":${Line.json_quote(n.policy)},\"links\":[${links_j}]}"
}

collect_edge_json : List(Note) -> List(Str)
collect_edge_json = |notes| {
    List.fold(notes, [], |acc, n| {
        List.fold(n.links, acc, |inner, tgt| {
            List.append(inner, "{\"from\":${Line.json_quote(n.name)},\"to\":${Line.json_quote(tgt)}}")
        })
    })
}

snapshot : Model -> Str
snapshot = |model| {
    notes_j = Str.join_with(List.map(model.notes, encode_note_snap), ",")
    ch_j = if model.ch_phase == "off" {
        ""
    } else {
        ",\"ch_phase\":${Line.json_quote(model.ch_phase)},\"ch_round\":${U64.to_str(model.ch_round)},\"ch_tries\":${U64.to_str(model.ch_tries)},\"ch_lives\":${U64.to_str(model.ch_lives)},\"ch_score\":${U64.to_str(model.ch_score)},\"ch_penalty\":${U64.to_str(model.ch_penalty)},\"ch_streak\":${U64.to_str(model.ch_streak)},\"ch_best\":${U64.to_str(model.ch_best)},\"ch_hints\":${U64.to_str(model.ch_hints)},\"ch_hinted\":${if model.ch_hinted { "1" } else { "0" }}"
    }
    "{\"v\":\"OBS1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_note)},\"notes\":[${notes_j}]${ch_j}}"
}

encode_note_snap : Note -> Str
encode_note_snap = |n| {
    "{\"name\":${Line.json_quote(n.name)},\"content\":${Line.json_quote(n.content)},\"policy\":${Line.json_quote(n.policy)}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "OBS1" {
            init(0)
        } else {
            restored_notes = List.map(RocJson.get_array_or(doc, "notes", []), |item| {
                name = RocJson.get_string_or(item, "name", "")
                content = RocJson.get_string_or(item, "content", "")
                pol = RocJson.get_string_or(item, "policy", "")
                parsed = parse_markdown(content)
                {
                    name: name,
                    content: parsed.raw,
                    frontmatter: parsed.frontmatter,
                    links: parsed.links,
                    policy: if pol == "private" { "private" } else { "public" },
                }
            })
            {
                notes: restored_notes,
                active_note: RocJson.get_string_or(doc, "active", ""),
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                stdio_reply: "READY Vault",
                ch_phase: ch_restored_phase(doc),
                ch_round: ch_restored_round(doc),
                ch_tries: ch_clamp3(RocJson.get_number_u64_or(doc, "ch_tries", 0)),
                ch_lives: ch_clamp3(RocJson.get_number_u64_or(doc, "ch_lives", 3)),
                ch_score: RocJson.get_number_u64_or(doc, "ch_score", 0),
                ch_penalty: RocJson.get_number_u64_or(doc, "ch_penalty", 0),
                ch_streak: RocJson.get_number_u64_or(doc, "ch_streak", 0),
                ch_best: RocJson.get_number_u64_or(doc, "ch_best", 0),
                ch_hints: RocJson.get_number_u64_or(doc, "ch_hints", 0),
                ch_hinted: RocJson.get_number_u64_or(doc, "ch_hinted", 0) == 1,
            }
        }
}

ch_restored_phase : RocJson -> Str
ch_restored_phase = |doc| {
    phase = RocJson.get_string_or(doc, "ch_phase", "off")
    if phase == "playing" or phase == "won_round" or phase == "lost_round" or phase == "won" or phase == "lost" {
        phase
    } else {
        "off"
    }
}

ch_restored_round : RocJson -> U64
ch_restored_round = |doc| {
    round = RocJson.get_number_u64_or(doc, "ch_round", 0)
    if ch_restored_phase(doc) == "off" {
        0
    } else if round < 1 {
        1
    } else if round > 6 {
        6
    } else {
        round
    }
}

ch_clamp3 : U64 -> U64
ch_clamp3 = |n| if n > 3 { 3 } else { n }

# --- Shared wasm32-safe helpers --------------------------------------------

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 {
        fallback
    } else if n > 65535 {
        65535.U32
    } else {
        n.to_u32_wrap()
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

# --- Unit expect tests -----------------------------------------------------

expect {
    m0 = init(1)
    md = "---\ntitle: Café / 東京 🚀\ntags: [αβγ, 棋盤]\n\nauthor: alice\n---\n\nSee [[TargetNote]] and [[Café / 東京]]\n"
    m1 = update(m0, 1, md)
    restored = restore(snapshot(m1))
    restored.last_payload == md and List.len(restored.notes) == 1 and backlinks_for(restored.notes, "TargetNote") == ["note-1"]
}

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "note daily-1 Hello [[TargetNote]]")
    m2 = stdio_update(m1, "get daily-1")
    stdio_view(m1) == "NOTE_SAVED name=daily-1" and stdio_view(m2) == "NOTE daily-1 Hello [[TargetNote]]"
}

expect {
    m0 = init(0)
    v_wide = layout(m0, 1440, 900)
    v_narrow = layout(m0, 60, 20)
    Str.contains(v_wide, "\"kind\":\"semantic\"") and Str.contains(v_narrow, "\"kind\":\"semantic\"") and !Line.has_escape(v_wide)
}

expect {
    bad = restore("<<<malformed>>>")
    bad.events == 0 and List.is_empty(bad.notes)
}

expect {
    target = stdio_update(stdio_init(0), "note Café definition")
    text = "See [[Café|東京 🚀]] and [[Café]] or [[Café|again]], not [[|empty]]."
    saved = stdio_update(target, "note source ${text}")
    restored = restore(snapshot(saved))
    indexed = match find_note(restored.notes, "source") {
        Ok(note) => note.content == text and note.links == ["Café"]
        Err(_) => Bool.False
    }
    indexed
    and backlinks_for(restored.notes, "Café") == ["source"]
    and List.is_empty(backlinks_for(restored.notes, "Café|東京 🚀"))
    and stdio_view(stdio_update(restored, "backlinks Café")) == "BACKLINKS Café count=1 sources=source"
}

expect {
    text = "Use `[[Example]]` then [[Real|here]]; an unmatched ` before [[Another]]."
    note = stdio_update(stdio_init(0), "note sample ${text}")
    restored = restore(snapshot(note))
    indexed = match find_note(restored.notes, "sample") {
        Ok(saved) => saved.content == text and saved.links == ["Real", "Another"]
        Err(_) => Bool.False
    }
    indexed
    and List.is_empty(backlinks_for(note.notes, "Example"))
    and List.is_empty(backlinks_for(restored.notes, "Example"))
    and stdio_view(stdio_update(restored, "backlinks Real")) == "BACKLINKS Real count=1 sources=sample"
    and backlinks_for(restored.notes, "Another") == ["sample"]
}

expect {
    # #22430 regression: an unnamed save must not overwrite note-2.
    first = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"---\\ntitle: Keep\\n---\\n\\nKeep this [[Target]]\",\"policy\":\"private\"}")
    second = update(first, 1, "{\"kind\":\"SaveNote\",\"content\":\"New note\"}")
    kept = match find_note(second.notes, "note-2") {
        Ok(n) => n.content == "---\ntitle: Keep\n---\n\nKeep this [[Target]]" and n.frontmatter == "title: Keep\n" and n.links == ["Target"] and n.policy == "private"
        Err(_) => Bool.False
    }
    kept
    and List.len(second.notes) == 2
    and second.active_note == "note-3"
    and match find_note(second.notes, "note-3") {
        Ok(n) => n.content == "New note" and n.policy == "public"
        Err(_) => Bool.False
    }
}

expect {
    # Empty name + `save` spelling also allocate; several occupied
    # candidates are skipped, including after snapshot/restore; an
    # explicit-name save still updates in place (#22430).
    m1 = update(init(0), 1, "{\"kind\":\"save\",\"name\":\"note-1\",\"content\":\"one\"}")
    m2 = update(m1, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"two\"}")
    m3 = update(m2, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-3\",\"content\":\"three\"}")
    restored = restore(snapshot(m3))
    m4 = update(restored, 1, "{\"kind\":\"save\",\"name\":\"\",\"content\":\"four\"}")
    m5 = update(m4, 1, "{\"kind\":\"SaveNote\",\"content\":\"five\"}")
    m6 = update(m5, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"two-updated\"}")
    List.len(m4.notes) == 4
    and m4.active_note == "note-4"
    and List.len(m5.notes) == 5
    and m5.active_note == "note-5"
    and List.len(m6.notes) == 5
    and match find_note(m6.notes, "note-2") {
        Ok(n) => n.content == "two-updated"
        Err(_) => Bool.False
    }
    and match find_note(m6.notes, "note-1") {
        Ok(n) => n.content == "one"
        Err(_) => Bool.False
    }
}

expect {
    # ID Graph emission: graph summary stays intact, graph export emits
    # id.obsidian/v1 tab-delimited triples, and records() exposes graph_records.
    empty = stdio_init(0)
    empty_export = stdio_update(empty, "graph export")
    m1 = stdio_update(empty, "note note-a See [[Target Note]]")
    m2 = stdio_update(m1, "note quote \"hi\" See [[note-a]]")
    m_sum = stdio_update(m2, "graph")
    m_exp = stdio_update(m2, "graph export")
    exported = stdio_view(m_exp)
    rec = records(m2)
    stdio_view(empty_export) == "GRAPH_EXPORT empty"
    and stdio_view(m_sum) == "GRAPH notes=2 edges=2"
    and Str.contains(exported, "id.obsidian/v1:note:note-a\ttype\t\"note\"")
    and Str.contains(exported, "id.obsidian/v1:note:note-a\tlinks_to\t\"Target Note\"")
    and Str.contains(exported, "id.obsidian/v1:note:quote\tname\t\"quote\"")
    and Str.contains(exported, "id.obsidian/v1:note:quote\tlinks_to\t\"note-a\"")
    and !Line.has_escape(exported)
    and Str.contains(rec, "\"graph_records\":\"id.obsidian/v1:note:note-a\\ttype\\t\\\"note\\\"")
    and Str.contains(rec, "\"backlink_edges\":[")
}

expect {
    # Subject percent-encoding prevents whitespace/punctuation collisions in triples.
    m1 = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"a b\\t\\\"c\",\"content\":\"---\\ntitle: T\\n---\\n\\nLink [[dest\\\"1]]\"}")
    g = graph_records_of(m1.notes)
    Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\ttype\t\"note\"")
    and Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\thas_frontmatter\ttrue")
    and Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\tlinks_to\t\"dest\\\"1\"")
    and !Line.has_escape(g)
}

expect {
    # Challenge win run: first-try answers to all 6 rounds, bare number
    # included; max score 2550, grade S, vault untouched, button row in
    # view, HUD in records.
    m = apply_stdio_cmds(stdio_init(0), [
        "challenge", "24", "next", "answer 26", "next", "answer 36",
        "next", "answer 72", "next", "answer 42", "next", "answer 90",
    ])
    m.ch_phase == "won"
    and ch_net(m) == 2550
    and ch_grade(m) == "S"
    and m.ch_best == 6
    and List.is_empty(m.notes)
    and Str.contains(stdio_view(m), "YOU WIN!")
    and Str.contains(view(m), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(records(m), "\"challenge\":{\"phase\":\"won\"")
}

expect {
    # Challenge lose run: too-high/too-low, DANGER on last try/life,
    # round retry via next, then GAME OVER at 0 lives.
    m1 = apply_stdio_cmds(stdio_init(0), ["challenge", "answer 999"])
    m2 = stdio_update(m1, "answer 1")
    m3 = stdio_update(m2, "answer 2")
    m4 = apply_stdio_cmds(m3, ["next", "answer 1", "answer 2", "answer 3"])
    m5 = stdio_update(m4, "next")
    m6 = apply_stdio_cmds(m5, ["answer 1", "answer 2", "answer 3"])
    Str.contains(stdio_view(m1), "TOO HIGH")
    and Str.contains(stdio_view(m2), "TOO LOW")
    and Str.contains(stdio_view(m2), "DANGER: last try!")
    and m3.ch_phase == "lost_round" and m3.ch_lives == 2
    and m4.ch_phase == "lost_round" and m4.ch_lives == 1
    and Str.contains(stdio_view(m5), "DANGER: last life!")
    and m6.ch_phase == "lost" and m6.ch_lives == 0
    and Str.contains(stdio_view(m6), "GAME OVER")
    and Str.contains(stdio_view(m6), "answer was 24")
}

expect {
    # Hint costs 30 once per round (carried penalty), next is gated
    # mid-round, vault commands lock mid-round and unlock on off.
    m1 = apply_stdio_cmds(stdio_init(0), ["challenge", "hint", "hint"])
    m2 = stdio_update(m1, "next")
    m3 = stdio_update(m1, "note sneak [[x]]")
    m4 = stdio_update(m1, "answer 24")
    m5 = apply_stdio_cmds(m4, ["challenge off", "note daily hi"])
    m1.ch_hints == 1 and m1.ch_penalty == 30
    and Str.contains(stdio_view(m2), "ERR: finish this round")
    and Str.contains(stdio_view(m3), "LOCKED")
    and List.is_empty(m3.notes)
    and ch_net(m4) == 70 and m4.ch_phase == "won_round"
    and m5.ch_phase == "off" and List.len(m5.notes) == 1
}

expect {
    # Snapshot round-trip mid-challenge; legacy snapshot (no ch_*
    # fields) restores with challenge off; idle snapshot/records are
    # byte-identical to the pre-challenge forms.
    m = apply_stdio_cmds(stdio_init(0), ["challenge", "hint", "answer 24", "next"])
    restored = restore(snapshot(m))
    legacy = restore("{\"v\":\"OBS1\",\"events\":1,\"lp\":1,\"pl\":\"\",\"active\":\"a\",\"notes\":[{\"name\":\"a\",\"content\":\"hi [[b]]\",\"policy\":\"public\"}]}")
    restored.ch_phase == "playing" and restored.ch_round == 2
    and restored.ch_lives == 3 and restored.ch_tries == 3
    and ch_net(restored) == 70 and restored.ch_streak == 1 and restored.ch_hints == 1
    and stdio_update(restored, "answer 26").ch_phase == "won_round"
    and legacy.ch_phase == "off" and legacy.ch_round == 0
    and List.len(legacy.notes) == 1 and legacy.active_note == "a"
    and snapshot(init(0)) == "{\"v\":\"OBS1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"active\":\"\",\"notes\":[]}"
    and !Str.contains(records(init(0)), "challenge")
}
