import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText
import widgets.AutoHints
import widgets.GraphExplorer
import primitives.Primitives
import transclude.Transclude
import vault_api.VaultApi
import issue_board_api.IssueBoardApi
import workspace_pages_api.WorkspacePagesApi
import qotd_api.QotdApi
import primitives.OptionalCap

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
## - Arcade challenge mode: 5 escalating vault-graph rounds (link hunt,
##   backlink count, frontmatter tag, two-hop trail, double link), 3 lives,
##   streak scoring, paid hints, win/lose grade. The init seed rotates the
##   choice order (and each restart advances it), so answer positions are
##   not memorisable. Driven by `challenge`/`play`, `answer <n>` or bare
##   `1`-`4`, `hint`, `next`, `quit`/`lab` (all case-insensitive), plus a
##   state-aware declared `Buttons:` row listing the exact command strings
##   valid in the current phase. Idle records/snapshot are byte-identical
##   to the pre-arcade form; challenge state rides additive snapshot fields
##   only while non-idle, and restore validates reachable states.
##
## ABI boundary note: pure Roc application core exposing `App.program`
## (8-callback `init`/`update`/`view`/`layout`/`records`/`wants`/`snapshot`/`restore`
## contract for `pkgs/id/examples/roc-world/ABI.md` and
## `pkgs/id/examples/roc-web-wasm/ABI.md`) and `App.stdio_program`
## (3-callback `init`/`update`/`view` contract for
## `pkgs/id/examples/roc-stdio/platform.roc`); defines no direct host FFI exports.

Note : {
    name : Str,
    content : Str,
    frontmatter : Str,
    links : List(Str),
    policy : Str,
}

## Arcade challenge state. `phase` is one of "idle", "playing",
## "round_won", "round_lost", "finished_win", "finished_lose".
## `round` is 0 while idle, else 1..5. `hint_penalty` is the score cost
## charged against the current round's reward when it is cleared.
Challenge : {
    phase : Str,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    best_streak : U64,
    cleared : U64,
    hint_used : Bool,
    hint_penalty : U64,
    variant : U64,
    message : Str,
}

Model : {
    local_only : Bool,
    notes : List(Note),
    active_note : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
    stdio_reply : Str,
    current_date : Str,
    seed : U64,
    challenge : Challenge,
    refused_caps : List(Str),
}

idle_challenge : Challenge
idle_challenge = {
    phase: "idle",
    round: 0,
    score: 0,
    lives: 3,
    streak: 0,
    best_streak: 0,
    cleared: 0,
    hint_used: Bool.False,
    hint_penalty: 0,
    variant: 0,
    message: "",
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

offline_seed : U64
offline_seed = 18446744073709551615

init : U64 -> Model
init = |seed| {
    local_only: seed == offline_seed,
    notes: [],
    active_note: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    stdio_reply: "READY Vault",
    current_date: date_for_seed(if seed == offline_seed { 0 } else { seed }),
    # Normalised so restart increments can never overflow; the seed
    # rotates choice order per run (see challenge_question display).
    seed: if seed == offline_seed { 0 } else { seed % 1000003 },
    challenge: idle_challenge,
    refused_caps: [],
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
    if cap_res.handled {
        { ..model, refused_caps: cap_res.refused_caps, stdio_reply: cap_res.notice }
    } else {
        m_cap = { ..model, refused_caps: cap_res.refused_caps }
        base = {
            ..m_cap,
            events: m_cap.events + 1,
            last_participant: pid,
            last_payload: ev,
        }
        if m_cap.local_only and pid == 0 {
            m_cap
    } else if pid != 0 and Line.parse_line(ev).command == "graphquiz" {
        { ..base, stdio_reply: practice_reply(ev) }
    } else if pid == 0 {
        base
    } else {
        match RocJson.decode(ev) {
            # A bare digit decodes as a JSON number, not an envelope:
            # only objects carrying kind/action fields are JSON commands.
            Ok(doc) if RocJson.get_string_or(doc, "kind", "") != "" or first_nonempty([RocJson.get_string_or(doc, "action", ""), RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "command", "")]) != "" =>
                apply_json_cmd(base, doc)
            _ =>
                if is_challenge_text(base, ev) {
                    challenge_command(base, ev)
                } else {
                    apply_raw_note_or_cmd(base, ev)
                }
        }
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = lower_word(RocJson.get_string_or(doc, "kind", ""))
    if kind == "savenote" or kind == "save" {
        save_from_doc(model, doc)
    } else if kind == "select" or kind == "open" {
        name = RocJson.get_string_or(doc, "name", "")
        if has_note(model.notes, name) {
            { ..model, active_note: name }
        } else {
            challenge_error(model, "ERR: not_found: no note named ${name}. Type list to see notes.")
        }
    } else if is_challenge_word(kind) {
        # Button-row / host action form: {"kind":"challenge"|"hint"|...},
        # with {"kind":"answer","value":2} (or "choice"/"name":"2"), or
        # the verbatim button command {"kind":"answer 2"}.
        if kind == "answer" {
            value = RocJson.get_number_u64_or(doc, "value", RocJson.get_number_u64_or(doc, "choice", 0))
            picked = if value == 0 { parse_choice(RocJson.get_string_or(doc, "name", "")) } else { value }
            challenge_command(model, "answer ${U64.to_str(picked)}")
        } else {
            challenge_command(model, kind)
        }
    } else {
        # Generic host action envelope: {"kind":"action","action":"hint"}
        # (also "id"/"command" spellings).
        action_name = lower_word(first_nonempty([RocJson.get_string_or(doc, "action", ""), RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "command", "")]))
        if action_name == "answer" {
            value = RocJson.get_number_u64_or(doc, "value", RocJson.get_number_u64_or(doc, "choice", 0))
            picked = if value == 0 { parse_choice(RocJson.get_string_or(doc, "name", "")) } else { value }
            challenge_command(model, "answer ${U64.to_str(picked)}")
        } else if is_challenge_word(action_name) {
            challenge_command(model, action_name)
        } else if action_name == "save_note" or action_name == "savenote" or action_name == "save" {
            save_from_doc(model, doc)
        } else {
            challenge_error(model, "ERR: unknown_action: expected challenge, answer, hint, next, help, quit or save_note.")
        }
    }
}

save_from_doc : Model, RocJson -> Model
save_from_doc = |model, doc| {
    name = RocJson.get_string_or(doc, "name", "")
    content = RocJson.get_string_or(doc, "content", "")
    pol = lower_word(RocJson.get_string_or(doc, "policy", ""))
    if pol == "" or pol == "public" or pol == "private" {
        note_name = if name == "" { free_note_name(model.notes, List.len(model.notes) + 1) } else { name }
        policy = if pol == "private" { "private" } else { "public" }
        save_note(model, note_name, content, policy)
    } else {
        # Never silently downgrade an unrecognised policy to public.
        challenge_error(model, "ERR: invalid_policy: expected public or private; note not saved.")
    }
}

first_nonempty : List(Str) -> Str
first_nonempty = |items| List.fold(items, "", |acc, item| if acc == "" { item } else { acc })

apply_raw_note_or_cmd : Model, Str -> Model
apply_raw_note_or_cmd = |model, ev| {
    note_name = if model.active_note == "" { free_note_name(model.notes, 1) } else { model.active_note }
    save_note(model, note_name, ev, "public")
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match lower_word(cmd.command) {
        "graphquiz" => { ..model, stdio_reply: practice_reply(raw_line) }
        "" =>
            # A bare digit may not surface as a parsed command; route it
            # from the raw line while a run is live.
            if model.challenge.phase != "idle" and parse_choice(RocText.split_first_word(cmd.raw).first) != 0 and RocText.split_first_word(cmd.raw).rest == "" {
                challenge_command(model, cmd.raw)
            } else {
                { ..model, stdio_reply: "ERR: unknown_command: type help for commands" }
            }
        "challenge" => challenge_command(model, cmd.raw)
        "play" => challenge_command(model, cmd.raw)
        "answer" => challenge_command(model, cmd.raw)
        "answer1" => challenge_command(model, cmd.raw)
        "answer2" => challenge_command(model, cmd.raw)
        "answer3" => challenge_command(model, cmd.raw)
        "answer4" => challenge_command(model, cmd.raw)
        "hint" => challenge_command(model, cmd.raw)
        "next" => challenge_command(model, cmd.raw)
        "lab" => challenge_command(model, cmd.raw)
        "1" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command: type help for commands" } } else { challenge_command(model, cmd.raw) }
        "2" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command: type help for commands" } } else { challenge_command(model, cmd.raw) }
        "3" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command: type help for commands" } } else { challenge_command(model, cmd.raw) }
        "4" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command: type help for commands" } } else { challenge_command(model, cmd.raw) }
        "quit" =>
            if RocText.split_first_word(RocText.split_first_word(cmd.raw).rest).first != "" {
                { ..model, stdio_reply: "ERR: usage: quit" }
            } else if model.challenge.phase == "idle" {
                { ..model, stdio_reply: "BYE" }
            } else {
                challenge_command(model, cmd.raw)
            }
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
            if name == "" {
                { ..model, stdio_reply: "ERR: missing_note_name" }
            } else {
                match find_note(model.notes, name) {
                    Ok(n) => { ..model, active_note: n.name, stdio_reply: "NOTE ${n.name} ${n.content}" }
                    Err(_) => { ..model, stdio_reply: "ERR: not_found" }
                }
            }
        }
        "backlinks" => {
            target = RocText.split_first_word(cmd.raw).rest
            if target == "" {
                { ..model, stdio_reply: "ERR: missing_target" }
            } else {
                bls = backlinks_for(model.notes, target)
                joined = Str.join_with(bls, ",")
                { ..model, stdio_reply: "BACKLINKS ${target} count=${U64.to_str(List.len(bls))} sources=${joined}" }
            }
        }
        "graph" => {
            sub = lower_word(RocText.split_first_word(cmd.raw).rest)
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
        "links" => {
            target = RocText.split_first_word(cmd.raw).rest
            chosen = if target == "" { model.active_note } else { target }
            match find_note(model.notes, chosen) {
                Ok(n) => {
                    refs = classify_cross_refs(n.links)
                    { ..model, stdio_reply: "LINKS ${n.name} count=${U64.to_str(List.len(n.links))} refs=${Str.join_with(refs, ",")}" }
                }
                Err(_) => {
                    all_refs = List.fold(model.notes, [], |acc, n| List.concat(acc, classify_cross_refs(n.links)))
                    if target == "" {
                        { ..model, stdio_reply: "LINKS count=${U64.to_str(List.len(all_refs))} refs=${Str.join_with(all_refs, ",")}" }
                    } else {
                        { ..model, stdio_reply: "ERR: not_found ${target}" }
                    }
                }
            }
        }
        "explore" => {
            arg = RocText.split_first_word(cmd.raw).rest
            focus = if arg != "" {
                if Str.contains(arg, ":") { arg } else { "note:${arg}" }
            } else if model.active_note != "" {
                "note:${model.active_note}"
            } else {
                match List.first(model.notes) {
                    Ok(n) => "note:${n.name}"
                    Err(_) => ""
                }
            }
            { ..model, stdio_reply: explore_vault_graph(model.notes, focus) }
        }
        "hints" => {
            arg = RocText.split_first_word(cmd.raw).rest
            { ..model, stdio_reply: vault_auto_hints(model.notes, arg) }
        }
        "date" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            if arg == "" {
                { ..model, stdio_reply: "DATE ${model.current_date}" }
            } else {
                { ..model, current_date: arg, stdio_reply: "OK date ${arg}" }
            }
        }
        "transclude" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            qref = QotdApi.to_transclude_ref(model.current_date)
            body = if arg == "" { qref } else if Str.contains(arg, "@ref(") or Str.contains(arg, "[[") { arg } else { "${arg} ${qref}" }
            refs = resolve_vault_refs(model, body)
            snap = Transclude.instantiate(body, model.current_date, "v1", refs)
            { ..model, stdio_reply: "TRANSCLUDE sha=${snap.manifest.instantiation_sha} date=${model.current_date} refs=${U64.to_str(List.len(refs))} uri=${VaultApi.note_uri("transcluded")} body=${snap.rendered_body}" }
        }
        "pin" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            source = if Str.contains(arg, "@ref(") or Str.contains(arg, "[[") {
                arg
            } else {
                target_uri = VaultApi.note_uri(if arg == "" { if model.active_note == "" { "note" } else { model.active_note } } else { arg })
                "@ref(target=\"${target_uri}\")"
            }
            refs = resolve_vault_refs(model, source)
            snap = Transclude.pin_snapshot(Transclude.instantiate(source, model.current_date, "v1", refs))
            { ..model, stdio_reply: "PINNED sha=${snap.manifest.instantiation_sha} date=${model.current_date} source=${snap.source_body}" }
        }
        "reset" => {
            fresh = init(model.seed)
            { ..fresh, local_only: model.local_only, stdio_reply: "OK reset" }
        }
        "list" => {
            if RocText.split_first_word(RocText.split_first_word(cmd.raw).rest).first != "" {
                { ..model, stdio_reply: "ERR: usage: list" }
            } else {
                names = Str.join_with(List.map(model.notes, |n| n.name), ",")
                { ..model, stdio_reply: "NOTES count=${U64.to_str(List.len(model.notes))} items=${names}" }
            }
        }
        "help" => challenge_command(model, cmd.raw)
        _ =>
            if model.challenge.phase != "idle" {
                challenge_command(model, cmd.raw)
            } else {
                { ..model, stdio_reply: "ERR: unknown_command: type help for commands" }
            }
    }
}

stdio_view : Model -> Str
stdio_view = |model|
    if Str.starts_with(model.stdio_reply, "id.vault/v1:") or Str.starts_with(model.stdio_reply, "id.obsidian/v1:") {
        model.stdio_reply
    } else {
        Line.format_line(model.stdio_reply)
    }

# --- Arcade challenge mode ---------------------------------------------------
#
# Escalating rounds over the vault domain. The puzzle vault is fixed in
# the prompt text, so a run never reads or mutates the user's notes and
# every host (stdio, world text box, button row, Quake terminal) plays
# the same game; the seed-derived variant rotates each round's choice
# order so correct positions vary by seed and by restart. Scoring:
# 100 * round + 25 * streak-before-this-round - hint penalty (40 if a
# hint was bought for this round; the penalty survives a lost attempt
# and its retry, so a hint can never be refunded by failing on purpose).
# Perfect run = 1750; worst possible win = 1450, so grades S>=1700,
# A>=1600, B>=1500, C below that are all reachable. A wrong answer costs
# one of 3 lives and the round; `next` then retries the same round.
# Losing the last life ends the run (grade D/F).

challenge_rounds : U64
challenge_rounds = 5

challenge_hint_cost : U64
challenge_hint_cost = 40

ChallengeQuestion : {
    title : Str,
    prompt : Str,
    choices : List(Str),
    correct : U64,
    hint_text : Str,
}

challenge_question : U64 -> ChallengeQuestion
challenge_question = |round|
    if round == 1 {
        {
            title: "Link hunt",
            prompt: "Link hunt: Alpha links to [[Beta]]. Gamma links to [[Delta]]. Epsilon links to [[Zeta]]. Eta links to [[Theta]]. Which note links to [[Beta]]?",
            choices: ["Gamma", "Alpha", "Eta", "Epsilon"],
            correct: 2,
            hint_text: "Scan the outgoing links: only one note points at Beta, and it sits early in the Greek alphabet.",
        }
    } else if round == 2 {
        {
            title: "Backlink count",
            prompt: "Backlink count: Atlas, Birch, Cedar and Elm each link to [[Hub]]. Dune links to [[Other]]. How many backlinks does [[Hub]] have?",
            choices: ["2", "3", "5", "4"],
            correct: 4,
            hint_text: "Count every note whose link target is Hub; ignore the note pointing elsewhere.",
        }
    } else if round == 3 {
        {
            title: "Frontmatter tag",
            prompt: "Frontmatter tag: the note Field Notes has frontmatter tags: [research, fieldwork] and links to [[Methods]]. Which tag is declared in its frontmatter?",
            choices: ["#research", "#archive", "#draft", "#personal"],
            correct: 1,
            hint_text: "Look inside the YAML tags list, not at the wikilink.",
        }
    } else if round == 4 {
        {
            title: "Two-hop trail",
            prompt: "Two-hop trail: Start links to [[Middle]]. Middle links to [[Core]]. Side links to [[Middle]]. Core links to [[Archive]]. Following links from Start, which note is exactly two hops away?",
            choices: ["Middle", "Archive", "Core", "Side"],
            correct: 3,
            hint_text: "Hop one lands on Middle; now follow Middle's outgoing link.",
        }
    } else {
        {
            title: "Double link",
            prompt: "Double link: Aster links to [[Cedar]]. Birch links to [[Cedar]] and [[Dune]]. Cedar links to [[Dune]]. Dune links nowhere. Which note links to BOTH [[Cedar]] and [[Dune]]?",
            choices: ["Aster", "Cedar", "Dune", "Birch"],
            correct: 4,
            hint_text: "Intersect the notes linking to Cedar with the notes linking to Dune.",
        }
    }

challenge_grade : Challenge -> Str
challenge_grade = |ch|
    if ch.phase == "finished_win" {
        if ch.score >= 1700 {
            "S"
        } else if ch.score >= 1600 {
            "A"
        } else if ch.score >= 1500 {
            "B"
        } else {
            "C"
        }
    } else if ch.cleared >= 3 {
        "D"
    } else {
        "F"
    }

choice_at : List(Str), U64 -> Str
choice_at = |choices, idx| List.get(choices, idx) ?? ""

## ASCII-lowercase a command word, so every spelling (challenge,
## Challenge, CHALLENGE) routes identically on every surface.
lower_word : Str -> Str
lower_word = |text|
    RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Seed variant rotates the displayed choice order; variant 0 is the
## original order, so legacy snapshots restore with identical choices.
display_choice : ChallengeQuestion, U64, U64 -> Str
display_choice = |q, variant, idx| choice_at(q.choices, (idx + variant % 4) % 4)

correct_display : ChallengeQuestion, U64 -> U64
correct_display = |q, variant| ((q.correct + 3 - variant % 4) % 4) + 1

parse_choice : Str -> U64
parse_choice = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

is_challenge_word : Str -> Bool
is_challenge_word = |raw_word| {
    word = lower_word(raw_word)
    word == "challenge" or word == "play"
    or word == "answer" or word == "answer 1" or word == "answer 2" or word == "answer 3" or word == "answer 4"
    or word == "answer1" or word == "answer2" or word == "answer3" or word == "answer4"
    or word == "hint"
    or word == "next"
    or word == "help"
    or word == "quit"
    or word == "lab"
}

## Raw world text starts a run with challenge/play (any case). While a
## run is live or finished, ALL raw text routes to the game, so a typo'd
## command gets an explanatory error instead of silently overwriting the
## active note; notes stay editable via SaveNote / stdio `note`, and
## quit/lab returns raw text to note duty. Idle raw text keeps its legacy
## meaning (saved as note content).
is_challenge_text : Model, Str -> Bool
is_challenge_text = |model, text| {
    word = lower_word(RocText.split_first_word(text).first)
    if word == "challenge" or word == "play" {
        Bool.True
    } else {
        model.challenge.phase != "idle"
    }
}

challenge_help_text : Str
challenge_help_text = "COMMANDS: graphquiz <round> [number or hint] | note <name> <body> | get <name> | backlinks <target> | graph [export] | list | challenge/play | answer <n> or 1-4 | hint | next | quit/lab | help"

## Goal/score/round HUD, shared by the stdio reply and the layout view.
## State-aware declared button row: exact command strings the parser
## accepts in the current phase, for the host default-controls deck.
challenge_buttons : Challenge -> Str
challenge_buttons = |ch|
    if ch.phase == "idle" {
        "Buttons: challenge | help"
    } else if ch.phase == "playing" {
        "Buttons: answer 1 | answer 2 | answer 3 | answer 4 | hint | quit"
    } else if ch.phase == "round_won" or ch.phase == "round_lost" {
        "Buttons: next | quit"
    } else {
        "Buttons: challenge | quit"
    }

challenge_hud : Model -> Str
challenge_hud = |model| {
    ch = model.challenge
    buttons = challenge_buttons(ch)
    message_line = if ch.message == "" { "" } else { "\n${ch.message}" }
    if ch.phase == "idle" {
        "ARCADE VAULT CHALLENGE\nGoal: clear ${U64.to_str(challenge_rounds)} escalating vault-graph rounds before your 3 lives run out.\nRound: 0/${U64.to_str(challenge_rounds)} Score: 0 Lives: 3 Streak: 0${message_line}\n${buttons}\nType challenge or play to start; answer <n> or bare 1-4, hint (costs ${U64.to_str(challenge_hint_cost)}), next, quit/lab to exit."
    } else {
        danger = if ch.lives == 1 and ch.phase != "finished_win" and ch.phase != "finished_lose" {
            "\nDANGER: last life - one more wrong answer ends the run!"
        } else {
            ""
        }
        body = if ch.phase == "playing" {
            q = challenge_question(ch.round)
            "Round ${U64.to_str(ch.round)}: ${q.title} (base ${U64.to_str(100 * ch.round)} points)\nQ: ${q.prompt}\n1) ${display_choice(q, ch.variant, 0)}\n2) ${display_choice(q, ch.variant, 1)}\n3) ${display_choice(q, ch.variant, 2)}\n4) ${display_choice(q, ch.variant, 3)}\nAnswer with answer <n> or bare 1-4. hint costs ${U64.to_str(challenge_hint_cost)} points off this round; quit/lab exits."
        } else if ch.phase == "round_won" {
            next_q = challenge_question(ch.round + 1)
            "Round ${U64.to_str(ch.round)} cleared. Type next for round ${U64.to_str(ch.round + 1)}: ${next_q.title} (base ${U64.to_str(100 * (ch.round + 1))} points), or quit/lab to exit."
        } else if ch.phase == "round_lost" {
            "Round ${U64.to_str(ch.round)} lost. Type next to retry it, or quit/lab to exit."
        } else if ch.phase == "finished_win" {
            "WIN! You cleared all ${U64.to_str(challenge_rounds)} rounds. Final score: ${U64.to_str(ch.score)} Grade: ${challenge_grade(ch)} Best streak: ${U64.to_str(ch.best_streak)} Lives left: ${U64.to_str(ch.lives)}\nType challenge to play again, or quit/lab to return to the vault."
        } else {
            "LOSE. The vault keeps its secrets this time. Final score: ${U64.to_str(ch.score)} Grade: ${challenge_grade(ch)} Rounds cleared: ${U64.to_str(ch.cleared)}/${U64.to_str(challenge_rounds)} Best streak: ${U64.to_str(ch.best_streak)}\nType challenge to try again, or quit/lab to return to the vault."
        }
        "ARCADE VAULT CHALLENGE\nGoal: clear ${U64.to_str(challenge_rounds)} escalating vault-graph rounds before your 3 lives run out.\nRound: ${U64.to_str(ch.round)}/${U64.to_str(challenge_rounds)} Score: ${U64.to_str(ch.score)} Lives: ${U64.to_str(ch.lives)} Streak: ${U64.to_str(ch.streak)}${danger}${message_line}\n${body}\n${buttons}"
    }
}

with_challenge_reply : Model -> Model
with_challenge_reply = |model| { ..model, stdio_reply: challenge_hud(model) }

challenge_error : Model, Str -> Model
challenge_error = |model, text|
    # The message rides the HUD in every phase (idle included) so world
    # and button hosts see the rejection too; while idle it is not
    # serialised, so idle records/snapshot stay legacy-exact.
    with_challenge_reply({ ..model, challenge: { ..model.challenge, message: text } })

challenge_command : Model, Str -> Model
challenge_command = |model, text| {
    split = RocText.split_first_word(text)
    word = lower_word(split.first)
    arg = RocText.split_first_word(split.rest)
    extra = arg.first != ""
    if word == "challenge" or word == "play" {
        if extra {
            challenge_error(model, "ERR: usage: challenge (no arguments)")
        } else if model.challenge.phase == "playing" or model.challenge.phase == "round_won" or model.challenge.phase == "round_lost" {
            # A stray Challenge button press must not wipe a live run.
            challenge_error(model, "ERR: challenge already running (round ${U64.to_str(model.challenge.round)}/${U64.to_str(challenge_rounds)}, score ${U64.to_str(model.challenge.score)}). Answer, type next, or quit/lab first to restart.")
        } else {
            started = {
                ..model,
                seed: (model.seed + 1) % 1000003,
                challenge: {
                    phase: "playing",
                    round: 1,
                    score: 0,
                    lives: 3,
                    streak: 0,
                    best_streak: 0,
                    cleared: 0,
                    hint_used: Bool.False,
                    hint_penalty: 0,
                    variant: model.seed % 4,
                    message: "CHALLENGE START: 3 lives, streaks pay bonus points. Good hunting!",
                },
            }
            with_challenge_reply(started)
        }
    } else if word == "answer" {
        if RocText.split_first_word(arg.rest).first != "" {
            challenge_error(model, "ERR: usage: answer <1-4> (or bare 1-4)")
        } else {
            answer_challenge(model, parse_choice(arg.first))
        }
    } else if word == "answer1" or word == "answer2" or word == "answer3" or word == "answer4" {
        if extra {
            challenge_error(model, "ERR: usage: answer <1-4> (or bare 1-4)")
        } else if word == "answer1" {
            answer_challenge(model, 1)
        } else if word == "answer2" {
            answer_challenge(model, 2)
        } else if word == "answer3" {
            answer_challenge(model, 3)
        } else {
            answer_challenge(model, 4)
        }
    } else if parse_choice(word) != 0 and split.rest == "" {
        answer_challenge(model, parse_choice(word))
    } else if word == "hint" {
        if extra {
            challenge_error(model, "ERR: usage: hint (no arguments)")
        } else {
            hint_challenge(model)
        }
    } else if word == "next" {
        if extra {
            challenge_error(model, "ERR: usage: next (no arguments)")
        } else {
            next_challenge(model)
        }
    } else if word == "quit" or word == "lab" {
        if extra {
            challenge_error(model, "ERR: usage: quit (or lab)")
        } else if model.challenge.phase == "idle" {
            exit_text = "LAB Vault (no challenge running). Type challenge to play."
            { ..model, challenge: { ..idle_challenge, message: exit_text }, stdio_reply: exit_text }
        } else {
            exit_text = "CHALLENGE_EXIT back in the lab. Final score was ${U64.to_str(model.challenge.score)} (round ${U64.to_str(model.challenge.round)}/${U64.to_str(challenge_rounds)}). Type challenge to play again."
            { ..model, challenge: { ..idle_challenge, message: exit_text }, stdio_reply: exit_text }
        }
    } else if word == "help" {
        if extra {
            challenge_error(model, "ERR: usage: help (no arguments)")
        } else if model.challenge.phase == "idle" {
            { ..model, challenge: { ..model.challenge, message: challenge_help_text }, stdio_reply: challenge_help_text }
        } else {
            { ..model, stdio_reply: "${challenge_help_text}\n${challenge_hud(model)}" }
        }
    } else {
        challenge_error(model, "ERR: unknown_command: type help for commands (challenge, answer <1-4>, hint, next, quit/lab)")
    }
}

answer_challenge : Model, U64 -> Model
answer_challenge = |model, picked| {
    ch = model.challenge
    if ch.phase == "idle" {
        challenge_error(model, "ERR: no challenge running. Type challenge or play to start.")
    } else if ch.phase == "round_won" or ch.phase == "round_lost" {
        challenge_error(model, "ERR: round already decided - type next to continue, or quit/lab to exit.")
    } else if ch.phase == "finished_win" or ch.phase == "finished_lose" {
        challenge_error(model, "ERR: run finished - type challenge to play again, or quit/lab to exit.")
    } else if picked == 0 or picked > 4 {
        challenge_error(model, "ERR: usage: answer <1-4> (or bare 1-4)")
    } else {
        q = challenge_question(ch.round)
        if picked == correct_display(q, ch.variant) {
            gross = 100 * ch.round + 25 * ch.streak
            reward = if gross > ch.hint_penalty { gross - ch.hint_penalty } else { 0 }
            new_streak = ch.streak + 1
            won_run = ch.round >= challenge_rounds
            updated = {
                ..model,
                challenge: {
                    ..ch,
                    phase: if won_run { "finished_win" } else { "round_won" },
                    score: ch.score + reward,
                    streak: new_streak,
                    best_streak: if new_streak > ch.best_streak { new_streak } else { ch.best_streak },
                    cleared: ch.cleared + 1,
                    message: "CORRECT: +${U64.to_str(reward)} points (base ${U64.to_str(100 * ch.round)} + streak bonus ${U64.to_str(25 * ch.streak)} - hint penalty ${U64.to_str(ch.hint_penalty)}).",
                },
            }
            with_challenge_reply(updated)
        } else {
            lives_left = if ch.lives > 0 { ch.lives - 1 } else { 0 }
            lost_run = lives_left == 0
            danger_note = if lives_left == 1 { " DANGER: last life!" } else { "" }
            reveal = if lost_run {
                " The correct answer was ${U64.to_str(correct_display(q, ch.variant))}) ${display_choice(q, ch.variant, correct_display(q, ch.variant) - 1)}."
            } else {
                " Type next to retry the round."
            }
            updated = {
                ..model,
                challenge: {
                    ..ch,
                    phase: if lost_run { "finished_lose" } else { "round_lost" },
                    lives: lives_left,
                    streak: 0,
                    message: "WRONG: that costs a life. Lives left: ${U64.to_str(lives_left)}.${danger_note}${reveal}",
                },
            }
            with_challenge_reply(updated)
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    ch = model.challenge
    if ch.phase != "playing" {
        challenge_error(model, "ERR: hint is only available while a round is live. Type challenge to start, next to continue, or quit/lab to exit.")
    } else {
        q = challenge_question(ch.round)
        if ch.hint_used {
            with_challenge_reply({
                ..model,
                challenge: { ..ch, message: "HINT (already paid ${U64.to_str(ch.hint_penalty)} for this round): ${q.hint_text}" },
            })
        } else {
            with_challenge_reply({
                ..model,
                challenge: {
                    ..ch,
                    hint_used: Bool.True,
                    hint_penalty: challenge_hint_cost,
                    message: "HINT (-${U64.to_str(challenge_hint_cost)} points off this round's reward): ${q.hint_text}",
                },
            })
        }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    ch = model.challenge
    if ch.phase == "round_won" {
        # Final-round wins land in finished_win directly, so round < 5 here.
        next_q = challenge_question(ch.round + 1)
        with_challenge_reply({
            ..model,
            challenge: {
                ..ch,
                phase: "playing",
                round: ch.round + 1,
                hint_used: Bool.False,
                hint_penalty: 0,
                message: "Harder round unlocked: round ${U64.to_str(ch.round + 1)} of ${U64.to_str(challenge_rounds)}: ${next_q.title} (base ${U64.to_str(100 * (ch.round + 1))} points).",
            },
        })
    } else if ch.phase == "round_lost" {
        # hint_used/hint_penalty deliberately carry into the retry: the
        # hint was already revealed, so failing must not refund it.
        hint_note = if ch.hint_used {
            " The ${U64.to_str(ch.hint_penalty)}-point hint penalty still applies to this round."
        } else {
            ""
        }
        with_challenge_reply({
            ..model,
            challenge: {
                ..ch,
                phase: "playing",
                message: "Retry round ${U64.to_str(ch.round)} - lives left: ${U64.to_str(ch.lives)}.${hint_note}",
            },
        })
    } else if ch.phase == "playing" {
        challenge_error(model, "ERR: answer the live round first (answer <n> or 1-4), or quit/lab to exit.")
    } else if ch.phase == "idle" {
        challenge_error(model, "ERR: no challenge running. Type challenge or play to start.")
    } else {
        challenge_error(model, "ERR: run finished - type challenge to play again, or quit/lab to exit.")
    }
}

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
    if len >= 4 and RocText.byte_at(bytes, 0) == 45 and RocText.byte_at(bytes, 1) == 45 and RocText.byte_at(bytes, 2) == 45 and RocText.byte_at(bytes, 3) == 10 {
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
    } else if RocText.byte_at(bytes, idx) == 45 and RocText.byte_at(bytes, idx + 1) == 45 and RocText.byte_at(bytes, idx + 2) == 45 {
        at_line_start = idx == 4 or RocText.byte_at(bytes, idx - 1) == 10
        after_ok = idx + 3 == len or RocText.byte_at(bytes, idx + 3) == 10 or RocText.byte_at(bytes, idx + 3) == 13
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
    } else if RocText.byte_at(bytes, idx) == 91 and RocText.byte_at(bytes, idx + 1) == 91 {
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
    RocText.byte_at(bytes, idx) == 96
    and (idx == 0 or RocText.byte_at(bytes, idx - 1) != 96)
    and RocText.byte_at(bytes, idx + 1) != 96

backtick_escaped : List(U8), U64, Bool -> Bool
backtick_escaped = |bytes, idx, escaped|
    if idx > 0 and RocText.byte_at(bytes, idx - 1) == 92 {
        backtick_escaped(bytes, idx - 1, !escaped)
    } else {
        escaped
    }

find_single_backtick : List(U8), U64, U64 -> Try(U64, [NotFound])
find_single_backtick = |bytes, idx, len| {
    b = RocText.byte_at(bytes, idx)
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
        b = RocText.byte_at(bytes, idx)
        if b == 10 or b == 13 or b == 91 {
            Err(NotFound)
        } else if b == 93 and RocText.byte_at(bytes, idx + 1) == 93 {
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

    # Arcade HUD + declared buttons: the HUD text carries the state-aware
    # Buttons: row of exact command strings for text hosts; the Ui.button
    # nodes and Ui.action declarations (command = second field) drive
    # host default controls, including answering and quitting, so a run
    # is completable button-only. Buttons invalid in the current phase
    # answer with an explanatory error, never silence.
    challenge_panel = Ui.panel("Arcade Challenge", [
        Ui.text(challenge_hud(model)),
        Ui.text(practice_view(model)),
        Ui.button("graphquiz", "Graph quiz"),
        Ui.button("challenge", "Challenge"),
        Ui.button("answer1", "Answer 1"),
        Ui.button("answer2", "Answer 2"),
        Ui.button("answer3", "Answer 3"),
        Ui.button("answer4", "Answer 4"),
        Ui.button("hint", "Hint"),
        Ui.button("next", "Next"),
        Ui.button("help", "Help"),
        Ui.button("quit", "Quit"),
    ])

    body = match bp {
        SM => Ui.section("Vault", [editor_panel, challenge_panel, graph_panel])
        MD => Ui.split("h", [30, 70], [sidebar_node, Ui.section("Vault", [editor_panel, challenge_panel])])
        _ => Ui.split("h", [22, 52, 26], [sidebar_node, Ui.section("Vault", [editor_panel, challenge_panel]), graph_panel])
    }

    challenge_status = if model.challenge.phase == "idle" {
        ""
    } else {
        " challenge=${model.challenge.phase} round=${U64.to_str(model.challenge.round)}/${U64.to_str(challenge_rounds)} score=${U64.to_str(model.challenge.score)} lives=${U64.to_str(model.challenge.lives)} streak=${U64.to_str(model.challenge.streak)}"
    }
    status = Ui.status_bar_text(
        "Vault",
        "notes=${U64.to_str(List.len(model.notes))} edges=${U64.to_str(count_edges(model.notes))} panes=${U64.to_str(slot_count)} bp=${bp_str}${challenge_status}",
    )
    doc = Ui.doc(
        "Vault",
        Ui.document([Ui.page("Vault", [body, status])]),
        [
            Ui.action("save", "save_note", "Save Note"),
            Ui.action("graphquiz", "graphquiz", "graphquiz"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("answer1", "answer 1", "Answer 1"),
            Ui.action("answer2", "answer 2", "Answer 2"),
            Ui.action("answer3", "answer 3", "Answer 3"),
            Ui.action("answer4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
            Ui.action("quit", "quit", "Quit"),
        ],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore (100% wasm32-safe JSON) ------------

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        vault_host_wants_json(model.last_payload)
    }

records : Model -> Str
records = |model| {
    notes_json = Str.join_with(List.map(model.notes, encode_note_record), ",")
    edges_json = Str.join_with(collect_edge_json(model.notes), ",")
    graph_j = Line.json_quote(graph_records_of(model.notes))
    # Additive only while a run is live/finished: idle records are
    # byte-identical to the pre-arcade form.
    ch = model.challenge
    challenge_json = if ch.phase == "idle" {
        ""
    } else {
        ",\"challenge\":{\"phase\":${Line.json_quote(ch.phase)},\"round\":${U64.to_str(ch.round)},\"score\":${U64.to_str(ch.score)},\"lives\":${U64.to_str(ch.lives)},\"streak\":${U64.to_str(ch.streak)},\"best_streak\":${U64.to_str(ch.best_streak)},\"cleared\":${U64.to_str(ch.cleared)},\"grade\":${Line.json_quote(challenge_grade(ch))}}"
    }
    "{\"app_id\":\"vault\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_note\":${Line.json_quote(model.active_note)},\"notes\":[${notes_json}],\"backlink_edges\":[${edges_json}],\"graph_records\":${graph_j}${challenge_json}}"
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.vault/v1 for every note and outgoing wikilink edge.
graph_records_of : List(Note) -> Str
graph_records_of = |notes| {
    lines = List.fold(notes, [], |acc, n| {
        subject = "id.vault/v1:note:${encode_id_component(n.name)}"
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
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    notes_j = Str.join_with(List.map(model.notes, encode_note_snap), ",")
    # Additive flat ch_* fields only while non-idle, so an idle snapshot
    # is byte-identical to the legacy form and legacy snapshots (no ch_*
    # fields) restore as idle.
    ch = model.challenge
    hint_flag = if ch.hint_used { 1 } else { 0 }
    # Feedback is transient and is never trusted on restore.
    # Preserve the legacy field while writing its canonical empty value.
    challenge_json = if ch.phase == "idle" {
        ""
    } else {
        ",\"ch_phase\":${Line.json_quote(ch.phase)},\"ch_round\":${U64.to_str(ch.round)},\"ch_score\":${U64.to_str(ch.score)},\"ch_lives\":${U64.to_str(ch.lives)},\"ch_streak\":${U64.to_str(ch.streak)},\"ch_best\":${U64.to_str(ch.best_streak)},\"ch_cleared\":${U64.to_str(ch.cleared)},\"ch_hint\":${U64.to_str(hint_flag)},\"ch_penalty\":${U64.to_str(ch.hint_penalty)},\"ch_variant\":${U64.to_str(ch.variant)},\"ch_seed\":${U64.to_str(model.seed)},\"ch_message\":${Line.json_quote("")}"
    }
    default_date = date_for_seed(if ch.phase == "idle" { 0 } else { model.seed })
    date_field = if model.current_date != default_date { ",\"current_date\":${Line.json_quote(model.current_date)}" } else { "" }
    "{\"v\":\"OBS1\"${mode_field}${date_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_note)},\"notes\":[${notes_j}]${challenge_json}}"
}

## Score bounds for a run that has cleared rounds 1..cleared in order:
## max is the no-loss/no-hint streak line, min is every round hinted
## with no streak bonus. A finished win is tighter (>= 1450: base 1500
## - at most 200 hint penalties + at least 150 streak bonus, since at
## most two lives can be lost in a win).
challenge_score_min : U64 -> U64
challenge_score_min = |cleared|
    if cleared == 0 {
        0
    } else if cleared == 1 {
        60
    } else if cleared == 2 {
        220
    } else if cleared == 3 {
        480
    } else if cleared == 4 {
        840
    } else {
        1300
    }

challenge_score_max : U64 -> U64
challenge_score_max = |cleared|
    if cleared == 0 {
        0
    } else if cleared == 1 {
        100
    } else if cleared == 2 {
        325
    } else if cleared == 3 {
        675
    } else if cleared == 4 {
        1150
    } else {
        1750
    }

## Restore challenge state from additive ch_* fields; absent or unknown
## phase (legacy snapshot) restores idle. A present state must be one the
## game can actually reach - phase/round/cleared/lives/streak relations,
## hint flag paired with its exact penalty, and score within the bounds
## above - or the whole challenge restores idle (notes are preserved).
## This rejects forged wins, resurrected lives, free hints, and the
## round_won-at-round-5 state whose `next` would farm rounds past 5.
## The transient message is never restored, so it cannot be forged.
## Legacy mid-run snapshots (no ch_variant/ch_seed) restore as variant 0,
## the original choice order they were played under.
restore_challenge : RocJson -> Challenge
restore_challenge = |doc| {
    phase = RocJson.get_string_or(doc, "ch_phase", "")
    round = RocJson.get_number_u64_or(doc, "ch_round", 0)
    score = RocJson.get_number_u64_or(doc, "ch_score", 0)
    lives = RocJson.get_number_u64_or(doc, "ch_lives", 0)
    streak = RocJson.get_number_u64_or(doc, "ch_streak", 0)
    best = RocJson.get_number_u64_or(doc, "ch_best", 0)
    cleared = RocJson.get_number_u64_or(doc, "ch_cleared", 0)
    hint_flag = RocJson.get_number_u64_or(doc, "ch_hint", 0)
    penalty = RocJson.get_number_u64_or(doc, "ch_penalty", 0)
    hint_ok = (hint_flag == 0 and penalty == 0) or (hint_flag == 1 and penalty == challenge_hint_cost)
    common_ok = hint_ok and round >= 1 and round <= challenge_rounds and cleared <= challenge_rounds and lives <= 3 and streak <= cleared and best >= streak and best <= cleared and score >= challenge_score_min(cleared) and score <= challenge_score_max(cleared)
    phase_ok =
        if phase == "playing" {
            cleared + 1 == round and lives >= 1
        } else if phase == "round_won" {
            round < challenge_rounds and cleared == round and lives >= 1 and streak >= 1
        } else if phase == "round_lost" {
            cleared + 1 == round and lives >= 1 and lives <= 2 and streak == 0
        } else if phase == "finished_win" {
            round == challenge_rounds and cleared == challenge_rounds and lives >= 1 and streak >= 1 and score >= 1450
        } else if phase == "finished_lose" {
            cleared + 1 == round and lives == 0 and streak == 0
        } else {
            Bool.False
        }
    if common_ok and phase_ok {
        {
            phase: phase,
            round: round,
            score: score,
            lives: lives,
            streak: streak,
            best_streak: best,
            cleared: cleared,
            hint_used: hint_flag == 1,
            hint_penalty: penalty,
            variant: RocJson.get_number_u64_or(doc, "ch_variant", 0) % 4,
            message: "",
        }
    } else {
        idle_challenge
    }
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
            parsed_notes = List.map(RocJson.get_array_or(doc, "notes", []), |item| {
                name = RocJson.get_string_or(item, "name", "")
                content = RocJson.get_string_or(item, "content", "")
                pol = lower_word(RocJson.get_string_or(item, "policy", ""))
                parsed = parse_markdown(content)
                {
                    name: name,
                    content: parsed.raw,
                    frontmatter: parsed.frontmatter,
                    links: parsed.links,
                    policy: if pol == "private" { "private" } else { "public" },
                }
            })
            # Reachable vaults have unique non-empty note names (save
            # updates by name); drop forged duplicates/empties, keep first.
            restored_notes = List.fold(parsed_notes, [], |acc, n| {
                if n.name == "" or has_note(acc, n.name) {
                    acc
                } else {
                    List.append(acc, n)
                }
            })
            active_raw = RocJson.get_string_or(doc, "active", "")
            {
                notes: restored_notes,
                active_note: if has_note(restored_notes, active_raw) { active_raw } else { "" },
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                stdio_reply: "READY Vault",
                current_date: RocJson.get_string_or(doc, "current_date", date_for_seed(RocJson.get_number_u64_or(doc, "ch_seed", 0))),
                seed: RocJson.get_number_u64_or(doc, "ch_seed", 0) % 1000003,
                challenge: restore_challenge(doc),
                refused_caps: [],
            }
        }
}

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
    # id.vault/v1 tab-delimited triples, and records() exposes graph_records.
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
    and Str.contains(exported, "id.vault/v1:note:note-a\ttype\t\"note\"")
    and Str.contains(exported, "id.vault/v1:note:note-a\tlinks_to\t\"Target Note\"")
    and Str.contains(exported, "id.vault/v1:note:quote\tname\t\"quote\"")
    and Str.contains(exported, "id.vault/v1:note:quote\tlinks_to\t\"note-a\"")
    and !Line.has_escape(exported)
    and Str.contains(rec, "\"graph_records\":\"id.vault/v1:note:note-a\\ttype\\t\\\"note\\\"")
    and Str.contains(rec, "\"backlink_edges\":[")
}

expect {
    # Subject percent-encoding prevents whitespace/punctuation collisions in triples.
    m1 = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"a b\\t\\\"c\",\"content\":\"---\\ntitle: T\\n---\\n\\nLink [[dest\\\"1]]\"}")
    g = graph_records_of(m1.notes)
    Str.contains(g, "id.vault/v1:note:a%20b%09%22c\ttype\t\"note\"")
    and Str.contains(g, "id.vault/v1:note:a%20b%09%22c\thas_frontmatter\ttrue")
    and Str.contains(g, "id.vault/v1:note:a%20b%09%22c\tlinks_to\t\"dest\\\"1\"")
    and !Line.has_escape(g)
}

expect {
    # Arcade win to completion at seed 0 (original choice order), mixing
    # `answer <n>` and bare digits, `next` for harder rounds. Perfect
    # run pays 100, 225, 350, 475, 600 per round (base 100*round plus
    # streak bonus 0/25/50/75/100) = 1750 total, grade S.
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "challenge")
    hud_start = stdio_view(m1)
    m2 = stdio_update(m1, "answer 2")
    m3 = stdio_update(m2, "next")
    m4 = stdio_update(m3, "4")
    m5 = stdio_update(m4, "next")
    m6 = stdio_update(m5, "answer 1")
    m7 = stdio_update(m6, "next")
    m8 = stdio_update(m7, "3")
    m9 = stdio_update(m8, "next")
    m10 = stdio_update(m9, "answer 4")
    final = stdio_view(m10)
    m1.challenge.phase == "playing"
    and m1.challenge.round == 1
    and Str.contains(hud_start, "Goal: clear 5")
    and Str.contains(hud_start, "Round: 1/5 Score: 0 Lives: 3 Streak: 0")
    and Str.contains(hud_start, "Buttons: answer 1 | answer 2 | answer 3 | answer 4 | hint | quit")
    and Str.contains(hud_start, "Which note links to [[Beta]]?")
    and m2.challenge.phase == "round_won"
    and m2.challenge.score == 100
    and m3.challenge.round == 2
    and m4.challenge.score == 325
    and m6.challenge.score == 675
    and m8.challenge.score == 1150
    and m9.challenge.round == 5
    and m10.challenge.phase == "finished_win"
    and m10.challenge.score == 1750
    and m10.challenge.lives == 3
    and m10.challenge.streak == 5
    and m10.challenge.best_streak == 5
    and m10.challenge.cleared == 5
    and Str.contains(final, "WIN!")
    and Str.contains(final, "Grade: S")
    and Str.contains(view(m10), "ARCADE VAULT CHALLENGE")
    and Str.contains(view(m10), "Challenge")
    and Str.contains(view(m10), "Buttons: challenge | quit")
    and Str.contains(view(m10), "Answer 1")
    and Str.contains(records(m10), "\"challenge\":{\"phase\":\"finished_win\"")
}

expect {
    # Arcade lose to completion: three wrong answers on round 1 (correct
    # is 2), `next` retries the same round, DANGER on the last life,
    # then quit exits to the lab and a second quit is the legacy BYE.
    m1 = stdio_update(stdio_init(0), "play")
    m2 = stdio_update(m1, "answer 1")
    m3 = stdio_update(m2, "next")
    m4 = stdio_update(m3, "3")
    danger = stdio_view(m4)
    m5 = stdio_update(m4, "next")
    m6 = stdio_update(m5, "answer 4")
    final = stdio_view(m6)
    m7 = stdio_update(m6, "next")
    m8 = stdio_update(m7, "quit")
    m9 = stdio_update(m8, "quit")
    m2.challenge.phase == "round_lost"
    and m2.challenge.lives == 2
    and m3.challenge.phase == "playing"
    and m3.challenge.round == 1
    and m4.challenge.lives == 1
    and Str.contains(danger, "DANGER: last life")
    and m5.challenge.phase == "playing"
    and Str.contains(stdio_view(m5), "DANGER: last life")
    and m6.challenge.phase == "finished_lose"
    and m6.challenge.lives == 0
    and m6.challenge.score == 0
    and m6.challenge.cleared == 0
    and Str.contains(final, "LOSE")
    and Str.contains(final, "Grade: F")
    and Str.contains(final, "correct answer was 2) Alpha")
    and m7.challenge.phase == "finished_lose"
    and Str.contains(stdio_view(m7), "ERR: run finished")
    and m8.challenge.phase == "idle"
    and Str.contains(stdio_view(m8), "CHALLENGE_EXIT")
    and stdio_view(m9) == "BYE"
}

expect {
    # Hint costs 40 off the round reward (repeat hint is free), `next`
    # while a round is live is an error, and a loss resets the streak
    # before the retry pays out.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "hint")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "answer 2")
    m5 = stdio_update(m4, "next")
    m6 = stdio_update(m5, "next")
    m7 = stdio_update(m6, "answer 1")
    m8 = stdio_update(m7, "next")
    m9 = stdio_update(m8, "answer 4")
    # A bought hint is not refunded by failing: penalty carries into
    # the retry, so hint -> wrong -> next -> correct pays 60.
    h1 = stdio_update(stdio_init(0), "challenge")
    h2 = stdio_update(h1, "hint")
    h3 = stdio_update(h2, "answer 1")
    h4 = stdio_update(h3, "next")
    h5 = stdio_update(h4, "answer 2")
    Str.contains(stdio_view(m2), "HINT (-40 points")
    and m2.challenge.hint_used
    and m2.challenge.hint_penalty == 40
    and m3.challenge.hint_penalty == 40
    and m4.challenge.score == 60
    and m5.challenge.round == 2
    and m5.challenge.hint_penalty == 0
    and m6.challenge.phase == "playing"
    and m6.challenge.round == 2
    and Str.contains(stdio_view(m6), "ERR: answer the live round first")
    and m7.challenge.phase == "round_lost"
    and m7.challenge.streak == 0
    and m7.challenge.lives == 2
    and m8.challenge.round == 2
    and m9.challenge.phase == "round_won"
    and m9.challenge.score == 260
    and m9.challenge.streak == 1
    and m9.challenge.best_streak == 1
    and h4.challenge.hint_used
    and h4.challenge.hint_penalty == 40
    and Str.contains(stdio_view(h4), "hint penalty still applies")
    and h5.challenge.phase == "round_won"
    and h5.challenge.score == 60
}

expect {
    # Snapshot round-trip mid-run, legacy snapshot restore, and idle
    # snapshot/records byte-identical to the pre-arcade forms.
    idle = init(0)
    m1 = stdio_update(stdio_init(0), "note keep See [[Hub]]")
    m2 = stdio_update(m1, "challenge")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "next")
    m5 = stdio_update(m4, "hint")
    snap = snapshot(m5)
    restored = restore(snap)
    m6 = stdio_update(restored, "answer 4")
    legacy = restore("{\"v\":\"OBS1\",\"events\":7,\"lp\":1,\"pl\":\"x\",\"active\":\"keep\",\"notes\":[{\"name\":\"keep\",\"content\":\"See [[Hub]]\",\"policy\":\"public\"}]}")
    snapshot(idle) == "{\"v\":\"OBS1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"active\":\"\",\"notes\":[]}"
    and records(idle) == "{\"app_id\":\"vault\",\"events\":0,\"last_participant\":0,\"last_payload\":\"\",\"active_note\":\"\",\"notes\":[],\"backlink_edges\":[],\"graph_records\":\"\"}"
    and Str.contains(snap, "\"ch_phase\":\"playing\"")
    and Str.contains(snap, "\"ch_round\":2")
    and Str.contains(snap, "\"ch_variant\":0")
    and Str.contains(snap, "\"ch_seed\":1")
    and restored.challenge.message == ""
    and restored.challenge.phase == "playing"
    and restored.challenge.round == 2
    and restored.challenge.score == 100
    and restored.challenge.lives == 3
    and restored.challenge.streak == 1
    and restored.challenge.hint_used
    and restored.challenge.hint_penalty == 40
    and List.len(restored.notes) == 1
    and m6.challenge.score == 285
    and legacy.challenge.phase == "idle"
    and legacy.events == 7
    and List.len(legacy.notes) == 1
    and backlinks_for(legacy.notes, "Hub") == ["keep"]
    and snapshot(legacy) == "{\"v\":\"OBS1\",\"events\":7,\"lp\":1,\"pl\":\"x\",\"active\":\"keep\",\"notes\":[{\"name\":\"keep\",\"content\":\"See [[Hub]]\",\"policy\":\"public\"}]}"
}

expect {
    # World routing: raw challenge text and JSON action forms drive the
    # game; idle raw text (including a bare digit) still saves a note,
    # and idle stdio bare digits / hint stay non-mutating errors.
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "2")
    w3 = update(w2, 1, "next")
    w4 = update(w3, 1, "lab")
    j1 = update(init(0), 1, "{\"kind\":\"challenge\"}")
    j2 = update(j1, 1, "{\"kind\":\"answer\",\"value\":2}")
    j3 = update(j2, 1, "{\"kind\":\"action\",\"action\":\"next\"}")
    raw_note = update(init(0), 1, "hello vault")
    raw_digit = update(init(0), 1, "1")
    idle_digit = stdio_update(stdio_init(0), "1")
    idle_hint = stdio_update(stdio_init(0), "hint")
    idle_help = stdio_update(stdio_init(0), "help")
    # Case-insensitive commands on every surface; a mid-run `challenge`
    # cannot wipe the run; unknown mid-run raw text is an error, not a
    # silent note overwrite; unknown JSON actions and bad policies get
    # feedback instead of silence/downgrade.
    c1 = stdio_update(stdio_init(0), "CHALLENGE")
    c2 = stdio_update(c1, "ANSWER 2")
    c3 = stdio_update(c2, "challenge")
    c4 = update(c2, 1, "answr 4")
    c5 = update(init(0), 1, "{\"kind\":\"bogus\"}")
    c6 = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"x\",\"content\":\"y\",\"policy\":\"Private\"}")
    c7 = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"x\",\"content\":\"y\",\"policy\":\"secret\"}")
    c8 = stdio_update(stdio_init(0), "answer 2 extra")
    w1.challenge.phase == "playing"
    and w2.challenge.phase == "round_won"
    and w3.challenge.round == 2
    and w4.challenge.phase == "idle"
    and j1.challenge.phase == "playing"
    and j2.challenge.phase == "round_won"
    and j3.challenge.round == 2
    and List.len(raw_note.notes) == 1
    and raw_note.challenge.phase == "idle"
    and List.len(raw_digit.notes) == 1
    and raw_digit.challenge.phase == "idle"
    and Str.contains(stdio_view(idle_digit), "ERR: unknown_command: type help")
    and Str.contains(stdio_view(idle_hint), "ERR: hint is only available")
    and idle_hint.challenge.phase == "idle"
    and List.is_empty(idle_hint.notes)
    and Str.contains(stdio_view(idle_help), "challenge/play")
    and Str.contains(stdio_view(idle_help), "note <name> <body>")
    and c1.challenge.phase == "playing"
    and c2.challenge.phase == "round_won"
    and c2.challenge.score == 100
    and c3.challenge.phase == "round_won"
    and c3.challenge.score == 100
    and Str.contains(stdio_view(c3), "ERR: challenge already running")
    and List.is_empty(c4.notes)
    and c4.challenge.phase == "round_won"
    and Str.contains(c4.challenge.message, "ERR: unknown_command")
    and Str.contains(c5.challenge.message, "ERR: unknown_action")
    and match find_note(c6.notes, "x") {
        Ok(n) => n.policy == "private"
        Err(_) => Bool.False
    }
    and List.is_empty(c7.notes)
    and Str.contains(c7.challenge.message, "ERR: invalid_policy")
    and Str.contains(stdio_view(c8), "ERR: usage: answer <1-4>")
}

expect {
    # Button-only win to completion: JSON button/action forms only
    # (challenge, answer buttons, next), seed 0 = original positions.
    b1 = update(init(0), 1, "{\"kind\":\"challenge\"}")
    b2 = update(b1, 1, "{\"kind\":\"action\",\"action\":\"answer 2\"}")
    b3 = update(b2, 1, "{\"kind\":\"next\"}")
    b4 = update(b3, 1, "{\"kind\":\"answer4\"}")
    b5 = update(b4, 1, "{\"kind\":\"action\",\"action\":\"next\"}")
    b6 = update(b5, 1, "{\"kind\":\"answer\",\"value\":1}")
    b7 = update(b6, 1, "{\"kind\":\"next\"}")
    b8 = update(b7, 1, "{\"kind\":\"action\",\"action\":\"answer\",\"value\":3}")
    b9 = update(b8, 1, "{\"kind\":\"next\"}")
    b10 = update(b9, 1, "{\"kind\":\"answer 4\"}")
    b1.challenge.phase == "playing"
    and Str.contains(view(b1), "Buttons: answer 1 | answer 2 | answer 3 | answer 4 | hint | quit")
    and b2.challenge.phase == "round_won"
    and b4.challenge.score == 325
    and b10.challenge.phase == "finished_win"
    and b10.challenge.score == 1750
    and Str.contains(view(b10), "Grade: S")
}

expect {
    # Seed rotates choice positions and each restart advances the
    # rotation: seed 1 puts round 1's answer at position 1 (position 2,
    # the seed-0 answer, is wrong); after quit + restart it moves to 4.
    s1 = stdio_update(stdio_init(1), "challenge")
    s_wrong = stdio_update(s1, "answer 2")
    s2 = stdio_update(s1, "answer 1")
    s3 = stdio_update(s2, "quit")
    s4 = stdio_update(s3, "challenge")
    s5 = stdio_update(s4, "answer 4")
    s1.challenge.variant == 1
    and s_wrong.challenge.phase == "round_lost"
    and s_wrong.challenge.lives == 2
    and s2.challenge.phase == "round_won"
    and s2.challenge.score == 100
    and s4.challenge.variant == 2
    and s5.challenge.phase == "round_won"
}

expect {
    # Forged/unreachable snapshot challenge states restore idle (notes
    # preserved); a reachable legacy mid-run state (no ch_variant /
    # ch_seed) still restores, with its message dropped.
    forged_win = restore("{\"v\":\"OBS1\",\"events\":1,\"lp\":1,\"pl\":\"\",\"active\":\"keep\",\"notes\":[{\"name\":\"keep\",\"content\":\"See [[Hub]]\",\"policy\":\"public\"}],\"ch_phase\":\"finished_win\",\"ch_round\":1,\"ch_score\":9999,\"ch_lives\":3,\"ch_streak\":0,\"ch_best\":0,\"ch_cleared\":0,\"ch_hint\":0,\"ch_penalty\":0}")
    farm = restore("{\"v\":\"OBS1\",\"notes\":[],\"ch_phase\":\"round_won\",\"ch_round\":5,\"ch_score\":1750,\"ch_lives\":3,\"ch_streak\":5,\"ch_best\":5,\"ch_cleared\":5,\"ch_hint\":0,\"ch_penalty\":0}")
    dead_playing = restore("{\"v\":\"OBS1\",\"notes\":[],\"ch_phase\":\"playing\",\"ch_round\":1,\"ch_score\":0,\"ch_lives\":0,\"ch_streak\":0,\"ch_best\":0,\"ch_cleared\":0,\"ch_hint\":0,\"ch_penalty\":0}")
    free_hint = restore("{\"v\":\"OBS1\",\"notes\":[],\"ch_phase\":\"playing\",\"ch_round\":1,\"ch_score\":0,\"ch_lives\":3,\"ch_streak\":0,\"ch_best\":0,\"ch_cleared\":0,\"ch_hint\":1,\"ch_penalty\":0}")
    rich = restore("{\"v\":\"OBS1\",\"notes\":[],\"ch_phase\":\"playing\",\"ch_round\":2,\"ch_score\":999,\"ch_lives\":3,\"ch_streak\":1,\"ch_best\":1,\"ch_cleared\":1,\"ch_hint\":0,\"ch_penalty\":0}")
    legacy_run = restore("{\"v\":\"OBS1\",\"notes\":[],\"ch_phase\":\"playing\",\"ch_round\":2,\"ch_score\":100,\"ch_lives\":3,\"ch_streak\":1,\"ch_best\":1,\"ch_cleared\":1,\"ch_hint\":1,\"ch_penalty\":40,\"ch_message\":\"forged\"}")
    forged_win.challenge.phase == "idle"
    and List.len(forged_win.notes) == 1
    and farm.challenge.phase == "idle"
    and dead_playing.challenge.phase == "idle"
    and free_hint.challenge.phase == "idle"
    and rich.challenge.phase == "idle"
    and legacy_run.challenge.phase == "playing"
    and legacy_run.challenge.round == 2
    and legacy_run.challenge.variant == 0
    and legacy_run.challenge.hint_used
    and legacy_run.challenge.message == ""
}

expect {
    # Every grade band is reachable: win floor is 1450, perfect 1750.
    challenge_grade({ ..idle_challenge, phase: "finished_win", score: 1750 }) == "S"
    and challenge_grade({ ..idle_challenge, phase: "finished_win", score: 1600 }) == "A"
    and challenge_grade({ ..idle_challenge, phase: "finished_win", score: 1500 }) == "B"
    and challenge_grade({ ..idle_challenge, phase: "finished_win", score: 1450 }) == "C"
    and challenge_grade({ ..idle_challenge, phase: "finished_lose", cleared: 3 }) == "D"
    and challenge_grade({ ..idle_challenge, phase: "finished_lose", cleared: 2 }) == "F"
}

practice_prompt : U64 -> Str
practice_prompt = |round|
    if round == 1 {
        "Q1: 8 notes, each has 3 wikilinks. Total edges?"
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

practice_answer : U64 -> U64
practice_answer = |round|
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

practice_hint : U64 -> Str
practice_hint = |round|
    if round == 1 {
        "notes x links per note."
    } else if round == 2 {
        "ring size x links per note."
    } else if round == 3 {
        "pairs = n*(n-1)/2."
    } else if round == 4 {
        "each of the 9 notes links to 8 others."
    } else if round == 5 {
        "first-hop count x second-hop count."
    } else {
        "count the notes, then links per note is 3."
    }


practice_reply : Str -> Str
practice_reply = |line| {
    parsed = Line.parse_line(line)
    choice = Line.arg(parsed, 1) ?? ""
    match U64.from_str(Line.arg(parsed, 0) ?? "1") {
        Ok(q) if q >= 1 and q <= 6 and (Line.arg(parsed, 2) ?? "") == "" => {
            prompt = "Practice ${q.to_str()}/6  ${practice_prompt(q)}"
            if choice == "" { "${prompt}  Try graphquiz ${q.to_str()} <answer> or graphquiz ${q.to_str()} hint" }
            else if choice == "hint" { "${prompt}  Hint: ${practice_hint(q)}" }
            else {
                match U64.from_str(choice) {
                    Ok(guess) if guess == practice_answer(q) =>
                        if q == 6 { "Practice correct! Final question. Replay with graphquiz 1" }
                        else { "Practice correct! Next: graphquiz ${(q + 1).to_str()}" }
                    Ok(guess) => if guess < practice_answer(q) { "${prompt}  Too low" } else { "${prompt}  Too high" }
                    Err(_) => "Practice needs a number or hint"
                }
            }
        }
        _ => "Practice usage: graphquiz 1-6 [number or hint]"
    }
}

practice_view : Model -> Str
practice_view = |model|
    if Str.starts_with(model.stdio_reply, "Practice ") { model.stdio_reply } else { "Practice: graphquiz 1-6 [number or hint]" }

expect {
    before = init(0)
    after = update(before, 1, "graphquiz 1 hint")
    Str.contains(view(after), "Hint:") and Str.contains(stdio_view(stdio_update(before, "graphquiz 0")), "usage")
    and Str.contains(practice_reply("graphquiz 1 0"), "Too low")
    and Str.contains(practice_reply("graphquiz 1 999"), "Too high")
    and after.notes == before.notes and after.challenge == before.challenge
}
expect Str.contains(practice_reply("graphquiz 1 24"), "correct!")
expect Str.contains(practice_reply("graphquiz 2 26"), "correct!")
expect Str.contains(practice_reply("graphquiz 3 36"), "correct!")
expect Str.contains(practice_reply("graphquiz 4 72"), "correct!")
expect Str.contains(practice_reply("graphquiz 5 42"), "correct!")
expect Str.contains(practice_reply("graphquiz 6 90"), "correct!")

expect {
    started = stdio_update(stdio_init(1766560007919), "challenge")
    answered = stdio_update(started, "4")
    saved = snapshot(answered)
    answered.challenge.message != "" and snapshot(restore(saved)) == saved
    and restore(saved).challenge.variant == started.challenge.variant
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "hello vault")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == vault_host_wants_json(live_start.last_payload)
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.notes) == 1
}

# --- Cross-app references, GraphExplorer & AutoHints (id-ui-widgets) -------

classify_cross_refs : List(Str) -> List(Str)
classify_cross_refs = |links|
    List.map(links, |l| if Str.contains(l, ":") { l } else { "note:${l}" })

explore_vault_graph : List(Note), Str -> Str
explore_vault_graph = |notes, focus| {
    nodes = List.map(notes, |n| {
        id: "note:${n.name}",
        kind: "note",
        label: n.name,
        source_app: "vault",
    })
    edges = List.fold(notes, [], |acc, n| {
        from = "note:${n.name}"
        note_edges = List.map(n.links, |l| {
            to = if Str.contains(l, ":") { l } else { "note:${l}" }
            rel = if Str.starts_with(l, "issue:") or Str.starts_with(l, "page:") { "cross_ref" } else { "links_to" }
            { from, to, relation: rel }
        })
        List.concat(acc, note_edges)
    })
    GraphExplorer.render(GraphExplorer.explore(nodes, edges, focus))
}

vault_auto_hints : List(Note), Str -> Str
vault_auto_hints = |notes, query| {
    note_hints = List.map(notes, |n| {
        ref: "note:${n.name}",
        label: n.name,
        source: AutoHints.Source.Graph,
        detail: "local note",
    })
    cross_hints = List.fold(notes, [], |acc, n| {
        refs = List.keep_if(n.links, |l| Str.starts_with(l, "issue:") or Str.starts_with(l, "page:"))
        mapped = List.map(refs, |r| {
            { ref: r, label: r, source: AutoHints.Source.Graph, detail: "local ref in ${n.name}" }
        })
        List.concat(acc, mapped)
    })
    candidates = List.concat(cross_hints, note_hints)
    suggestion = if Str.contains(query, "[[") {
        AutoHints.suggest(query, candidates, 8)
    } else {
        AutoHints.suggest_query("", query, candidates, 8)
    }
    AutoHints.render_popup(suggestion)
}

## Build a WANTS_PROTOCOL.md §6.2 host request envelope for live graph joins,
## cached/activity/Atlas auto-hints, cross-device activity logs, and Atlas Search.
vault_host_wants_json : Str -> Str
vault_host_wants_json = |prefix| {
    q = Line.json_quote(prefix)
    "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[{\"id\":\"h0\",\"cap\":\"hints.suggest\",\"args\":{\"prefix\":${q},\"limit\":8}},{\"id\":\"g0\",\"cap\":\"graph.query\",\"args\":{\"join\":\"vault_issue\",\"limit\":16}},{\"id\":\"g1\",\"cap\":\"graph.query\",\"args\":{\"join\":\"vault_page\",\"limit\":16}},{\"id\":\"a0\",\"cap\":\"activity.recent\",\"args\":{\"limit\":16}},{\"id\":\"s0\",\"cap\":\"search.atlas\",\"args\":{\"query\":${q},\"limit\":8}}]}"
}

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "note arch See [[issue:ID-42]] and [[page:roadmap]] and [[index]]")
    m_links = stdio_update(m1, "links arch")
    m_exp = stdio_update(m1, "explore arch")
    m_hint = stdio_update(m1, "hints [[issue:ID")
    m_export = stdio_update(m1, "graph export")
    hw = vault_host_wants_json("ID")
    Str.contains(stdio_view(m_links), "issue:ID-42")
        and Str.contains(stdio_view(m_links), "page:roadmap")
        and Str.contains(stdio_view(m_links), "note:index")
        and Str.contains(stdio_view(m_exp), "--[cross_ref]--> [[issue:ID-42]]")
        and Str.contains(stdio_view(m_exp), "--[cross_ref]--> [[page:roadmap]]")
        and Str.contains(stdio_view(m_hint), "[[issue:ID-42]]")
        and Str.contains(stdio_view(m_hint), "[graph]")
        and !Str.contains(stdio_view(m_hint), "[cache]")
        and Str.contains(stdio_view(m_export), "id.vault/v1:note:arch\tlinks_to\t\"issue:ID-42\"")
        and Str.contains(hw, "\"hints.suggest\"")
        and Str.contains(hw, "\"graph.query\"")
        and Str.contains(hw, "\"activity.recent\"")
        and Str.contains(hw, "\"search.atlas\"")
}

date_for_seed : U64 -> Str
date_for_seed = |seed| {
    day = (seed % 28) + 1
    day_s = if day < 10 { "0${U64.to_str(day)}" } else { U64.to_str(day) }
    "2026-11-${day_s}"
}

arg_val : List(Transclude.Arg), Str, Str -> Str
arg_val = |args, key, fallback|
    List.fold(args, fallback, |acc, a| if a.key == key { a.value } else { acc })

find_note_body : List(Note), Str -> Str
find_note_body = |notes, name|
    List.fold(notes, "", |acc, n| if n.name == name { n.content } else { acc })

resolve_vault_refs : Model, Str -> List(Transclude.ResolvedRef)
resolve_vault_refs = |model, body|
    match Transclude.parse_directives(body) {
        Err(_) => []
        Ok(dirs) =>
            List.map(dirs, |d| {
                eff_date = arg_val(d.args, "date", model.current_date)
                match QotdApi.parse_quote_ref(d.target) {
                    Ok(qdate) => {
                        use_date = if qdate == "" { eff_date } else { qdate }
                        q = QotdApi.quote_for_date(use_date)
                        rendered = "\"${q.text}\" — ${q.author}"
                        { ref: d.target, target_sha: Transclude.digest_str("${use_date}|${rendered}"), args: d.args, content: rendered }
                    }
                    Err(_) => match VaultApi.parse_note_ref(d.target) {
                        Ok(nname) => {
                            nb = find_note_body(model.notes, nname)
                            content = if nb == "" { "[note ${nname}]" } else { nb }
                            { ref: d.target, target_sha: Transclude.digest_str(content), args: d.args, content: content }
                        }
                        Err(_) => match IssueBoardApi.parse_issue_ref(d.target) {
                            Ok(ikey) => {
                                uri = IssueBoardApi.issue_uri(ikey)
                                content = "[issue ${ikey}] (${uri})"
                                { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                            }
                            Err(_) => match WorkspacePagesApi.parse_page_ref(d.target) {
                                Ok(pid) => {
                                    uri = WorkspacePagesApi.page_uri(pid)
                                    content = "[page ${pid}] (${uri})"
                                    { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                                }
                                Err(_) => {
                                    nb = find_note_body(model.notes, d.target)
                                    content = if nb == "" { d.target } else { nb }
                                    { ref: d.target, target_sha: Transclude.digest_str("${content}|${eff_date}"), args: d.args, content: content }
                                }
                            }
                        }
                    }
                }
            })
    }

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "note arch See [[issue:ID-42]]")
    m_d1 = stdio_update(m1, "date 2027-01-02")
    m_t1 = stdio_update(m_d1, "transclude Daily")
    m_d2 = stdio_update(m1, "date 2027-01-03")
    m_t2 = stdio_update(m_d2, "transclude Daily")
    issue_ref = "@ref(target=\"${IssueBoardApi.issue_uri("ID-42")}\", scope=\"sprint\")"
    page_ref = "@ref(target=\"${WorkspacePagesApi.page_uri("p1")}\")"
    m_cross = stdio_update(m_d1, "transclude ${issue_ref} ${page_ref}")
    m_pin = stdio_update(m_d1, "pin arch")
    Str.contains(stdio_view(m_t1), "TRANSCLUDE sha=")
        and Str.contains(stdio_view(m_t1), "date=2027-01-02")
        and Str.contains(stdio_view(m_t1), "refs=1")
        and stdio_view(m_t1) != stdio_view(m_t2)
        and Str.contains(stdio_view(m_cross), "[issue ID-42]")
        and Str.contains(stdio_view(m_cross), "[page p1]")
        and Str.contains(stdio_view(m_pin), "PINNED sha=")
        and Str.contains(stdio_view(m_pin), "sha=")
        and Str.contains(stdio_view(stdio_update(m0, "reset")), "OK reset")
}

# Oracle: OptionalCap refusal suppresses refused graph/notes capabilities in wants and degrades cleanly.
expect {
    m0 = init(0)
    refused = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":true}")
    Str.contains(wants(m0), "\"notes\"")
        and !Str.contains(wants(refused), "\"notes\"")
        and OptionalCap.is_refused(refused.refused_caps, "notes")
        and Str.contains(wants(granted), "\"notes\"")
}

# Oracle (R2.08): current_date persists across snapshot/restore round-trip (including idle non-zero seeds).
expect {
    m0 = init(0)
    m5 = init(5)
    m_dated = stdio_update(m0, "date 2027-01-02")
    restored = restore(snapshot(m_dated))
    restored5 = restore(snapshot(m5))
    restored.current_date == "2027-01-02"
        and !Str.contains(snapshot(m0), "\"current_date\"")
        and restored5.current_date == m5.current_date
}



