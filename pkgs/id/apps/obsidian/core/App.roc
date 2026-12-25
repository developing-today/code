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
## - Arcade challenge mode: 5 deterministic escalating vault-graph rounds
##   (link hunt, backlink count, frontmatter tag, two-hop trail, double
##   link), 3 lives, streak scoring, paid hints, win/lose grade. Driven by
##   `challenge`/`play`, `answer <n>` or bare `1`-`4`, `hint`, `next`,
##   `quit`/`lab`, plus a declared [Challenge] [Hint] [Next] [Help] button
##   row. Idle records/snapshot are byte-identical to the pre-arcade form;
##   challenge state rides additive snapshot fields only while non-idle.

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
    message : Str,
}

Model : {
    notes : List(Note),
    active_note : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
    stdio_reply : Str,
    challenge : Challenge,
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

init : U64 -> Model
init = |_seed| {
    notes: [],
    active_note: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    stdio_reply: "READY Vault",
    challenge: idle_challenge,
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
    } else if kind == "Select" or kind == "open" {
        name = RocJson.get_string_or(doc, "name", "")
        if has_note(model.notes, name) {
            { ..model, active_note: name }
        } else {
            model
        }
    } else if is_challenge_word(kind) {
        # Button-row / host action form: {"kind":"challenge"|"hint"|...},
        # with {"kind":"answer","value":2} (or "choice"/"name":"2").
        if kind == "answer" or kind == "Answer" {
            value = RocJson.get_number_u64_or(doc, "value", RocJson.get_number_u64_or(doc, "choice", 0))
            picked = if value == 0 { parse_choice(RocJson.get_string_or(doc, "name", "")) } else { value }
            challenge_command(model, "answer ${U64.to_str(picked)}")
        } else {
            challenge_command(model, kind)
        }
    } else {
        # Generic host action envelope: {"kind":"action","action":"hint"}
        # (also "id"/"command" spellings), only for challenge words.
        action_name = first_nonempty([RocJson.get_string_or(doc, "action", ""), RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "command", "")])
        if is_challenge_word(action_name) {
            challenge_command(model, action_name)
        } else {
            model
        }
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
    match cmd.command {
        "" =>
            # A bare digit may not surface as a parsed command; route it
            # from the raw line while a run is live.
            if model.challenge.phase != "idle" and parse_choice(RocText.split_first_word(cmd.raw).first) != 0 and RocText.split_first_word(cmd.raw).rest == "" {
                challenge_command(model, cmd.raw)
            } else {
                model
            }
        "challenge" => challenge_command(model, cmd.raw)
        "play" => challenge_command(model, cmd.raw)
        "Challenge" => challenge_command(model, cmd.raw)
        "Play" => challenge_command(model, cmd.raw)
        "answer" => challenge_command(model, cmd.raw)
        "Answer" => challenge_command(model, cmd.raw)
        "hint" => challenge_command(model, cmd.raw)
        "Hint" => challenge_command(model, cmd.raw)
        "next" => challenge_command(model, cmd.raw)
        "Next" => challenge_command(model, cmd.raw)
        "lab" => challenge_command(model, cmd.raw)
        "Lab" => challenge_command(model, cmd.raw)
        "1" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command" } } else { challenge_command(model, cmd.raw) }
        "2" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command" } } else { challenge_command(model, cmd.raw) }
        "3" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command" } } else { challenge_command(model, cmd.raw) }
        "4" => if model.challenge.phase == "idle" { { ..model, stdio_reply: "ERR: unknown_command" } } else { challenge_command(model, cmd.raw) }
        "quit" =>
            if model.challenge.phase == "idle" {
                { ..model, stdio_reply: "BYE" }
            } else {
                challenge_command(model, cmd.raw)
            }
        "Quit" =>
            if model.challenge.phase == "idle" {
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
        "help" => challenge_command(model, cmd.raw)
        "Help" => challenge_command(model, cmd.raw)
        _ =>
            if model.challenge.phase != "idle" and parse_choice(RocText.split_first_word(cmd.raw).first) != 0 and RocText.split_first_word(cmd.raw).rest == "" {
                challenge_command(model, cmd.raw)
            } else {
                { ..model, stdio_reply: "ERR: unknown_command" }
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

# --- Arcade challenge mode ---------------------------------------------------
#
# Deterministic escalating rounds over the vault domain. The puzzle vault
# is fixed in the prompt text, so a run never reads or mutates the user's
# notes and every host (stdio, world text box, button row, Quake terminal)
# plays the identical game. Correct answers by round: 2, 4, 1, 3, 4.
# Scoring: 100 * round + 25 * streak-before-this-round - hint penalty
# (40 if this attempt used a hint). Perfect run = 1750 (grade S).
# A wrong answer costs one of 3 lives and the round; `next` then retries
# the same round. Losing the last life ends the run (grade D/F).

challenge_rounds : U64
challenge_rounds = 5

challenge_hint_cost : U64
challenge_hint_cost = 40

ChallengeQuestion : {
    prompt : Str,
    choices : List(Str),
    correct : U64,
    hint_text : Str,
}

challenge_question : U64 -> ChallengeQuestion
challenge_question = |round|
    if round == 1 {
        {
            prompt: "Link hunt: Alpha links to [[Beta]]. Gamma links to [[Delta]]. Epsilon links to [[Zeta]]. Eta links to [[Theta]]. Which note links to [[Beta]]?",
            choices: ["Gamma", "Alpha", "Eta", "Epsilon"],
            correct: 2,
            hint_text: "Scan the outgoing links: only one note points at Beta, and it sits early in the Greek alphabet.",
        }
    } else if round == 2 {
        {
            prompt: "Backlink count: Atlas, Birch, Cedar and Elm each link to [[Hub]]. Dune links to [[Other]]. How many backlinks does [[Hub]] have?",
            choices: ["2", "3", "5", "4"],
            correct: 4,
            hint_text: "Count every note whose link target is Hub; ignore the note pointing elsewhere.",
        }
    } else if round == 3 {
        {
            prompt: "Frontmatter tag: the note Field Notes has frontmatter tags: [research, fieldwork] and links to [[Methods]]. Which tag is declared in its frontmatter?",
            choices: ["#research", "#archive", "#draft", "#personal"],
            correct: 1,
            hint_text: "Look inside the YAML tags list, not at the wikilink.",
        }
    } else if round == 4 {
        {
            prompt: "Two-hop trail: Start links to [[Middle]]. Middle links to [[Core]]. Side links to [[Middle]]. Core links to [[Archive]]. Following links from Start, which note is exactly two hops away?",
            choices: ["Middle", "Archive", "Core", "Side"],
            correct: 3,
            hint_text: "Hop one lands on Middle; now follow Middle's outgoing link.",
        }
    } else {
        {
            prompt: "Double link: Aster links to [[Cedar]]. Birch links to [[Cedar]] and [[Dune]]. Cedar links to [[Dune]]. Dune links nowhere. Which note links to BOTH [[Cedar]] and [[Dune]]?",
            choices: ["Aster", "Cedar", "Dune", "Birch"],
            correct: 4,
            hint_text: "Intersect the notes linking to Cedar with the notes linking to Dune.",
        }
    }

challenge_grade : Challenge -> Str
challenge_grade = |ch|
    if ch.phase == "finished_win" {
        if ch.score >= 1600 {
            "S"
        } else if ch.score >= 1300 {
            "A"
        } else if ch.score >= 1000 {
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

parse_choice : Str -> U64
parse_choice = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

is_challenge_word : Str -> Bool
is_challenge_word = |word|
    word == "challenge" or word == "play" or word == "Challenge" or word == "Play"
    or word == "answer" or word == "Answer"
    or word == "hint" or word == "Hint"
    or word == "next" or word == "Next"
    or word == "help" or word == "Help"
    or word == "quit" or word == "Quit"
    or word == "lab" or word == "Lab"

## Raw world text is a challenge command when it starts a run, or when a
## run is live/finished and the text is a challenge word or a bare 1-4.
## Idle raw text keeps its legacy meaning (saved as note content).
is_challenge_text : Model, Str -> Bool
is_challenge_text = |model, text| {
    split = RocText.split_first_word(text)
    word = split.first
    if word == "challenge" or word == "play" or word == "Challenge" or word == "Play" {
        Bool.True
    } else if model.challenge.phase == "idle" {
        Bool.False
    } else {
        is_challenge_word(word) or (parse_choice(word) != 0 and split.rest == "")
    }
}

challenge_help_text : Str
challenge_help_text = "COMMANDS: note <name> <body> | get <name> | backlinks <target> | graph [export] | list | challenge/play | answer <n> or 1-4 | hint | next | quit/lab | help"

## Goal/score/round HUD, shared by the stdio reply and the layout view.
challenge_hud : Model -> Str
challenge_hud = |model| {
    ch = model.challenge
    buttons = "[Challenge] [Hint] [Next] [Help]"
    if ch.phase == "idle" {
        "ARCADE VAULT CHALLENGE\nGoal: clear ${U64.to_str(challenge_rounds)} escalating vault-graph rounds before your 3 lives run out.\nRound: 0/${U64.to_str(challenge_rounds)} Score: 0 Lives: 3 Streak: 0\n${buttons}\nType challenge or play to start; answer <n> or bare 1-4, hint (costs ${U64.to_str(challenge_hint_cost)}), next, quit/lab to exit."
    } else {
        danger = if ch.lives == 1 and (ch.phase == "playing" or ch.phase == "round_lost") {
            "\nDANGER: last life - one more wrong answer ends the run!"
        } else {
            ""
        }
        message_line = if ch.message == "" { "" } else { "\n${ch.message}" }
        body = if ch.phase == "playing" {
            q = challenge_question(ch.round)
            "Q: ${q.prompt}\n1) ${choice_at(q.choices, 0)}\n2) ${choice_at(q.choices, 1)}\n3) ${choice_at(q.choices, 2)}\n4) ${choice_at(q.choices, 3)}\nAnswer with answer <n> or bare 1-4. hint costs ${U64.to_str(challenge_hint_cost)} points off this round; quit/lab exits."
        } else if ch.phase == "round_won" {
            "Round ${U64.to_str(ch.round)} cleared. Type next for a harder round, or quit/lab to exit."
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
    if model.challenge.phase == "idle" {
        # No state mutation while idle: records/snapshot stay legacy-exact.
        { ..model, stdio_reply: text }
    } else {
        with_challenge_reply({ ..model, challenge: { ..model.challenge, message: text } })
    }

challenge_command : Model, Str -> Model
challenge_command = |model, text| {
    split = RocText.split_first_word(text)
    word = split.first
    if word == "challenge" or word == "play" or word == "Challenge" or word == "Play" {
        started = {
            ..model,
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
                message: "CHALLENGE START: 3 lives, streaks pay bonus points. Good hunting!",
            },
        }
        with_challenge_reply(started)
    } else if word == "answer" or word == "Answer" {
        answer_challenge(model, parse_choice(RocText.split_first_word(split.rest).first))
    } else if parse_choice(word) != 0 and split.rest == "" {
        answer_challenge(model, parse_choice(word))
    } else if word == "hint" or word == "Hint" {
        hint_challenge(model)
    } else if word == "next" or word == "Next" {
        next_challenge(model)
    } else if word == "quit" or word == "Quit" or word == "lab" or word == "Lab" {
        if model.challenge.phase == "idle" {
            { ..model, stdio_reply: "LAB Vault (no challenge running). Type challenge to play." }
        } else {
            {
                ..model,
                challenge: idle_challenge,
                stdio_reply: "CHALLENGE_EXIT back in the lab. Final score was ${U64.to_str(model.challenge.score)} (round ${U64.to_str(model.challenge.round)}/${U64.to_str(challenge_rounds)}). Type challenge to play again.",
            }
        }
    } else if word == "help" or word == "Help" {
        if model.challenge.phase == "idle" {
            { ..model, stdio_reply: challenge_help_text }
        } else {
            { ..model, stdio_reply: "${challenge_help_text}\n${challenge_hud(model)}" }
        }
    } else {
        model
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
        if picked == q.correct {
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
                " The correct answer was ${U64.to_str(q.correct)}) ${choice_at(q.choices, q.correct - 1)}."
            } else {
                ""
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
                challenge: { ..ch, message: "HINT (already paid ${U64.to_str(ch.hint_penalty)}): ${q.hint_text}" },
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
        with_challenge_reply({
            ..model,
            challenge: {
                ..ch,
                phase: "playing",
                round: ch.round + 1,
                hint_used: Bool.False,
                hint_penalty: 0,
                message: "Harder round unlocked: round ${U64.to_str(ch.round + 1)} of ${U64.to_str(challenge_rounds)}.",
            },
        })
    } else if ch.phase == "round_lost" {
        with_challenge_reply({
            ..model,
            challenge: {
                ..ch,
                phase: "playing",
                hint_used: Bool.False,
                hint_penalty: 0,
                message: "Retry round ${U64.to_str(ch.round)} - lives left: ${U64.to_str(ch.lives)}.",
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

    # Arcade HUD + declared button row: the HUD text carries the literal
    # [Challenge] [Hint] [Next] [Help] row for text hosts, the Ui.button
    # nodes and Ui.action declarations drive host default controls.
    challenge_panel = Ui.panel("Arcade Challenge", [
        Ui.text(challenge_hud(model)),
        Ui.button("challenge", "Challenge"),
        Ui.button("hint", "Hint"),
        Ui.button("next", "Next"),
        Ui.button("help", "Help"),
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
    # Additive only while a run is live/finished: idle records are
    # byte-identical to the pre-arcade form.
    ch = model.challenge
    challenge_json = if ch.phase == "idle" {
        ""
    } else {
        ",\"challenge\":{\"phase\":${Line.json_quote(ch.phase)},\"round\":${U64.to_str(ch.round)},\"score\":${U64.to_str(ch.score)},\"lives\":${U64.to_str(ch.lives)},\"streak\":${U64.to_str(ch.streak)},\"best_streak\":${U64.to_str(ch.best_streak)},\"cleared\":${U64.to_str(ch.cleared)},\"grade\":${Line.json_quote(challenge_grade(ch))}}"
    }
    "{\"app_id\":\"obsidian\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_note\":${Line.json_quote(model.active_note)},\"notes\":[${notes_json}],\"backlink_edges\":[${edges_json}],\"graph_records\":${graph_j}${challenge_json}}"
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
    # Additive flat ch_* fields only while non-idle, so an idle snapshot
    # is byte-identical to the legacy form and legacy snapshots (no ch_*
    # fields) restore as idle.
    ch = model.challenge
    hint_flag = if ch.hint_used { 1 } else { 0 }
    challenge_json = if ch.phase == "idle" {
        ""
    } else {
        ",\"ch_phase\":${Line.json_quote(ch.phase)},\"ch_round\":${U64.to_str(ch.round)},\"ch_score\":${U64.to_str(ch.score)},\"ch_lives\":${U64.to_str(ch.lives)},\"ch_streak\":${U64.to_str(ch.streak)},\"ch_best\":${U64.to_str(ch.best_streak)},\"ch_cleared\":${U64.to_str(ch.cleared)},\"ch_hint\":${U64.to_str(hint_flag)},\"ch_penalty\":${U64.to_str(ch.hint_penalty)},\"ch_message\":${Line.json_quote(ch.message)}"
    }
    "{\"v\":\"OBS1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_note)},\"notes\":[${notes_j}]${challenge_json}}"
}

## Restore challenge state from additive ch_* fields; absent or unknown
## phase (legacy snapshot) restores idle. Numeric fields are clamped to
## the game's ranges so a hand-edited snapshot cannot wedge the run.
restore_challenge : RocJson -> Challenge
restore_challenge = |doc| {
    phase = RocJson.get_string_or(doc, "ch_phase", "")
    if phase == "playing" or phase == "round_won" or phase == "round_lost" or phase == "finished_win" or phase == "finished_lose" {
        raw_round = RocJson.get_number_u64_or(doc, "ch_round", 1)
        raw_lives = RocJson.get_number_u64_or(doc, "ch_lives", 3)
        {
            phase: phase,
            round: if raw_round == 0 { 1 } else if raw_round > challenge_rounds { challenge_rounds } else { raw_round },
            score: RocJson.get_number_u64_or(doc, "ch_score", 0),
            lives: if raw_lives > 3 { 3 } else { raw_lives },
            streak: RocJson.get_number_u64_or(doc, "ch_streak", 0),
            best_streak: RocJson.get_number_u64_or(doc, "ch_best", 0),
            cleared: RocJson.get_number_u64_or(doc, "ch_cleared", 0),
            hint_used: RocJson.get_number_u64_or(doc, "ch_hint", 0) != 0,
            hint_penalty: RocJson.get_number_u64_or(doc, "ch_penalty", 0),
            message: RocJson.get_string_or(doc, "ch_message", ""),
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
                challenge: restore_challenge(doc),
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
    # Arcade win to completion (answers 2, 4, 1, 3, 4), mixing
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
    and Str.contains(hud_start, "[Challenge] [Hint] [Next] [Help]")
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
    and records(idle) == "{\"app_id\":\"obsidian\",\"events\":0,\"last_participant\":0,\"last_payload\":\"\",\"active_note\":\"\",\"notes\":[],\"backlink_edges\":[],\"graph_records\":\"\"}"
    and Str.contains(snap, "\"ch_phase\":\"playing\"")
    and Str.contains(snap, "\"ch_round\":2")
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
    and stdio_view(idle_digit) == "ERR: unknown_command"
    and Str.contains(stdio_view(idle_hint), "ERR: hint is only available")
    and idle_hint.challenge.phase == "idle"
    and List.is_empty(idle_hint.notes)
    and Str.contains(stdio_view(idle_help), "challenge/play")
    and Str.contains(stdio_view(idle_help), "note <name> <body>")
}

