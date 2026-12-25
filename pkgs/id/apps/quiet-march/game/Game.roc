import lib.RocText

# Quiet March: two caravans race for one bridge with sealed plans.
#
# A road of seven cells runs between the caravans; cell 3 is the bridge. Each
# round both sides seal a plan of two destination cells and a bid from their
# purse, which starts at 10. Side A types its plan first and the view hides
# it until side B has sealed theirs; then both resolve at once. A side whose
# plan touches the bridge claims it, and when both do the higher bid wins and
# an equal bid leaves it empty. Every bid is spent, won or lost. The bridge
# scores a point; the first side to 3 points wins, and after 7 rounds the
# higher score wins or the game is drawn.
#
# The second cell matters too: each distinct non-bridge cell in your plan
# that the rival did not also visit is forage, refunding 1 coin (never above
# your starting purse) and worth arcade points. So "3 3" is a pure bridge
# grab, while "2 3" hedges with forage. Arcade points are
# 100 per bridge + 10 per forage + 5 per coin left; a finished march is
# graded S/A/B/C on margin and purse left.
#
# A plan is typed as three numbers: two cells from 0 to 6 and a bid, such as
# "2 3 4" (commas and a leading plan/seal also parse). One-tap preset plans
# and every other control are declared in the view's Buttons row; each label
# parses verbatim, bracketed or not, in any case, and text aliases drive the
# same path: safe, bold, bluff, all-in, cpu/solo, versus, hint, help,
# retry/reset, next. Typing "cpu" before the first plan makes caravan B a
# deterministic CPU rival (escalating bids, match-point surges, save/bluff
# rounds while ahead) so a solo player gets a real game. "next" after a
# finished march starts the next level: the CPU purse grows by 2 and its
# bids grow by 1 per level. "retry" restarts the same level, keeping the
# cpu/versus mode. Snapshots replay the sealed plans and control tokens
# (QM1 versus, QM2 cpu), so legacy snapshots still restore.

Plan : { moves : List(U64), bid : U64 }
Resolution : { valid : Bool, first_moves : List(U64), second_moves : List(U64), bridge : Str, bid_a : U64, bid_b : U64, forage_a : U64, forage_b : U64 }

Model : {
    seed : U64,
    round : U64,
    score_a : U64,
    score_b : U64,
    purse_a : U64,
    purse_b : U64,
    sealed : List(U64),
    last : Resolution,
    phase : Str,
    winner : Str,
    cpu : Bool,
    path : Str,
    level : U64,
    wins : U64,
    forage_a : U64,
    forage_b : U64,
    help : Bool,
    msg : Str,
}

Game := {}.{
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
}

bridge_cell : U64
bridge_cell = 3

target : U64
target = 3

last_round : U64
last_round = 7

purse : U64
purse = 10

empty : Resolution
empty = { valid: Bool.False, first_moves: [], second_moves: [], bridge: "", bid_a: 0, bid_b: 0, forage_a: 0, forage_b: 0 }

valid_plan : Plan -> Bool
valid_plan = |plan| List.len(plan.moves) == 2 and List.all(plan.moves, |cell| cell < 7)

# Resolve both immutable plans together. Only contention at the central bridge
# is adjudicated by bids; a tie deliberately leaves it unoccupied.
resolve : Plan, Plan -> Resolution
resolve = |first, second|
    if !valid_plan(first) or !valid_plan(second) {
        empty
    } else {
        first_bridge = List.any(first.moves, |cell| cell == bridge_cell)
        second_bridge = List.any(second.moves, |cell| cell == bridge_cell)
        bridge =
            if first_bridge and second_bridge {
                if first.bid > second.bid { "A" } else if second.bid > first.bid { "B" } else { "" }
            } else if first_bridge {
                "A"
            } else if second_bridge {
                "B"
            } else {
                ""
            }
        { valid: Bool.True, first_moves: first.moves, second_moves: second.moves, bridge, bid_a: first.bid, bid_b: second.bid, forage_a: 0, forage_b: 0 }
    }

# Distinct non-bridge cells visited by one side and not the other.
forage_count : List(U64), List(U64) -> U64
forage_count = |mine, theirs| {
    seen = List.fold(mine, [], |acc, cell|
        if cell == bridge_cell or List.any(acc, |c| c == cell) or List.any(theirs, |c| c == cell) {
            acc
        } else {
            List.append(acc, cell)
        })
    List.len(seen)
}

init : U64 -> Model
init = |seed| {
    seed,
    round: 1,
    score_a: 0,
    score_b: 0,
    purse_a: purse,
    purse_b: purse,
    sealed: [],
    last: empty,
    phase: "in_progress",
    winner: "",
    cpu: Bool.False,
    path: "",
    level: 1,
    wins: 0,
    forage_a: 0,
    forage_b: 0,
    help: Bool.False,
    msg: "",
}

## Starting purse for caravan B: the CPU gets richer every level.
start_purse_b : Bool, U64 -> U64
start_purse_b = |cpu, level| if cpu { purse + 2 * (level - 1) } else { purse }

points : U64, U64, U64 -> U64
points = |score, forage, coins| score * 100 + forage * 10 + coins * 5

grade : Model -> Str
grade = |m|
    if m.phase != "finished" or m.winner == "draw" {
        "-"
    } else {
        margin = if m.score_a > m.score_b { m.score_a - m.score_b } else { m.score_b - m.score_a }
        coins = if m.winner == "A" { m.purse_a } else { m.purse_b }
        if margin >= 3 and coins >= 4 { "S" }
        else if margin >= 2 or coins >= 5 { "A" }
        else if coins >= 2 { "B" }
        else { "C" }
    }

## ---- typed plans and commands ---------------------------------------------------

## Whitespace/comma-separated words of the line.
words : Str -> List(Str)
words = |line| {
    out = List.fold(Str.to_utf8(line), { done: [], word: [] }, |acc, b|
        if b == 32 or b == 9 or b == 10 or b == 13 or b == 44 {
            if List.len(acc.word) == 0 { acc } else { { done: List.append(acc.done, RocText.text_of(acc.word)), word: [] } }
        } else {
            { ..acc, word: List.append(acc.word, b) }
        })
    if List.len(out.word) == 0 { out.done } else { List.append(out.done, RocText.text_of(out.word)) }
}

## Command key: lowercase alphanumerics only, so "[All-in]", "ALL IN" and
## "allin" are the same command and no advertised label is dead.
command_key : Str -> Str
command_key = |line| {
    bytes = List.fold(Str.to_utf8(line), [], |acc, b| {
        lower = if b >= 65 and b <= 90 { b + 32 } else { b }
        if (lower >= 97 and lower <= 122) or (lower >= 48 and lower <= 57) {
            List.append(acc, lower)
        } else {
            acc
        }
    })
    RocText.text_of(bytes)
}

## Two cells and a bid, or an empty list when the line is not a plan.
## A leading plan/seal/go/move word is allowed.
parse_plan : Str -> List(U64)
parse_plan = |line| {
    parts = words(line)
    first_key = command_key(List.first(parts) ?? "")
    trimmed =
        if List.len(parts) == 4 and (first_key == "plan" or first_key == "seal" or first_key == "go" or first_key == "move") {
            [List.get(parts, 1) ?? "", List.get(parts, 2) ?? "", List.get(parts, 3) ?? ""]
        } else {
            parts
        }
    numbers = List.map(trimmed, |w| U64.from_str(w) ?? 1000)
    if List.len(trimmed) == 3 and List.all(numbers, |n| n < 1000) { numbers } else { [] }
}

## ---- rounds -------------------------------------------------------------------

purse_of : Model, Bool -> U64
purse_of = |m, first| if first { m.purse_a } else { m.purse_b }

acceptable : Model, List(U64) -> Bool
acceptable = |m, plan| {
    first = List.len(m.sealed) == 0
    a = List.get(plan, 0) ?? 9
    b = List.get(plan, 1) ?? 9
    bid = List.get(plan, 2) ?? 1000
    List.len(plan) == 3 and a < 7 and b < 7 and bid <= purse_of(m, first)
}

capped : U64, U64 -> U64
capped = |coins, cap| if coins > cap { cap } else { coins }

settle : Model, List(U64), List(U64) -> Model
settle = |m, first, second| {
    a = { moves: List.take_first(first, 2), bid: List.get(first, 2) ?? 0 }
    b = { moves: List.take_first(second, 2), bid: List.get(second, 2) ?? 0 }
    base = resolve(a, b)
    fa = forage_count(a.moves, b.moves)
    fb = forage_count(b.moves, a.moves)
    out = { ..base, forage_a: fa, forage_b: fb }
    score_a = if out.bridge == "A" { m.score_a + 1 } else { m.score_a }
    score_b = if out.bridge == "B" { m.score_b + 1 } else { m.score_b }
    winner =
        if score_a >= target { "A" }
        else if score_b >= target { "B" }
        else if m.round >= last_round {
            if score_a > score_b { "A" } else if score_b > score_a { "B" } else { "draw" }
        } else { "" }
    settled = {
        ..m,
        round: if winner == "" { m.round + 1 } else { m.round },
        score_a,
        score_b,
        purse_a: capped(m.purse_a - a.bid + fa, purse),
        purse_b: capped(m.purse_b - b.bid + fb, start_purse_b(m.cpu, m.level)),
        forage_a: m.forage_a + fa,
        forage_b: m.forage_b + fb,
        sealed: [],
        last: out,
        phase: if winner == "" { "in_progress" } else { "finished" },
        winner,
        msg: "",
    }
    held =
        if out.bridge == "" { "Bridge stayed empty (tied or unclaimed)." }
        else { "Caravan ${out.bridge} took the bridge." }
    forage_note =
        if fa + fb == 0 { "" }
        else { " Forage refunded A +${fa.to_str()}, B +${fb.to_str()}." }
    finish_note =
        if winner == "" { "" }
        else if winner == "draw" { " March drawn - [Retry] or [Next]." }
        else { " Caravan ${winner} wins, grade ${grade(settled)}! [Next] for level ${(m.level + 1).to_str()}, [Retry] to replay." }
    { ..settled, msg: "${held}${forage_note}${finish_note}" }
}

plan_text : List(U64) -> Str
plan_text = |plan| Str.join_with(List.map(plan, |n| n.to_str()), " ")

append_token : Str, Str -> Str
append_token = |path, token| if path == "" { token } else { "${path};${token}" }

# CPU caravan B: contests the bridge with bids that escalate by
# round, level, and how far A has scored, surges at match point, and
# saves its purse with a bluff round while ahead. Deterministic in
# (seed, round, scores, purses, level) so snapshot replay is canonical.
cpu_plan : Model -> List(U64)
cpu_plan = |m|
    if m.score_b > m.score_a and m.round % 3 == 0 {
        [0, 6, 0]
    } else {
        surge = if m.score_a + 1 >= target or m.score_b + 1 >= target { 2 } else { 0 }
        want = 1 + (m.round - 1) / 2 + m.score_a + surge + (m.level - 1)
        bid = if want < m.purse_b { want } else { m.purse_b }
        [bridge_cell, (m.round + m.seed) % 7, bid]
    }

## A rotating non-bridge cell, for preset plans and hints.
forage_cell : Model -> U64
forage_cell = |m| List.get([0, 1, 2, 4, 5, 6], (m.round + m.seed + m.level) % 6) ?? 2

## One-tap preset plans behind the Safe/Bold/Bluff/All-in buttons.
preset_plan : Model, Str -> List(U64)
preset_plan = |m, key| {
    coins = purse_of(m, List.len(m.sealed) == 0)
    bid =
        if key == "safe" { capped(1, coins) }
        else if key == "bold" { capped(3, coins) }
        else if key == "allin" { coins }
        else { 0 }
    if key == "bluff" { [0, 6, 0] } else { [bridge_cell, forage_cell(m), bid] }
}

fresh_game : Model -> Bool
fresh_game = |m|
    m.phase == "in_progress" and m.round == 1 and m.score_a == 0 and m.score_b == 0
    and List.len(m.sealed) == 0 and !m.last.valid
    and m.purse_a == purse and m.purse_b == start_purse_b(m.cpu, m.level)

## A fresh march at the given level, keeping mode and win tally. The control
## token stays on the snapshot tape so replay reaches the same state.
fresh_march : Model, U64, Str, Str -> Model
fresh_march = |m, level, token, msg| {
    ..init(m.seed),
    cpu: m.cpu,
    level,
    wins: m.wins,
    purse_b: start_purse_b(m.cpu, level),
    path: append_token(m.path, token),
    msg,
}

hint_text : Model -> Str
hint_text = |m|
    if m.phase != "in_progress" {
        "Hint: the march is over - [Next] starts a harder level, [Retry] replays this one."
    } else {
        first = List.len(m.sealed) == 0
        coins = purse_of(m, first)
        own = if first { m.score_a } else { m.score_b }
        rival = if first { m.score_b } else { m.score_a }
        surge = if own + 1 >= target or rival + 1 >= target { 2 } else { 0 }
        want = 1 + (m.round - 1) / 2 + surge + (m.level - 1)
        bid = capped(want, coins)
        who = if first { "A" } else { "B" }
        "Hint for caravan ${who}: try ${plan_text([bridge_cell, forage_cell(m), bid])} - bridge plus a forage cell; a tied bid leaves the bridge empty, so beat the rival bid, do not match it. Bluff (0 6 0) saves coins when you are ahead."
    }

## Why a typed plan was refused, as a replayable token plus its message.
bad_token : Model, Str -> Str
bad_token = |m, event| {
    plan = parse_plan(event)
    if List.len(plan) != 3 {
        "badform"
    } else if (List.get(plan, 0) ?? 9) >= 7 or (List.get(plan, 1) ?? 9) >= 7 {
        "badcell"
    } else if (List.get(plan, 2) ?? 1000) > purse_of(m, List.len(m.sealed) == 0) {
        "badbid"
    } else {
        "badform"
    }
}

bad_msg : Str -> Str
bad_msg = |token|
    if token == "badcell" {
        "Not sealed: cells must be on the road, 0 to 6 (3 is the bridge). Try 2 3 4 or [Safe]."
    } else if token == "badbid" {
        "Not sealed: that bid is above your purse. Lower it, or [Bluff] to save coins."
    } else {
        "Not a plan: type two cells and a bid, such as 2 3 4, or tap [Safe] [Bold] [Bluff] [All-in]. [Help] lists every control."
    }

submit_plan : Model, List(U64) -> Model
submit_plan = |m, plan| {
    path = append_token(m.path, plan_text(plan))
    if m.cpu and List.len(m.sealed) == 0 {
        settle({ ..m, path }, plan, cpu_plan(m))
    } else if List.len(m.sealed) == 0 {
        { ..m, sealed: plan, path, msg: "Caravan A sealed its plan (hidden). Caravan B: seal yours - it resolves the round." }
    } else {
        settle({ ..m, path }, m.sealed, plan)
    }
}

update : Model, U64, Str -> Model
update = |m, _player, event| {
    key = command_key(event)
    if key == "retry" or key == "reset" or key == "restart" or key == "rematch" {
        fresh_march(m, m.level, "retry", "Fresh march at level ${m.level.to_str()}. Seal two cells and a bid.")
    } else if key == "next" or key == "nextlevel" or key == "continue" {
        if m.phase == "finished" {
            level = m.level + 1
            wins = if m.winner == "A" { m.wins + 1 } else { m.wins }
            fresh_march({ ..m, wins }, level, "next", "Level ${level.to_str()}! Seal two cells and a bid; a CPU rival grows richer and bolder each level.")
        } else {
            { ..m, path: append_token(m.path, "next"), msg: "Finish this march first (first to ${target.to_str()} bridges, or best score after round ${last_round.to_str()}), then [Next] opens the next level." }
        }
    } else if key == "help" or key == "rules" or key == "how" or key == "controls" {
        { ..m, help: !m.help, path: append_token(m.path, "help"), msg: if m.help { "Help hidden. [Help] brings it back." } else { "Help shown below." } }
    } else if key == "hint" or key == "tip" or key == "suggest" {
        { ..m, path: append_token(m.path, "hint"), msg: hint_text(m) }
    } else if key == "cpu" or key == "solo" or key == "1p" or key == "computer" or key == "versus" or key == "2p" or key == "twoplayer" or key == "latecpu" {
        want_cpu = key == "cpu" or key == "solo" or key == "1p" or key == "computer"
        if key != "latecpu" and fresh_game(m) {
            # Mode is encoded in the snapshot prefix (QM1/QM2), so no tape
            # token here; msg/help/path are preserved for exact replay.
            cpu = if want_cpu { !m.cpu } else { Bool.False }
            { ..m, cpu, purse_b: start_purse_b(cpu, m.level) }
        } else {
            { ..m, path: append_token(m.path, "latecpu"), msg: "Mode is locked once the march starts. [Retry] to a fresh march, then [Cpu] for solo or versus for two players." }
        }
    } else if key == "badform" or key == "badcell" or key == "badbid" {
        # Replay tokens for refused plans: same feedback, same tape.
        { ..m, path: append_token(m.path, key), msg: bad_msg(key) }
    } else if m.phase != "in_progress" {
        { ..m, path: append_token(m.path, "done"), msg: "The march is over. [Next] for level ${(m.level + 1).to_str()}, [Retry] to replay level ${m.level.to_str()}, [Help] for controls." }
    } else if key == "safe" or key == "bold" or key == "bluff" or key == "allin" {
        submit_plan(m, preset_plan(m, key))
    } else {
        plan = parse_plan(event)
        if acceptable(m, plan) {
            submit_plan(m, plan)
        } else {
            token = bad_token(m, event)
            { ..m, path: append_token(m.path, token), msg: bad_msg(token) }
        }
    }
}

## ---- view -----------------------------------------------------------------------

road : Model -> Str
road = |m| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6], |c| {
        owner = if c == bridge_cell and m.last.bridge != "" { m.last.bridge } else if c == bridge_cell { "=" } else { "." }
        owner
    })
    Str.join_with(cells, "")
}

notice : Model -> Str
notice = |m|
    if m.phase == "finished" {
        if m.winner == "draw" { "The march ends in a draw." } else { "Caravan ${m.winner} wins the march! Grade ${grade(m)}." }
    } else if m.cpu {
        "Solo vs CPU caravan B: seal two cells and a bid, such as 2 3 4, or tap a preset."
    } else if List.len(m.sealed) == 0 {
        "Caravan A: seal two cells and a bid, such as 2 3 4, or tap a preset. ([Cpu] before the first plan for solo)"
    } else {
        "Caravan A has sealed its plan. Caravan B: seal two cells and a bid."
    }

## Match point, final round, empty purse: say the danger out loud.
danger : Model -> Str
danger = |m|
    if m.phase != "in_progress" {
        ""
    } else {
        notes = List.keep_if(
            [
                if m.score_a + 1 >= target { "Danger: caravan A is at match point." } else { "" },
                if m.score_b + 1 >= target { "Danger: caravan B is at match point." } else { "" },
                if m.round >= last_round { "Final round: best score after this round wins." } else { "" },
                if m.purse_a <= 1 { "Caravan A purse nearly empty: forage or bluff." } else { "" },
                if m.purse_b <= 1 { "Caravan B purse nearly empty: forage or bluff." } else { "" },
                if m.cpu and m.level > 1 { "Level ${m.level.to_str()} CPU: richer purse, bolder bids." } else { "" },
            ],
            |note| note != "",
        )
        Str.join_with(notes, " ")
    }

last_line : Model -> Str
last_line = |m|
    if !m.last.valid {
        "No round resolved yet."
    } else {
        held = if m.last.bridge == "" { "the bridge stayed empty" } else { "caravan ${m.last.bridge} took the bridge" }
        "Last round: A went ${plan_text(m.last.first_moves)} (bid ${m.last.bid_a.to_str()}, forage +${m.last.forage_a.to_str()}), B went ${plan_text(m.last.second_moves)} (bid ${m.last.bid_b.to_str()}, forage +${m.last.forage_b.to_str()}); ${held}."
    }

help_text : Str
help_text = "Help: Goal - first to 3 bridges wins; after round 7 the higher score wins, ties draw.\nEach round seal two cells (0-6, 3 is the bridge) and a bid, e.g. 2 3 4. Both touching the bridge: higher bid takes it, equal bids leave it empty. Bids are spent either way.\nForage: a distinct non-bridge cell the rival did not visit refunds 1 coin. Points: 100/bridge + 10/forage + 5/coin left; grade S/A/B/C at the end.\nControls: [Safe] bridge+forage bid 1, [Bold] bid 3, [Bluff] 0 6 0 saves coins, [All-in] whole purse, [Cpu] solo toggle before the first plan, versus = two players, [Hint] a suggested plan, [Help] this text, [Retry] restart level, [Next] harder level after finishing. Text aliases in any case, brackets optional."

view : Model -> Str
view = |m| {
    danger_line = danger(m)
    msg_line = if m.msg == "" { "" } else { "\n${m.msg}" }
    danger_part = if danger_line == "" { "" } else { "\n${danger_line}" }
    help_part = if m.help { "\n${help_text}" } else { "" }
    "QUIET MARCH  Level ${m.level.to_str()}  Round ${m.round.to_str()} of ${last_round.to_str()}  Wins ${m.wins.to_str()}\nGoal: first to ${target.to_str()} bridges wins (best score after round ${last_round.to_str()}); forage cells refund coins.\nA ${m.score_a.to_str()} bridges, purse ${m.purse_a.to_str()}, ${points(m.score_a, m.forage_a, m.purse_a).to_str()} pts  |  B ${m.score_b.to_str()} bridges, purse ${m.purse_b.to_str()}, ${points(m.score_b, m.forage_b, m.purse_b).to_str()} pts\nRoad 0123456: ${road(m)}  (= is the bridge, cell 3)\n${last_line(m)}${danger_part}${msg_line}\n${notice(m)}${help_part}\nButtons: [Safe] [Bold] [Bluff] [All-in] [Cpu] [Hint] [Help] [Retry] [Next]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    outcome = if m.phase == "finished" { m.winner } else { "in_progress" }
    sealed = if List.len(m.sealed) == 0 { "false" } else { "true" }
    cpu = if m.cpu { "true" } else { "false" }
    result = "{\"app_id\":\"quiet-march\",\"result_kind\":\"completion\",\"players\":[\"A\",\"B\"],\"outcome\":\"${outcome}\",\"summary\":\"Quiet March level ${m.level.to_str()} round ${m.round.to_str()}: A ${m.score_a.to_str()}, B ${m.score_b.to_str()}\"}"
    "{\"round\":${m.round.to_str()},\"level\":${m.level.to_str()},\"wins\":${m.wins.to_str()},\"score_a\":${m.score_a.to_str()},\"score_b\":${m.score_b.to_str()},\"purse_a\":${m.purse_a.to_str()},\"purse_b\":${m.purse_b.to_str()},\"forage_a\":${m.forage_a.to_str()},\"forage_b\":${m.forage_b.to_str()},\"points_a\":${points(m.score_a, m.forage_a, m.purse_a).to_str()},\"points_b\":${points(m.score_b, m.forage_b, m.purse_b).to_str()},\"grade\":\"${grade(m)}\",\"sealed\":${sealed},\"cpu\":${cpu},\"bridge\":\"${m.last.bridge}\",\"phase\":\"${m.phase}\",\"winner\":\"${m.winner}\",\"app_result\":${result}}"
}

wants : Model -> Str
wants = |_m| "{}"

## ---- snapshot -----------------------------------------------------------------

## Sealed plans and control tokens in order, separated by semicolons.
## QM1 = versus, QM2 = cpu; legacy snapshots replay unchanged.
snapshot : Model -> Str
snapshot = |m| "${if m.cpu { "QM2" } else { "QM1" }}:${m.seed.to_str()}:${m.path}"

split_on : Str, U8 -> List(Str)
split_on = |text, sep| {
    out = List.fold(Str.to_utf8(text), { done: [], part: [] }, |acc, b|
        if b == sep { { done: List.append(acc.done, RocText.text_of(acc.part)), part: [] } } else { { ..acc, part: List.append(acc.part, b) } })
    List.append(out.done, RocText.text_of(out.part))
}

restore : Str -> Model
restore = |text| {
    parts = split_on(text, 58)
    prefix = List.first(parts) ?? ""
    if List.len(parts) != 3 or (prefix != "QM1" and prefix != "QM2") {
        init(0)
    } else {
        seed = U64.from_str(List.get(parts, 1) ?? "") ?? 0
        tape = List.get(parts, 2) ?? ""
        plans = if tape == "" { [] } else { split_on(tape, 59) }
        start = { ..init(seed), cpu: prefix == "QM2" }
        replay = List.fold(plans, start, |m, p| update(m, 1, p))
        if snapshot(replay) == text { replay } else { init(0) }
    }
}

## ---- tests ------------------------------------------------------------------------

# Independent decision table: expected bridge results are literal outcomes,
# not computed by duplicating resolve's bid comparison.
bridge_cases : List({ first : Plan, second : Plan, expected : Str })
bridge_cases = [
    { first: { moves: [2, 3], bid: 4 }, second: { moves: [3, 4], bid: 4 }, expected: "" },
    { first: { moves: [2, 3], bid: 5 }, second: { moves: [3, 4], bid: 2 }, expected: "A" },
    { first: { moves: [2, 3], bid: 1 }, second: { moves: [3, 4], bid: 6 }, expected: "B" },
    { first: { moves: [1, 2], bid: 0 }, second: { moves: [3, 4], bid: 99 }, expected: "B" },
]

expect List.all(bridge_cases, |case| resolve(case.first, case.second).bridge == case.expected)
expect {
    a = { moves: [2, 3], bid: 4 }
    b = { moves: [3, 4], bid: 4 }
    once = resolve(a, b)
    twice = resolve(a, b)
    once == twice and once.bridge == "" and once.first_moves == [2, 3] and once.second_moves == [3, 4]
}
expect !resolve({ moves: [2], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 7], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 3], bid: 4 }, { moves: [3, 4, 5], bid: 4 }).valid

play : Model, List(Str) -> Model
play = |m, lines| List.fold(lines, m, |s, line| update(s, 1, line))

# A seals first and the view hides the plan; B's plan resolves the round.
# Forage refunds each side's uncontested non-bridge cell.
expect {
    half = update(init(0), 1, "2 3 4")
    full = update(half, 2, "3 4 2")
    half.sealed == [2, 3, 4] and half.round == 1 and !Str.contains(view(half), "2 3 4")
    and Str.contains(view(half), "Caravan A has sealed its plan.")
    and full.round == 2 and full.score_a == 1 and full.score_b == 0 and full.purse_a == 7 and full.purse_b == 9
    and full.forage_a == 1 and full.forage_b == 1
    and full.last.bridge == "A" and full.sealed == [] and Str.contains(view(full), "caravan A took the bridge")
    and Str.contains(view(full), "Goal: first to 3 bridges")
}

# Bad plans and overspending are refused with feedback, never silently.
expect {
    fresh = init(0)
    bad_cell = update(fresh, 1, "2 7 1")
    bad_bid = update(fresh, 1, "2 3 11")
    bad_form = update(fresh, 1, "a b c")
    bad_cell.sealed == [] and Str.contains(bad_cell.msg, "cells must be on the road")
    and Str.contains(bad_bid.msg, "above your purse")
    and Str.contains(bad_form.msg, "Not a plan")
    and update(fresh, 1, "2 3").sealed == [] and update(fresh, 1, "2 3 4 5").sealed == []
    and update(fresh, 1, "  2   3  10 ").sealed == [2, 3, 10]
    and update(fresh, 1, "plan 2,3,4").sealed == [2, 3, 4]
    and restore(snapshot(bad_bid)) == bad_bid
}

# First to three bridges wins; afterwards plans get feedback, retry restarts.
expect {
    won = play(init(0), ["3 3 2", "0 1 0", "3 3 2", "0 1 0", "3 3 2", "0 1 0"])
    after = update(won, 1, "3 3 0")
    retried = update(won, 1, "reset")
    won.phase == "finished" and won.winner == "A" and won.score_a == 3 and won.round == 3 and won.purse_a == 4
    and after.phase == "finished" and Str.contains(after.msg, "march is over")
    and Str.contains(view(won), "Caravan A wins the march!")
    and Str.contains(records(won), "\"outcome\":\"A\"")
    and retried.phase == "in_progress" and retried.round == 1 and retried.score_a == 0 and retried.level == 1
    and restore(snapshot(retried)) == retried
}

# Seven rounds of ties end in a draw.
expect {
    tie = play(init(0), List.repeat("3 3 0", 14))
    tie.phase == "finished" and tie.winner == "draw" and tie.round == 7 and tie.score_a == 0 and tie.score_b == 0
    and Str.contains(view(tie), "The march ends in a draw.")
}

# Solo CPU: B answers immediately, bids escalate, match point surges,
# and a leading CPU saves its purse on a bluff round.
expect {
    solo = update(update(init(0), 1, "cpu"), 1, "2 3 4")
    solo.cpu and solo.round == 2 and solo.score_a == 1 and solo.purse_b == 10 and solo.sealed == []
    and update(update(init(0), 1, "cpu"), 1, "cpu") == init(0)
    and Str.contains(view(update(init(0), 1, "cpu")), "Solo vs CPU")
}
expect {
    surge = update({ ..init(0), cpu: Bool.True, score_a: 2, round: 5, path: "3 3 0" }, 1, "3 3 6")
    bluff = update({ ..init(0), cpu: Bool.True, score_b: 1, round: 3, path: "3 3 0" }, 1, "3 3 0")
    solo = play(update(init(4), 1, "cpu"), ["3 3 3", "3 3 3"])
    surge.score_b == 1 and surge.purse_b == 4
    and bluff.score_a == 1 and bluff.purse_b == 10
    and restore(snapshot(solo)) == solo
}

# Snapshots replay the sealed plans, half-sealed rounds included;
# legacy QM1/QM2 tapes restore, garbage does not.
expect {
    half = play(init(4), ["2 3 4", "3 4 2", "1 3 5"])
    snapshot(half) == "QM1:4:2 3 4;3 4 2;1 3 5" and restore(snapshot(half)) == half
    and restore("QM1:0:") == init(0) and restore("QM1:0:2 3 99") == init(0) and restore("bad") == init(0)
    and restore("QM2:0:3 4 2").cpu and restore("QM2:0:3 4 2").round == 2
}

# Every declared button label parses verbatim, in any case, brackets or not.
expect {
    fresh = init(0)
    Str.contains(view(fresh), "Buttons: [Safe] [Bold] [Bluff] [All-in] [Cpu] [Hint] [Help] [Retry] [Next]")
    and List.len(update(fresh, 1, "[Safe]").sealed) == 3
    and List.len(update(fresh, 1, "BOLD").sealed) == 3
    and update(fresh, 1, "[Bluff]").sealed == [0, 6, 0]
    and (List.get(update(fresh, 1, "ALL IN").sealed, 2) ?? 0) == 10
    and (List.get(update(fresh, 1, "allin").sealed, 2) ?? 0) == 10
    and update(fresh, 1, "[Cpu]").cpu
    and Str.contains(update(fresh, 1, "[Hint]").msg, "Hint for caravan A")
    and update(fresh, 1, "[Help]").help and Str.contains(view(update(fresh, 1, "help")), "Help: Goal")
    and Str.contains(update(fresh, 1, "[Retry]").msg, "Fresh march")
    and Str.contains(update(fresh, 1, "[Next]").msg, "Finish this march first")
    and update(fresh, 1, "SOLO").cpu and !update(update(fresh, 1, "cpu"), 1, "versus").cpu
}

# Win to completion through the buttons alone (Safe beats Bluff), then
# Next escalates the level and Retry keeps it; both snapshot-round-trip.
expect {
    won = play(init(0), ["[Safe]", "[Bluff]", "[Safe]", "[Bluff]", "[Safe]", "[Bluff]"])
    next = update(won, 1, "[Next]")
    retried = update(next, 1, "[Retry]")
    won.phase == "finished" and won.winner == "A" and won.score_a == 3 and grade(won) != "-"
    and next.level == 2 and next.wins == 1 and next.phase == "in_progress" and next.round == 1
    and retried.level == 2 and retried.wins == 1
    and restore(snapshot(next)) == next and restore(snapshot(retried)) == retried
}

# Solo win to completion against the CPU, then a richer level 2 CPU.
expect {
    won = play(update(init(0), 1, "cpu"), ["3 4 2", "3 4 3", "3 4 7"])
    next = update(won, 1, "next")
    won.phase == "finished" and won.winner == "A" and won.score_a == 3
    and Str.contains(view(won), "grade")
    and next.level == 2 and next.cpu and next.purse_b == 12 and next.wins == 1
    and restore(snapshot(won)) == won and restore(snapshot(next)) == next
}

# Solo lose to completion: bluffing every round lets the CPU take three
# bridges (its round-3 save round only delays the end).
expect {
    lost = play(update(init(0), 1, "[Cpu]"), ["[Bluff]", "[Bluff]", "[Bluff]", "[Bluff]"])
    retried = update(lost, 1, "retry")
    lost.phase == "finished" and lost.winner == "B" and lost.score_b == 3
    and Str.contains(view(lost), "Caravan B wins the march!")
    and retried.cpu and retried.level == 1 and retried.phase == "in_progress"
    and restore(snapshot(lost)) == lost
}

# Hint never leaks A's sealed plan, danger notices fire at match point,
# and control tokens (help/hint/bad/next) snapshot-round-trip.
expect {
    half = update(init(0), 1, "1 3 9")
    hinted = update(half, 2, "hint")
    match_point = { ..init(0), score_b: 2, round: 7, purse_a: 1 }
    messy = play(init(2), ["help", "hint", "nonsense", "next", "cpu", "2 3 4"])
    !Str.contains(view(hinted), "1 3 9") and Str.contains(hinted.msg, "Hint for caravan B")
    and Str.contains(view(match_point), "Danger: caravan B is at match point.")
    and Str.contains(view(match_point), "Final round")
    and messy.cpu and messy.help and restore(snapshot(messy)) == messy
}
