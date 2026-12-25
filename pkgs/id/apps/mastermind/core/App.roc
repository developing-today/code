import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import kit.Panel

## mastermind: four-peg code breaking with black and white key pegs.
##
## Pure and deterministic: the seed sets the secret code, and the same seed
## and guesses give the same game on every surface.
##
## - The secret is four pegs, each one of six colours: R red, O orange,
##   Y yellow, G green, B blue, P purple. A colour may repeat.
## - Each guess is four colours. It is scored with a black peg for each
##   guess peg of the right colour in the right place, and a white peg for
##   each other guess peg whose colour is still in the secret. A colour scores
##   no more often than it appears in the secret.
## - Four black pegs win. Ten guesses without them lose, and so does
##   `resign`; either way the secret is shown.
## - The secret stays out of the view and the records until the game ends.
## - Illegal commands (a guess of the wrong length or with an unknown
##   colour, any guess after the game ends) are refused with a reason and
##   change nothing.

Score : { black : U64, white : U64 }

Model : {
    seed : U64,
    secret : List(U64),
    guesses : List(List(U64)),
    scores : List(Score),
    resigned : Bool,
    hints : U64,
    undos : U64,
    level : U64,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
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

pegs : U64
pegs = 4

colours : U64
colours = 6

max_rows : U64
max_rows = 10

max_seed : U64
max_seed = 1000000

max_hints : U64
max_hints = 2

hint_cost : U64
hint_cost = 150

undo_cost : U64
undo_cost = 50

## Guesses allowed at a campaign level: ten, minus one per level, floor six.
rows_allowed : U64 -> U64
rows_allowed = |level| if level >= 4 { 6 } else { max_rows - level }

## Live score: what a win on the next guess would pay. Fewer guesses,
## hints and undos keep more of the thousand; a win banks at least 100.
live_score : Model -> U64
live_score = |model| {
    used = List.len(model.guesses)
    gross = 1000 + model.level * 100
    cost = used * 80 + model.hints * hint_cost + model.undos * undo_cost
    if gross > cost + 100 { gross - cost } else { 100 }
}

max_journal : U64
max_journal = 200

## The colour letters, in order: 1 is R, 6 is P.
letters : List(Str)
letters = ["R", "O", "Y", "G", "B", "P"]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(norm_seed(seed))

## Seeds run from 1 to 1000000; any seed maps onto one of them.
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % max_seed + 1 }

deal : U64 -> Model
deal = |seed| deal_at(seed, 0)

## A deal at a campaign level: each level won shaves one guess off the
## allowance (floor six), so `next` after a win is a real step up.
deal_at : U64, U64 -> Model
deal_at = |seed, level| {
    fresh = {
        seed: seed,
        secret: secret_of(seed),
        guesses: [],
        scores: [],
        resigned: Bool.False,
        hints: 0,
        undos: 0,
        level: level,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    logged = log(fresh, "code ${U64.to_str(seed)}")
    { ..logged, last_msg: "NEW code ${U64.to_str(seed)} level ${U64.to_str(level + 1)}: guess four colours of R O Y G B P in ${U64.to_str(rows_allowed(level))} guesses" }
}

## The secret for a seed: four draws from a linear congruential generator,
## taking the high bits of each state.
secret_of : U64 -> List(U64)
secret_of = |seed| {
    drawn = List.fold(RocList.indices(pegs), { state: seed, code: [] }, |acc, _| {
        state = (acc.state * 1103515245 + 12345) % 2147483648
        { state: state, code: List.append(acc.code, (state / 65536) % colours + 1) }
    })
    drawn.code
}

## Black pegs for right colour and place, white pegs for right colour in the
## wrong place, each colour counted no more often than the secret holds it.
score : List(U64), List(U64) -> Score
score = |secret, guess| {
    black = List.len(List.keep_if(RocList.indices(pegs), |i| at(secret, i) == at(guess, i)))
    common = List.sum(List.map(RocList.indices(colours), |k| {
        in_secret = count_of(secret, k + 1)
        in_guess = count_of(guess, k + 1)
        if in_secret < in_guess { in_secret } else { in_guess }
    }))
    { black: black, white: common - black }
}

count_of : List(U64), U64 -> U64
count_of = |code, colour| List.len(List.keep_if(code, |c| c == colour))

## A code from text: letters R O Y G B P in either case, or digits 1 to 6,
## with spaces ignored. Unknown characters read as 0.
parse_code : Str -> List(U64)
parse_code = |text| List.map(List.keep_if(Str.to_utf8(text), |b| b != 32), colour_of)

colour_of : U8 -> U64
colour_of = |b| {
    up = if b >= 97 and b <= 122 { b - 32 } else { b }
    if up >= 49 and up <= 54 {
        (up - 48).to_u64()
    } else if up == 82 {
        1
    } else if up == 79 {
        2
    } else if up == 89 {
        3
    } else if up == 71 {
        4
    } else if up == 66 {
        5
    } else if up == 80 {
        6
    } else {
        0
    }
}

code_text : List(U64) -> Str
code_text = |code| Str.join_with(List.map(code, |c| List.get(letters, c - 1) ?? "?"), "")

score_text : Score -> Str
score_text = |s| "${U64.to_str(s.black)} black ${U64.to_str(s.white)} white"

wants : Model -> Str
wants = |_model| "{}"

## ---- state -------------------------------------------------------------------

won : Model -> Bool
won = |model| List.any(model.scores, |s| s.black == pegs)

lost : Model -> Bool
lost = |model| !won(model) and (model.resigned or List.len(model.guesses) >= rows_allowed(model.level))

over : Model -> Bool
over = |model| won(model) or lost(model)

outcome : Model -> Str
outcome = |model| if won(model) { "won" } else if lost(model) { "lost" } else { "in_progress" }

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "guess" => handle_guess(model, cmd.args)
        "g" => handle_guess(model, cmd.args)
        "resign" => handle_resign(model)
        "hint" => handle_hint(model)
        "undo" => handle_undo(model)
        "next" => handle_next(model)
        "new" => handle_new(model, cmd.args)
        "restart" => restarted(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE mastermind" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: guess <four colours> | hint | undo | next | resign | new [seed] | restart | quit. Colours are R O Y G B P, or 1 to 6, as in guess RGBY or g 1 2 3 4. Hint reveals one peg (-150 score, max 2); undo takes back a guess (-50); next after a win deals a harder code with one fewer guess."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { model.seed % max_seed + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else {
        deal(seed)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = deal_at(model.seed, model.level)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

## Why a guess is refused, or "".
guess_refusal : Model, List(Str), List(U64) -> Str
guess_refusal = |model, args, guess| {
    if over(model) {
        "game_over ${outcome(model)}"
    } else if List.is_empty(args) {
        "usage guess <four colours>"
    } else if List.len(guess) != pegs {
        "wrong_length ${U64.to_str(List.len(guess))} need 4"
    } else if List.any(guess, |c| c == 0) {
        "unknown_colour use R O Y G B P"
    } else {
        ""
    }
}

handle_guess : Model, List(Str) -> Model
handle_guess = |model, args| {
    guess = parse_code(Str.join_with(args, ""))
    refusal = guess_refusal(model, args, guess)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else {
        added = played(model, guess)
        row = List.len(added.guesses)
        s = score(added.secret, guess)
        logged = log(added, "${U64.to_str(row)}. ${code_text(guess)} ${score_text(s)}")
        if won(logged) {
            { ..logged, last_msg: "WON in ${U64.to_str(row)} guesses: ${code_text(guess)}" }
        } else if lost(logged) {
            { ..logged, last_msg: "LOST: the code was ${code_text(logged.secret)}" }
        } else {
            { ..logged, last_msg: "GUESS ${U64.to_str(row)} ${code_text(guess)}: ${score_text(s)}" }
        }
    }
}

## The model with one more scored guess.
played : Model, List(U64) -> Model
played = |model, guess| { ..model, guesses: List.append(model.guesses, guess), scores: List.append(model.scores, score(model.secret, guess)) }

handle_resign : Model -> Model
handle_resign = |model| {
    if over(model) {
        { ..model, last_msg: "ERROR: game_over ${outcome(model)}" }
    } else {
        gave_up = log({ ..model, resigned: Bool.True }, "resigned")
        { ..gave_up, last_msg: "LOST: the code was ${code_text(gave_up.secret)}" }
    }
}

## Reveal one peg (the first not yet hinted), at a score cost. The peg
## shows in the board line; the rest of the secret stays hidden.
handle_hint : Model -> Model
handle_hint = |model| {
    if over(model) {
        { ..model, last_msg: "ERROR: game_over ${outcome(model)}" }
    } else if model.hints >= max_hints {
        { ..model, last_msg: "ERROR: no_hints_left max ${U64.to_str(max_hints)}" }
    } else {
        pos = model.hints
        colour = code_text([at(model.secret, pos)])
        logged = log({ ..model, hints: model.hints + 1 }, "hint peg ${U64.to_str(pos + 1)} is ${colour}")
        { ..logged, last_msg: "HINT peg ${U64.to_str(pos + 1)} is ${colour} (-${U64.to_str(hint_cost)} score)" }
    }
}

## Take back the last guess at a small score cost. Resigning and winning
## are final; running out of guesses can be undone.
handle_undo : Model -> Model
handle_undo = |model| {
    if won(model) or model.resigned {
        { ..model, last_msg: "ERROR: game_over ${outcome(model)}" }
    } else if List.is_empty(model.guesses) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        logged = log({ ..model, guesses: List.drop_last(model.guesses, 1), scores: List.drop_last(model.scores, 1), undos: model.undos + 1 }, "undo")
        { ..logged, last_msg: "UNDO guess taken back (-${U64.to_str(undo_cost)} score), ${U64.to_str(List.len(logged.guesses))}/${U64.to_str(rows_allowed(logged.level))} used" }
    }
}

## After a win, the next code is one level harder.
handle_next : Model -> Model
handle_next = |model| {
    if !won(model) {
        { ..model, last_msg: "ERROR: next needs a win first" }
    } else {
        deal_at(model.seed % max_seed + 1, model.level + 1)
    }
}

# --- Views ---------------------------------------------------------------------

## The secret as shown to the player: hidden until the game ends.
secret_shown : Model -> Str
secret_shown = |model| {
    if over(model) {
        code_text(model.secret)
    } else {
        Str.join_with(List.map_with_index(model.secret, |c, i| if i < model.hints { code_text([c]) } else { "?" }), "")
    }
}

rows_text : Model -> List(Str)
rows_text = |model| List.map_with_index(model.guesses, |g, i| {
    s = List.get(model.scores, i) ?? { black: 0, white: 0 }
    "${U64.to_str(i + 1)}. ${code_text(g)}  ${score_text(s)}"
})

projection : Model -> List(Str)
projection = |model| List.concat(["secret: ${secret_shown(model)}"], rows_text(model))

status_line : Model -> Str
status_line = |model| "MASTERMIND code=${U64.to_str(model.seed)} level=${U64.to_str(model.level + 1)} guesses=${U64.to_str(List.len(model.guesses))}/${U64.to_str(rows_allowed(model.level))} score=${U64.to_str(live_score(model))} hints=${U64.to_str(model.hints)}/${U64.to_str(max_hints)} ${outcome(model)}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Mastermind", [
            Ui.heading(1, "Mastermind code ${U64.to_str(model.seed)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Board", [Ui.list("ordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("mastermind", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Mastermind", root, [
        Ui.action("guess", "guess", "Guess"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next code"),
        Ui.action("resign", "resign", "Resign"),
        Ui.action("new", "new", "New code"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records show the guesses and their scores; the secret only once the game
## has ended.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("mastermind") },
    { key: "code", value: num(model.seed) },
    { key: "secret", value: RocJson.String(secret_shown(model)) },
    { key: "guesses", value: RocJson.Array(List.map(model.guesses, |g| RocJson.String(code_text(g)))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Array([num(s.black), num(s.white)]))) },
    { key: "rows_left", value: num(rows_allowed(model.level) - List.len(model.guesses)) },
    { key: "score", value: num(live_score(model)) },
    { key: "level", value: num(model.level + 1) },
    { key: "hints", value: num(model.hints) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("mastermind") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(outcome(model)) },
            { key: "summary", value: RocJson.String("${U64.to_str(List.len(model.guesses))} of ${U64.to_str(rows_allowed(model.level))} guesses used, score ${U64.to_str(live_score(model))}") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("MASTERMIND1") },
    { key: "seed", value: num(model.seed) },
    { key: "guesses", value: RocJson.Array(List.map(model.guesses, |g| RocJson.String(code_text(g)))) },
    { key: "resigned", value: RocJson.Bool(model.resigned) },
    { key: "hints", value: num(model.hints) },
    { key: "undos", value: num(model.undos) },
    { key: "level", value: num(model.level) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore deals the seed again and replays the guesses, so the scores are
## recomputed, never read. It refuses a snapshot whose guesses are not four
## known colours, that has more than ten of them, or that goes on after a
## win, and deals code 1 instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "MASTERMIND1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            guesses = List.map(RocJson.get_array_or(obj, "guesses", []), |g| parse_code(RocJson.as_string_or(g, "")))
            resigned = RocJson.get_bool_or(obj, "resigned", Bool.False)
            shape_ok = seed >= 1 and seed <= max_seed and List.len(guesses) <= max_rows and RocJson.get_u64_or(obj, "hints", 0) <= max_hints and List.all(guesses, |g| List.len(g) == pegs and !List.any(g, |c| c == 0))
            if !shape_ok {
                init(0)
            } else {
                replayed = List.fold(guesses, { model: deal_at(seed, RocJson.get_u64_or(obj, "level", 0)), ok: Bool.True }, |acc, g| {
                    if won(acc.model) { { model: acc.model, ok: Bool.False } } else { { model: played(acc.model, g), ok: acc.ok } }
                })
                if !replayed.ok or (resigned and won(replayed.model)) {
                    init(0)
                } else {
                    {
                        ..replayed.model,
                        resigned: resigned,
                        hints: RocJson.get_u64_or(obj, "hints", 0),
                        undos: RocJson.get_u64_or(obj, "undos", 0),
                        journal: Panel.journal_read(obj, max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY mastermind")),
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}



# --- Tests ---------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

codes : Str -> List(U64)
codes = |text| parse_code(text)

# The seed sets the secret, the same way every time.
expect {
    m = init(3)
    code_text(m.secret) == "PGGY"
    and code_text(init(1).secret) == "YBGO"
    and code_text(init(42).secret) == "OPPG"
    and init(3) == m
    and init(0).seed == 1
    and init(1000001).seed == 1
    and m.last_msg == "NEW code 3 level 1: guess four colours of R O Y G B P in 10 guesses"
    and play(m, ["new"]).seed == 4
    and code_text(play(m, ["new 42"]).secret) == "OPPG"
    and play(m, ["new 0"]).last_msg == "ERROR: invalid_seed 1 to 1000000"
}

# Every secret is four pegs of the six colours, and all six turn up.
expect {
    secrets = List.map(List.map(RocList.indices(300), |s| s + 1), secret_of)
    List.all(secrets, |c| List.len(c) == 4 and List.all(c, |p| p >= 1 and p <= 6))
    and List.all(List.map(RocList.indices(6), |k| k + 1), |k| List.any(secrets, |c| List.any(c, |p| p == k)))
}

# Scoring: black for place and colour, white for colour only, and no colour
# scores more often than the secret holds it.
expect score(codes("RGBY"), codes("RGBY")) == { black: 4, white: 0 }
expect score(codes("RRGG"), codes("GGRR")) == { black: 0, white: 4 }
expect score(codes("RRGB"), codes("RRRR")) == { black: 2, white: 0 }
expect score(codes("RGBB"), codes("BBBR")) == { black: 1, white: 2 }
expect score(codes("ROYG"), codes("BPBP")) == { black: 0, white: 0 }
expect score(codes("RRRR"), codes("RORO")) == { black: 2, white: 0 }
expect score(codes("YGRO"), codes("ROYG")) == { black: 0, white: 4 }

# Codes read as letters in either case or as digits, with spaces ignored.
expect codes("rOyG") == [1, 2, 3, 4]
expect codes("1 2 5 6") == [1, 2, 5, 6]
expect codes("RXG") == [1, 0, 4]

# A guess is scored, and the secret stays hidden while the game goes on.
expect {
    m = play(init(3), ["guess RRRR", "g g 1 y y"])
    m.scores == [{ black: 0, white: 0 }, { black: 1, white: 1 }]
    and m.last_msg == "GUESS 2 GRYY: 1 black 1 white"
    and List.any(projection(m), |l| l == "secret: ????")
    and List.any(projection(m), |l| l == "2. GRYY  1 black 1 white")
    and outcome(m) == "in_progress"
}

# Illegal commands are refused with a reason and change nothing else.
expect {
    m = play(init(3), ["guess RRRR"])
    quiet = |r| { ..r, last_msg: "", steps: 0 }
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(play(m, ["guess"]), "usage guess <four colours>")
    and same(play(m, ["guess RGB"]), "wrong_length 3 need 4")
    and same(play(m, ["guess RGBYO"]), "wrong_length 5 need 4")
    and same(play(m, ["guess RGBX"]), "unknown_colour use R O Y G B P")
    and same(play(m, ["guess 1 2 3 7"]), "unknown_colour use R O Y G B P")
    and same(play(m, ["shuffle"]), "unknown_command shuffle")
}

# Guessing the secret wins, and nothing more can be played.
expect {
    m = play(init(3), ["guess RRRR", "guess PGGY"])
    won(m)
    and m.last_msg == "WON in 2 guesses: PGGY"
    and play(m, ["guess RRRR"]).last_msg == "ERROR: game_over won"
    and play(m, ["resign"]).last_msg == "ERROR: game_over won"
    and List.any(projection(m), |l| l == "secret: PGGY")
    and Str.contains(records(m), "\"outcome\":\"won\"")
}

# Ten wrong guesses lose and show the secret; so does resigning.
expect {
    m = play(init(3), List.map(RocList.indices(10), |_| "guess RRRR"))
    r = play(init(3), ["guess RRRR", "resign"])
    lost(m)
    and m.last_msg == "LOST: the code was PGGY"
    and play(m, ["guess PGGY"]).last_msg == "ERROR: game_over lost"
    and Str.contains(records(m), "\"secret\":\"PGGY\"")
    and lost(r)
    and r.last_msg == "LOST: the code was PGGY"
    and Str.contains(records(r), "\"outcome\":\"lost\"")
    and List.len(play(init(3), List.map(RocList.indices(9), |_| "guess RRRR")).guesses) == 9
    and !over(play(init(3), List.map(RocList.indices(9), |_| "guess RRRR")))
}

# While the game goes on, the records and the view do not depend on the
# secret: a different secret with the same scores reads the same.
expect {
    script = ["guess RRRR", "guess OOOO", "guess YYYY", "guess GGGG", "guess BBBB"]
    List.all(List.map(RocList.indices(List.len(script) + 1), |k| play(init(3), List.take_first(script, k))), |m| {
        blind = { ..m, secret: [6, 6, 6, 6] }
        !over(m) and records(blind) == records(m) and view(blind) == view(m) and !Str.contains(records(m), "PGGY")
    })
}

# Snapshots round-trip at every step of a scripted game, and the restored
# game finishes as the uninterrupted one did.
expect {
    start = init(42)
    script = ["guess RRRR", "help", "guess OOOO", "guess 1 2 3", "guess PPPP", "guess OPGP", "guess OPPG", "guess RRRR"]
    finish = play(start, script)
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = play(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and play(restore(snapshot(play(start, List.take_first(script, 3)))), List.drop_first(script, 3)) == finish
    and won(finish)
    and finish.last_msg == "ERROR: game_over won"
    and restore(snapshot(play(start, ["guess RRRR", "resign"]))) == play(start, ["guess RRRR", "resign"])
}

# A restore refuses broken snapshots and deals code 1 instead.
expect {
    start = play(init(42), ["guess RRRR"])
    won_twice = { ..start, guesses: [codes("OPPG"), codes("RRRR")] }
    too_many = { ..start, guesses: List.map(RocList.indices(11), |_| codes("RRRR")) }
    bad_colour = Str.join_with(Str.split_on(snapshot(start), "\"RRRR\""), "\"RRXR\"")
    restore(snapshot(won_twice)) == init(0)
    and restore(snapshot(too_many)) == init(0)
    and restore(bad_colour) == init(0)
    and restore(snapshot({ ..start, seed: 0 })) == init(0)
    and restore(snapshot({ ..start, guesses: [codes("OPPG")], resigned: Bool.True })) == init(0)
    and restore("junk") == init(0)
}

# A long run of mixed commands never breaks the rules: at most ten guesses,
# a score for each, and the game ends exactly when it should.
expect {
    lines = ["guess RGBY", "g 6 5 4 3", "resign", "new", "guess OOPP", "restart", "guess Y", "guess YBGO", "new 7", "guess BYYR", "guess RRRR"]
    List.all(RocList.indices(List.len(lines) + 1), |k| {
        m = play(init(1), List.take_first(lines, k))
        List.len(m.guesses) <= 10 and List.len(m.scores) == List.len(m.guesses) and over(m) == (won(m) or lost(m))
    })
}

# Hint reveals one peg at a score cost, capped; undo takes a guess back;
# next after a win deals a harder code. All snapshot-safe.
expect {
    m = play(init(3), ["hint"])
    m.hints == 1
    and Str.contains(m.last_msg, "HINT peg 1 is P")
    and List.any(projection(m), |l| l == "secret: P???")
    and live_score(m) == 850
    and play(m, ["hint", "hint"]).last_msg == "ERROR: no_hints_left max 2"
    and restore(snapshot(play(m, ["guess RRRR"]))) == play(m, ["guess RRRR"])
}
expect {
    m = play(init(3), ["guess RRRR", "guess OOOO", "undo"])
    List.len(m.guesses) == 1 and m.undos == 1
    and live_score(m) == 1000 - 80 - 50
    and play(init(3), ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and restore(snapshot(m)) == m
}
expect {
    m = play(init(3), ["guess PGGY", "next"])
    m.level == 1 and m.seed == 4 and rows_allowed(m.level) == 9
    and rows_allowed(9) == 6
    and play(init(3), ["next"]).last_msg == "ERROR: next needs a win first"
    and restore(snapshot(play(m, ["guess RRRR"]))) == play(m, ["guess RRRR"])
}
# Undo resurrects a rows-exhausted loss but not a resign or a win.
expect {
    m = play(init(3), List.map(RocList.indices(10), |_| "guess RRRR"))
    lost(m) and !over(play(m, ["undo"]))
    and play(play(init(3), ["guess RRRR", "resign"]), ["undo"]).last_msg == "ERROR: game_over lost"
}
