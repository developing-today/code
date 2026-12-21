import lib.Line
import lib.RocJson

## Codenames: a deterministic hidden-information word game for two teams.
## Spymasters see the answer key; operatives see only revealed cards.
## The key is committed at setup and published after the match.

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

init : U64 -> Model
init = |seed| {
    actual_seed = if seed == 0 { 1 } else { seed }
    board_words = List.map(seq(25), |i| List.get(word_bank, (i + actual_seed) % List.len(word_bank)) ?? "WORD")
    base_key = List.concat(
        List.concat(List.concat(repeat_role(0, 9), repeat_role(1, 8)), repeat_role(2, 7)),
        [3],
    )
    key = shuffle(base_key, actual_seed)
    commit = board_commitment(actual_seed, key)
    {
        seed: actual_seed,
        words: board_words,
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
        last_msg: "READY codenames team=red phase=clue",
    }
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = Line.parse_line(raw)
    n = apply(m, cmd.command, cmd.args)
    if cmd.command == "" { n } else { { ..n, history: List.append(n.history, raw), steps: m.steps + 1 } }
}

apply : Model, Str, List(Str) -> Model
apply = |m, command, args| match command {
    "as" => {
        who = arg(args, 0)
        if is_viewer(who) { { ..m, viewer: who, last_msg: "VIEWER ${who}" } } else { err(m, "invalid_viewer") }
    }
    "clue" => {
        count = parse_num(arg(args, 1))
        if m.phase != "clue" { err(m, "not_clue_phase") }
        else if !is_spymaster(m.viewer, m.team) { err(m, "spymaster_only") }
        else if arg(args, 0) == "" or count == 0 or count > 9 { err(m, "invalid_clue") }
        else if List.any(m.words, |word| ascii_equal_fold(word, arg(args, 0))) { err(m, "clue_word_on_board") }
        else {
            clue = arg(args, 0)
            { ..m, phase: "guess", clue: clue, clue_count: count, guesses_left: count + 1,
                journal: add(m.journal, "${m.team} clue ${clue} ${U64.to_str(count)}"),
                last_msg: "CLUE ${clue} ${U64.to_str(count)}" }
        }
    }
    "guess" => guess(m, parse_num(arg(args, 0)))
    "end" => if m.phase == "guess" and is_agent(m.viewer, m.team) { next_team(m, "${m.team} ended turn") } else { err(m, "not_your_turn") }
    "reveal" => if m.phase == "over" {
        key_text = Str.join_with(List.map(m.key, U64.to_str), ",")
        integrity = if board_commitment(m.seed, m.key) == m.commitment { "ok" } else { "mismatch" }
        { ..m, revealed: Bool.True, journal: add(m.journal, "key revealed ${key_text} commitment=${integrity}"), last_msg: "REVEALED ${key_text} commitment=${integrity}" }
    } else { err(m, "not_over") }
    "help" => { ..m, last_msg: "COMMANDS: as red-spymaster|red-agent|blue-spymaster|blue-agent|spectator | clue <word> <count> | guess <1..25> | end | reveal" }
    "quit" => { ..m, last_msg: "BYE codenames" }
    "" => m
    _ => err(m, "unknown_command")
}

guess : Model, U64 -> Model
guess = |m, cell| {
    if m.phase != "guess" { err(m, "not_guess_phase") }
    else if !is_agent(m.viewer, m.team) { err(m, "operative_only") }
    else if cell < 1 or cell > 25 { err(m, "invalid_cell") }
    else {
        i = cell - 1
        if contains_u64(m.opened, i) { err(m, "already_revealed") }
        else {
            role = List.get(m.key, i) ?? 2
            opened = List.append(m.opened, i)
            word = List.get(m.words, i) ?? "WORD"
            base = { ..m, opened: opened, journal: add(m.journal, "${m.team} guessed ${word} ${role_name(role)}") }
            if role == 3 {
                { ..base, phase: "over", winner: other(m.team), last_msg: "ASSASSIN ${word}; ${other(m.team)} wins" }
            } else if role == 0 {
                red = base.found_red + 1
                if red == 9 { { ..base, found_red: red, phase: "over", winner: "red", last_msg: "RED WINS" } }
                else if m.team == "red" and m.guesses_left <= 1 { next_team({ ..base, found_red: red }, "red exhausted guesses") }
                else { { ..base, found_red: red, guesses_left: m.guesses_left - 1, last_msg: "REVEALED ${word} red" } }
            } else if role == 1 {
                blue = base.found_blue + 1
                if blue == 8 { { ..base, found_blue: blue, phase: "over", winner: "blue", last_msg: "BLUE WINS" } }
                else if m.team == "blue" and m.guesses_left <= 1 { next_team({ ..base, found_blue: blue }, "blue exhausted guesses") }
                else { { ..base, found_blue: blue, guesses_left: m.guesses_left - 1, last_msg: "REVEALED ${word} blue" } }
            } else { next_team(base, "${m.team} guessed ${role_name(role)}") }
        }
    }
}

next_team : Model, Str -> Model
next_team = |m, why| {
    team = other(m.team)
    { ..m, team: team, phase: "clue", clue: "", clue_count: 0, guesses_left: 0,
        journal: add(m.journal, why), last_msg: "TURN ${team}" }
}

view : Model -> Str
view = |m| Line.format_lines(List.concat([header(m)], projection(m)))

header : Model -> Str
header = |m| "CODENAMES team=${m.team} phase=${m.phase} clue=${m.clue} ${U64.to_str(m.clue_count)} commit=${short(m.commitment)}"

projection : Model -> List(Str)
projection = |m| List.map(seq(25), |i| {
    word = List.get(m.words, i) ?? "WORD"
    role = List.get(m.key, i) ?? 2
    shown = contains_u64(m.opened, i)
    show_key = is_spymaster_viewer(m.viewer) or m.revealed
    label = if show_key { role_name(role) } else if shown { role_name(role) } else { "hidden" }
    "${U64.to_str(i + 1)} ${word} ${label}"
})

stdio_view : Model -> Str
stdio_view = |m| Line.format_lines(List.concat(projection(m), [m.last_msg]))

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| Line.format_lines(List.concat(
    [header(m), layout_action(m)],
    projection(m),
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
} else {
    "WAIT: ${m.team} ${m.phase}"
}

records : Model -> Str
records = |m| json(RocJson.Object([
    { key: "app_id", value: RocJson.String("codenames") },
    { key: "phase", value: RocJson.String(m.phase) },
    { key: "team", value: RocJson.String(m.team) },
    { key: "commitment", value: RocJson.String(m.commitment) },
    { key: "opened", value: RocJson.Array(List.map(m.opened, |i| RocJson.Number(U64.to_str(i + 1)))) },
    { key: "journal", value: RocJson.Array(List.map(m.journal, |s| RocJson.String(s))) },
    { key: "winner", value: RocJson.String(m.winner) },
    { key: "steps", value: RocJson.Number(U64.to_str(m.steps)) },
]))

snapshot : Model -> Str
snapshot = |m| json(RocJson.Object([
    { key: "version", value: RocJson.String("CODENAMES1") },
    { key: "seed", value: RocJson.Number(U64.to_str(m.seed)) },
    { key: "history", value: RocJson.Array(List.map(m.history, |s| RocJson.String(s))) },
]))

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(1)
    Ok(obj) => if json_str(obj, "version") != "CODENAMES1" { init(1) } else {
        List.fold(json_array(obj, "history"), init(json_num(obj, "seed")), |m, item| update(m, 1, json_string(item)))
    }
}

role_name : U64 -> Str
role_name = |r| if r == 0 { "red" } else if r == 1 { "blue" } else if r == 3 { "assassin" } else { "neutral" }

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
repeat_role = |role, count| List.map(seq(count), |_i| role)

shuffle : List(U64), U64 -> List(U64)
shuffle = |input, seed| {
    List.fold(seq(List.len(input)), { left: input, out: [], rng: seed }, |s, _i| {
        r = xorshift(s.rng)
        n = List.len(s.left)
        pick = (r / 1024) % n
        item = List.get(s.left, pick) ?? 2
        { left: List.concat(List.take_first(s.left, pick), List.drop_first(s.left, pick + 1)), out: List.append(s.out, item), rng: r }
    }).out
}

contains_u64 : List(U64), U64 -> Bool
contains_u64 = |xs, x| List.any(xs, |y| y == x)

contains_str : List(Str), Str -> Bool
contains_str = |xs, x| List.any(xs, |y| y == x)

ascii_equal_fold : Str, Str -> Bool
ascii_equal_fold = |a, b| {
    upper = |s| List.map(Str.to_utf8(s), |byte| if byte >= 97 and byte <= 122 { byte - 32 } else { byte })
    upper(a) == upper(b)
}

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

add : List(Str), Str -> List(Str)
add = |xs, x| List.append(xs, x)

arg : List(Str), U64 -> Str
arg = |xs, i| List.get(xs, i) ?? ""

parse_num : Str -> U64
parse_num = |s| {
    parsed = List.fold(Str.to_utf8(s), { valid: Bool.True, value: 0 }, |a, b| if b >= 48 and b <= 57 and a.valid { { valid: Bool.True, value: a.value * 10 + (b - 48).to_u64() } } else { { valid: Bool.False, value: 0 } })
    if parsed.valid { parsed.value } else { 0 }
}

board_commitment : U64, List(U64) -> Str
board_commitment = |seed, key| sha256_hex(Str.to_utf8("codenames-v1|${U64.to_str(seed)}|${Str.join_with(List.map(key, U64.to_str), ",")}"))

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

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) { Ok(v) => match RocJson.as_array(v) { Ok(xs) => xs Err(_) => [] } Err(_) => [] }

# Oracle: the Codenames setup rules require 25 unique positions split 9/8/7/1.
# Sweep seeds to exercise the deterministic shuffle invariant over many boards.
expect List.all(seq(64), |seed| {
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
expect List.all(seq(64), |seed| {
    m = init(seed)
    agent = { ..m, viewer: "red-agent" }
    spectator = { ..m, viewer: "spectator" }
    spymaster = { ..m, viewer: "red-spymaster" }
    List.all(projection(agent), |line| Str.contains(line, " hidden"))
    and List.all(projection(spectator), |line| Str.contains(line, " hidden"))
    and List.count_if(projection(spymaster), |line| !Str.contains(line, " hidden")) == 25
})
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

sha_k : List(U64)
sha_k = [
    1116352408, 1899447441, 3049323471, 3921009573, 961987163, 1508970993, 2453635748, 2870763221,
    3624381080, 310598401, 607225278, 1426881987, 1925078388, 2162078206, 2614888103, 3248222580,
    3835390401, 4022224774, 264347078, 604807628, 770255983, 1249150122, 1555081692, 1996064986,
    2554220882, 2821834349, 2952996808, 3210313671, 3336571891, 3584528711, 113926993, 338241895,
    666307205, 773529912, 1294757372, 1396182291, 1695183700, 1986661051, 2177026350, 2456956037,
    2730485921, 2820302411, 3259730800, 3345764771, 3516065817, 3600352804, 4094571909, 275423344,
    430227734, 506948616, 659060556, 883997877, 958139571, 1322822218, 1537002063, 1747873779,
    1955562222, 2024104815, 2227730452, 2361852424, 2428436474, 2756734187, 3204031479, 3329325298,
]

sha_h0 : List(U64)
sha_h0 = [1779033703, 3144134277, 1013904242, 2773480762, 1359893119, 2600822924, 528734635, 1541459225]

rotr : U64, U8 -> U64
rotr = |x, n| U64.bitwise_and(U64.bitwise_or(U64.shr_zf_wrap(x, n), U64.shl_wrap(x, 32 - n)), mask32)

add32 : U64, U64 -> U64
add32 = |a, b| U64.bitwise_and(a + b, mask32)

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.
sha_pad : List(U8) -> List(U8)
sha_pad = |bytes| {
    len = List.len(bytes)
    r = (len + 1) % 64
    zeros = if r <= 56 { 56 - r } else { 120 - r }
    bits = len * 8
    length_bytes = List.map([56, 48, 40, 32, 24, 16, 8, 0], |s| U64.bitwise_and(U64.shr_zf_wrap(bits, s), 255).to_u8_wrap())
    List.concat(List.concat(List.append(bytes, 128), List.repeat(0, zeros)), length_bytes)
}

word_at : List(U8), U64 -> U64
word_at = |bytes, i| {
    b = |k| (List.get(bytes, i * 4 + k) ?? 0).to_u64()
    b(0) * 16777216 + b(1) * 65536 + b(2) * 256 + b(3)
}

sha_schedule : List(U64) -> List(U64)
sha_schedule = |w| {
    n = List.len(w)
    if n >= 64 {
        w
    } else {
        g = |k| List.get(w, n - k) ?? 0
        w15 = g(15)
        w2 = g(2)
        s0 = xor3(rotr(w15, 7), rotr(w15, 18), U64.shr_zf_wrap(w15, 3))
        s1 = xor3(rotr(w2, 17), rotr(w2, 19), U64.shr_zf_wrap(w2, 10))
        sha_schedule(List.append(w, add32(add32(g(16), s0), add32(g(7), s1))))
    }
}

ShaState : { a : U64, b : U64, c : U64, d : U64, e : U64, f : U64, g : U64, h : U64 }

sha_round : ShaState, List(U64), U64 -> ShaState
sha_round = |st, w, i| {
    if i >= 64 {
        st
    } else {
        big_s1 = xor3(rotr(st.e, 6), rotr(st.e, 11), rotr(st.e, 25))
        ch = U64.bitwise_xor(U64.bitwise_and(st.e, st.f), U64.bitwise_and(U64.bitwise_xor(st.e, mask32), st.g))
        t1 = add32(add32(add32(st.h, big_s1), add32(ch, List.get(sha_k, i) ?? 0)), List.get(w, i) ?? 0)
        big_s0 = xor3(rotr(st.a, 2), rotr(st.a, 13), rotr(st.a, 22))
        maj = xor3(U64.bitwise_and(st.a, st.b), U64.bitwise_and(st.a, st.c), U64.bitwise_and(st.b, st.c))
        t2 = add32(big_s0, maj)
        next = { a: add32(t1, t2), b: st.a, c: st.b, d: st.c, e: add32(st.d, t1), f: st.e, g: st.f, h: st.g }
        sha_round(next, w, i + 1)
    }
}

sha_block : List(U64), List(U8) -> List(U64)
sha_block = |hs, block| {
    w = sha_schedule(List.map(seq(16), |i| word_at(block, i)))
    hv = |k| List.get(hs, k) ?? 0
    start = { a: hv(0), b: hv(1), c: hv(2), d: hv(3), e: hv(4), f: hv(5), g: hv(6), h: hv(7) }
    out = sha_round(start, w, 0)
    [
        add32(hv(0), out.a),
        add32(hv(1), out.b),
        add32(hv(2), out.c),
        add32(hv(3), out.d),
        add32(hv(4), out.e),
        add32(hv(5), out.f),
        add32(hv(6), out.g),
        add32(hv(7), out.h),
    ]
}

sha_blocks : List(U64), List(U8), U64 -> List(U64)
sha_blocks = |hs, padded, offset| {
    if offset >= List.len(padded) {
        hs
    } else {
        sha_blocks(sha_block(hs, List.sublist(padded, { start: offset, len: 64 })), padded, offset + 64)
    }
}

hex_digits : List(U8)
hex_digits = Str.to_utf8("0123456789abcdef")

word_hex : U64 -> List(U8)
word_hex = |word| List.map([28, 24, 20, 16, 12, 8, 4, 0], |s| List.get(hex_digits, U64.bitwise_and(U64.shr_zf_wrap(word, s), 15)) ?? 48)

sha256_hex : List(U8) -> Str
sha256_hex = |bytes| {
    hs = sha_blocks(sha_h0, sha_pad(bytes), 0)
    sha_bytes_to_str(List.fold(hs, [], |acc, w| List.concat(acc, word_hex(w))))
}

sha_bytes_to_str : List(U8) -> Str
sha_bytes_to_str = |bytes| match Str.from_utf8(bytes) { Ok(s) => s Err(_) => "" }

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
