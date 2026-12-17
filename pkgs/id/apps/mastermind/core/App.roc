import lib.Ui
import lib.Line
import lib.RocJson

## mastermind: break a secret code of four pegs over six colours in ten
## guesses. Each guess is scored with black pegs for the right colour in the
## right place and white pegs for a right colour in the wrong place, never
## counting a colour more often than the code holds it.
##
## Pure and deterministic: each code is drawn from the match seed and the
## game number, never from a clock, so the same commands give the same game
## on every platform.
##
## - Colours are red, green, blue, yellow, orange and purple, written
##   `R G B Y O P`. A code may repeat a colour.
## - `guess RGBY` (or `guess r g b y`) scores a guess. Four black pegs win;
##   a tenth guess that misses loses and shows the code.
## - `next` deals the next code once a game is over. The tally counts games
##   won and lost and the guesses spent on the wins.
## - Every view is a projection for one viewer, picked with `as`. The
##   breaker `p1` and a spectator see the guesses and pegs but never the
##   code until the game is over; the `maker` sees the code all along.
##   Records name the code only once the game is over.

Model : {
    seed : U64,
    game : U64,
    code : List(U64),
    guesses : List(List(U64)),
    phase : Str,
    won : U64,
    lost : U64,
    spent : U64,
    viewer : Str,
    moves : List(Str),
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

max_journal : U64
max_journal = 40

max_moves : U64
max_moves = 5000

viewers : List(Str)
viewers = ["p1", "maker", "spectator"]

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        seed: seed,
        game: 0,
        code: [],
        guesses: [],
        phase: "guess",
        won: 0,
        lost: 0,
        spent: 0,
        viewer: viewer,
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Codes -----------------------------------------------------------------------

colour_letters : List(U8)
colour_letters = Str.to_utf8("RGBYOP")

colour_words : List(Str)
colour_words = ["red", "green", "blue", "yellow", "orange", "purple"]

code_text : List(U64) -> Str
code_text = |code| bytes_to_str(List.map(code, |k| List.get(colour_letters, k) ?? 63))

words_text : List(U64) -> Str
words_text = |code| Str.join_with(List.map(code, |k| List.get(colour_words, k) ?? "?"), " ")

## `RGBY`, `rgby` or `r g b y`: four colour letters. Empty when it is not a
## code.
parse_code : Str -> List(U64)
parse_code = |text| {
    bytes = List.keep_if(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), |b| b != 32)
    found = List.map(bytes, |b| List.fold(seq(colours), colours, |hit, k| if (List.get(colour_letters, k) ?? 0) == b { k } else { hit }))
    if List.len(found) == pegs and List.all(found, |k| k < colours) { found } else { [] }
}

## The secret for a game: four colours drawn from the seed and the game
## number.
secret : U64, U64 -> List(U64)
secret = |seed, game| {
    start = { out: [], rng: xorshift(seed * 2654435761 + game * 40503 + 7) }
    drawn = List.fold(seq(pegs), start, |acc, _| {
        next = xorshift(acc.rng)
        { out: List.append(acc.out, (next / 1024) % colours), rng: next }
    })
    drawn.out
}

count_of : List(U64), U64 -> U64
count_of = |list, k| List.len(List.keep_if(list, |x| x == k))

## Black and white pegs for a guess against a code.
score : List(U64), List(U64) -> { black : U64, white : U64 }
score = |code, guess| {
    black = List.len(List.keep_if(seq(pegs), |i| (List.get(code, i) ?? 98) == (List.get(guess, i) ?? 99)))
    common = List.fold(seq(colours), 0.U64, |acc, k| {
        a = count_of(code, k)
        b = count_of(guess, k)
        least = if a < b { a } else { b }
        acc + least
    })
    { black: black, white: common - black }
}

pegs_text : List(U64), List(U64) -> Str
pegs_text = |code, guess| {
    s = score(code, guess)
    "${U64.to_str(s.black)} black ${U64.to_str(s.white)} white"
}

# --- Deal ------------------------------------------------------------------------

deal : Model -> Model
deal = |model| {
    game = model.game + 1
    dealt = log({ ..model, game: game, code: secret(model.seed, game), guesses: [], phase: "guess" }, "game ${U64.to_str(game)}: a new code is set")
    { ..dealt, last_msg: "DEAL game ${U64.to_str(game)} guess four of R G B Y O P" }
}

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "guess" => act(model, "guess ${Str.join_with(cmd.args, "")}")
        "next" => act(model, "next")
        "new" => handle_new(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE mastermind" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|maker|spectator | guess <four of R G B Y O P> | next | new <seed> | quit. Black pegs are right colour and place, white pegs right colour wrong place"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(viewers, |v| v == who) {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, seed_text| {
    seed = parse_u64_or(seed_text, 0)
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(seed % 1000000007, model.viewer)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## One move by the breaker, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, Str -> Model
act = |model, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if model.viewer != "p1" {
        fail(model, "only_p1_guesses")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match arg(words, 0) {
            "guess" => do_guess(model, arg(words, 1))
            "next" => do_next(model)
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")) }
        }
    }
}

do_guess : Model, Str -> Model
do_guess = |model, text| {
    guess = parse_code(text)
    if model.phase != "guess" {
        fail(model, "game_over_say_next")
    } else if List.is_empty(guess) {
        fail(model, "four_of_RGBYOP")
    } else {
        row = List.len(model.guesses) + 1
        s = score(model.code, guess)
        placed = { ..model, guesses: List.append(model.guesses, guess) }
        said = "GUESS ${U64.to_str(row)} ${code_text(guess)} ${pegs_text(model.code, guess)}"
        if s.black == pegs {
            done = log({ ..placed, phase: "won", won: model.won + 1, spent: model.spent + row }, "game ${U64.to_str(model.game)} broken in ${U64.to_str(row)}")
            { ..done, last_msg: "${said} WON in ${U64.to_str(row)} CODE ${code_text(model.code)}" }
        } else if row >= max_rows {
            done = log({ ..placed, phase: "lost", lost: model.lost + 1 }, "game ${U64.to_str(model.game)} lost, the code was ${code_text(model.code)}")
            { ..done, last_msg: "${said} LOST CODE ${code_text(model.code)}" }
        } else {
            logged = log(placed, "guess ${U64.to_str(row)}: ${pegs_text(model.code, guess)}")
            { ..logged, last_msg: "${said} ${U64.to_str(max_rows - row)} left" }
        }
    }
}

do_next : Model -> Model
do_next = |model| {
    if model.phase == "guess" {
        fail(model, "game_in_progress")
    } else {
        deal(model)
    }
}

# --- Projection ----------------------------------------------------------------

over : Model -> Bool
over = |model| model.phase != "guess"

tally : Model -> Str
tally = |model| "won ${U64.to_str(model.won)}, lost ${U64.to_str(model.lost)}, guesses on wins ${U64.to_str(model.spent)}"

## The lines one viewer may see: the code only for the maker, or for anyone
## once the game is over.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    rows = List.map_with_index(model.guesses, |g, i| "row ${U64.to_str(i + 1)}: ${code_text(g)} ${pegs_text(model.code, g)}")
    code_line = if over(model) or viewer == "maker" { ["code: ${code_text(model.code)} (${words_text(model.code)})"] } else { ["code: ? ? ? ?"] }
    state = if model.phase == "won" {
        "broken in ${U64.to_str(List.len(model.guesses))}; say next for another code"
    } else if model.phase == "lost" {
        "out of guesses; say next for another code"
    } else {
        "${U64.to_str(max_rows - List.len(model.guesses))} guesses left"
    }
    List.concat(List.concat(["game ${U64.to_str(model.game)}: ${state}", "tally: ${tally(model)}"], code_line), if List.is_empty(rows) { ["no guesses yet"] } else { rows })
}

status_line : Model -> Str
status_line = |model| "MASTERMIND viewer=${model.viewer} game=${U64.to_str(model.game)} phase=${model.phase} row=${U64.to_str(List.len(model.guesses))} won=${U64.to_str(model.won)} lost=${U64.to_str(model.lost)}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Mastermind", [
            Ui.heading(1, "Mastermind as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Board", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("mastermind", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Mastermind", root, [
        Ui.action("next", "next", "Next code"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore ------------------------------------------------

## Records carry the guesses, their pegs, the tally and the journal; the
## code appears only once the game is over.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object(List.concat(
    [
        { key: "app_id", value: RocJson.String("mastermind") },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "game", value: num(model.game) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "guesses", value: RocJson.Array(List.map(model.guesses, |g| RocJson.String("${code_text(g)} ${pegs_text(model.code, g)}"))) },
        { key: "won", value: num(model.won) },
        { key: "lost", value: num(model.lost) },
        { key: "guesses_on_wins", value: num(model.spent) },
        { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
        { key: "steps", value: num(model.steps) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("mastermind") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
                { key: "outcome", value: RocJson.String(if over(model) { model.phase } else { "in_progress" }) },
            ]),
        },
    ],
    if over(model) { [{ key: "code", value: RocJson.String(code_text(model.code)) }] } else { [] },
)))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every code is the one the seed drew and no snapshot can change it. A move
## list that does not replay is refused.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("MASTERMIND-1") },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.Array(List.map(model.moves, |m| RocJson.String(m))) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

replay : Model, Str -> Model
replay = |model, line| if Str.starts_with(model.last_msg, "ERROR") { model } else { act(model, line) }

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "MASTERMIND-1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            viewer = json_str_or(obj, "viewer", "p1")
            moves = List.map(json_array(obj, "moves"), json_as_str)
            steps = json_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(List.any(viewers, |v| v == viewer)) {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: json_str_or(obj, "last_msg", "") }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => json_as_str_or(v, fallback)
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| json_as_str_or(v, "")

json_as_str_or : RocJson, Str -> Str
json_as_str_or = |v, fallback| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## A game in play against a chosen code.
against : Str -> Model
against = |text| {
    m = init(5)
    { ..m, code: parse_code(text) }
}

has_text : Str, Str -> Bool
has_text = |hay, needle| List.len(Str.split_on(hay, needle)) > 1

all_codes : List(List(U64))
all_codes = List.map(seq(1296), |n| [n % 6, (n / 6) % 6, (n / 36) % 6, (n / 216) % 6])

## A code that fits every peg score so far.
consistent : Model, List(U64) -> Bool
consistent = |model, cand| List.all(model.guesses, |g| score(cand, g) == score(model.code, g))

## The breaker's move: the first code that fits every score so far, or the
## next code once a game is over.
bot_step : Model -> Model
bot_step = |m| {
    if over(m) {
        run(m, ["as p1", "next"])
    } else {
        cand = List.fold(all_codes, [], |found, c| if !(List.is_empty(found)) { found } else if consistent(m, c) { c } else { found })
        run(m, ["as p1", "guess ${code_text(cand)}"])
    }
}

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(seq(count), model, |m, _| bot_step(m))

# Scoring never counts a colour more often than the code holds it.
expect score(parse_code("RGBY"), parse_code("RGBY")) == { black: 4, white: 0 }
expect score(parse_code("RRGG"), parse_code("GGRR")) == { black: 0, white: 4 }
expect score(parse_code("RGBY"), parse_code("RRRR")) == { black: 1, white: 0 }
expect score(parse_code("RBRB"), parse_code("RRBB")) == { black: 2, white: 2 }
expect score(parse_code("RGBO"), parse_code("YYYY")) == { black: 0, white: 0 }
expect score(parse_code("RGGB"), parse_code("GGGP")) == { black: 2, white: 0 } and score(parse_code("ROOP"), parse_code("OPRO")) == { black: 0, white: 4 }

# Codes: four of six colours, either case, spaces allowed.
expect parse_code("rgby") == [0, 1, 2, 3] and parse_code("O P R R") == [4, 5, 0, 0] and code_text([5, 4, 3, 2]) == "POYB"
expect parse_code("RGBX") == [] and parse_code("RGB") == [] and parse_code("RGBYR") == [] and parse_code("") == []
expect words_text(parse_code("RGBP")) == "red green blue purple"

# Deals: the same seed and game draw the same code, of four valid colours.
expect {
    m = init(42)
    List.len(m.code) == 4 and List.all(m.code, |k| k < 6) and init(42).code == m.code and m.game == 1
    and (secret(42, 1) != secret(42, 2) or secret(42, 2) != secret(42, 3))
    and List.all(seq(20), |g| List.len(secret(9, g)) == 4)
}

# A win, a guess after it, and the next code.
expect {
    w = run(against("RGBY"), ["guess RRRR", "guess r g b y"])
    nxt = run(w, ["next"])
    w.phase == "won" and w.won == 1 and w.spent == 2 and List.len(w.guesses) == 2
    and run(w, ["guess RGBY"]).last_msg == "ERROR: game_over_say_next"
    and nxt.game == 2 and nxt.phase == "guess" and nxt.guesses == [] and nxt.won == 1
}

# Ten misses lose; bad guesses and an early next are refused.
expect {
    m = against("RGBY")
    l = run(m, List.repeat("guess OOOO", 10))
    l.phase == "lost" and l.lost == 1 and l.won == 0 and List.len(l.guesses) == 10
    and run(m, List.repeat("guess OOOO", 9)).phase == "guess"
    and run(m, ["guess RGBX"]).last_msg == "ERROR: four_of_RGBYOP"
    and run(m, ["guess"]).last_msg == "ERROR: four_of_RGBYOP"
    and run(m, ["next"]).last_msg == "ERROR: game_in_progress"
    and run(m, ["as maker", "guess RGBY"]).last_msg == "ERROR: only_p1_guesses"
    and run(m, ["as spectator", "guess RGBY"]).last_msg == "ERROR: only_p1_guesses"
}

# Secrecy: the code shows to the maker, and to everyone else only once
# the game is over; records name it only then.
expect {
    m = run(against("RGBY"), ["guess OOOO"])
    l = run(m, List.repeat("guess OOOO", 9))
    List.any(projection(m, "p1"), |line| line == "code: ? ? ? ?")
    and List.any(projection(m, "spectator"), |line| line == "code: ? ? ? ?")
    and List.any(projection(m, "maker"), |line| line == "code: RGBY (red green blue yellow)")
    and !(has_text(records(m), "\"code\""))
    and !(has_text(records(m), "RGBY"))
    and List.any(projection(l, "p1"), |line| line == "code: RGBY (red green blue yellow)")
    and has_text(records(l), "\"code\"") and has_text(records(l), "RGBY")
}

# The breaker that plays any code fitting the scores wins within ten. Once a
# game is won the bot deals the next one, so the check reads the tally.
expect List.all(seq(5), |s| {
    w = bot_steps(init(s + 1), 10)
    w.won >= 1 and w.lost == 0 and w.spent <= max_rows
})

# Snapshot and restore replay the moves at every step, and a restored
# match goes on the same way; a move list that does not replay is refused.
expect {
    walk = List.fold(seq(25), { m: run(init(5), ["new 11"]), ok: Bool.True }, |acc, _| {
        next = bot_step(acc.m)
        back = restore(snapshot(next))
        same = back.code == next.code and back.guesses == next.guesses and back.phase == next.phase and back.game == next.game and back.won == next.won and back.moves == next.moves
        { m: next, ok: acc.ok and same }
    })
    whole = bot_steps(walk.m, 20)
    resumed = bot_steps(restore(snapshot(walk.m)), 20)
    walk.ok and walk.m.won >= 2 and resumed.won == whole.won and resumed.spent == whole.spent and resumed.code == whole.code
}

expect restore("not json").seed == 1 and restore("{\"v\":\"MASTERMIND-1\",\"seed\":9,\"moves\":[\"next\"],\"viewer\":\"p1\",\"steps\":1,\"last_msg\":\"\"}").seed == 1

# Commands.
expect {
    m = init(42)
    run(m, ["as p2"]).last_msg == "ERROR: invalid_viewer"
    and Str.starts_with(run(m, ["frob"]).last_msg, "ERROR: unknown_command")
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["new 5"]).code == init(5).code
    and run(m, ["quit"]).last_msg == "BYE mastermind"
    and Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS")
    and run(m, ["help"]).steps == m.steps + 1
}
