import lib.RocNum
import lib.Line
import lib.RocJson
import rng.Rng
import cards.Cards
import lib.RocList
import hash.Blake3
import hidden.HiddenView

## Codenames: a deterministic hidden-information word game for two teams.
## Spymasters see the answer key; operatives see only revealed cards.
## The key is committed at setup and published after the match.
##
## Solo arcade mode (the default): press [Hint] and a CPU spymaster clues
## your red team with a codebook category (see `codebook`); after your turn
## a CPU blue team clues and guesses against you, then the CPU spymaster
## clues you again. Find all 9 red words before blue finds its 8, before
## the turn clock runs out, and never touch the assassin. Winning a round
## unlocks [Next]: the CPU clues bigger, guesses sharper, and your clock
## shrinks. `hotseat` restores manual two-team play with human spymasters.

Model : {
    seed : U64,
    words : List(Str),
    key : List(U64),
    opened : List(U64),
    viewer : Str,
    team : Str,
    phase : Str,
    clue : Str,
    clue_count : U64,
    guesses_left : U64,
    found_red : U64,
    found_blue : U64,
    winner : Str,
    revealed : Bool,
    commitment : Str,
    journal : List(Str),
    history : List(Str),
    steps : U64,
    last_msg : Str,
    mode : Str,
    cpu_active : Bool,
    round : U64,
    score_red : U64,
    score_blue : U64,
    streak : U64,
    best_streak : U64,
    turn_correct : U64,
    turns_left : U64,
    clue_kind : Str,
    board_version : U64,
    origin_seed : U64,
    origin_version : U64,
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

word_bank : List(Str)
word_bank = [
    "ANCHOR", "APPLE", "ARM", "AZTEC", "BAND", "BANK", "BARK", "BASS", "BAT", "BEACH",
    "BEAR", "BELT", "BERRY", "BLOCK", "BOLT", "BOND", "BOOM", "BOOT", "BOTTLE", "BOW",
    "BOX", "BRIDGE", "BRUSH", "BUCK", "BUG", "BUGLE", "BUN", "BUNK", "BUTTON", "CALF",
    "CANADA", "CAP", "CARD", "CARROT", "CAST", "CAT", "CELL", "CHANGE", "CHARGE", "CHECK",
    "CHEST", "CHICK", "CHINA", "CHOCOLATE", "CHURCH", "CIRCLE", "CLIFF", "CLUB", "CODE", "COLD",
    "COMIC", "COMPOUND", "CONCERT", "CONDUCTOR", "CONTRACT", "COOK", "COPPER", "COTTON", "COURT", "COVER",
    "CRANE", "CRASH", "CRICKET", "CROSS", "CROWN", "CYCLE", "CZECH", "DANCE", "DATE", "DEATH",
    "DEGREE", "DIAMOND", "DICE", "DINOSAUR", "DOCTOR", "DOG", "DRAFT", "DRAGON", "DRILL", "DROP",
    "DUCK", "DWARF", "EAGLE", "EGYPT", "ENGINE", "ENGLAND", "EYE", "FACE", "FAIR", "FALL",
    "FAN", "FENCE", "FIELD", "FIGURE", "FILE", "FILM", "FIRE", "FISH", "FLUTE", "FLY",
    "FOOT", "FORCE", "FOREST", "FORK", "FRANCE", "GAME", "GAS", "GENIUS", "GERMANY", "GHOST",
    "GIANT", "GLASS", "GLOVE", "GOLD", "GOLF", "GRACE", "GRASS", "GREECE", "GREEN", "GROUND",
    "HAM", "HAND", "HAWK", "HEAD", "HEART", "HELICOPTER", "HIMALAYAS", "HOLE", "HOLLYWOOD", "HONEY",
    "HOOD", "HOOK", "HORN", "HORSE", "HOSPITAL", "HOTEL", "ICE", "ICE CREAM", "INDIA", "IRON",
    "IVORY", "JACK", "JAM", "JET", "JUPITER", "KANGAROO", "KETCHUP", "KEY", "KID", "KING",
    "KIWI", "KNIGHT", "LAB", "LAP", "LASER", "LITTER", "LIMOUSINE", "LINE", "LION",
    "LOCK", "LOG", "LONDON", "LUCK", "MAIL", "MAMMOTH", "MAPLE", "MARBLE", "MARCH", "MASS",
    "MATCH", "MERCURY", "MEXICO", "MICROSCOPE", "MILLIONAIRE", "MINE", "MINT", "MISSILE", "MODEL", "MOLE",
    "MOON", "MOSCOW", "MOUNT", "MOUSE", "MOUTH", "MUG", "NAIL", "NEEDLE", "NET", "NEW YORK",
    "NIGHT", "NINJA", "NOTE", "NOVEL", "NURSE", "OCTOPUS", "OIL", "OLIVE", "OLYMPUS", "OPERA",
    "ORANGE", "ORGAN", "PALM", "PAN", "PANTS", "PAPER", "PARACHUTE", "PARK", "PART", "PASS",
    "PASTE", "PEACH", "PEARL", "PEN", "PENGUIN", "PHOENIX", "PIANO", "PILOT", "PIN", "PIPE",
    "PIRATE", "PISTOL", "PITCH", "PLANE", "PLASTIC", "PLATE", "PLATYPUS", "PLAY", "POINT", "POISON",
    "POLE", "POLICE", "POOL", "PORT", "POST", "POUND", "PRESS", "PRINCESS", "PUMPKIN", "PUPIL",
    "PUPPET", "PYRAMID", "QUEEN", "RACKET", "RAY", "REVOLUTION", "RING", "ROBIN", "ROBOT", "ROCK",
    "ROME", "ROOT", "ROSE", "ROULETTE", "ROUND", "ROW", "RULER", "SATELLITE", "SATURN", "SCALE",
    "SCHOOL", "SCIENTIST", "SCORPION", "SCREEN", "SCUBA DIVER", "SEAL", "SERVER", "SHADOW", "SHAKESPEARE", "SHARK",
    "SHIP", "SHOE", "SHOP", "SHOT", "SINK", "SKYSCRAPER", "SLIP", "SLUG", "SMUGGLER", "SNOW",
    "SNOWMAN", "SOCK", "SOLDIER", "SOUL", "SOUND", "SPACE", "SPELL", "SPIDER", "SPIKE", "SPINE",
    "SPOT", "SPRING", "SPY", "SQUARE", "STAFF", "STAR", "STATE", "STICK", "STOCK", "STRAW",
    "STREAM", "SUB", "SUIT", "SUPERHERO", "SWING", "SWITCH", "TABLE", "TAG", "TAIL", "TAP",
    "TEACHER", "TELESCOPE", "TEMPLE", "THEATER", "THUMB", "TICK", "TIE", "TIME", "TOKYO", "TOOTH",
    "TORCH", "TOWER", "TRACK", "TRAIN", "TRIANGLE", "TRIP", "TRUNK", "TUBE", "TURKEY", "UNDERTAKER",
    "UNICORN", "VACUUM", "VAN", "VET", "WAKE", "WALL", "WAR", "WASHER", "WASHINGTON", "WATCH",
    "WATER", "WAVE", "WEB", "WELL", "WHALE", "WHIP", "WIND", "WITCH", "WORM", "YARD",
]

## The CPU codebook. Every board word (board_version 2) belongs to exactly
## one category, drawn from five seed-chosen categories so boards cluster
## and category clues can cover two or three agents at once. A category
## clue names the category; look-alike words of other roles may share it.
categories : List({ name : Str, words : List(Str) })
categories = [
    { name: "ANIMAL", words: ["BAT", "BEAR", "BUG", "CALF", "CAT", "CHICK", "CRICKET", "DINOSAUR", "DOG", "DUCK", "EAGLE", "FISH", "FLY", "HORSE", "KANGAROO", "KIWI", "LION", "MAMMOTH", "MOLE", "MOUSE", "OCTOPUS", "PENGUIN", "PHOENIX", "PLATYPUS", "ROBIN", "SCORPION", "SEAL", "SHARK", "SLUG", "SPIDER", "TURKEY", "UNICORN", "WHALE", "WORM"] },
    { name: "FOOD", words: ["APPLE", "BERRY", "BUN", "CARROT", "CHOCOLATE", "DATE", "HAM", "HONEY", "ICE CREAM", "JAM", "KETCHUP", "OLIVE", "ORANGE", "PEACH", "PUMPKIN"] },
    { name: "PLACE", words: ["BEACH", "CANADA", "CHINA", "CHURCH", "EGYPT", "ENGLAND", "FRANCE", "GERMANY", "GREECE", "HIMALAYAS", "HOLLYWOOD", "HOSPITAL", "HOTEL", "INDIA", "LONDON", "MEXICO", "MOSCOW", "NEW YORK", "OLYMPUS", "PARK", "PYRAMID", "ROME", "SCHOOL", "TEMPLE", "THEATER", "TOKYO", "WASHINGTON"] },
    { name: "NATURE", words: ["BARK", "CLIFF", "COLD", "DIAMOND", "FALL", "FIELD", "FIRE", "FOREST", "GOLD", "GRASS", "GREEN", "GROUND", "ICE", "IRON", "IVORY", "MAPLE", "MOON", "NIGHT", "PALM", "ROCK", "ROOT", "ROSE", "SNOW", "SPRING", "STAR", "STREAM", "WATER", "WAVE", "WIND"] },
    { name: "TOOL", words: ["BLOCK", "BOLT", "BRUSH", "DRILL", "FAN", "FORK", "HOOK", "KEY", "LASER", "LOCK", "MICROSCOPE", "NAIL", "NEEDLE", "NET", "PIPE", "PRESS", "RULER", "SCALE", "SCREEN", "SERVER", "SPIKE", "STAFF", "STICK", "SWITCH", "TAG", "TAP", "TELESCOPE", "TORCH", "TUBE", "VACUUM"] },
    { name: "HOME", words: ["BOTTLE", "BOX", "BUTTON", "CARD", "CHEST", "COVER", "GLASS", "HOLE", "LITTER", "MAIL", "MATCH", "MUG", "PAN", "PAPER", "PLATE", "POST", "RING", "TABLE", "TRUNK", "WALL", "WASHER", "WATCH", "YARD"] },
    { name: "TRAVEL", words: ["ANCHOR", "BRIDGE", "CYCLE", "ENGINE", "HELICOPTER", "JET", "LIMOUSINE", "MARCH", "PLANE", "PORT", "SATELLITE", "SHIP", "SPACE", "SUB", "TOWER", "TRACK", "TRAIN", "TRIP", "VAN"] },
    { name: "PERSON", words: ["AZTEC", "CONDUCTOR", "DOCTOR", "DWARF", "GENIUS", "GIANT", "KING", "KNIGHT", "MILLIONAIRE", "NINJA", "NURSE", "PILOT", "PIRATE", "POLICE", "PRINCESS", "PUPIL", "QUEEN", "ROBOT", "SCIENTIST", "SCUBA DIVER", "SMUGGLER", "SOLDIER", "SPY", "SUPERHERO", "TEACHER", "UNDERTAKER", "WITCH"] },
    { name: "BODY", words: ["ARM", "EYE", "FACE", "FOOT", "HAND", "HEAD", "HEART", "MOUTH", "SOUL", "SPINE", "TAIL", "THUMB", "TOOTH"] },
    { name: "ART", words: ["BAND", "BASS", "BOW", "BUGLE", "COMIC", "CONCERT", "DANCE", "FLUTE", "HORN", "NOVEL", "OPERA", "PIANO", "PLAY", "SHAKESPEARE", "SPELL"] },
    { name: "MONEY", words: ["BANK", "BOND", "BUCK", "CHANGE", "CHARGE", "CHECK", "CONTRACT", "COURT", "JACK", "LUCK", "POUND", "STOCK"] },
    { name: "DANGER", words: ["BOOM", "CRASH", "DEATH", "DRAGON", "GHOST", "MINE", "MISSILE", "PISTOL", "POISON", "REVOLUTION", "SHOT", "SINK", "WAR"] },
    { name: "SCIENCE", words: ["CELL", "CODE", "COMPOUND", "COPPER", "DEGREE", "FIGURE", "JUPITER", "LAB", "MASS", "MERCURY", "OIL", "POINT", "SATURN"] },
    { name: "SPORT", words: ["CAST", "CLUB", "FAIR", "GAME", "GOLF", "PASS", "PITCH", "POOL", "ROUND", "ROW", "SLIP", "SPOT", "SWING", "TICK"] },
    { name: "CLOTHING", words: ["BELT", "BOOT", "CAP", "GLOVE", "HOOD", "PANTS", "SHOE", "SOCK", "SUIT", "TIE"] },
]

init : U64 -> Model
init = |seed| {
    actual_seed = if seed == 0 { 1 } else { seed }
    board = board_words(actual_seed, 2)
    base_key = List.concat(
        List.concat(List.concat(repeat_role(0, 9), repeat_role(1, 8)), repeat_role(2, 7)),
        [3],
    )
    key = shuffle(base_key, actual_seed)
    commit = board_commitment(actual_seed, key)
    {
        seed: actual_seed,
        words: board,
        key: key,
        opened: [],
        viewer: "red-agent",
        team: "red",
        phase: "clue",
        clue: "",
        clue_count: 0,
        guesses_left: 0,
        found_red: 0,
        found_blue: 0,
        winner: "",
        revealed: Bool.False,
        commitment: commit,
        journal: ["board committed ${commit}"],
        history: [],
        steps: 0,
        last_msg: "READY codenames solo: press [Hint] for a CPU clue, find 9 red",
        mode: "solo",
        cpu_active: Bool.False,
        round: 1,
        score_red: 0,
        score_blue: 0,
        streak: 0,
        best_streak: 0,
        turn_correct: 0,
        turns_left: turn_budget(1),
        clue_kind: "",
        board_version: 2,
        origin_seed: actual_seed,
        origin_version: 2,
    }
}

## Solo clock: red turns available this round. Shrinks as rounds climb.
turn_budget : U64 -> U64
turn_budget = |round| if round >= 5 { 6 } else { 11 - round }

## Largest clue the CPU blue spymaster may give this round.
cpu_cap : U64 -> U64
cpu_cap = |round| if round >= 3 { 4 } else { 1 + round }

board_words : U64, U64 -> List(Str)
board_words = |seed, version| if version == 1 {
    # Legacy CODENAMES1 boards: a consecutive slice of the word bank.
    # Kept so old snapshots restore onto the exact board they left.
    List.map(RocList.indices(25), |i| List.get(word_bank, (i + seed) % List.len(word_bank)) ?? "WORD")
} else {
    cat_order = shuffle(RocList.indices(List.len(categories)), seed + 12345)
    chosen = List.take_first(cat_order, 5)
    pool = List.fold(chosen, [], |acc, ci| List.concat(acc, cat_words(ci)))
    order = shuffle(RocList.indices(List.len(pool)), seed + 67890)
    List.map(List.take_first(order, 25), |i| List.get(pool, i) ?? "WORD")
}

cat_words : U64 -> List(Str)
cat_words = |i| match List.get(categories, i) { Ok(cat) => cat.words Err(_) => [] }

cat_name : U64 -> Str
cat_name = |i| match List.get(categories, i) { Ok(cat) => cat.name Err(_) => "" }

category_of : Str -> Str
category_of = |word| List.fold(categories, "", |found, cat|
    if found != "" { found } else if contains_str(cat.words, word) { cat.name } else { "" })

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: hint | solo | hotseat | guess <1..25|word> | end | clue <word> <count> | as red-spymaster|red-agent|blue-spymaster|blue-agent|spectator | next | reveal | codebook | status | reset | help | usage | quit"

codebook_text : Str
codebook_text = "CODEBOOK CPU clues are categories: ANIMAL FOOD PLACE NATURE TOOL HOME TRAVEL PERSON BODY ART MONEY DANGER SCIENCE SPORT CLOTHING; INITIAL-X means a word starts with X; look-alikes of other colors may share a category"

status_text : Model -> Str
status_text = |m| "GOAL find 9 red before blue finds 8, clock empties, or assassin bites; ${score_line(m)}"

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    parsed = Line.parse_line(raw)
    canon = canonical(m, parsed.command, parsed.args)
    if canon.command == "reset" {
        init(m.seed)
    } else if canon.command == "" {
        m
    } else {
        applied = apply(m, canon.command, canon.args)
        settled = maybe_cpu(applied, canon.command)
        { ..settled, history: List.append(settled.history, canon.text), steps: m.steps + 1 }
    }
}

## Word aliases are normalized to one canonical command before they reach
## history, so snapshots and replays are canonical no matter how a command
## was typed ("Pass", "g 7", a bare word, "mode 2p" all tape the same).
## Old snapshots replay through the same path, so their raw commands still
## restore; a manual old game never presses hint, so no CPU joins it.
canonical : Model, Str, List(Str) -> { command : Str, args : List(Str), text : Str }
canonical = |m, command, args| {
    lower = ascii_lower(command)
    alias = canonical_command(lower, args)
    joined = Str.join_with(List.concat([command], args), " ")
    if alias == "guess" {
        cell = guess_cell(m, Str.join_with(args, " "))
        { command: "guess", args: [U64.to_str(cell)], text: "guess ${U64.to_str(cell)}" }
    } else if alias == "clue" {
        word = ascii_upper(arg(args, 0))
        count = parse_count(arg(args, 1))
        parts = if word == "" { ["clue"] } else { ["clue", word, U64.to_str(count)] }
        { command: "clue", args: [word, U64.to_str(count)], text: Str.join_with(parts, " ") }
    } else if alias == "as" {
        role = canonical_role(ascii_lower(arg(args, 0)))
        parts = List.keep_if(["as", role], |s| s != "")
        { command: "as", args: [role], text: Str.join_with(parts, " ") }
    } else if alias != "" {
        { command: alias, args: [], text: alias }
    } else if parse_num(lower) > 0 or word_cell(m, joined) > 0 {
        cell = guess_cell(m, joined)
        { command: "guess", args: [U64.to_str(cell)], text: "guess ${U64.to_str(cell)}" }
    } else {
        lowered = List.map(args, ascii_lower)
        { command: lower, args: lowered, text: Str.join_with(List.concat([lower], lowered), " ") }
    }
}

canonical_command : Str, List(Str) -> Str
canonical_command = |cmd, args|
    if contains_str(["as", "role", "viewer"], cmd) { "as" }
    else if contains_str(["clue", "c"], cmd) { "clue" }
    else if contains_str(["guess", "g", "pick", "choose", "tap"], cmd) { "guess" }
    else if contains_str(["end", "pass", "done", "stop"], cmd) { "end" }
    else if contains_str(["hint", "cpu", "spymaster"], cmd) { "hint" }
    else if contains_str(["solo", "1p", "single"], cmd) { "solo" }
    else if contains_str(["hotseat", "2p", "versus", "vs"], cmd) { "hotseat" }
    else if cmd == "mode" {
        if contains_str(["hotseat", "2p", "versus", "vs"], ascii_lower(arg(args, 0))) { "hotseat" } else { "solo" }
    }
    else if contains_str(["next", "rematch", "again", "continue"], cmd) { "next" }
    else if contains_str(["reset", "restart"], cmd) { "reset" }
    else if contains_str(["reveal", "show"], cmd) { "reveal" }
    else if contains_str(["help", "h", "?"], cmd) { "help" }
    else if cmd == "usage" { "usage" }
    else if contains_str(["quit", "q", "exit"], cmd) { "quit" }
    else if contains_str(["codebook", "categories", "clues"], cmd) { "codebook" }
    else if contains_str(["status", "score", "board"], cmd) { "status" }
    else { "" }

canonical_role : Str -> Str
canonical_role = |role|
    if contains_str(["red-spymaster", "red-spy", "red-master"], role) { "red-spymaster" }
    else if contains_str(["red-agent", "red-op", "red-operative"], role) { "red-agent" }
    else if contains_str(["blue-spymaster", "blue-spy", "blue-master"], role) { "blue-spymaster" }
    else if contains_str(["blue-agent", "blue-op", "blue-operative"], role) { "blue-agent" }
    else if contains_str(["spectator", "spectate", "watcher"], role) { "spectator" }
    else { role }

## A guess target is a cell number or a board word (any case, spaces,
## hyphens or squashed: "ice cream", "ice-cream", "icecream" all match).
guess_cell : Model, Str -> U64
guess_cell = |m, target| {
    num = parse_num(target)
    if num > 0 { num } else { word_cell(m, target) }
}

word_cell : Model, Str -> U64
word_cell = |m, target| List.fold(RocList.indices(25), 0, |found, i|
    if found > 0 { found }
    else if squash(List.get(m.words, i) ?? "") == squash(target) and squash(target) != [] { i + 1 }
    else { 0 })

apply : Model, Str, List(Str) -> Model
apply = |m, command, args| match command {
    "as" => {
        who = arg(args, 0)
        if !is_viewer(who) { err(m, "invalid_viewer") }
        else if is_spymaster_viewer(who) and m.cpu_active {
            # Peeking at the key ends the solo run; hotseat takes over.
            { ..m, viewer: who, mode: "hotseat", cpu_active: Bool.False, last_msg: "VIEWER ${who} (solo off)" }
        } else { { ..m, viewer: who, last_msg: "VIEWER ${who}" } }
    }
    "clue" => {
        count = parse_num(arg(args, 1))
        if m.phase != "clue" { err(m, "not_clue_phase") }
        else if !is_spymaster(m.viewer, m.team) { err(m, "spymaster_only") }
        else if arg(args, 0) == "" or count == 0 or count > 9 { err(m, "invalid_clue") }
        else if List.any(m.words, |word| squash(word) == squash(arg(args, 0))) { err(m, "clue_word_on_board") }
        else {
            clue = arg(args, 0)
            { ..m, phase: "guess", clue: clue, clue_count: count, clue_kind: "manual", guesses_left: count + 1, turn_correct: 0,
                journal: add(m.journal, "${m.team} clue ${clue} ${U64.to_str(count)}"),
                last_msg: "CLUE ${clue} ${U64.to_str(count)} guesses=${U64.to_str(count + 1)}" }
        }
    }
    "guess" => guess(m, parse_num(arg(args, 0)))
    "end" => end_cmd(m)
    "hint" => hint_cmd(m)
    "solo" => solo_cmd(m)
    "hotseat" => { ..m, mode: "hotseat", cpu_active: Bool.False, last_msg: "HOTSEAT manual spymasters; [Solo] for CPU" }
    "next" => next_round(m)
    "reveal" => if m.phase == "over" {
        key_text = Str.join_with(List.map(m.key, U64.to_str), ",")
        integrity = if board_commitment(m.seed, m.key) == m.commitment { "ok" } else { "mismatch" }
        { ..m, revealed: Bool.True, journal: add(m.journal, "key revealed ${key_text} commitment=${integrity}"), last_msg: "REVEALED ${key_text} commitment=${integrity}" }
    } else { err(m, "not_over") }
    "codebook" => { ..m, last_msg: codebook_text }
    "status" => { ..m, last_msg: status_text(m) }
    "help" => { ..m, last_msg: help_text }
    "usage" => { ..m, last_msg: help_text }
    "quit" => { ..m, last_msg: "BYE codenames" }
    "" => m
    _ => err(m, "unknown_command")
}

end_cmd : Model -> Model
end_cmd = |m|
    if m.phase == "guess" and is_agent(m.viewer, m.team) {
        if m.turn_correct > 0 {
            # Banking a found agent and passing pays a small bonus, so
            # stopping while ahead beats greedily burning the clock.
            banked = add_score(m, m.team, 25)
            ended = end_turn(banked, "${m.team} banked +25 and ended turn")
            if ended.phase == "over" { ended } else { { ..ended, last_msg: "BANKED +25; TURN ${ended.team}" } }
        } else {
            end_turn(m, "${m.team} ended turn")
        }
    } else { err(m, "not_your_turn") }

hint_cmd : Model -> Model
hint_cmd = |m|
    if m.phase == "over" { err(m, "match_over") }
    else if m.team == "blue" {
        { ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent", last_msg: "CPU blue to play" }
    } else if m.phase == "guess" {
        { ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent",
            last_msg: "CLUE ${m.clue} ${U64.to_str(m.clue_count)} guesses_left=${U64.to_str(m.guesses_left)} ${clue_note(m)}" }
    } else {
        do_hint({ ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent" }, "")
    }

solo_cmd : Model -> Model
solo_cmd = |m|
    if m.phase == "over" {
        { ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent", last_msg: "SOLO on: press [Next]" }
    } else if m.team == "blue" {
        { ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent", last_msg: "CPU blue to play" }
    } else if m.phase == "guess" {
        { ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent", last_msg: "SOLO on: guess or [End]" }
    } else {
        do_hint({ ..m, mode: "solo", cpu_active: Bool.True, viewer: "red-agent" }, "")
    }

clue_note : Model -> Str
clue_note = |m|
    if m.clue_kind == "category" { "category clue: find red words that fit" }
    else if m.clue_kind == "initial" { "a red word starts with that letter" }
    else { "" }

## CPU spymaster clues red from the codebook, capped at three agents.
do_hint : Model, Str -> Model
do_hint = |m, prefix| {
    pick = cpu_clue(m, "red", 3)
    { ..m, phase: "guess", clue: pick.word, clue_count: pick.count, clue_kind: pick.kind,
        guesses_left: pick.count + 1, turn_correct: 0,
        journal: add(m.journal, "cpu clue ${pick.word} ${U64.to_str(pick.count)}"),
        last_msg: "${prefix}CPU CLUE ${pick.word} ${U64.to_str(pick.count)}: ${pick.note} guesses=${U64.to_str(pick.count + 1)}" }
}

## After a human guess/end (or solo/next), the CPU blue team takes its
## whole turn and the CPU spymaster immediately clues red again, so solo
## play loops guess -> CPU -> new clue with no viewer switching.
maybe_cpu : Model, Str -> Model
maybe_cpu = |m, command|
    if !m.cpu_active or m.phase == "over" { m }
    else if !contains_str(["guess", "end", "solo", "hint", "next"], command) { m }
    else if m.team == "blue" {
        after = cpu_blue_turn(m)
        if after.phase == "clue" and after.team == "red" {
            do_hint(after, "${after.last_msg}; ")
        } else { after }
    } else if m.team == "red" and m.phase == "clue" and command == "next" {
        do_hint(m, "${m.last_msg}; ")
    } else { m }

cpu_blue_turn : Model -> Model
cpu_blue_turn = |m| {
    setup = if m.phase == "guess" {
        # A manual blue clue was already given; the CPU operatives play it.
        { model: { ..m, journal: add(m.journal, "cpu blue guesses on ${m.clue}") },
          cells: order_cells(m, unopened_cells(m), "blue"), left: m.guesses_left,
          clue_word: m.clue, clue_count: m.clue_count }
    } else {
        pick = cpu_clue(m, "blue", cpu_cap(m.round))
        left = pick.count + (if m.round >= 4 { 1 } else { 0 })
        { model: { ..m, phase: "guess", clue: pick.word, clue_count: pick.count, clue_kind: pick.kind,
              guesses_left: left, turn_correct: 0,
              journal: add(m.journal, "cpu blue clue ${pick.word} ${U64.to_str(pick.count)}") },
          cells: order_cells(m, pick.cells, "blue"), left: left,
          clue_word: pick.word, clue_count: pick.count }
    }
    done = List.fold(RocList.indices(setup.left), { model: setup.model, cells: setup.cells }, |s, _i|
        if s.model.phase != "guess" or s.model.team != "blue" or List.len(s.cells) == 0 { s }
        else {
            cell = List.get(s.cells, 0) ?? 0
            { model: apply_guess(s.model, cell), cells: List.drop_first(s.cells, 1) }
        }).model
    finished = if done.phase == "guess" and done.team == "blue" {
        end_turn(done, "blue cpu passes")
    } else { done }
    if finished.phase == "over" { finished }
    else {
        { ..finished, last_msg: "CPU BLUE ${setup.clue_word} ${U64.to_str(setup.clue_count)}: blue ${U64.to_str(finished.found_blue)}/8 score=${U64.to_str(finished.score_blue)}" }
    }
}

## Pick a clue for a team: the category holding the most of its unopened
## agents, penalized for opponent/neutral look-alikes, and never a
## category the assassin shares while any safe category remains. Falls
## back to an INITIAL-X clue when no safe category covers an agent
## (legacy boards, or the endgame).
cpu_clue : Model, Str, U64 -> { word : Str, count : U64, kind : Str, note : Str, cells : List(U64) }
cpu_clue = |m, team, cap| {
    own_role = team_role(team)
    foe_role = team_role(other(team))
    offset = (m.seed + m.steps) % List.len(categories)
    best = List.fold(RocList.indices(List.len(categories)), { idx: 999, score: 0, own: 0 }, |acc, i| {
        ci = (i + offset) % List.len(categories)
        name = cat_name(ci)
        own = count_in_category(m, name, own_role)
        foe = count_in_category(m, name, foe_role)
        neutral = count_in_category(m, name, 2)
        assassin = count_in_category(m, name, 3)
        score = own * 100 + 1000 - foe * 30 - neutral * 20
        if own >= 1 and assassin == 0 and score > acc.score {
            { idx: ci, score: score, own: own }
        } else { acc }
    })
    if best.idx == 999 {
        initial_clue(m, team)
    } else {
        name = cat_name(best.idx)
        { word: name, count: RocNum.min_u64(best.own, cap), kind: "category",
          note: "${team} ${name} words, look-alikes bite",
          cells: cells_in_category(m, name) }
    }
}

initial_clue : Model, Str -> { word : Str, count : U64, kind : Str, note : Str, cells : List(U64) }
initial_clue = |m, team| {
    own_role = team_role(team)
    best = List.fold(RocList.indices(25), { cell: 0, score: 0 }, |acc, i|
        if contains_u64(m.opened, i) or (List.get(m.key, i) ?? 2) != own_role { acc }
        else {
            letter = initial_of(List.get(m.words, i) ?? "")
            score = 1000 - initial_danger(m, i, letter)
            if acc.cell == 0 or score > acc.score { { cell: i + 1, score: score } } else { acc }
        })
    if best.cell == 0 {
        { word: "NONE", count: 1, kind: "initial", note: "no ${team} words remain", cells: [] }
    } else {
        letter = initial_of(List.get(m.words, best.cell - 1) ?? "")
        { word: "INITIAL-${letter}", count: 1, kind: "initial",
          note: "a ${team} word starts with ${letter}",
          cells: cells_with_initial(m, letter) }
    }
}

## Weighted danger of other unopened words sharing an initial.
initial_danger : Model, U64, Str -> U64
initial_danger = |m, skip, letter| List.fold(RocList.indices(25), 0, |acc, i|
    if i == skip or contains_u64(m.opened, i) or initial_of(List.get(m.words, i) ?? "") != letter { acc }
    else {
        role = List.get(m.key, i) ?? 2
        acc + (if role == 3 { 50 } else if role == 2 { 3 } else { 5 })
    })

count_in_category : Model, Str, U64 -> U64
count_in_category = |m, name, role| List.fold(RocList.indices(25), 0, |acc, i|
    if !contains_u64(m.opened, i) and (List.get(m.key, i) ?? 2) == role
        and category_of(List.get(m.words, i) ?? "") == name {
        acc + 1
    } else { acc })

cells_in_category : Model, Str -> List(U64)
cells_in_category = |m, name| List.fold(RocList.indices(25), [], |acc, i|
    if !contains_u64(m.opened, i) and category_of(List.get(m.words, i) ?? "") == name {
        List.append(acc, i + 1)
    } else { acc })

cells_with_initial : Model, Str -> List(U64)
cells_with_initial = |m, letter| List.fold(RocList.indices(25), [], |acc, i|
    if !contains_u64(m.opened, i) and initial_of(List.get(m.words, i) ?? "") == letter {
        List.append(acc, i + 1)
    } else { acc })

unopened_cells : Model -> List(U64)
unopened_cells = |m| List.fold(RocList.indices(25), [], |acc, i|
    if contains_u64(m.opened, i) { acc } else { List.append(acc, i + 1) })

initial_of : Str -> Str
initial_of = |word| bytes_str(List.take_first(Str.to_utf8(word), 1))

## CPU operative ordering: true agents get a skill bonus that grows with
## the round against per-cell noise, so early CPU turns sometimes bite a
## look-alike and late rounds guess almost perfectly.
order_cells : Model, List(U64), Str -> List(U64)
order_cells = |m, cells, team| List.fold(RocList.indices(List.len(cells)), { left: cells, out: [] }, |s, _i| {
    pick = List.fold(s.left, { cell: 0, rank: 0, found: Bool.False }, |acc, cell| {
        rank = rank_cell(m, team, cell)
        if !acc.found or rank > acc.rank { { cell: cell, rank: rank, found: Bool.True } } else { acc }
    })
    { left: remove_u64(s.left, pick.cell), out: List.append(s.out, pick.cell) }
}).out

rank_cell : Model, Str, U64 -> U64
rank_cell = |m, team, cell| {
    noise = Rng.step(m.seed + cell * 2654435761 + m.round * 97 + m.steps * 13) % 100
    role = List.get(m.key, cell - 1) ?? 2
    bonus = if role == team_role(team) { RocNum.min_u64(40 + 15 * m.round, 100) } else { 0 }
    noise + bonus
}

guess : Model, U64 -> Model
guess = |m, cell| {
    if m.phase != "guess" { err(m, "not_guess_phase") }
    else if !is_agent(m.viewer, m.team) { err(m, "operative_only") }
    else if cell < 1 or cell > 25 { err(m, "invalid_cell") }
    else { apply_guess(m, cell) }
}

## Score: a correct agent pays 100 + 25 per prior streak step (capped at
## +100), banking a turn pays +25, neutral costs 25, an opponent agent
## costs 50, the assassin costs 300 and the match, and winning pays 500
## plus 50 per unused solo clock turn. Scores floor at zero. Any wrong
## card (neutral or opponent) ends the turn.
apply_guess : Model, U64 -> Model
apply_guess = |m, cell| {
    i = cell - 1
    if contains_u64(m.opened, i) { err(m, "already_revealed") }
    else {
        role = List.get(m.key, i) ?? 2
        word = List.get(m.words, i) ?? "WORD"
        base = { ..m, opened: List.append(m.opened, i),
            journal: add(m.journal, "${m.team} guessed ${word} ${role_name(role)}") }
        if role == 3 {
            fined = sub_score(base, m.team, 300)
            { ..fined, phase: "over", winner: other(m.team), streak: 0,
                last_msg: "ASSASSIN ${word}; ${other(m.team)} wins -300 press [Next]" }
        } else if role == team_role(m.team) {
            points = 100 + 25 * RocNum.min_u64(m.streak, 4)
            scored = add_score(with_found(base, role), m.team, points)
            streak = m.streak + 1
            grown = { ..scored, streak: streak, best_streak: RocNum.max_u64(m.best_streak, streak),
                turn_correct: m.turn_correct + 1 }
            if found_for(grown, m.team) >= target_for(m.team) {
                bonus = 500 + (if m.cpu_active and m.team == "red" { 50 * m.turns_left } else { 0 })
                won = add_score(grown, m.team, bonus)
                { ..won, phase: "over", winner: m.team,
                    last_msg: "${ascii_upper(m.team)} WINS +${U64.to_str(bonus)} score=${U64.to_str(score_for(won, m.team))} press [Next]" }
            } else if m.guesses_left <= 1 {
                ended = end_turn(grown, "${m.team} exhausted guesses")
                if ended.phase == "over" { ended }
                else { { ..ended, last_msg: "REVEALED ${word} ${role_name(role)} +${U64.to_str(points)}; TURN ${ended.team}" } }
            } else {
                { ..grown, guesses_left: m.guesses_left - 1,
                    last_msg: "REVEALED ${word} ${role_name(role)} +${U64.to_str(points)} streak=${U64.to_str(streak)} guesses_left=${U64.to_str(m.guesses_left - 1)}${match_point_note(grown)}" }
            }
        } else if role == 2 {
            fined = sub_score(base, m.team, 25)
            ended = end_turn(fined, "${m.team} guessed neutral")
            if ended.phase == "over" { ended }
            else { { ..ended, last_msg: "REVEALED ${word} neutral -25; TURN ${ended.team}" } }
        } else {
            fined = sub_score(with_found(base, role), m.team, 50)
            if found_for(fined, other(m.team)) >= target_for(other(m.team)) {
                { ..fined, phase: "over", winner: other(m.team), streak: 0,
                    last_msg: "REVEALED ${word} ${role_name(role)} -50; ${ascii_upper(other(m.team))} WINS press [Next]" }
            } else {
                ended = end_turn(fined, "${m.team} guessed ${role_name(role)}")
                if ended.phase == "over" { ended }
                else { { ..ended, last_msg: "REVEALED ${word} ${role_name(role)} -50; TURN ${ended.team}" } }
            }
        }
    }
}

match_point_note : Model -> Str
match_point_note = |m|
    if m.found_red == 8 { " MATCH POINT red" }
    else if m.found_blue == 7 { " MATCH POINT blue" }
    else { "" }

end_turn : Model, Str -> Model
end_turn = |m, why| {
    team = other(m.team)
    clocked = if m.cpu_active and m.team == "red" and m.turns_left > 0 {
        m.turns_left - 1
    } else if m.cpu_active and m.team == "red" { 0 } else { m.turns_left }
    base = { ..m, team: team, phase: "clue", clue: "", clue_count: 0, clue_kind: "",
        guesses_left: 0, streak: 0, turn_correct: 0, turns_left: clocked,
        journal: add(m.journal, why), last_msg: "TURN ${team}" }
    if m.cpu_active and m.team == "red" and clocked == 0 {
        { ..base, phase: "over", winner: "blue",
            journal: add(base.journal, "clock expired"),
            last_msg: "TIME UP; blue wins press [Next]" }
    } else { base }
}

## [Next] after a match: a fresh clustered board one round harder, with
## cumulative scores and mode carried over. The snapshot origin is kept,
## so replaying history still derives this board from the first seed.
next_round : Model -> Model
next_round = |m|
    if m.phase != "over" { err(m, "match_not_over") }
    else {
        fresh = init(m.seed + 104729)
        round = m.round + 1
        { ..fresh, mode: m.mode, cpu_active: m.cpu_active, round: round,
            score_red: m.score_red, score_blue: m.score_blue, best_streak: m.best_streak,
            turns_left: turn_budget(round), origin_seed: m.origin_seed,
            origin_version: m.origin_version, history: m.history, steps: m.steps,
            journal: add(fresh.journal, "round ${U64.to_str(round)} cpu_cap=${U64.to_str(cpu_cap(round))} clock=${U64.to_str(turn_budget(round))}"),
            last_msg: "ROUND ${U64.to_str(round)} cpu_cap=${U64.to_str(cpu_cap(round))} clock=${U64.to_str(turn_budget(round))}" }
    }

view : Model -> Str
view = |m| Line.format_lines(List.concat(
    [header(m), score_line(m), clue_line(m), buttons(m)],
    List.concat(projection(m), [m.last_msg, log_line(m)]),
))

header : Model -> Str
header = |m| "CODENAMES round=${U64.to_str(m.round)} mode=${m.mode} team=${m.team} phase=${m.phase} commit=${short(m.commitment)}"

score_line : Model -> Str
score_line = |m| {
    clock = if m.cpu_active { U64.to_str(m.turns_left) } else { "-" }
    warning = if m.cpu_active and m.turns_left <= 2 and m.phase != "over" { " CLOCK WARNING" } else { match_point_note(m) }
    "SCORE red=${U64.to_str(m.score_red)} ${U64.to_str(m.found_red)}/9 blue=${U64.to_str(m.score_blue)} ${U64.to_str(m.found_blue)}/8 streak=${U64.to_str(m.streak)} clock=${clock} guesses=${U64.to_str(m.guesses_left)}${warning}"
}

clue_line : Model -> Str
clue_line = |m| if m.clue == "" { "CLUE -" }
    else { "CLUE ${m.clue} ${U64.to_str(m.clue_count)} kind=${m.clue_kind}" }

buttons : Model -> Str
buttons = |m|
    if m.phase == "over" { "[Reveal] [Next] [Reset] [Help]" }
    else if m.phase == "guess" and (m.cpu_active or m.team == "red") {
        "[End] [Hint] [Codebook] [Reset] [Help]"
    } else if m.phase == "guess" { "[End] [Solo] [Reset] [Help]" }
    else if m.mode == "solo" { "[Hint] [Hotseat] [Codebook] [Reset] [Help]" }
    else { "[Solo] [Codebook] [Reset] [Help]" }

log_line : Model -> Str
log_line = |m| "LOG ${short_line(Str.join_with(last_entries(m.journal, 2), " | "), 84)}"

last_entries : List(Str), U64 -> List(Str)
last_entries = |xs, n| List.drop_first(xs, if List.len(xs) > n { List.len(xs) - n } else { 0 })

short_line : Str, U64 -> Str
short_line = |s, n| bytes_str(List.take_first(Str.to_utf8(s), n))

projection : Model -> List(Str)
projection = |m| {
    indices = RocList.indices(25)
    show_key = is_spymaster_viewer(m.viewer) or m.revealed
    mask = List.map(indices, |i| show_key or contains_u64(m.opened, i))
    # Public words are independent of secret roles. Only the shared typed
    # slots may supply role labels to the renderer. A malformed key length
    # fails closed through the mask's shape check.
    roles = List.get(HiddenView.by_card_visibility(0, [mask], [m.key]), 0) ?? []
    List.map(indices, |i| {
        word = List.get(m.words, i) ?? "WORD"
        label = match (List.get(roles, i) ?? FaceDown) {
            FaceUp(role) => role_name(role)
            FaceDown => "hidden"
        }
        "${U64.to_str(i + 1)} ${word} ${label}"
    })
}

stdio_view : Model -> Str
stdio_view = |m| Line.format_lines(List.concat(
    [header(m), score_line(m), clue_line(m), buttons(m)],
    List.concat(projection(m), [m.last_msg]),
))

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| Line.format_lines(List.concat(
    [header(m), score_line(m), clue_line(m), layout_action(m), buttons(m)],
    List.concat(projection(m), [m.last_msg, log_line(m)]),
))

layout_action : Model -> Str
layout_action = |m| if m.phase == "over" {
    "ACTION: reveal"
} else if m.viewer == "spectator" {
    "READ ONLY: follow the clue and revealed words"
} else if is_spymaster(m.viewer, m.team) and m.phase == "clue" {
    "ACTION: clue <word> <count>"
} else if is_agent(m.viewer, m.team) and m.phase == "guess" {
    "ACTION: guess <1..25> or end"
} else if m.viewer == "red-agent" and m.team == "red" and m.phase == "clue" and m.mode == "solo" {
    "ACTION: hint for CPU spymaster clue"
} else {
    "WAIT: ${m.team} ${m.phase}"
}

records : Model -> Str
records = |m| {
    ar_outcome = if m.phase == "over" {
        if m.winner == "red" { "red_wins" } else if m.winner == "blue" { "blue_wins" } else { "completed" }
    } else {
        "in_progress"
    }
    ar_score = if m.mode == "solo" { m.score_red } else if m.score_red >= m.score_blue { m.score_red } else { m.score_blue }
    ar_summary = "Codenames round ${U64.to_str(m.round)} red ${U64.to_str(m.score_red)} - blue ${U64.to_str(m.score_blue)} (${m.phase})"
    json(RocJson.Object([
        { key: "app_id", value: RocJson.String("codenames") },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "team", value: RocJson.String(m.team) },
        { key: "commitment", value: RocJson.String(m.commitment) },
        { key: "opened", value: RocJson.Array(List.map(m.opened, |i| RocJson.Number(U64.to_str(i + 1)))) },
        { key: "journal", value: RocJson.from_strings(m.journal) },
        { key: "winner", value: RocJson.String(m.winner) },
        { key: "steps", value: RocJson.Number(U64.to_str(m.steps)) },
        { key: "mode", value: RocJson.String(m.mode) },
        { key: "round", value: RocJson.Number(U64.to_str(m.round)) },
        { key: "score_red", value: RocJson.Number(U64.to_str(m.score_red)) },
        { key: "score_blue", value: RocJson.Number(U64.to_str(m.score_blue)) },
        { key: "streak", value: RocJson.Number(U64.to_str(m.streak)) },
        { key: "best_streak", value: RocJson.Number(U64.to_str(m.best_streak)) },
        { key: "turns_left", value: RocJson.Number(U64.to_str(m.turns_left)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("codenames") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("red"), RocJson.String("blue")]) },
                { key: "score", value: RocJson.Number(U64.to_str(ar_score)) },
                { key: "outcome", value: RocJson.String(ar_outcome) },
                { key: "leaderboard_eligible", value: RocJson.Bool(Bool.True) },
                { key: "round", value: RocJson.Number(U64.to_str(m.round)) },
                { key: "moves", value: RocJson.Number(U64.to_str(m.steps)) },
                { key: "score_red", value: RocJson.Number(U64.to_str(m.score_red)) },
                { key: "score_blue", value: RocJson.Number(U64.to_str(m.score_blue)) },
                { key: "best_streak", value: RocJson.Number(U64.to_str(m.best_streak)) },
                { key: "summary", value: RocJson.String(ar_summary) },
            ]),
        },
    ]))
}

snapshot : Model -> Str
snapshot = |m| json(RocJson.Object([
    { key: "version", value: RocJson.String(if m.origin_version == 1 { "CODENAMES1" } else { "CODENAMES2" }) },
    { key: "seed", value: RocJson.Number(U64.to_str(m.origin_seed)) },
    { key: "history", value: RocJson.from_strings(m.history) },
]))

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(1)
    Ok(obj) => {
        version = json_str(obj, "version")
        if version != "CODENAMES1" and version != "CODENAMES2" { init(1) } else {
            fresh = init(json_num(obj, "seed"))
            base = if version == "CODENAMES1" {
                { ..fresh, words: board_words(fresh.seed, 1), board_version: 1, origin_version: 1 }
            } else { fresh }
            List.fold(RocJson.get_array_or(obj, "history", []), base, |m, item| update(m, 1, json_string(item)))
        }
    }
}

role_name : U64 -> Str
role_name = |r| if r == 0 { "red" } else if r == 1 { "blue" } else if r == 3 { "assassin" } else { "neutral" }

team_role : Str -> U64
team_role = |team| if team == "red" { 0 } else { 1 }

target_for : Str -> U64
target_for = |team| if team == "red" { 9 } else { 8 }

found_for : Model, Str -> U64
found_for = |m, team| if team == "red" { m.found_red } else { m.found_blue }

score_for : Model, Str -> U64
score_for = |m, team| if team == "red" { m.score_red } else { m.score_blue }

with_found : Model, U64 -> Model
with_found = |m, role| if role == 0 { { ..m, found_red: m.found_red + 1 } }
    else if role == 1 { { ..m, found_blue: m.found_blue + 1 } }
    else { m }

add_score : Model, Str, U64 -> Model
add_score = |m, team, points| if team == "red" {
    { ..m, score_red: m.score_red + points }
} else { { ..m, score_blue: m.score_blue + points } }

sub_score : Model, Str, U64 -> Model
sub_score = |m, team, points| if team == "red" {
    { ..m, score_red: if m.score_red >= points { m.score_red - points } else { 0 } }
} else {
    { ..m, score_blue: if m.score_blue >= points { m.score_blue - points } else { 0 } }
}

is_viewer : Str -> Bool
is_viewer = |s| contains_str(["red-agent", "red-spymaster", "blue-agent", "blue-spymaster", "spectator"], s)

is_spymaster : Str, Str -> Bool
is_spymaster = |viewer, team| viewer == "${team}-spymaster"

is_spymaster_viewer : Str -> Bool
is_spymaster_viewer = |viewer| viewer == "red-spymaster" or viewer == "blue-spymaster"

is_agent : Str, Str -> Bool
is_agent = |viewer, team| viewer == "${team}-agent"

other : Str -> Str
other = |team| if team == "red" { "blue" } else { "red" }

err : Model, Str -> Model
err = |m, code| { ..m, last_msg: "ERROR: ${code}" }

repeat_role : U64, U64 -> List(U64)
repeat_role = |role, count| List.map(RocList.indices(count), |_i| role)

shuffle : List(U64), U64 -> List(U64)
shuffle = |input, seed| Cards.draw_order(input, seed).deck

contains_u64 : List(U64), U64 -> Bool
contains_u64 = |xs, x| List.any(xs, |y| y == x)

contains_str : List(Str), Str -> Bool
contains_str = |xs, x| List.any(xs, |y| y == x)

remove_u64 : List(U64), U64 -> List(U64)
remove_u64 = |xs, x| List.fold(xs, [], |acc, y| if y == x { acc } else { List.append(acc, y) })

ascii_lower : Str -> Str
ascii_lower = |s| bytes_str(List.map(Str.to_utf8(s), |byte|
    if byte >= 65 and byte <= 90 { byte + 32 } else { byte }))

ascii_upper : Str -> Str
ascii_upper = |s| bytes_str(List.map(Str.to_utf8(s), |byte|
    if byte >= 97 and byte <= 122 { byte - 32 } else { byte }))

ascii_equal_fold : Str, Str -> Bool
ascii_equal_fold = |a, b| ascii_upper(a) == ascii_upper(b)

## Uppercase alphanumeric bytes only: "ICE CREAM", "ice-cream" and
## "icecream" all squash to the same key.
squash : Str -> List(U8)
squash = |s| List.map(
    List.keep_if(Str.to_utf8(s), |byte|
        (byte >= 48 and byte <= 57) or (byte >= 65 and byte <= 90) or (byte >= 97 and byte <= 122)),
    |byte| if byte >= 97 and byte <= 122 { byte - 32 } else { byte },
)

add : List(Str), Str -> List(Str)
add = |xs, x| List.append(xs, x)

arg : List(Str), U64 -> Str
arg = |xs, i| List.get(xs, i) ?? ""

parse_num : Str -> U64
parse_num = |s| {
    # Guard both the multiply and the last digit before doing U64 arithmetic.
    parsed = List.fold(Str.to_utf8(s), { valid: Bool.True, value: 0 }, |a, b| {
        if !a.valid or b < 48 or b > 57 or a.value > 1844674407370955161 or (a.value == 1844674407370955161 and b > 53) {
            { valid: Bool.False, value: 0 }
        } else {
            { valid: Bool.True, value: a.value * 10 + (b - 48).to_u64() }
        }
    })
    if parsed.valid { parsed.value } else { 0 }
}

parse_count : Str -> U64
parse_count = |s| {
    num = parse_num(s)
    if num > 0 { num }
    else if ascii_lower(s) == "one" { 1 }
    else if ascii_lower(s) == "two" { 2 }
    else if ascii_lower(s) == "three" { 3 }
    else if ascii_lower(s) == "four" { 4 }
    else if ascii_lower(s) == "five" { 5 }
    else if ascii_lower(s) == "six" { 6 }
    else if ascii_lower(s) == "seven" { 7 }
    else if ascii_lower(s) == "eight" { 8 }
    else if ascii_lower(s) == "nine" { 9 }
    else { 0 }
}

board_commitment : U64, List(U64) -> Str
board_commitment = |seed, key| Blake3.hash_bytes(Str.to_utf8("codenames-v1|${U64.to_str(seed)}|${Str.join_with(List.map(key, U64.to_str), ",")}"))

short : Str -> Str
short = |s| bytes_str(List.take_first(Str.to_utf8(s), 12))

bytes_str : List(U8) -> Str
bytes_str = |b| match Str.from_utf8(b) { Ok(s) => s Err(_) => "" }

json : RocJson -> Str
json = |v| match RocJson.encode(v) { Ok(s) => s Err(_) => "{}" }

json_str : RocJson, Str -> Str
json_str = |obj, key| match RocJson.get(obj, key) { Ok(v) => json_string(v) Err(_) => "" }

json_string : RocJson -> Str
json_string = |v| match RocJson.as_string(v) { Ok(s) => s Err(_) => "" }

json_num : RocJson, Str -> U64
json_num = |obj, key| match RocJson.get(obj, key) { Ok(v) => match RocJson.as_number(v) { Ok(s) => parse_num(s) Err(_) => 1 } Err(_) => 1 }


# Oracle: the Codenames setup rules require 25 unique positions split 9/8/7/1.
# Sweep seeds to exercise the deterministic shuffle invariant over many boards.
expect List.all(RocList.indices(64), |seed| {
    m = init(seed)
    List.len(m.key) == 25
    and List.len(m.words) == 25
    and List.len(List.keep_if(m.key, |role| role == 0)) == 9
    and List.len(List.keep_if(m.key, |role| role == 1)) == 8
    and List.len(List.keep_if(m.key, |role| role == 2)) == 7
    and List.len(List.keep_if(m.key, |role| role == 3)) == 1
})
expect init(12).commitment == init(12).commitment
expect {
    m = { ..init(12), phase: "over", winner: "red" }
    revealed = apply(m, "reveal", [])
    revealed.revealed and Str.contains(revealed.last_msg, "commitment=ok")
}
expect {
    base = init(12)
    tampered = { ..base, phase: "over", key: List.drop_first(base.key, 1) }
    Str.contains(apply(tampered, "reveal", []).last_msg, "commitment=mismatch")
}
# Oracle: the projection contract hides every unrevealed role from operatives
# and spectators, while either spymaster gets all 25 key labels.
expect List.all(RocList.indices(64), |seed| {
    m = init(seed)
    agent = { ..m, viewer: "red-agent" }
    spectator = { ..m, viewer: "spectator" }
    spymaster = { ..m, viewer: "red-spymaster" }
    List.all(projection(agent), |line| Str.contains(line, " hidden"))
    and List.all(projection(spectator), |line| Str.contains(line, " hidden"))
    and List.count_if(projection(spymaster), |line| !Str.contains(line, " hidden")) == 25
})
# Two hidden roles may exchange positions without changing any operative
# or spectator projection. Public words and the already opened role stay
# identical; either spymaster or a revealed board distinguishes the keys.
expect {
    a = { ..init(12), viewer: "red-agent", opened: [0] }
    first = List.get(a.key, 1) ?? 0
    other_idx = List.find_first(RocList.indices(25), |i| i > 1 and (List.get(a.key, i) ?? first) != first) ?? 1
    second = List.get(a.key, other_idx) ?? first
    exchanged = List.set(List.set(a.key, 1, second) ?? a.key, other_idx, first) ?? a.key
    b = { ..a, key: exchanged }
    first != second
    and projection(a) == projection(b)
    and !Str.contains(List.first(projection(a)) ?? "", " hidden")
    and projection({ ..a, viewer: "spectator" }) == projection({ ..b, viewer: "spectator" })
    and projection({ ..a, viewer: "red-spymaster" }) != projection({ ..b, viewer: "red-spymaster" })
    and projection({ ..a, revealed: Bool.True }) != projection({ ..b, revealed: Bool.True })
    and List.all(projection({ ..a, key: List.drop_last(a.key, 1), viewer: "blue-spymaster" }), |line| Str.contains(line, " hidden"))
}

expect {
    m = init(12)
    agent = { ..m, viewer: "red-agent" }
    spymaster = { ..m, viewer: "red-spymaster" }
    !Str.contains(view(agent), "assassin") and Str.contains(view(spymaster), "assassin")
}
expect {
    spectator = { ..init(12), viewer: "spectator" }
    !Str.contains(view(spectator), "assassin")
}
# Oracle: browser users can see the action available to their role without
# exposing the hidden key to operatives or spectators.
expect {
    spymaster = { ..init(12), viewer: "red-spymaster" }
    operative = { ..init(12), viewer: "red-agent", phase: "guess", clue: "PLANET", clue_count: 2 }
    spectator = { ..init(12), viewer: "spectator" }
    ended = { ..init(12), viewer: "spectator", phase: "over" }
    Str.contains(layout(spymaster, 800, 600), "ACTION: clue <word> <count>")
    and Str.contains(layout(operative, 800, 600), "ACTION: guess <1..25> or end")
    and Str.contains(layout(spectator, 800, 600), "READ ONLY")
    and Str.contains(layout(ended, 800, 600), "ACTION: reveal")
    and !Str.contains(layout(operative, 800, 600), "assassin")
    and !Str.contains(layout(spectator, 800, 600), "assassin")
}
expect {
    spectator = { ..init(12), viewer: "spectator", phase: "guess" }
    update(spectator, 1, "guess 1").last_msg == "ERROR: operative_only"
}
expect {
    red_master = { ..init(12), viewer: "red-spymaster", team: "blue", phase: "guess" }
    Str.contains(view(red_master), "assassin")
}
expect {
    m = init(12)
    !Str.contains(records(m), "\"key\"") and !Str.contains(records(m), "\"words\"")
}
# Oracle: Codenames clues cannot repeat a board word, regardless of case.
expect {
    m = init(12)
    board_word = List.get(m.words, 0) ?? ""
    lower_word = match Str.from_utf8(List.map(Str.to_utf8(board_word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
        Ok(s) => s
        Err(_) => ""
    }
    master = { ..m, viewer: "red-spymaster" }
    apply(master, "clue", [lower_word, "1"]).last_msg == "ERROR: clue_word_on_board"
}
expect {
    master = { ..init(12), viewer: "red-spymaster" }
    next = apply(master, "clue", ["MOONBASE", "1"])
    next.phase == "guess" and next.clue == "MOONBASE"
}
mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.

sha_bytes_to_str : List(U8) -> Str
sha_bytes_to_str = |bytes| match Str.from_utf8(bytes) { Ok(s) => s Err(_) => "" }

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"

# Interactive help/usage enumerate real commands, reset returns init(seed), invalid command reports error.
expect {
    m0 = init(7)
    m1 = update(m0, 1, "as red-spymaster")
    helped = update(m1, 1, "help")
    used = update(m1, 1, "usage")
    bad = update(m1, 1, "bogus")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "clue <word> <count>")
    and Str.contains(helped.last_msg, "reset")
    and used.last_msg == helped.last_msg
    and helped.viewer == m1.viewer
    and update(m1, 1, "reset") == m0
    and Str.contains(bad.last_msg, "unknown_command")
}

# --- Solo arcade regression tests ---

first_cell_role : Model, U64 -> U64
first_cell_role = |m, role| List.fold(RocList.indices(25), 0, |found, i|
    if found > 0 { found }
    else if (List.get(m.key, i) ?? 2) == role and !contains_u64(m.opened, i) { i + 1 }
    else { 0 })

unique_count : List(Str) -> U64
unique_count = |xs| List.len(List.fold(xs, [], |seen, x|
    if contains_str(seen, x) { seen } else { List.append(seen, x) }))

# Codebook integrity: categories are disjoint, and every clustered board
# deals 25 unique categorized words.
expect {
    pool = List.fold(categories, [], |acc, cat| List.concat(acc, cat.words))
    unique_count(pool) == List.len(pool) and List.len(pool) >= 200
}
expect List.all(RocList.indices(64), |seed| {
    m = init(seed)
    unique_count(m.words) == 25 and List.all(m.words, |word| category_of(word) != "")
})

# Solo starts with one press: [Hint] engages the CPU spymaster, clues red,
# and tapes the canonical command however it was typed.
expect {
    m = update(init(12), 1, "Hint")
    m.cpu_active and m.phase == "guess" and m.team == "red" and m.clue != ""
    and m.guesses_left == m.clue_count + 1 and m.history == ["hint"]
    and Str.contains(view(init(12)), "[Hint]")
    and Str.contains(view(init(12)), "[Reset]")
}

# Aliases tape canonically: a bare board word guesses its cell, and
# "pass" tapes as "end" while the CPU blue team plays and re-clues red.
expect {
    hinted = update(init(12), 1, "hint")
    word = List.get(hinted.words, 0) ?? ""
    guessed = update(hinted, 1, "guess ${word}")
    passed = update(hinted, 1, "pass")
    guessed.history == ["hint", "guess 1"]
    and passed.history == ["hint", "end"]
    and (passed.phase == "over" or (passed.team == "red" and passed.phase == "guess"))
    and List.any(passed.journal, |entry| Str.starts_with(entry, "cpu blue clue"))
}

# Any wrong card ends the turn, including an opponent agent (the old code
# let the guessing team play on), and the opponent card still counts.
expect {
    master = { ..init(12), viewer: "red-spymaster" }
    clued = apply(master, "clue", ["MOONBASE", "2"])
    agent = { ..clued, viewer: "red-agent" }
    hit = apply(agent, "guess", [U64.to_str(first_cell_role(agent, 1))])
    hit.team == "blue" and hit.phase == "clue" and hit.found_blue == 1 and hit.streak == 0
}

# Scoring and streaks: 100 for the first agent, 125 for the second.
expect {
    master = { ..init(12), viewer: "red-spymaster" }
    clued = apply(master, "clue", ["MOONBASE", "3"])
    agent = { ..clued, viewer: "red-agent" }
    one = apply(agent, "guess", [U64.to_str(first_cell_role(agent, 0))])
    two = apply(one, "guess", [U64.to_str(first_cell_role(one, 0))])
    one.score_red == 100 and one.streak == 1
    and two.score_red == 225 and two.streak == 2 and two.best_streak == 2
}

# The assassin loses on the spot, whoever clues.
expect {
    hinted = update(init(12), 1, "hint")
    dead = update(hinted, 1, "guess ${U64.to_str(first_cell_role(hinted, 3))}")
    dead.phase == "over" and dead.winner == "blue"
    and Str.contains(layout(dead, 800, 600), "[Next]")
}

# The solo clock: ending the last red turn loses to blue.
expect {
    m = { ..init(12), cpu_active: Bool.True, phase: "guess", clue: "TOOL",
        clue_count: 1, guesses_left: 2, turns_left: 1 }
    timed = update(m, 1, "end")
    timed.phase == "over" and timed.winner == "blue"
    and Str.contains(timed.last_msg, "TIME UP")
}

solo_step : Model -> Model
solo_step = |m|
    if m.phase == "over" { m }
    else if m.phase == "clue" { update(m, 1, "hint") }
    else { update(m, 1, "guess ${U64.to_str(first_cell_role(m, 0))}") }

# Full solo playthrough to completion, then [Next] into a harder round
# with the score carried over, and a snapshot roundtrip across both.
expect {
    played = List.fold(RocList.indices(80), init(12), |m, _i| solo_step(m))
    nexted = update(played, 1, "again")
    played.phase == "over" and played.winner != "" and played.score_red > 0
    and nexted.round == 2 and nexted.score_red == played.score_red
    and nexted.turns_left == turn_budget(2)
    and (nexted.phase == "guess" or nexted.phase == "over")
    and restore(snapshot(nexted)) == nexted
}

# Snapshot roundtrip mid-match, with CPU turns on the tape.
expect {
    hinted = update(init(12), 1, "hint")
    guessed = update(hinted, 1, "guess ${U64.to_str(first_cell_role(hinted, 0))}")
    passed = update(guessed, 1, "end")
    restore(snapshot(passed)) == passed
    and Str.contains(snapshot(passed), "CODENAMES2")
}

# Old CODENAMES1 snapshots still restore onto their legacy board and
# manual game: no CPU joins a tape that never pressed hint.
expect {
    old = json(RocJson.Object([
        { key: "version", value: RocJson.String("CODENAMES1") },
        { key: "seed", value: RocJson.Number("12") },
        { key: "history", value: RocJson.from_strings(["as red-spymaster", "clue MOONBASE 1"]) },
    ]))
    restored = restore(old)
    restored.board_version == 1 and restored.phase == "guess"
    and restored.clue == "MOONBASE" and !restored.cpu_active
    and restored.words == board_words(12, 1)
    and Str.contains(snapshot(restored), "CODENAMES1")
}

# Hotseat is one alias away and disengages the CPU; codebook and status
# explain the goal and the category clues.
expect {
    hot = update(init(12), 1, "2p")
    book = update(init(12), 1, "codebook")
    stat = update(init(12), 1, "status")
    hot.mode == "hotseat" and !hot.cpu_active and hot.history == ["hotseat"]
    and Str.contains(book.last_msg, "ANIMAL")
    and Str.contains(stat.last_msg, "GOAL")
}

expect parse_num("18446744073709551615") == 18446744073709551615
expect parse_num("18446744073709551616") == 0
expect parse_num("99999999999999999999") == 0

expect {
    ar_init_rec = records(init(12))
    ar_done_rec = records({ ..init(12), phase: "over", winner: "red", score_red: 450 })
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"codenames\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"match\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_done_rec, "\"outcome\":\"red_wins\"")
    and Str.contains(ar_done_rec, "\"score\":450")
}

expect shuffle([0, 0, 1, 1, 2, 2, 3], 0) == [0, 1, 2, 2, 0, 3, 1]
expect shuffle([0, 0, 1, 1, 2, 2, 3], 42) == [0, 0, 3, 1, 2, 1, 2]
