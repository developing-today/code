# Crest Tricks. Jacks to aces, four suits. Hearts are trump.
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, pos : U64, choice : U64, journal : Str,
    hand : List(U64), rival : List(U64), lead : U64, turn : U64,
    score : U64, mine : U64, theirs : U64, result : Str, phase : Str,
    points : U64, streak : U64, level : U64, hints : U64, notice : Str,
    resets : U64, debt : U64,
    difficulty : Str,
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

at : List(U64), U64 -> U64
at = |cards, i| match List.get(cards, i) {
    Ok(card) => card
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |cards, i, card| match List.set(cards, i, card) {
    Ok(changed) => changed
    Err(_) => cards
}

# In-place permutation by descending prefix. Deal zero is the fixed
# teaching deal, while the other 63 seeds drive Fisher-Yates swaps.
shuffle : List(U64), U64 -> List(U64)
shuffle = |cards, seed| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    dealt = List.fold(order, { pile: cards, rng: seed }, |prev, i| {
        rng = (prev.rng * 48271 + 31) % 2147483647
        j = rng % (i + 1)
        swapped = put(put(prev.pile, i, at(prev.pile, j)), j, at(prev.pile, i))
        { pile: swapped, rng: rng }
    })
    if seed == 0 { cards } else { dealt.pile }
}

char_at : List(U8), U64 -> Str
char_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

suit : U64 -> Str
suit = |i| char_at(Str.to_utf8("HDCS"), i % 4)

face : U64 -> Str
face = |card| {
    rank = char_at(Str.to_utf8("-A23456789TJQKA"), card / 4)
    if card == 0 { "--" } else { "${rank}${suit(card)}" }
}

face_lower : U64 -> Str
face_lower = |card| {
    rank = char_at(Str.to_utf8("-a23456789tjqka"), card / 4)
    lower_suit = char_at(Str.to_utf8("hdcs"), card % 4)
    if card == 0 { "--" } else { "${rank}${lower_suit}" }
}

symbol : U64 -> Str
symbol = |i| char_at(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"), i)

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 65 and b <= 90 { b.to_u64() - 65 }
        else if b >= 97 and b <= 122 { b.to_u64() - 71 }
        else if b >= 48 and b <= 57 { b.to_u64() + 4 }
        else if b == 45 { 62 }
        else if b == 95 { 63 }
        else { 64 }
    Err(_) => 64
}

# Break after eight cards so the terminal view stays compact.
rack : List(U64), U64, U64 -> Str
rack = |cards, pos, row| {
    labels = List.map_with_index(cards, |card, i|
        if i / 8 != row { "" }
        else if i == pos { ">${face(card)}" }
        else { " ${face(card)}" }
    )
    List.fold(labels, "", |acc, label| "${acc}${label}")
}

remove : List(U64), U64 -> List(U64)
remove = |cards, card| List.keep_if(cards, |c| c != card)

# Rematch level 0 needs five tricks; a won match escalates the next
# deal to level 1+, which needs six and faces a trump-saving rival.
target : Model -> U64
target = |m| if m.level == 0 { 5 } else { 6 }

grade : Model -> Str
grade = |m|
    if m.phase == "in_progress" { "-" }
    else if m.phase == "won" and m.score == 8 and m.hints == 0 and m.resets == 0 and m.debt == 0 { "S" }
    else if m.phase == "won" and m.score >= 7 { "A" }
    else if m.phase == "won" { "B" }
    else if m.phase == "draw" { "C" }
    else if m.score >= 3 { "D" }
    else { "F" }

# Net score: gross points minus anti-farming debt (hints, resets and
# concessions), floored at zero. Debt is capped so it stays bounded.
net : Model -> U64
net = |m| if m.points > m.debt { m.points - m.debt } else { 0 }

add_debt : U64, U64 -> U64
add_debt = |debt, extra| if debt + extra > 180 { 180 } else { debt + extra }

# Winnable generation. Exhaustive offline search against the fixed
# rival policy shows many raw deals cannot reach the target even under
# optimal play (26 of 64 at level 0, 42 of 64 at level 1+). These are
# the seeds whose optimal finish reaches the target (5 tricks at
# level 0, 6 at level 1+); new deals are remapped forward to the next
# such seed, so every fresh deal is winnable in principle. Raw deals
# are still reachable through legacy snapshot restore (see restore).
winnable : U64, U64 -> Bool
winnable = |seed, level| {
    seeds =
        if level == 0 {
            [0, 1, 3, 4, 8, 9, 10, 12, 14, 15, 17, 18, 19, 20, 21, 23, 24, 26, 30, 33, 34, 37, 42, 43, 44, 45, 46, 47, 49, 52, 54, 56, 57, 58, 59, 61, 62, 63]
        } else {
            [0, 1, 4, 8, 10, 14, 15, 17, 18, 21, 23, 42, 43, 44, 47, 49, 53, 54, 56, 57, 58, 59, 61]
        }
    List.any(seeds, |s| s == seed)
}

first_winnable : U64, U64, U64 -> U64
first_winnable = |base, level, first|
    List.fold(
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63],
        64,
        |found, offset| {
            candidate = (base + first + offset) % 64
            if found < 64 or !winnable(candidate, level) { found } else { candidate }
        }
    )

start_raw : U64, U64 -> Model
start_raw = |seed, level| {
    deal = seed % 64
    cards = shuffle([56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50], deal)
    {
        seed: deal, pos: 0, choice: 0, journal: "",
        hand: List.map([0, 1, 2, 3, 4, 5, 6, 7], |i| at(cards, i)),
        rival: List.drop_first(cards, 8), lead: 0, turn: 0,
        score: 0, mine: 0, theirs: 0, result: "First trick", phase: "in_progress",
        points: 0, streak: 0, level: level, hints: 0, notice: "",
        resets: 0, debt: 0,
        difficulty: "normal",
    }
}

# Fresh deals (init and [Next]) go through winnable generation.
start : U64, U64 -> Model
start = |seed, level| start_raw(first_winnable(seed % 64, level, 0), level)

init : U64 -> Model
init = |seed| start(seed, 0)

position : Model, U64, U64 -> Model
position = |m, pos, choice|
    if m.phase == "in_progress" and pos < List.len(m.hand) and choice == 0 {
        { ..m, pos: pos }
    } else { m }

legal : List(U64), U64, U64 -> Bool
legal = |cards, lead, card|
    lead == 0 or card % 4 == lead % 4 or !List.any(cards, |c| c % 4 == lead % 4)

# Only a trump or a higher card of the same suit can beat the lead.
beats : U64, U64 -> Bool
beats = |reply, lead|
    if reply % 4 == lead % 4 { reply > lead } else { reply % 4 == 0 }

cost : U64 -> U64
cost = |card| card + (if card % 4 == 0 { 100 } else { 0 })

cheapest : List(U64) -> U64
cheapest = |cards|
    List.fold(cards, at(cards, 0), |best, card|
        if cost(card) < cost(best) { card } else { best })

# The rival replies with its cheapest winning legal card, or sheds its
# cheapest legal card. From level 1 it will not spend a trump to beat a
# jack or queen lead when it has a plain card to shed instead.
answer : List(U64), U64, U64 -> U64
answer = |cards, lead, level| {
    options = List.keep_if(cards, |c| legal(cards, lead, c))
    wins = List.keep_if(options, |c| beats(c, lead))
    if List.len(wins) > 0 {
        reply = cheapest(wins)
        shed = List.keep_if(options, |c| c % 4 != 0)
        if level >= 1 and reply % 4 == 0 and lead % 4 != 0 and lead / 4 <= 12 and List.len(shed) > 0 {
            cheapest(shed)
        } else {
            reply
        }
    } else {
        cheapest(options)
    }
}

cpu_lead : List(U64) -> U64
cpu_lead = |cards| {
    plain = List.keep_if(cards, |c| c % 4 != 0)
    if List.len(plain) > 0 {
        List.fold(plain, at(plain, 0), |best, card| if card > best { card } else { best })
    } else {
        cheapest(cards)
    }
}

trick : Model -> Model
trick = |m| {
    mine = at(m.hand, m.pos)
    if !legal(m.hand, m.lead, mine) {
        { ..m, notice: "ERROR: ${face(mine)} must follow ${suit(m.lead)} - no change." }
    } else {
        theirs = if m.lead == 0 { answer(m.rival, mine, m.level) } else { m.lead }
        took = if m.lead == 0 { !beats(theirs, mine) } else { beats(mine, theirs) }
        turn = m.turn + 1
        score = if took { m.score + 1 } else { m.score }
        streak = if took { m.streak + 1 } else { 0 }
        phase = if turn < 8 { "in_progress" } else if score >= target(m) { "won" } else if score == target(m) - 1 { "draw" } else { "lost" }
        bonus = if phase == "won" { 25 * m.level } else { 0 }
        points = (if took { m.points + 10 + 5 * m.streak } else { m.points }) + bonus
        hand = remove(m.hand, mine)
        rival = remove(m.rival, theirs)
        {
            ..m, turn: turn, score: score, hand: hand, rival: rival,
            pos: if m.pos < List.len(hand) { m.pos } else { 0 },
            lead: if took or List.len(rival) == 0 { 0 } else { cpu_lead(rival) },
            mine: mine, theirs: theirs, points: points, streak: streak, notice: "",
            result: if took { "Your trick: ${face(mine)} takes ${face(theirs)}" }
                else { "CPU trick: ${face(theirs)} takes ${face(mine)}" },
            phase: phase, journal: "${m.journal}x${symbol(m.pos)}A",
        }
    }
}

# Rollout policy for hints: lead the dearest card; reply with the
# cheapest winning card, else shed the cheapest legal card.
policy_pos : Model -> U64
policy_pos = |m| {
    indices = List.map_with_index(m.hand, |_card, i| i)
    List.fold(indices, 8, |best, i| {
        cand = at(m.hand, i)
        held = at(m.hand, best)
        better = legal(m.hand, m.lead, cand)
            and (best >= List.len(m.hand)
                or (m.lead == 0 and cost(cand) > cost(held))
                or (m.lead != 0 and beats(cand, m.lead) and !beats(held, m.lead))
                or (m.lead != 0 and beats(cand, m.lead) == beats(held, m.lead) and cost(cand) < cost(held)))
        if better { i } else { best }
    })
}

rollout : Model -> Model
rollout = |m|
    List.fold([0, 1, 2, 3, 4, 5, 6, 7], m, |state, _step|
        if state.phase != "in_progress" { state }
        else { trick({ ..state, pos: policy_pos(state) }) })

# A hint tries every legal card, rolls the match out under the policy
# above, and selects the card with the best simulated finish (cheapest
# on ties). Three hints per match at 10 points of debt each, and the
# simulated finish is never shown, so it cannot simply play for you
# or leak the rival's hidden cards through an oracle scoreline.
hint_step : Model -> Model
hint_step = |m|
    if m.hints >= 3 {
        { ..m, notice: "ERROR: no hints left (3 per match) - no change." }
    } else {
        indices = List.map_with_index(m.hand, |_card, i| i)
        choice = List.fold(indices, { pos: 8, final: 0 }, |best, i| {
            cand = at(m.hand, i)
            if !legal(m.hand, m.lead, cand) {
                best
            } else {
                final = rollout(trick({ ..m, pos: i })).score
                if best.pos >= List.len(m.hand) or final > best.final
                    or (final == best.final and cost(cand) < cost(at(m.hand, best.pos))) {
                    { pos: i, final: final }
                } else {
                    best
                }
            }
        })
        {
            ..m, pos: choice.pos, hints: m.hints + 1, debt: add_debt(m.debt, 10),
            notice: "Hint: play ${face(at(m.hand, choice.pos))} - ${(2 - m.hints).to_str()} hint(s) left, debt +10 pts.",
        }
    }

help_text : Str
help_text = "A/D move, X play, H hint, AH select, C concede, N/R next/reset"

# Buttons, the text box and the terminal all send the same text, so the
# parser accepts the exact button labels plus case/word aliases.
normalize : Str -> Str
normalize = |key|
    if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "[Left]" or key == "[left]" or key == "<" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "[Right]" or key == "[right]" or key == ">" { "d" }
    else if key == "x" or key == "X" or key == "play" or key == "Play" or key == "PLAY" or key == "[Play]" or key == "[play]" or key == "p" or key == "P" or key == "enter" or key == "Enter" { "x" }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" or key == "[Hint]" or key == "[hint]" { "h" }
    else if key == "help" or key == "Help" or key == "HELP" or key == "[Help]" or key == "[help]" or key == "?" { "help" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "[Next]" or key == "[next]" or key == "n" or key == "N" or key == "rematch" or key == "Rematch" or key == "REMATCH" or key == "[Rematch]" { "next" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "[Reset]" or key == "[reset]" or key == "r" or key == "R" or key == "restart" or key == "Restart" { "reset" }
    else if key == "concede" or key == "Concede" or key == "CONCEDE" or key == "[Concede]" or key == "[concede]" or key == "forfeit" or key == "Forfeit" or key == "c" or key == "C" { "concede" }
    else { key }

# Typing a card face (AH or ah) selects that card directly.
find_card : Model, Str -> U64
find_card = |m, key| {
    indices = List.map_with_index(m.hand, |_card, i| i)
    List.fold(indices, 8, |best, i|
        if key == face(at(m.hand, i)) or key == face_lower(at(m.hand, i)) { i } else { best })
}

is_face_key : Str -> Bool
is_face_key = |key| {
    bytes = Str.to_utf8(key)
    List.len(bytes) == 2
        and Str.contains("JQKAjqka", char_at(bytes, 0))
        and Str.contains("HDCShdcs", char_at(bytes, 1))
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, key| {
    n = List.len(m.hand)
    cmd = normalize(key)
    selected = find_card(m, key)
    if cmd == "reset" {
        # Replay the same deal at most twice; a reset after seeing any
        # trick or hint costs 15 points of debt, so memorising the
        # rival's cards and replaying for a clean grade does not pay.
        if m.resets >= 2 {
            { ..m, notice: "ERROR: reset cap reached (2 per deal) - no change." }
        } else {
            fresh = start_raw(m.seed, m.level)
            debt = add_debt(m.debt, if m.turn > 0 or m.hints > 0 { 15 } else { 0 })
            {
                ..fresh, resets: m.resets + 1, debt: debt,
                notice: "Reset ${(m.resets + 1).to_str()}/2 - debt ${debt.to_str()} pts.",
            }
        }
    }
    else if cmd == "help" { { ..m, notice: help_text } }
    else if cmd == "concede" {
        if m.phase != "in_progress" {
            { ..m, notice: "ERROR: match already over - no change." }
        } else {
            # Lose path out of a hopeless match; the 10-point debt,
            # carried into the next deal, stops concede-cycling seeds.
            # choice = 1 marks the concession in snapshots.
            {
                ..m, phase: "lost", choice: 1, debt: add_debt(m.debt, 10),
                notice: "Conceded - match lost, debt +10 pts. [Next] or [Reset].",
            }
        }
    }
    else if cmd == "next" {
        if m.phase == "in_progress" {
            { ..m, notice: "ERROR: finish or [Concede] before [Next] - no change." }
        } else {
            # A win escalates (cap 9), a draw holds the level, a loss
            # eases one level. The next deal is the next winnable seed
            # at the new level; debt carries, the reset cap refreshes.
            level =
                if m.phase == "won" and m.level < 9 { m.level + 1 }
                else if m.phase == "lost" and m.level > 0 { m.level - 1 }
                else { m.level }
            fresh = start_raw(first_winnable(m.seed, level, 1), level)
            # Gross points earned repay debt once; only the uncovered
            # remainder (an early concession, say) carries forward.
            carried = if m.debt > m.points { m.debt - m.points } else { 0 }
            {
                ..fresh, debt: carried,
                notice: "New deal L${level.to_str()} - debt ${carried.to_str()} pts carried.",
            }
        }
    }
    else if m.phase != "in_progress" {
        { ..m, notice: "ERROR: match over (${m.phase}, grade ${grade(m)}). [Next]/[Reset]." }
    }
    else if cmd == "a" { { ..m, pos: (m.pos + n - 1) % n, notice: "" } }
    else if cmd == "d" { { ..m, pos: (m.pos + 1) % n, notice: "" } }
    else if cmd == "x" { trick(m) }
    else if cmd == "h" { hint_step(m) }
    else if selected < n { { ..m, pos: selected, notice: "" } }
    else if is_face_key(key) { { ..m, notice: "ERROR: you do not hold that card - no change." } }
    else { { ..m, notice: "ERROR: unknown command - no change. Try [Help]." } }
}

view : Model -> Str
view = |m| {
    rival = m.turn - m.score
    goal_target = target(m)
    remaining = 8 - m.turn
    needed = if m.score >= goal_target { 0 } else { goal_target - m.score }
    title = "CREST TRICKS L${m.level.to_str()}   You ${m.score.to_str()}  CPU ${rival.to_str()}   ${net(m).to_str()} pts  streak x${m.streak.to_str()}"
    score_line = "SCORE ${net(m).to_str()} pts (gross ${m.points.to_str()}, debt ${m.debt.to_str()})  GRADE ${grade(m)}  hints ${m.hints.to_str()}/3 resets ${m.resets.to_str()}/2"
    goal =
        if m.phase != "in_progress" { "GOAL ${goal_target.to_str()} tricks - final ${m.score.to_str()}-${rival.to_str()}, grade ${grade(m)}" }
        else if needed == 0 { "GOAL ${goal_target.to_str()} tricks reached - play out for points and grade" }
        else if m.score + remaining < goal_target { "GOAL ${goal_target.to_str()} tricks out of reach - play for the draw and grade" }
        else { "GOAL win ${goal_target.to_str()} of 8 tricks - need ${needed.to_str()} more, CPU needs ${(remaining - needed + 1).to_str()} to stop you" }
    danger =
        if m.phase == "in_progress" and needed > 0 and needed == remaining {
            "\nDANGER: must win every remaining trick (${remaining.to_str()} left) or the target is gone"
        } else if m.phase == "in_progress" and m.score + remaining < goal_target {
            "\nDANGER: target out of reach - best finish ${(m.score + remaining).to_str()}-${rival.to_str()}"
        } else if m.phase == "in_progress" and m.lead != 0 and m.lead % 4 == 0 {
            "\nDANGER: CPU led trump ${face(m.lead)} - only a higher heart beats it"
        } else {
            ""
        }
    previous = "Last  You ${face(m.mine)}  CPU ${face(m.theirs)}"
    hearts = List.count_if(m.rival, |c| c % 4 == 0)
    table = "Lead ${face(m.lead)}  Trump H  CPU ${List.len(m.rival).to_str()} cards (${hearts.to_str()} hearts)"
    status =
        if m.phase != "in_progress" {
            if m.resets < 2 { "${m.phase}, grade ${grade(m)} - [Next] new deal or [Reset] replay" }
            else { "${m.phase}, grade ${grade(m)} - [Next] new deal" }
        }
        else if m.lead == 0 { "Your lead - [Play] ${face(at(m.hand, m.pos))}" }
        else if legal(m.hand, m.lead, at(m.hand, m.pos)) { "[Play] reply with ${face(at(m.hand, m.pos))}" }
        else { "Must follow ${suit(m.lead)} - ${face(at(m.hand, m.pos))} is illegal" }
    notice_line = if m.notice == "" { "" } else { "\n${m.notice}" }
    # State-aware button row: only commands that are legal right now,
    # spelled exactly as the parser accepts them.
    buttons =
        if m.phase != "in_progress" {
            if m.resets < 2 { "Buttons: [Next] [Reset] [Help]" } else { "Buttons: [Next] [Help]" }
        } else if m.hints >= 3 and m.resets < 2 {
            "Buttons: [Left] [Right] [Play] [Concede] [Reset] [Help]"
        } else if m.hints >= 3 {
            "Buttons: [Left] [Right] [Play] [Concede] [Help]"
        } else if m.resets < 2 {
            "Buttons: [Left] [Right] [Play] [Hint] [Concede] [Reset] [Help]"
        } else {
            "Buttons: [Left] [Right] [Play] [Hint] [Concede] [Help]"
        }
    "${title}\n${goal}${danger}\n${score_line}\n${previous}\n${table}\n${rack(m.hand, m.pos, 0)}\n${m.result}   ${status}${notice_line}\nA K Q J high to low. H trumps. Follow suit if you can.\n${buttons}"
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    rival = m.turn - m.score
    "{\"turn\":${m.turn.to_str()},\"score\":${net(m).to_str()},\"gross\":${m.points.to_str()},\"debt\":${m.debt.to_str()},\"resets\":${m.resets.to_str()},\"tricks\":${m.score.to_str()},\"rival\":${rival.to_str()},\"level\":${m.level.to_str()},\"hints\":${m.hints.to_str()},\"app_result\":{\"app_id\":\"crest-tricks\",\"result_kind\":\"match\",\"players\":[\"herald\",\"cpu\"],\"score\":${net(m).to_str()},\"outcome\":\"${m.phase}\",\"grade\":\"${grade(m)}\",\"summary\":\"Crest Tricks ${m.score.to_str()} to ${rival.to_str()}\"}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

encode_notice : Str -> Str
encode_notice = |notice|
    List.fold(Str.to_utf8(notice), "", |acc, b|
        "${acc}${symbol(b.to_u64() / 64)}${symbol(b.to_u64() % 64)}")

decode_notice : List(U8), U64, U64 -> Str
decode_notice = |bytes, base, count| {
    indices = List.keep_if(List.map_with_index(bytes, |_b, i| i), |i| i < count)
    decoded = List.map(indices, |i|
        (number(bytes, base + 2 * i) * 64 + number(bytes, base + 2 * i + 1)).to_u8_wrap())
    match Str.from_utf8(decoded) {
        Ok(s) => s
        Err(_) => ""
    }
}

# C4 snapshot: version, then one symbol each for deal, cursor, choice
# (1 marks a concession), level and hints, points and debt (two symbols
# each), resets and notice length, the 3-byte journal entries
# (x<pos>A per played trick), then the notice encoded as two symbols
# per byte. Every notice above is at most 63 bytes.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m|
    "C4${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${symbol(m.level)}${symbol(m.hints)}${symbol(m.points / 64)}${symbol(m.points % 64)}${symbol(m.debt / 64)}${symbol(m.debt % 64)}${symbol(m.resets)}${symbol(List.len(Str.to_utf8(m.notice)))}${m.journal}${encode_notice(m.notice)}"

# The C3 format, kept only so legacy snapshots still restore exactly
# (at zero debt and resets, on the raw deal they were saved from).
snapshot_c3 : Model -> Str
snapshot_c3 = |m|
    "C3${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${symbol(m.level)}${symbol(m.hints)}${symbol(m.points / 64)}${symbol(m.points % 64)}${symbol(List.len(Str.to_utf8(m.notice)))}${m.journal}${encode_notice(m.notice)}"

# The pre-C3 format, kept only so legacy snapshots still restore.
legacy_snapshot : Model -> Str
legacy_snapshot = |m| "C2${symbol(m.seed)}${symbol(m.pos)}${symbol(m.choice)}${m.journal}"

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if char_at(bytes, 0) == "C" and char_at(bytes, 1) == "2" {
        if n < 5 or n > 29 or n % 3 != 2 {
            init(0)
        } else {
            steps = List.map_with_index(bytes, |_b, i| i)
            replay = List.fold(steps, start_raw(number(bytes, 2), 0), |m, i|
                if i >= 5 and i % 3 == 2 {
                    prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                    update(prior, 1, char_at(bytes, i))
                } else {
                    m
                }
            )
            candidate = position(replay, number(bytes, 3), number(bytes, 4))
            if legacy_snapshot(candidate) == text { candidate } else { init(0) }
        }
    } else if char_at(bytes, 0) == "C" and char_at(bytes, 1) == "4" and n >= 13 {
        seed = number(bytes, 2)
        saved_pos = number(bytes, 3)
        saved_choice = number(bytes, 4)
        level = number(bytes, 5)
        hints = number(bytes, 6)
        points = number(bytes, 7) * 64 + number(bytes, 8)
        debt = number(bytes, 9) * 64 + number(bytes, 10)
        resets = number(bytes, 11)
        notice_len = number(bytes, 12)
        journal_len = if n >= 13 + 2 * notice_len { n - 13 - 2 * notice_len } else { 999 }
        valid = seed < 64 and saved_pos < 8 and saved_choice <= 1 and level <= 9
            and hints <= 3 and points <= 445 and debt <= 180 and resets <= 2
            and notice_len <= 63 and journal_len <= 24 and journal_len % 3 == 0
        if !valid {
            init(0)
        } else {
            steps = List.map_with_index(bytes, |_b, i| i)
            replay = List.fold(steps, start_raw(seed, level), |m, i|
                if i >= 13 and i < 13 + journal_len and (i - 13) % 3 == 0 {
                    prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                    update(prior, 1, char_at(bytes, i))
                } else {
                    m
                }
            )
            candidate = {
                ..replay,
                pos: if replay.phase == "in_progress" and saved_pos < List.len(replay.hand) { saved_pos } else { 0 },
                choice: saved_choice,
                phase: if saved_choice == 1 { "lost" } else { replay.phase },
                hints: hints, points: points, debt: debt, resets: resets,
                notice: decode_notice(bytes, 13 + journal_len, notice_len),
            }
            # Gross points must be exactly what the journal earned, hint
            # debt cannot be forged away, and a concession only ends a
            # match that was still in progress.
            if snapshot(candidate) == text and points == replay.points
                and debt >= 10 * hints
                and (saved_choice == 0 or replay.phase == "in_progress") {
                candidate
            } else {
                init(0)
            }
        }
    } else if char_at(bytes, 0) == "C" and char_at(bytes, 1) == "3" and n >= 10 {
        seed = number(bytes, 2)
        saved_pos = number(bytes, 3)
        saved_choice = number(bytes, 4)
        level = number(bytes, 5)
        hints = number(bytes, 6)
        points = number(bytes, 7) * 64 + number(bytes, 8)
        notice_len = number(bytes, 9)
        journal_len = if n >= 10 + 2 * notice_len { n - 10 - 2 * notice_len } else { 999 }
        valid = seed < 64 and saved_pos < 8 and saved_choice == 0 and level <= 9
            and hints <= 3 and points <= 445 and notice_len <= 63
            and journal_len <= 24 and journal_len % 3 == 0
        if !valid {
            init(0)
        } else {
            steps = List.map_with_index(bytes, |_b, i| i)
            replay = List.fold(steps, start_raw(seed, level), |m, i|
                if i >= 10 and i < 10 + journal_len and (i - 10) % 3 == 0 {
                    prior = position(m, number(bytes, i + 1), number(bytes, i + 2))
                    update(prior, 1, char_at(bytes, i))
                } else {
                    m
                }
            )
            candidate = {
                ..replay,
                pos: if replay.phase == "in_progress" and saved_pos < List.len(replay.hand) { saved_pos } else { 0 },
                hints: hints, points: points,
                notice: decode_notice(bytes, 10 + journal_len, notice_len),
            }
            if snapshot_c3(candidate) == text { candidate } else { init(0) }
        }
    } else {
        init(0)
    }
}

play : Model, Str -> Model
play = |start_model, tape| Tape.play(start_model, tape, |m, key| update(m, 1, key))

expect Str.contains(update(init(0), 1, "?").notice, "hint") and play(init(0), "da") == init(0)
expect update(init(39), 1, "reset").seed == init(39).seed
    and update(init(39), 1, "reset").resets == 1 and restore("wrong") == init(0)
expect restore("C2???") == init(0) and restore("C2ABA?xx?") == init(0)
    and restore("C3???") == init(0) and restore("C4???") == init(0)
expect List.all([0, 1, 13, 31, 63], |seed| {
    mid = play(init(seed), "dxwda")
    restore(snapshot(mid)) == mid
})
expect won.phase == "won" and restore(snapshot(won)) == won
expect restore("C2AAA${won.journal}") == won and restore("C2BAA") == init(1)
    and restore(snapshot_c3(won)) == won and restore("C2CAA").seed == 2
expect {
    over = play(won, "awdxxz")
    over.phase == "won" and over.score == won.score and over.hand == []
        and Str.contains(over.notice, "ERROR: match over")
        and update(won, 1, "reset").hand == init(0).hand
        and update(won, 1, "reset").debt == 15
}
expect restore("${snapshot(won)}xAA") == init(0)

won = play(init(0), "xddxxddxdddxxxx")
expect won.turn == 8 and won.score == 6 and won.rival == [] and won.hand == []
expect won.points == 95 and won.phase == "won" and grade(won) == "B"
expect Str.contains(view(won), "GRADE B") and Str.contains(view(won), "SCORE 95 pts")
    and Str.contains(view(won), "Buttons: [Next] [Reset] [Help]")
    and Str.contains(records(won), "\"grade\":\"B\"")
expect answer([59, 47, 55], 54, 0) == 47 and cpu_lead([52, 47, 55]) == 55
expect beats(44, 59) and !beats(59, 44) and !beats(59, 46)
expect answer([44, 47], 59, 0) == 47
expect answer([44, 46], 51, 0) == 44 and answer([44, 46], 51, 1) == 46
expect {
    following = play(init(0), "xx")
    illegal = update(following, 1, "d")
    rejected = update(illegal, 1, "x")
    following.lead == 55 and following.score == 1 and rejected.turn == following.turn
        and rejected.hand == illegal.hand and Str.contains(rejected.notice, "ERROR:")
}
expect List.len(Str.to_utf8(snapshot(won))) == 37

lost = play(init(3), "xdxddxxxxxx")
expect lost.turn == 8 and lost.score == 3 and lost.phase == "lost" and lost.points == 35
expect grade(lost) == "D" and restore(snapshot(lost)) == lost
    and Str.contains(view(lost), "GRADE D")
expect {
    drawn = play(init(0), "dddddddxdxxddxddxdxdxx")
    drawn.phase == "draw" and drawn.score == 4 and grade(drawn) == "C"
}
expect Str.contains(view(init(0)), "GOAL win 5 of 8 tricks")
    and Str.contains(view(init(0)), "SCORE 0 pts")
    and Str.contains(view(init(0)), "GRADE -")
    and Str.contains(view(init(0)), "Buttons: [Left] [Right] [Play] [Hint] [Concede] [Reset] [Help]")
expect Str.contains(view(play(init(0), "xxxddddx")), "DANGER: must win every remaining trick")
expect update(init(0), 1, "[Right]") == update(init(0), 1, "d")
    and update(init(0), 1, "D") == update(init(0), 1, "right")
    and update(init(0), 1, "[Play]") == update(init(0), 1, "x")
    and update(init(0), 1, "X") == update(init(0), 1, "play")
expect update(init(0), 1, "kd").pos == 5 and update(init(0), 1, "KD").pos == 5
    and Str.contains(update(init(0), 1, "KH").notice, "ERROR:")
    and Str.contains(update(init(0), 1, "zebra").notice, "ERROR: unknown command")
expect {
    hinted = update(init(0), 1, "[Hint]")
    hinted.pos == 5 and hinted.hints == 1 and hinted.debt == 10
        and Str.contains(hinted.notice, "KD") and !Str.contains(hinted.notice, "rollout")
        and restore(snapshot(hinted)) == hinted
}
expect {
    spent = update(update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "hint"), 1, "hint")
    spent.hints == 3 and spent.debt == 30 and Str.contains(spent.notice, "ERROR:")
        and !Str.contains(view(spent), "[Hint]")
        and restore(snapshot(spent)) == spent
}
expect {
    nxt = update(won, 1, "[Next]")
    nxt.seed == 1 and nxt.level == 1 and nxt.phase == "in_progress"
        and Str.contains(view(nxt), "GOAL win 6 of 8 tricks")
        and update(play(nxt, "d"), 1, "reset").hand == nxt.hand
        and update(play(nxt, "d"), 1, "reset").resets == 1
        and restore(snapshot(play(nxt, "dx"))) == play(nxt, "dx")
}
expect Str.contains(update(init(0), 1, "next").notice, "ERROR:")
    and update(lost, 1, "next").seed == 4 and update(lost, 1, "next").level == 0
expect init(2).seed == 3 and init(25).seed == 26 and start(2, 1).seed == 4
    and List.all([2, 5, 25, 27, 39, 60], |seed| winnable(init(seed).seed, 0))
expect {
    conceded = update(play(init(0), "x"), 1, "[Concede]")
    eased = update(update(update(won, 1, "[Next]"), 1, "concede"), 1, "[Next]")
    conceded.phase == "lost" and conceded.turn == 1 and conceded.debt == 10
        and grade(conceded) == "F" and restore(snapshot(conceded)) == conceded
        and Str.contains(view(conceded), "Buttons: [Next] [Reset] [Help]")
        and eased.seed == 3 and eased.level == 0 and eased.debt == 10
}
expect {
    once = update(play(init(0), "x"), 1, "reset")
    twice = update(play(once, "x"), 1, "reset")
    capped = update(twice, 1, "reset")
    once.resets == 1 and once.debt == 15 and twice.resets == 2 and twice.debt == 30
        and capped.resets == 2 and capped.hand == twice.hand and capped.debt == twice.debt
        and Str.contains(capped.notice, "ERROR: reset cap")
        and restore(snapshot(twice)) == twice
}
expect {
    before = play(init(0), "dx")
    junk = update(before, 1, "zebra")
    Str.contains(junk.notice, "ERROR:") and junk.turn == before.turn
        and junk.score == before.score and junk.hand == before.hand
        and junk.pos == before.pos and junk.points == before.points
        and junk.hints == before.hints and junk.debt == before.debt
        and junk.journal == before.journal
}

# --- Additional edge-case, alias, scoring, and snapshot/restore tests ---

expect face(0) == "--" and face_lower(0) == "--"
    and suit(0) == "H" and suit(1) == "D" and suit(2) == "C" and suit(3) == "S"
    and face(56) == "AH" and face_lower(56) == "ah"

expect symbol(0) == "A" and symbol(26) == "a" and symbol(52) == "0" and symbol(62) == "-" and symbol(63) == "_"
    and number(Str.to_utf8("Aa0-_?"), 0) == 0
    and number(Str.to_utf8("Aa0-_?"), 1) == 26
    and number(Str.to_utf8("Aa0-_?"), 2) == 52
    and number(Str.to_utf8("Aa0-_?"), 3) == 62
    and number(Str.to_utf8("Aa0-_?"), 4) == 63
    and number(Str.to_utf8("Aa0-_?"), 5) == 64

expect {
    s = shuffle([1, 2, 3, 4, 5, 6], 13)
    shuffle([1, 2, 3, 4, 5, 6], 0) == [1, 2, 3, 4, 5, 6]
    and List.len(s) == 6
    and List.all([1, 2, 3, 4, 5, 6], |v| List.contains(s, v))
}

expect target(init(0)) == 5 and target({ ..init(0), level: 1 }) == 6 and target({ ..init(0), level: 9 }) == 6

expect grade(init(0)) == "-"
    and grade({ ..init(0), phase: "won", score: 8, hints: 0, resets: 0, debt: 0 }) == "S"
    and grade({ ..init(0), phase: "won", score: 8, hints: 1, resets: 0, debt: 0 }) == "A"
    and grade({ ..init(0), phase: "won", score: 7, hints: 0, resets: 0, debt: 0 }) == "A"
    and grade({ ..init(0), phase: "won", score: 6, hints: 0, resets: 0, debt: 0 }) == "B"
    and grade({ ..init(0), phase: "draw", score: 4 }) == "C"
    and grade({ ..init(0), phase: "lost", score: 3 }) == "D"
    and grade({ ..init(0), phase: "lost", score: 2 }) == "F"

expect net({ ..init(0), points: 40, debt: 15 }) == 25
    and net({ ..init(0), points: 10, debt: 25 }) == 0
    and add_debt(170, 20) == 180
    and add_debt(10, 15) == 25

expect legal([45, 46, 47], 0, 45)
    and !legal([45, 46, 47], 49, 46)
    and legal([45, 46, 47], 49, 45)
    and legal([44, 46, 47], 49, 46)

expect beats(53, 49) and !beats(49, 53) and beats(44, 59) and !beats(59, 44) and !beats(58, 57)

expect cost(44) == 144 and cost(59) == 59 and cheapest([44, 59, 47]) == 47

expect normalize("LEFT") == "a"
    and normalize("<") == "a"
    and normalize(">") == "d"
    and normalize("Enter") == "x"
    and normalize("p") == "x"
    and normalize("HELP") == "help"
    and normalize("?") == "help"
    and normalize("Rematch") == "next"
    and normalize("restart") == "reset"
    and normalize("Forfeit") == "concede"
    and normalize("bogus") == "bogus"

expect is_face_key("AH") and is_face_key("jd") and !is_face_key("2H") and !is_face_key("AX") and !is_face_key("A")

expect {
    m = init(0)
    helped = update(m, 1, "help")
    qmark = update(m, 1, "?")
    helped.notice == help_text and qmark.notice == help_text
    and helped.turn == m.turn and helped.points == m.points and helped.debt == m.debt
    and restore(snapshot(helped)) == helped
}

expect update(init(0), 1, "a").pos == 7
    and update(update(init(0), 1, "a"), 1, "d").pos == 0

expect wants(init(0)) == "{}" and layout(init(0), 100, 30) == view(init(0))

expect {
    rec = records(won)
    Str.contains(rec, "\"app_id\":\"crest-tricks\"")
    and Str.contains(rec, "\"score\":95")
    and Str.contains(rec, "\"outcome\":\"won\"")
    and Str.contains(rec, "\"grade\":\"B\"")
}

expect {
    l9_win = { ..won, level: 9 }
    nxt = update(l9_win, 1, "next")
    nxt.level == 9 and winnable(nxt.seed, 9)
}

expect {
    drawn = { ..init(0), phase: "draw", level: 2, score: 5, points: 50, debt: 10 }
    nxt = update(drawn, 1, "next")
    nxt.level == 2 and nxt.debt == 0
}

expect {
    m = init(0)
    reset_clean = update(m, 1, "reset")
    reset_clean.debt == 0 and reset_clean.resets == 1 and reset_clean.hand == m.hand
}

expect restore("C2") == init(0)
    and restore("C3AA") == init(0)
    and restore("C4AA") == init(0)
    and restore("C4AAAAAAAAAAAAx") == init(0)

expect List.all([0, 3, 8, 17, 42, 61], |seed| {
    m = init(seed)
    List.len(m.hand) == 8 and List.len(m.rival) == 8 and restore(snapshot(m)) == m
})

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
