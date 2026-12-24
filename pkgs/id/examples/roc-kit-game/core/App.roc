## Pure seeded game starter built on the shared kits: a hidden number from a
## seed (`Rng`), a save that restores by replaying its keys (`Tape`), the
## completion record playthroughs read (`Record`), and the line commands every
## app shares (`Commands`, `Panel`). It implements the 8-function ABI v1
## program record and the 3-function `App.stdio_program` adapter.
## ABI specs: `../../roc-world/ABI.md` (`plaza_*`, 16 exports), `../../roc-web-wasm/ABI.md`
## (`web_*`, 14 exports), and `../../roc-stdio/platform.roc` (3-callback native stdio).
import kit.Commands
import kit.Panel
import midway.Tape
import midway.Record
import rng.Rng

## One round shared by the semantic and plain-text hosts.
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

Model : {
    seed : U64,
    difficulty : U64,
    hidden : U64,
    guess : U64,
    misses : U64,
    phase : Str,
    path : Str,
    message : Str,
    ok : Bool,
}

title = "Number Hunt"
app_id = "number-hunt"
help = "Find the hidden number. Press + or - to move your guess and x to check it. You have five misses. Enter level 2 or level 3 before your first move for a wider range, or reset to start over."

## Each save starts with this tag, so another game's save never loads here.
tag : Str
tag = "NH1"

seed_count : U64
seed_count = 90

max_path : U64
max_path = 200

max_misses : U64
max_misses = 5

## The highest number on each level.
span : U64 -> U64
span = |difficulty| if difficulty == 2 { 19 } else if difficulty == 3 { 49 } else { 9 }

## A fresh round. The same seed and level always hide the same number.
start : U64, U64 -> Model
start = |seed, difficulty| {
    drawn = Rng.park_miller_sample(seed + 1, span(difficulty))
    {
        seed,
        difficulty,
        hidden: drawn.index + 1,
        guess: 1,
        misses: 0,
        phase: "in_progress",
        path: "",
        message: "Find the hidden number from 1 to ${span(difficulty).to_str()}.",
        ok: Bool.True,
    }
}

init : U64 -> Model
init = |seed| start(seed % seed_count, 1)

wants : Model -> Str
wants = |_model| "{}"

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 40) {
    TooLong => reject(model, "Use at most 40 UTF-8 bytes. Enter help for the keys.")
    Multiline => reject(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => start(model.seed, model.difficulty)
    Example => { ..model, ok: Bool.True, message: "Try + + x to check 3." }
    Submit(words) => {
        verb = Commands.arg(words, 0)
        if List.len(words) == 2 and verb == "level" {
            level(model, Commands.arg(words, 1))
        } else if List.len(words) != 1 {
            reject(model, "Use +, -, x, level 1 to 3, reset or help.")
        } else if model.phase != "in_progress" {
            reject(model, "The round is over. Enter reset to play again.")
        } else if verb == "+" {
            if model.guess >= span(model.difficulty) { reject(model, "That is already the highest number.") } else { accept({ ..model, guess: model.guess + 1, message: "Guess ${(model.guess + 1).to_str()}." }, verb) }
        } else if verb == "-" {
            if model.guess <= 1 { reject(model, "That is already the lowest number.") } else { accept({ ..model, guess: model.guess - 1, message: "Guess ${(model.guess - 1).to_str()}." }, verb) }
        } else if verb == "x" {
            accept(check(model), verb)
        } else {
            reject(model, "Use +, -, x, level 1 to 3, reset or help.")
        }
    }
}

## Record an accepted key on the tape, and end the round if the tape is full.
accept : Model, Str -> Model
accept = |model, key| Tape.capped({ ..model, path: "${model.path}${key}", ok: Bool.True }, max_path)

check : Model -> Model
check = |model|
    if model.guess == model.hidden {
        { ..model, phase: "won", message: "Found it: ${model.hidden.to_str()}." }
    } else {
        misses = model.misses + 1
        hint = if model.guess < model.hidden { "Higher" } else { "Lower" }
        if misses >= max_misses {
            { ..model, misses, phase: "lost", message: "Out of misses. It was ${model.hidden.to_str()}." }
        } else {
            { ..model, misses, message: "${hint} than ${model.guess.to_str()}." }
        }
    }

level : Model, Str -> Model
level = |model, text|
    if !Str.is_empty(model.path) {
        reject(model, "Change the level before your first move.")
    } else {
        match U64.from_str(text) {
            Ok(picked) if picked >= 1 and picked <= 3 => start(model.seed, picked)
            _ => reject(model, "Use level 1, level 2 or level 3.")
        }
    }

score : Model -> U64
score = |model| if model.phase == "won" { 100 - 10 * model.misses } else { 0 }

panel : Model -> Panel.Data
panel = |model| {
    app_id,
    title,
    lines: [
        "Guess: ${model.guess.to_str()} of 1 to ${span(model.difficulty).to_str()}",
        "Misses: ${model.misses.to_str()} of ${max_misses.to_str()}   Level: ${Record.level_name(model.difficulty)}",
    ],
    message: model.message,
    ok: model.ok,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), [
    { id: "down", action: "-", label: "Lower guess" },
    { id: "up", action: "+", label: "Raise guess" },
    { id: "check", action: "x", label: "Check guess" },
    { id: "help", action: "help", label: "How to play" },
    { id: "reset", action: "reset", label: "Start over" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Record.completion({
    app_id,
    title,
    phase: model.phase,
    level: Record.level_name(model.difficulty),
    difficulty: model.difficulty,
    score: score(model),
    fields: [{ name: "misses", value: model.misses }, { name: "guess", value: model.guess }],
})

## The save is the seed, the level and every accepted key.
snapshot : Model -> Str
snapshot = |model| Tape.write(tag, model.seed, model.difficulty, model.path)

## Restore by replaying the keys; any edited or foreign save starts over.
restore : Str -> Model
restore = |text| Tape.replay(text, tag, { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## Press `key` `count` times.
press : Model, Str, U64 -> Model
press = |model, key, count| List.fold(List.repeat(key, count), model, |m, k| update(m, 1, k))

expect {
    m = init(0)
    m.hidden >= 1 and m.hidden <= 9 and m.guess == 1 and m.phase == "in_progress"
}
expect init(7) == init(97)

# Walking up to the hidden number and checking it wins with full marks.
expect {
    m = init(4)
    won = update(press(m, "+", m.hidden - 1), 1, "x")
    won.phase == "won" and score(won) == 100 and Str.contains(records(won), "\"result_kind\":\"completion\"")
}

# Five wrong checks lose the round, and keys after that are refused.
expect {
    m = init(4)
    wrong = if m.hidden == 1 { update(m, 1, "+") } else { m }
    lost = press(wrong, "x", 5)
    lost.phase == "lost" and (update(lost, 1, "+")).ok == Bool.False
}

# A refused key leaves the tape alone, so the save still restores exactly.
expect {
    m = update(update(update(init(12), 1, "-"), 1, "+"), 1, "x")
    restore(snapshot(m)) == m and m.path == "+x"
}
expect restore("NH1101q") == init(0) and restore("XX1101") == init(0)

expect (update(init(3), 1, "level 3")).difficulty == 3
expect (update(update(init(3), 1, "+"), 1, "level 2")).ok == Bool.False
expect (update(init(3), 1, "help")).message == help
