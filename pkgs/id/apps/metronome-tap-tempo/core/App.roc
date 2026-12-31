import lib.RocNum
import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocList
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

## A steady-beat metronome and tap-along game. `bpm` is beats per minute in
## hundredths, so 12000 is 120 BPM; a beat is one unit of the time signature.
## `accents` lists accented beats of the bar, 1-based and ascending. `taps`
## holds the current tap run's times in milliseconds, at most `max_taps`.
## `show` is how many beats from the start the panel lists, 0 for none.
## `target` is the challenge tempo in hundredths, 0 for no challenge; while a
## challenge runs `bpm` stays equal to `target` and taps are scored against
## it instead of setting the tempo. Accuracy, streak and grade are derived
## from `taps` and `target`. The arcade layer adds banked `score`, `lives`
## (a judged miss or forfeiting a bad run costs one; zero is game over),
## `level` (rounds cleared via `next`, which tightens the goal), `hints`
## (0 or 1: an unpaid hint debt, deducted when a round next banks and
## surviving retry, quit, reset and loss until then) and
## `seed` (the init seed reduced mod 99990, so replays vary by seed).
Model : {
    bpm : U64,
    beats : U64,
    unit : U64,
    accents : List(U64),
    taps : List(U64),
    show : U64,
    target : U64,
    score : U64,
    lives : U64,
    level : U64,
    hints : U64,
    seed : U64,
    message : Str,
    ok : Bool,
}

title = "Metronome & Tap Tempo"
app_id = "metronome-tap-tempo"
help = "Try challenge, then tap <ms> on each beat; next when cleared; hint is a 15-point debt until a round banks; retry; restart keeps your setup and any hint debt; or bpm 90; sig 3/4; accent 1 3; beats 6."

min_bpm : U64
min_bpm = 2000

max_bpm : U64
max_bpm = 30000

## The fastest and slowest tap intervals the tempo range allows.
min_gap : U64
min_gap = 200

max_gap : U64
max_gap = 3000

## Nine taps give eight intervals to average.
max_taps : U64
max_taps = 9

max_beats : U64
max_beats = 16

max_show : U64
max_show = 64

## Challenge tempi run from 40 to 240 BPM; `next` raises the target by
## 8, 12 or 16 BPM depending on seed and level. A round starts cleared by
## four intervals (five taps) averaging at least 90% accuracy; higher
## levels demand more gaps and a higher percentage. A gap within 8% of
## the beat extends the streak. The round is judged the moment the
## required gaps are in: a pass banks points, a miss costs a life.
min_target : U64
min_target = 4000

max_target : U64
max_target = 24000

goal_gaps : U64
goal_gaps = 4

goal_accuracy : U64
goal_accuracy = 90

max_lives : U64
max_lives = 3

hint_cost : U64
hint_cost = 15

win_bonus : U64
win_bonus = 250

## Taps are milliseconds since any start, below about 31 years.
max_tap_time : U64
max_tap_time = 999999999999

## One minute in hundredths of a millisecond, times the BPM scale of 100.
minute_scaled : U64
minute_scaled = 600000000

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    reset = |_seed| restart_model(model)
    Commands.dispatch(model, raw, 160, "BPM counts beats of the time signature's unit. ${help}", { reset, example, apply })
}

## Seed 0 is the classic 120 BPM start; other seeds start at a different
## tempo and step differently on `next`, so replays are not identical.
init : U64 -> Model
init = |seed| {
    start = List.get([12000, 11000, 10000, 13200, 9000], seed % 5) ?? 12000
    { bpm: start, beats: 4, unit: 4, accents: [1], taps: [], show: 0, target: 0, score: 0, lives: max_lives, level: 0, hints: 0, seed: seed % 99990, message: help, ok: Bool.True }
}

## Difficulty escalation: every three levels add a required gap (to at
## most eight, nine taps), every two levels add a point of goal accuracy
## (to at most 95%).
required_gaps : Model -> U64
required_gaps = |model| goal_gaps + RocNum.min_u64(model.level / 3, 4)

goal_pct : Model -> U64
goal_pct = |model| goal_accuracy + RocNum.min_u64(model.level / 2, 5)

judged : Model -> Bool
judged = |model| model.target > 0 and List.len(gaps_of(model.taps)) >= required_gaps(model)

## Points banked by a cleared round: accuracy plus streak and level
## bonuses, minus any unpaid hint debt; banking pays the debt off.
round_points : Model -> U64
round_points = |model| {
    total = challenge_accuracy(model) + challenge_streak(model) * 5 + model.level * 10
    penalty = model.hints * hint_cost
    if total > penalty { total - penalty } else { 10 }
}

next_target : Model -> U64
next_target = |model| {
    raised = model.target + 800 + ((model.seed + model.level + 1) % 3) * 400
    if raised > max_target { max_target } else { raised }
}

victory_target : Model -> U64
victory_target = |model| 10000 + (model.seed % 3) * 1000

## Starting a challenge is always a fresh game, so re-challenging an easy
## tempo cannot farm banked points; `next` is the only way to carry a
## score forward. An unpaid hint debt is the one thing that carries into
## the fresh game, so quitting or losing cannot shed it.
fresh_game : Model, U64 -> Model
fresh_game = |model, target| settle({ ..model, target: target, bpm: target, taps: [], score: 0, lives: max_lives, level: 0 })

## `reset`/`restart` clears the game and tap run but keeps the player's
## setup (tempo, signature, accents, listed beats), the seed and any
## unpaid hint debt, so it never wipes configuration the player chose
## and cannot be used to shed the debt. The dispatch reset callback
## closes over the current model for the same reason.
restart_model : Model -> Model
restart_model = |model| settle({ ..model, taps: [], target: 0, score: 0, lives: max_lives, level: 0 })

## `retry` (and `tap clear`) clears the run. A judged miss already paid
## its life, so retrying it is free; forfeiting an unjudged run whose
## accuracy is already below goal costs a life, so bad gaps cannot be
## dodged for free; a cleared round cannot be cleared at all, so its
## banked points and unlock cannot be re-earned.
retry : Model -> Model
retry = |model| {
    if model.target == 0 {
        settle({ ..model, taps: [] })
    } else if model.lives == 0 {
        refuse(model, "Game over: type challenge for a fresh game.")
    } else if challenge_done(model) {
        refuse(model, "Round already cleared: type next; clearing it would erase the unlock.")
    } else if judged(model) {
        settle({ ..model, taps: [] })
    } else if List.len(gaps_of(model.taps)) >= 1 and challenge_accuracy(model) < goal_pct(model) {
        settle({ ..model, taps: [], lives: model.lives - 1 })
    } else {
        settle({ ..model, taps: [] })
    }
}

## ASCII case-insensitive word equality, so the text box and terminal
## accept the same commands in any case.
eq_ci : Str, Str -> Bool
eq_ci = |a, b| {
    fold = |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }
    left = Str.to_utf8(a)
    right = Str.to_utf8(b)
    List.len(left) == List.len(right) and List.all(RocList.range(0, List.len(left)), |i| fold(List.get(left, i) ?? 0) == fold(List.get(right, i) ?? 0))
}

## Canonical command word, with aliases; unknown words pass through so
## the refusal can name the problem instead of failing silently.
canonical : Str -> Str
canonical = |word| {
    if eq_ci(word, "bpm") or eq_ci(word, "tempo") {
        "bpm"
    } else if eq_ci(word, "sig") or eq_ci(word, "signature") {
        "sig"
    } else if eq_ci(word, "accent") or eq_ci(word, "accents") {
        "accent"
    } else if eq_ci(word, "tap") {
        "tap"
    } else if eq_ci(word, "taps") {
        "taps"
    } else if eq_ci(word, "beats") {
        "beats"
    } else if eq_ci(word, "challenge") or eq_ci(word, "play") or eq_ci(word, "start") {
        "challenge"
    } else if eq_ci(word, "next") or eq_ci(word, "advance") {
        "next"
    } else if eq_ci(word, "hint") or eq_ci(word, "clue") {
        "hint"
    } else if eq_ci(word, "retry") or eq_ci(word, "clear") or eq_ci(word, "again") {
        "retry"
    } else if eq_ci(word, "help") {
        "help"
    } else if eq_ci(word, "example") {
        "example"
    } else if eq_ci(word, "reset") or eq_ci(word, "restart") {
        "reset"
    } else {
        word
    }
}

## The worked example: four taps half a second apart, then four beats.
## Refused during a challenge, where it would abandon the round and show
## a worked tap spacing; outside one it keeps the seed and any hint debt.
example : Model -> Model
example = |model| {
    if model.target > 0 {
        refuse(model, "Example is refused during a challenge; finish the round, or retry, next or reset. Nothing changed.")
    } else {
        shown = apply(apply(init(model.seed), ["taps", "0", "500", "1000", "1500"]), ["beats", "4"])
        { ..shown, hints: model.hints }
    }
}

## Every refusal is a loud ERROR and changes nothing but the message.
refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message: "ERROR: ${message}" }

## Accepted commands leave a message that depends only on the state, so a
## restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    hint_note = if model.hints > 0 { "an unpaid hint debt of ${hint_cost.to_str()} points comes off the bank for this round" } else { "hint costs ${hint_cost.to_str()} points" }
    message = if model.target > 0 and model.lives == 0 {
        "GAME OVER at ${bpm_text(model.target)} BPM: score ${model.score.to_str()}, level ${(model.level + 1).to_str()}. Type challenge for a fresh game."
    } else if model.target > 0 and judged(model) and challenge_done(model) and model.target >= max_target {
        "WIN: top tempo ${bpm_text(model.target)} BPM cleared at ${challenge_accuracy(model).to_str()}% accuracy, grade ${challenge_grade(model)}, score ${model.score.to_str()}. Type next for a victory lap at ${bpm_text(victory_target(model))} BPM."
    } else if model.target > 0 and judged(model) and challenge_done(model) {
        "Cleared ${bpm_text(model.target)} BPM: accuracy ${challenge_accuracy(model).to_str()}%, streak ${challenge_streak(model).to_str()}, grade ${challenge_grade(model)}, score ${model.score.to_str()}. Type next for ${bpm_text(next_target(model))} BPM."
    } else if model.target > 0 and judged(model) {
        "Miss at ${bpm_text(model.target)} BPM: accuracy ${challenge_accuracy(model).to_str()}% is below the ${goal_pct(model).to_str()}% goal, grade ${challenge_grade(model)}, lives left ${model.lives.to_str()}. Type retry to try again."
    } else if model.target > 0 and List.len(model.taps) >= 2 {
        "Challenge ${bpm_text(model.target)} BPM: accuracy ${challenge_accuracy(model).to_str()}%, streak ${challenge_streak(model).to_str()}, grade ${challenge_grade(model)}; ${(required_gaps(model) + 1 - List.len(model.taps)).to_str()} more tap(s) to judgment at ${goal_pct(model).to_str()}%+."
    } else if model.target > 0 {
        "Challenge level ${(model.level + 1).to_str()}: tap on the beat; ${(required_gaps(model) + 1).to_str()} taps at ${goal_pct(model).to_str()}%+ accuracy clear ${bpm_text(model.target)} BPM. A miss costs a life; ${hint_note}."
    } else if List.len(model.taps) >= 2 {
        "Tapped tempo: ${bpm_text(model.bpm)} BPM."
    } else if List.len(model.taps) == 1 {
        "Tap again to measure the tempo."
    } else {
        help
    }
    { ..model, ok: Bool.True, message: message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = canonical(Commands.arg(words, 0))
    count = List.len(words)
    if command == "bpm" and count == 2 {
        value = Portions.amount(Commands.arg(words, 1), 2)
        if value == Portions.invalid or value < min_bpm or value > max_bpm {
            refuse(model, "Enter a tempo from 20 to 300 BPM, with at most two decimals.")
        } else {
            settle({ ..model, bpm: value, taps: [], target: 0 })
        }
    } else if command == "sig" and count == 2 {
        match parse_sig(Commands.arg(words, 1)) {
            Ok(sig) => settle({ ..model, beats: sig.beats, unit: sig.unit, accents: [1] })
            Err(_) => refuse(model, "Write a time signature like 4/4, 3/4 or 6/8: 1 to 16 beats of a 1, 2, 4, 8, 16 or 32 note.")
        }
    } else if command == "accent" and count >= 2 {
        accent(model, List.drop_first(words, 1))
    } else if command == "tap" and count == 2 and eq_ci(Commands.arg(words, 1), "clear") {
        retry(model)
    } else if command == "tap" and count == 2 {
        taps(model, [Commands.arg(words, 1)])
    } else if command == "taps" and count >= 2 and count <= 10 {
        taps(model, List.drop_first(words, 1))
    } else if command == "beats" and count == 2 {
        shown = whole(Commands.arg(words, 1), 2) ?? (max_show + 1)
        if shown <= max_show {
            settle({ ..model, show: shown })
        } else {
            refuse(model, "List from 0 to 64 beats.")
        }
    } else if command == "challenge" and count == 1 {
        if model.bpm < min_target or model.bpm > max_target {
            refuse(model, "Set a tempo from 40 to 240 BPM first, or challenge 120.")
        } else {
            fresh_game(model, model.bpm)
        }
    } else if command == "challenge" and count == 2 and eq_ci(Commands.arg(words, 1), "off") {
        settle({ ..model, target: 0, taps: [] })
    } else if command == "challenge" and count == 2 {
        value = Portions.amount(Commands.arg(words, 1), 2)
        if value == Portions.invalid or value < min_target or value > max_target {
            refuse(model, "Enter a challenge tempo from 40 to 240 BPM, like challenge 120, or challenge off.")
        } else {
            fresh_game(model, value)
        }
    } else if command == "next" and count == 1 {
        if model.target == 0 {
            refuse(model, "No challenge yet: type challenge, then tap on the beat.")
        } else if model.lives == 0 {
            refuse(model, "Game over: type challenge for a fresh game.")
        } else if !challenge_done(model) {
            refuse(model, "Not yet: ${(required_gaps(model) + 1).to_str()} taps at ${goal_pct(model).to_str()}%+ accuracy clear ${bpm_text(model.target)} BPM; retry restarts the run.")
        } else if model.target >= max_target {
            settle({ ..model, target: victory_target(model), bpm: victory_target(model), taps: [], score: model.score + (if model.score > 0 { win_bonus } else { 0 }), lives: if model.score > 0 { RocNum.min_u64(model.lives + 1, max_lives) } else { model.lives }, level: model.level + 1, hints: 0 })
        } else {
            settle({ ..model, target: next_target(model), bpm: next_target(model), taps: [], level: model.level + 1, hints: 0 })
        }
    } else if command == "hint" and count == 1 {
        hint(model)
    } else if command == "retry" and count == 1 {
        retry(model)
    } else if command == "help" and count == 1 {
        { ..model, ok: Bool.True, message: help }
    } else if command == "example" and count == 1 {
        example(model)
    } else if command == "reset" and count == 1 {
        restart_model(model)
    } else if is_known(command) {
        refuse(model, "Wrong form (extra words or missing words) for ${command}: try ${usage_for(command)}. Nothing changed.")
    } else {
        refuse(model, "Unknown command \"${Commands.arg(words, 0)}\"; nothing changed. ${help}")
    }
}

is_known : Str -> Bool
is_known = |command| List.any(["bpm", "sig", "accent", "tap", "taps", "beats", "challenge", "next", "hint", "retry", "help", "example", "reset"], |known| known == command)

usage_for : Str -> Str
usage_for = |command| {
    if command == "bpm" {
        "bpm 90"
    } else if command == "sig" {
        "sig 3/4"
    } else if command == "accent" {
        "accent 1 3, or accent none"
    } else if command == "tap" {
        "tap 1500, or tap clear"
    } else if command == "taps" {
        "taps with one to nine tap times"
    } else if command == "beats" {
        "beats 6"
    } else if command == "challenge" {
        "challenge, challenge 90, or challenge off"
    } else {
        command
    }
}

## A hint never states the exact beat length (the panel hides it during a
## challenge too): it reports how the last gap felt and the tolerances.
## One unpaid hint at a time: the debt comes off the next round that
## banks, so it is neither free at score 0 nor refundable by retrying,
## quitting, resetting or losing.
hint : Model -> Model
hint = |model| {
    if model.target == 0 {
        refuse(model, "Hint is only for a challenge round: type challenge first; there it is a ${hint_cost.to_str()}-point debt until a round banks.")
    } else if model.lives == 0 {
        refuse(model, "Game over: type challenge for a fresh game.")
    } else if judged(model) {
        refuse(model, "Round already judged: type next or retry.")
    } else if model.hints > 0 {
        refuse(model, "Hint already used or its debt is still unpaid; it costs ${hint_cost.to_str()} points when a round banks, and survives retry, quit, reset and loss until then.")
    } else {
        gaps = gaps_of(model.taps)
        feel = if List.is_empty(gaps) {
            "count a steady pulse and tap on it"
        } else if gap_error(model.target, last_of(gaps)) <= 80 {
            "your last gap was in the pocket; keep that pulse"
        } else if gap_error(model.target, last_of(gaps)) <= 150 {
            "your last gap was close; steady the pulse"
        } else {
            "your last gap was far off; subdivide and count evenly"
        }
        { ..model, hints: 1, ok: Bool.True, message: "Hint (${hint_cost.to_str()}-point debt until a round banks): ${feel}. Gaps within 8% of the beat hold the streak; average error must stay under ${(100 - goal_pct(model)).to_str()}%." }
    }
}

## Whole numbers of at most `width` digits, with no sign or leading zero.
whole : Str, U64 -> Try(U64, [Bad])
whole = |text, width| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    first = List.first(bytes) ?? 0
    if size == 0 or size > width or (size > 1 and first == 48) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Bad)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + b.to_u64() - 48))
    }
}

parse_sig : Str -> Try({ beats : U64, unit : U64 }, [Bad])
parse_sig = |text| {
    parts = Str.split_on(text, "/")
    if List.len(parts) != 2 {
        Err(Bad)
    } else {
        b = whole(List.first(parts) ?? "", 2) ?? 0
        u = whole(List.get(parts, 1) ?? "", 2) ?? 0
        if b >= 1 and b <= max_beats and List.any([1, 2, 4, 8, 16, 32], |x| x == u) {
            Ok({ beats: b, unit: u })
        } else {
            Err(Bad)
        }
    }
}

accent : Model, List(Str) -> Model
accent = |model, args| {
    if List.len(args) == 1 and eq_ci(List.first(args) ?? "", "none") {
        settle({ ..model, accents: [] })
    } else {
        parsed = List.map(args, |a| whole(a, 2))
        good = List.all(parsed, |r| {
            match r {
                Ok(n) => n >= 1 and n <= model.beats
                Err(_) => Bool.False
            }
        })
        if !good {
            refuse(model, "Name accented beats from 1 to ${model.beats.to_str()}, or accent none.")
        } else {
            wanted = List.map(parsed, |r| r ?? 0)
            chosen = List.keep_if(RocList.range(1, model.beats + 1), |n| List.any(wanted, |w| w == n))
            settle({ ..model, accents: chosen })
        }
    }
}

## Taps must come in order. A gap shorter than 200 ms is faster than the
## tempo range and is refused. Outside a challenge a gap longer than 3 s
## starts a new run and the run keeps its latest nine taps; inside a
## challenge a long gap counts as the (bad) gap it is, the run is locked
## once judged, and sending more taps than the round needs is refused, so
## early bad gaps cannot slide out of the average. Every tap in one
## command is checked before any is kept. Reaching the required gaps
## judges the round at once: a pass banks points, a miss costs a life.
taps : Model, List(Str) -> Model
taps = |model, args| {
    if model.target > 0 and model.lives == 0 {
        refuse(model, "Game over: type challenge for a fresh game.")
    } else if judged(model) {
        refuse(model, "Round already judged: type next if you cleared it, or retry if you missed.")
    } else if model.target > 0 and List.len(model.taps) + List.len(args) > required_gaps(model) + 1 {
        refuse(model, "This round is judged after ${(required_gaps(model) + 1).to_str()} taps; send fewer taps.")
    } else {
        parsed = List.map(args, |a| whole(a, 12))
        if !List.all(parsed, |r| (r ?? max_tap_time + 1) <= max_tap_time) {
            refuse(model, "Enter tap times as whole milliseconds, like tap 1500.")
        } else {
            times = List.map(parsed, |r| r ?? 0)
            step = List.fold(times, Ok(model.taps), |acc, t| {
                match acc {
                    Ok(run) => add_tap(run, t, model.target > 0)
                    Err(e) => Err(e)
                }
            })
            match step {
                Ok(run) => {
                    tempo = if model.target > 0 { model.bpm } else if List.len(run) >= 2 { tap_bpm(run) } else { model.bpm }
                    candidate = { ..model, taps: run, bpm: tempo }
                    if judged(candidate) and challenge_done(candidate) {
                        settle({ ..candidate, score: candidate.score + round_points(candidate), hints: 0 })
                    } else if judged(candidate) {
                        settle({ ..candidate, lives: candidate.lives - 1 })
                    } else {
                        settle(candidate)
                    }
                }
                Err(Early) => refuse(model, "Each tap must come after the previous one.")
                Err(Fast) => refuse(model, "Taps closer than 200 ms are faster than 300 BPM.")
            }
        }
    }
}

add_tap : List(U64), U64, Bool -> Try(List(U64), [Early, Fast])
add_tap = |run, t, in_challenge| {
    last = last_of(run)
    if List.is_empty(run) {
        Ok([t])
    } else if t <= last {
        Err(Early)
    } else if t - last < min_gap {
        Err(Fast)
    } else if t - last > max_gap and !in_challenge {
        Ok([t])
    } else {
        kept = if List.len(run) >= max_taps { List.drop_first(run, 1) } else { run }
        Ok(List.append(kept, t))
    }
}

last_of : List(U64) -> U64
last_of = |values| if List.is_empty(values) { 0 } else { List.get(values, List.len(values) - 1) ?? 0 }

## The average of the run's intervals, as BPM in hundredths, rounded half up.
tap_bpm : List(U64) -> U64
tap_bpm = |run| {
    n = List.len(run) - 1
    span = last_of(run) - (List.first(run) ?? 0)
    (6000000 * n + span / 2) / span
}

## Beat k starts at k minutes divided by the tempo, rounded half up to a
## hundredth of a millisecond. Each start is computed from zero, so the
## listed times never drift.
start_of : U64, U64 -> U64
start_of = |bpm, k| (2 * k * minute_scaled + bpm) / (2 * bpm)

## The run's intervals in milliseconds, oldest first.
gaps_of : List(U64) -> List(U64)
gaps_of = |tap_list| {
    if List.len(tap_list) < 2 {
        []
    } else {
        List.map(RocList.range(1, List.len(tap_list)), |i| (List.get(tap_list, i) ?? 0) - (List.get(tap_list, i - 1) ?? 0))
    }
}

## One gap's error against the target beat, in permille of the beat.
gap_error : U64, U64 -> U64
gap_error = |target, gap| {
    beat = start_of(target, 1)
    actual = gap * 100
    diff = if actual >= beat { actual - beat } else { beat - actual }
    diff * 1000 / beat
}

## 100 minus the mean gap error in percent, floored at 0; no gaps, no score.
challenge_accuracy : Model -> U64
challenge_accuracy = |model| {
    gaps = gaps_of(model.taps)
    if model.target == 0 or List.is_empty(gaps) {
        0
    } else {
        total = List.fold(gaps, 0, |acc, gap| acc + gap_error(model.target, gap))
        mean = total / List.len(gaps)
        if mean >= 1000 { 0 } else { 100 - mean / 10 }
    }
}

## Trailing gaps within 8% of the beat; folding in order resets on a miss,
## so the count left standing is the current streak.
challenge_streak : Model -> U64
challenge_streak = |model| {
    if model.target == 0 {
        0
    } else {
        List.fold(gaps_of(model.taps), 0, |streak, gap| if gap_error(model.target, gap) <= 80 { streak + 1 } else { 0 })
    }
}

challenge_done : Model -> Bool
challenge_done = |model| model.target > 0 and List.len(gaps_of(model.taps)) >= required_gaps(model) and challenge_accuracy(model) >= goal_pct(model)

challenge_grade : Model -> Str
challenge_grade = |model| {
    gaps = List.len(gaps_of(model.taps))
    if gaps == 0 {
        "pending"
    } else {
        base = if challenge_accuracy(model) >= 97 {
            "S"
        } else if challenge_accuracy(model) >= goal_pct(model) {
            "A"
        } else if challenge_accuracy(model) >= 80 {
            "B"
        } else if challenge_accuracy(model) >= 70 {
            "C"
        } else if challenge_accuracy(model) >= 60 {
            "D"
        } else if challenge_accuracy(model) >= 50 {
            "E"
        } else {
            "F"
        }
        if gaps < required_gaps(model) { "${base} (provisional)" } else { base }
    }
}

## The declared button row offers only verbatim commands that succeed
## and do something in the current state (no dead retry on an empty run,
## no next before the unlock, no hint once its debt is outstanding), so
## the default-controls deck, text box and terminal all drive the same
## commands exactly as written.
buttons_for : Model -> Str
buttons_for = |model| {
    if model.target > 0 and model.lives == 0 {
        "Buttons: [challenge] [help]"
    } else if model.target > 0 and judged(model) and challenge_done(model) {
        "Buttons: [next] [help]"
    } else if model.target > 0 and judged(model) {
        "Buttons: [retry] [help]"
    } else if model.target > 0 and model.hints == 0 and List.is_empty(model.taps) {
        "Buttons: [hint] [help]"
    } else if model.target > 0 and model.hints == 0 {
        "Buttons: [hint] [retry] [help]"
    } else if model.target > 0 and List.is_empty(model.taps) {
        "Buttons: [help]"
    } else if model.target > 0 {
        "Buttons: [retry] [help]"
    } else if model.bpm >= min_target and model.bpm <= max_target {
        "Buttons: [challenge] [help]"
    } else {
        "Buttons: [challenge 120] [help]"
    }
}

lines : Model -> List(Str)
lines = |model| {
    beat = start_of(model.bpm, 1)
    bar = start_of(model.bpm, model.beats)
    pattern = Str.join_with(List.map(RocList.range(1, model.beats + 1), |n| if is_accent(model, n) { ">" } else { "." }), " ")
    beat_line_text = if model.target > 0 { "Beat: hidden during challenge" } else { "Beat: ${ms_text(beat)} ms, bar: ${ms_text(bar)} ms" }
    base = [
        "Tempo: ${bpm_text(model.bpm)} BPM",
        "Time signature: ${model.beats.to_str()}/${model.unit.to_str()}",
        beat_line_text,
        "Accents: ${pattern}",
    ]
    tapped = List.len(model.taps)
    with_taps = if tapped >= 2 {
        span = last_of(model.taps) - (List.first(model.taps) ?? 0)
        gaps = tapped - 1
        average = (span * 100 + gaps / 2) / gaps
        List.append(base, "Taps: ${tapped.to_str()}, average interval ${ms_text(average)} ms")
    } else if tapped == 1 {
        List.append(base, "Taps: 1")
    } else {
        base
    }
    debt = if model.hints > 0 { ", hint debt ${hint_cost.to_str()} points" } else { "" }
    with_arcade = if model.target > 0 {
        goal = "GOAL: ${(required_gaps(model) + 1).to_str()} taps at ${goal_pct(model).to_str()}%+ accuracy clear ${bpm_text(model.target)} BPM (level ${(model.level + 1).to_str()}); next raises the tempo and difficulty"
        danger = "DANGER: a judged miss or forfeiting a bad run costs a life; hint debt survives retry, quit, reset and loss until a round banks; a cleared round cannot be cleared; bpm or challenge off ends the game and challenge restarts it fresh"
        score_line = if tapped >= 2 {
            unlocked = if challenge_done(model) { ", next unlocked" } else { "" }
            "SCORE: accuracy ${challenge_accuracy(model).to_str()}%, streak ${challenge_streak(model).to_str()}, grade ${challenge_grade(model)}${unlocked}, points ${model.score.to_str()}, lives ${model.lives.to_str()}, level ${(model.level + 1).to_str()}${debt}"
        } else {
            "SCORE: points ${model.score.to_str()}, lives ${model.lives.to_str()}, level ${(model.level + 1).to_str()}, grade pending${debt}"
        }
        List.concat(with_taps, [goal, danger, score_line])
    } else {
        goal = "GOAL: type challenge at 40 to 240 BPM, tap on the beat to clear rounds, and next raises the tempo and difficulty; clearing 240 BPM wins"
        danger = "DANGER: a judged miss or forfeiting a bad run costs a life and zero lives is game over; a hint is a ${hint_cost.to_str()}-point debt that survives quit, reset and loss until a round banks"
        score_line = "SCORE: points ${model.score.to_str()}, lives ${model.lives.to_str()}, level ${(model.level + 1).to_str()}, grade pending${debt}"
        List.concat(with_taps, [goal, danger, score_line])
    }
    List.append(List.concat(with_arcade, List.map(RocList.range(0, model.show), |k| beat_line(model, k))), buttons_for(model))
}

beat_line : Model, U64 -> Str
beat_line = |model, k| {
    bar = k / model.beats + 1
    n = k % model.beats + 1
    mark = if is_accent(model, n) { " (accent)" } else { "" }
    if model.target > 0 {
        "Bar ${bar.to_str()} beat ${n.to_str()}${mark} (time hidden in challenge)"
    } else {
        "Bar ${bar.to_str()} beat ${n.to_str()} at ${ms_text(start_of(model.bpm, k))} ms${mark}"
    }
}

is_accent : Model, U64 -> Bool
is_accent = |model, n| List.any(model.accents, |a| a == n)

## Hundredths as a decimal with the trailing zeros of the fraction dropped.
hundredths : U64 -> Str
hundredths = |value| {
    whole_part = value / 100
    cents = value % 100
    if cents == 0 {
        whole_part.to_str()
    } else if cents % 10 == 0 {
        "${whole_part.to_str()}.${(cents / 10).to_str()}"
    } else if cents < 10 {
        "${whole_part.to_str()}.0${cents.to_str()}"
    } else {
        "${whole_part.to_str()}.${cents.to_str()}"
    }
}

bpm_text : U64 -> Str
bpm_text = |bpm| hundredths(bpm)

ms_text : U64 -> Str
ms_text = |value| hundredths(value)

csv : List(U64) -> Str
csv = |values| if List.is_empty(values) { "-" } else { Str.join_with(List.map(values, |v| v.to_str()), ",") }

## `metronome <bpm> <beats>/<unit> <accents> <taps> <show> <target>
## <score>,<lives>,<level>,<hints>,<seed>,<check>`, where empty lists are
## written as a dash and target 0 means no challenge. The eighth field is
## additive: legacy six-field (no target) and seven-field snapshots still
## restore with arcade defaults (score 0, three lives, level 1, no hint
## used, seed 0). `check` is a tamper-evident checksum over every field,
## so editing the score (or any field) without recomputing it restores
## fresh instead of forging a state.
core_snapshot : Model -> Str
core_snapshot = |m| "metronome ${hundredths(m.bpm)} ${m.beats.to_str()}/${m.unit.to_str()} ${csv(m.accents)} ${csv(m.taps)} ${m.show.to_str()} ${hundredths(m.target)}"

check_of : Model -> U64
check_of = |m| {
    base = ((m.bpm % 99991) * 31 + m.beats * 17 + m.unit * 13 + m.show * 7 + (m.target % 99991) * 3 + (m.score % 99991) * 5 + m.lives * 11 + m.level * 19 + m.hints * 23 + m.seed * 29) % 99991
    with_accents = List.fold(m.accents, base, |acc, a| (acc + (a % 99991) * 37) % 99991)
    List.fold(m.taps, with_accents, |acc, t| (acc + (t % 99991) * 41) % 99991)
}

## Reachable upper bound on a legitimately banked score at a level.
## At most level + 1 rounds can have banked (one per `next`, plus the
## current cleared round), the round banked at level r pays at most
## accuracy 100 + streak 8*5 + level bonus 10*r, and win bonuses need
## a climb back to 240 BPM between them, so at most one per eight
## levels after the first (none is banked yet at level 0). A forged
## snapshot claiming more is rejected even with a recomputed checksum.
score_bound : U64 -> U64
score_bound = |level| {
    rounds = (level + 1) * 140 + 5 * level * (level + 1)
    bonuses = if level == 0 { 0 } else { win_bonus * (level / 8 + 1) }
    rounds + bonuses
}

snapshot : Model -> Str
snapshot = |m| "${core_snapshot(m)} ${m.score.to_str()},${m.lives.to_str()},${m.level.to_str()},${m.hints.to_str()},${m.seed.to_str()},${check_of(m).to_str()}"

## Restore replays the snapshot through the same commands a person types,
## so it accepts exactly what those commands accept. The challenge is
## replayed before the taps so they are scored, not tempo-setting, and
## the level is set before the taps so a high-level round replays under
## its own required-gap count (legacy snapshots replay at the widest
## count, so a legacy nine-tap challenge run still restores, then take
## the arcade defaults). Judging during replay may bank or deduct, so
## the encoded arcade fields are applied afterwards and the whole
## snapshot, checksum included, must reproduce the text exactly.
restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, " ")
    count = List.len(parts)
    if (count != 6 and count != 7 and count != 8) or (List.first(parts) ?? "") != "metronome" {
        init(0)
    } else {
        field = |i| List.get(parts, i) ?? ""
        items = |t| if t == "-" { [] } else { Str.split_on(t, ",") }
        extra = if count == 8 { Str.split_on(field(7), ",") } else { [] }
        extra_value = |i, width| whole(List.get(extra, i) ?? "", width) ?? 999999999
        saved_score = if count == 8 { extra_value(0, 9) } else { 0 }
        saved_lives = if count == 8 { extra_value(1, 2) } else { max_lives }
        saved_level = if count == 8 { extra_value(2, 4) } else { 0 }
        saved_hints = if count == 8 { extra_value(3, 2) } else { 0 }
        saved_seed = if count == 8 { extra_value(4, 6) } else { 0 }
        saved_check = if count == 8 { extra_value(5, 6) } else { 0 }
        extra_ok = count != 8 or (List.len(extra) == 6 and saved_score <= score_bound(saved_level) and saved_lives <= max_lives and saved_level <= 999 and saved_hints <= 1 and saved_seed < 99990 and saved_check < 99991)
        s1 = apply(init(0), ["sig", field(2)])
        s2 = if s1.ok { apply(s1, ["bpm", field(1)]) } else { s1 }
        accents = items(field(3))
        s3 = if !s2.ok {
            s2
        } else if List.is_empty(accents) {
            apply(s2, ["accent", "none"])
        } else {
            apply(s2, List.concat(["accent"], accents))
        }
        s_challenge = if !s3.ok or count == 6 or field(6) == "0" {
            s3
        } else {
            apply(s3, ["challenge", field(6)])
        }
        replay_level = if count == 8 { saved_level } else { 12 }
        s_ready = if s_challenge.ok { { ..s_challenge, level: replay_level, lives: max_lives } } else { s_challenge }
        tap_list = items(field(4))
        s4 = if !s_ready.ok or List.is_empty(tap_list) { s_ready } else { apply(s_ready, List.concat(["taps"], tap_list)) }
        s5 = if s4.ok { apply(s4, ["beats", field(5)]) } else { s4 }
        candidate = settle({ ..s5, score: saved_score, lives: saved_lives, level: saved_level, hints: saved_hints, seed: saved_seed })
        expected_core = if count == 6 { "${text} 0" } else if count == 7 { text } else { core_snapshot(candidate) }
        reachable = !(candidate.lives == 0 and challenge_done(candidate))
        if extra_ok and reachable and s5.ok and core_snapshot(candidate) == expected_core and (count != 8 or snapshot(candidate) == text) {
            candidate
        } else {
            init(0)
        }
    }
}

## Oracles: the issue's worked example by hand (four taps 500 ms apart is
## 120 BPM; 3/4 at 90 BPM accents every third beat, 666.67 ms apart).
expect example(init(0)).bpm == 12000
expect lines(example(init(0))) == [
    "Tempo: 120 BPM",
    "Time signature: 4/4",
    "Beat: 500 ms, bar: 2000 ms",
    "Accents: > . . .",
    "Taps: 4, average interval 500 ms",
    "GOAL: type challenge at 40 to 240 BPM, tap on the beat to clear rounds, and next raises the tempo and difficulty; clearing 240 BPM wins",
    "DANGER: a judged miss or forfeiting a bad run costs a life and zero lives is game over; a hint is a 15-point debt that survives quit, reset and loss until a round banks",
    "SCORE: points 0, lives 3, level 1, grade pending",
    "Bar 1 beat 1 at 0 ms (accent)",
    "Bar 1 beat 2 at 500 ms",
    "Bar 1 beat 3 at 1000 ms",
    "Bar 1 beat 4 at 1500 ms",
    "Buttons: [challenge] [help]",
]
expect {
    waltz = List.fold(["bpm 90", "sig 3/4", "beats 7"], init(0), |m, line| update(m, 1, line))
    lines(waltz) == [
        "Tempo: 90 BPM",
        "Time signature: 3/4",
        "Beat: 666.67 ms, bar: 2000 ms",
        "Accents: > . .",
        "GOAL: type challenge at 40 to 240 BPM, tap on the beat to clear rounds, and next raises the tempo and difficulty; clearing 240 BPM wins",
        "DANGER: a judged miss or forfeiting a bad run costs a life and zero lives is game over; a hint is a 15-point debt that survives quit, reset and loss until a round banks",
        "SCORE: points 0, lives 3, level 1, grade pending",
        "Bar 1 beat 1 at 0 ms (accent)",
        "Bar 1 beat 2 at 666.67 ms",
        "Bar 1 beat 3 at 1333.33 ms",
        "Bar 2 beat 1 at 2000 ms (accent)",
        "Bar 2 beat 2 at 2666.67 ms",
        "Bar 2 beat 3 at 3333.33 ms",
        "Bar 3 beat 1 at 4000 ms (accent)",
        "Buttons: [challenge] [help]",
    ]
}
## Uneven taps average their intervals: 0, 400, 1000 is two gaps of 500 ms
## on average, 120 BPM; 0, 700, 1400 is 85.71 BPM.
expect update(init(0), 1, "taps 0 400 1000").bpm == 12000
expect update(init(0), 1, "taps 0 700 1400").bpm == 8571
## A gap over 3 s starts a new run; the run keeps the latest nine taps.
expect update(init(0), 1, "taps 0 500 5000").taps == [5000]
expect List.len(update(update(init(0), 1, "taps 0 300 600 900 1200 1500 1800 2100 2400"), 1, "tap 2700").taps) == 9
## Typed errors leave the state as it was.
expect {
    m = update(init(0), 1, "taps 0 500")
    bad = update(m, 1, "tap 100")
    !bad.ok and bad.taps == [0, 500] and bad.bpm == m.bpm
}
expect !update(init(0), 1, "taps 0 150").ok
expect !update(init(0), 1, "bpm 19.99").ok
expect update(init(0), 1, "bpm 300").bpm == 30000
expect !update(init(0), 1, "bpm 300.01").ok
expect !update(init(0), 1, "sig 3/5").ok
expect !update(init(0), 1, "sig 17/4").ok
expect !update(init(0), 1, "accent 5").ok
expect update(init(0), 1, "accent 3 1 3").accents == [1, 3]
expect !update(init(0), 1, "beats 65").ok
expect !update(init(0), 1, "tap -5").ok
expect !update(init(0), 1, "").ok
expect lines(update(init(0), 1, "bpm 92.5")) == ["Tempo: 92.5 BPM", "Time signature: 4/4", "Beat: 648.65 ms, bar: 2594.59 ms", "Accents: > . . .", "GOAL: type challenge at 40 to 240 BPM, tap on the beat to clear rounds, and next raises the tempo and difficulty; clearing 240 BPM wins", "DANGER: a judged miss or forfeiting a bad run costs a life and zero lives is game over; a hint is a 15-point debt that survives quit, reset and loss until a round banks", "SCORE: points 0, lives 3, level 1, grade pending", "Buttons: [challenge] [help]"]
## Snapshot and restore round-trip exactly; anything else restores fresh.
expect {
    m = List.fold(["taps 0 480 1000", "sig 6/8", "accent 1 4", "beats 3"], init(0), |s, line| update(s, 1, line))
    restore(snapshot(m)) == m
}
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("metronome 120 4/4 1 - 0x") == init(0)
expect restore("metronome 400 4/4 1 - 0") == init(0)
expect Str.contains(view(example(init(0))), "Metronome")
## Challenge: perfect 500 ms taps at 120 BPM score 100%, streak 4, grade S,
## and the taps no longer move the tempo off the target.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    m.target == 12000 and m.bpm == 12000 and challenge_accuracy(m) == 100 and challenge_streak(m) == 4 and challenge_grade(m) == "S" and challenge_done(m)
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    Str.contains(view(m), "SCORE: accuracy 100%, streak 4, grade S, next unlocked") and Str.contains(view(m), "Buttons: [next] [help]")
}
## Uneven gaps 600/500/600/500 average 10% error: 90% accuracy, grade A,
## streak 1 (only the last gap held), still enough to advance.
expect {
    m = List.fold(["challenge 120", "taps 0 600 1100 1700 2200"], init(0), |s, line| update(s, 1, line))
    challenge_accuracy(m) == 90 and challenge_streak(m) == 1 and challenge_grade(m) == "A" and challenge_done(m)
}
## `next` raises the target (12 BPM at seed 0, level 1) and clears the run; the faster beat
## (about 455 ms) can then be cleared the same way.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000", "next"], init(0), |s, line| update(s, 1, line))
    m.target == 13200 and m.bpm == 13200 and m.taps == []
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000", "next", "taps 0 455 909 1364 1818"], init(0), |s, line| update(s, 1, line))
    challenge_accuracy(m) == 100 and challenge_grade(m) == "S" and challenge_done(m)
}
## `next` is refused before the goal and with no challenge; the state the
## refusal leaves behind keeps its target.
expect !update(init(0), 1, "next").ok
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000"], init(0), |s, line| update(s, 1, line))
    refused = update(m, 1, "next")
    !refused.ok and refused.target == 12000 and refused.taps == m.taps
}
## Challenge starts at the current tempo, `bpm` and `challenge off` end it,
## and out-of-range targets are refused.
expect update(update(init(0), 1, "bpm 90"), 1, "challenge").target == 9000
expect List.fold(["challenge 120", "bpm 90"], init(0), |s, line| update(s, 1, line)).target == 0
expect List.fold(["challenge 120", "challenge off"], init(0), |s, line| update(s, 1, line)).target == 0
expect !update(init(0), 1, "challenge 30").ok
expect !update(init(0), 1, "challenge 241").ok
expect Str.contains(update(update(init(0), 1, "challenge 120"), 1, "hint").message, "15-point debt")
## Challenge state round-trips through the snapshot; a legacy six-field
## snapshot still restores as no challenge.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000", "beats 2"], init(0), |s, line| update(s, 1, line))
    restore(snapshot(m)) == m
}
expect restore("metronome 120 4/4 1 - 0") == init(0)

## Arcade layer: a cleared round banks accuracy plus streak bonus
## (100 + 4*5), cannot be cleared or re-tapped to re-earn it, and the
## score survives `next` while the seed/level step grows (12, then 16).
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    m.score == 120 and !update(m, 1, "retry").ok and !update(m, 1, "tap 2500").ok and update(m, 1, "retry").score == 120
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000", "next", "taps 0 455 909 1364 1818", "next"], init(0), |s, line| update(s, 1, line))
    m.target == 14800 and m.level == 2 and m.score == 250
}
## Win to completion: clearing the top tempo wins, and `next` starts a
## victory lap with the win bonus instead of dead-ending.
expect {
    m = List.fold(["challenge 240", "taps 0 250 500 750 1000"], init(0), |s, line| update(s, 1, line))
    Str.contains(m.message, "WIN") and challenge_done(m)
}
expect {
    m = List.fold(["challenge 240", "taps 0 250 500 750 1000", "next"], init(0), |s, line| update(s, 1, line))
    m.target == 10000 and m.level == 1 and m.score == 370 and m.lives == 3 and m.taps == []
}
## Lose to completion: three judged misses spend three lives, taps are
## then refused, and `challenge` restarts a fresh game.
expect {
    miss = ["taps 0 1000 2000 3000 4000", "retry"]
    m = List.fold(List.concat(List.concat(List.concat(["challenge 120"], miss), miss), ["taps 0 1000 2000 3000 4000"]), init(0), |s, line| update(s, 1, line))
    m.lives == 0 and Str.contains(m.message, "GAME OVER") and !update(m, 1, "tap 4500").ok and !update(m, 1, "next").ok
}
expect {
    miss = ["taps 0 1000 2000 3000 4000", "retry"]
    m = List.fold(List.concat(List.concat(List.concat(["challenge 120"], miss), miss), ["taps 0 1000 2000 3000 4000", "challenge"]), init(0), |s, line| update(s, 1, line))
    m.lives == 3 and m.score == 0 and m.target == 12000 and m.taps == []
}
## A judged miss locks the run until retry; forfeiting a bad unjudged
## run costs a life; overshooting the judged tap count is refused whole.
expect {
    m = List.fold(["challenge 120", "taps 0 1000 2000 3000 4000"], init(0), |s, line| update(s, 1, line))
    m.lives == 2 and !update(m, 1, "tap 4500").ok and update(m, 1, "retry").taps == []
}
expect {
    m = List.fold(["challenge 120", "taps 0 1000 2000", "retry"], init(0), |s, line| update(s, 1, line))
    m.lives == 2 and m.taps == []
}
expect {
    m = update(init(0), 1, "challenge 120")
    refused = update(m, 1, "taps 0 500 1000 1500 2000 2500")
    !refused.ok and refused.taps == [] and refused.lives == 3
}
## Hint: once per round, never states the exact beat, and its cost comes
## out of the banked score even when retrying in between.
expect {
    m = List.fold(["challenge 120", "hint"], init(0), |s, line| update(s, 1, line))
    m.hints == 1 and !Str.contains(m.message, "500") and !update(m, 1, "hint").ok
}
expect {
    m = List.fold(["challenge 120", "hint", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    m.score == 105 and m.hints == 0
}
## The panel hides exact beat times during a challenge and declares only
## state-valid buttons; help carries no worked answer.
expect {
    m = List.fold(["challenge 120", "beats 4"], init(0), |s, line| update(s, 1, line))
    !Str.contains(view(m), "at 500 ms") and Str.contains(view(m), "GOAL:") and Str.contains(view(m), "DANGER:") and Str.contains(view(m), "SCORE:") and Str.contains(view(m), "Buttons: [hint] [help]")
}
expect !Str.contains(view(init(0)), "taps 0 500")
expect Str.contains(view(init(0)), "Buttons: [challenge] [help]") and !Str.contains(view(init(0)), "[hint]")
## Case-insensitive commands and aliases drive the same game; unknown or
## extra words are refused loudly and change nothing.
expect update(init(0), 1, "CHALLENGE 120").target == 12000
expect update(init(0), 1, "Play 90").target == 9000
expect update(init(0), 1, "TEMPO 90").bpm == 9000
expect {
    m = update(init(0), 1, "bpm 90 now")
    !m.ok and m.bpm == 12000 and Str.contains(m.message, "extra words")
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    refused = update(m, 1, "next please")
    !refused.ok and refused.target == 12000 and refused.score == 120
}
expect !update(init(0), 1, "frobnicate").ok
## Seeds vary the start; seed 0 keeps the classic 120 BPM.
expect init(0).bpm == 12000 and init(1).bpm == 11000 and init(2).bpm == 10000
## Re-challenging cannot farm banked points: it starts a fresh game.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000", "challenge off", "challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    m.score == 120 and m.level == 0
}
## Snapshots: the arcade field round-trips, tampering with the score
## breaks the checksum and restores fresh, and legacy seven-field
## snapshots (including a nine-tap challenge run) restore with defaults.
expect {
    m = List.fold(["challenge 120", "hint", "taps 0 500 1000 1500 2000", "next"], init(0), |s, line| update(s, 1, line))
    restore(snapshot(m)) == m
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    restore(Str.replace_each(snapshot(m), " 120,3,0,0,0,", " 999,3,0,0,0,")) == init(0)
}
expect {
    m = restore("metronome 120 4/4 1 0,1000,2000,3000,4000 0 120")
    m.target == 12000 and m.lives == 3 and m.score == 0 and List.len(m.taps) == 5
}
expect List.len(restore("metronome 120 4/4 1 0,500,1000,1500,2000,2500,3000,3500,4000 0 120").taps) == 9

## Reset/restart preserves the player's setup and seed while clearing
## the game; the example preserves the seed too.
expect {
    m = List.fold(["sig 3/4", "accent 1 3", "beats 5", "bpm 90", "challenge 90", "taps 0 667"], init(1), |s, line| update(s, 1, line))
    r = update(m, 1, "reset")
    r.bpm == 9000 and r.beats == 3 and r.unit == 4 and r.accents == [1, 3] and r.show == 5 and r.seed == 1 and r.target == 0 and r.taps == [] and r.score == 0 and r.lives == 3 and update(m, 1, "RESTART").accents == [1, 3]
}
expect example(init(3)).seed == 3 and example(init(3)).bpm == 12000
## Hint outside a challenge is refused, not free; button labels work
## typed exactly as declared in each state.
expect !update(init(0), 1, "hint").ok and Str.contains(update(init(0), 1, "hint").message, "only for a challenge")
expect {
    m = update(init(0), 1, "Challenge")
    h = update(m, 1, "Hint")
    m.target == 12000 and h.hints == 1 and update(h, 1, "Retry").taps == [] and update(init(0), 1, "Help").ok
}
## Grade is provisional mid-run and final once judged.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000"], init(0), |s, line| update(s, 1, line))
    challenge_grade(m) == "S (provisional)" and Str.contains(m.message, "provisional")
}
## Wrong arity and unknown words explain themselves and change nothing.
expect Str.contains(update(init(0), 1, "bpm").message, "try bpm 90") and !update(init(0), 1, "bpm").ok
expect Str.contains(update(init(0), 1, "taps 0 500 1000 1500 2000 2500 3000 3500 4000 4500").message, "one to nine")
expect Str.contains(update(init(0), 1, "frobnicate").message, "frobnicate")
## A legacy cleared top round earns no win bonus (no points were banked
## for it), and a forged score beyond the level bound is rejected even
## with a recomputed checksum.
expect {
    m = update(restore("metronome 240 4/4 1 0,250,500,750,1000 0 240"), 1, "next")
    m.score == 0 and m.target == 10000 and m.level == 1
}
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    restore(snapshot({ ..m, score: 999999 })) == init(0)
}

## Second pass: every grade S-F is reachable at judgment (S and A above;
## even gaps of 600/650/700/750/1000 ms against a 500 ms beat average
## 80/70/60/50/0% accuracy).
expect {
    b = List.fold(["challenge 120", "taps 0 600 1200 1800 2400"], init(0), |s, line| update(s, 1, line))
    c = List.fold(["challenge 120", "taps 0 650 1300 1950 2600"], init(0), |s, line| update(s, 1, line))
    challenge_grade(b) == "B" and challenge_grade(c) == "C"
}
expect challenge_grade(List.fold(["challenge 120", "taps 0 700 1400 2100 2800"], init(0), |s, line| update(s, 1, line))) == "D"
expect challenge_grade(List.fold(["challenge 120", "taps 0 750 1500 2250 3000"], init(0), |s, line| update(s, 1, line))) == "E"
expect challenge_grade(List.fold(["challenge 120", "taps 0 1000 2000 3000 4000"], init(0), |s, line| update(s, 1, line))) == "F"
## Hint debt survives reset, quitting and a judged loss, and is paid
## exactly once when a round next banks (120 - 15 = 105).
expect {
    r = List.fold(["challenge 120", "hint", "reset"], init(0), |s, line| update(s, 1, line))
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], r, |s, line| update(s, 1, line))
    r.hints == 1 and r.target == 0 and m.score == 105 and m.hints == 0
}
expect {
    q = List.fold(["challenge 120", "hint", "challenge off"], init(0), |s, line| update(s, 1, line))
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], q, |s, line| update(s, 1, line))
    q.hints == 1 and m.score == 105
}
expect {
    m = List.fold(["challenge 120", "hint", "taps 0 1000 2000 3000 4000", "retry", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    m.lives == 2 and m.score == 105 and m.hints == 0
}
## Example cannot abandon a challenge or shed a debt outside one.
expect {
    m = List.fold(["challenge 120", "hint", "tap 0"], init(0), |s, line| update(s, 1, line))
    refused = update(m, 1, "example")
    shown = List.fold(["challenge off", "example"], m, |s, line| update(s, 1, line))
    !refused.ok and Str.contains(refused.message, "ERROR:") and refused.target == 12000 and refused.hints == 1 and refused.taps == [0] and shown.hints == 1 and shown.bpm == 12000
}
## Junk input is a loud ERROR and changes no game state.
expect {
    m = List.fold(["challenge 120", "hint", "taps 0 500"], init(0), |s, line| update(s, 1, line))
    bad = update(m, 1, "frobnicate now")
    bad2 = update(m, 1, "tap x")
    !bad.ok and Str.contains(bad.message, "ERROR:") and bad.taps == m.taps and bad.target == m.target and bad.score == m.score and bad.lives == m.lives and bad.hints == m.hints and !bad2.ok and bad2.taps == m.taps
}
## Buttons are verbatim commands, state-aware in every phase.
expect {
    fast = update(init(0), 1, "bpm 300")
    partial = List.fold(["challenge 120", "tap 0"], init(0), |s, line| update(s, 1, line))
    hinted = update(partial, 1, "hint")
    missed = List.fold(["challenge 120", "taps 0 1000 2000 3000 4000"], init(0), |s, line| update(s, 1, line))
    Str.contains(view(fast), "Buttons: [challenge 120] [help]") and update(fast, 1, "challenge 120").target == 12000 and Str.contains(view(partial), "Buttons: [hint] [retry] [help]") and Str.contains(view(hinted), "Buttons: [retry] [help]") and Str.contains(view(missed), "Buttons: [retry] [help]")
}
## Forgery is bounded by reachable states even with a recomputed
## checksum: 999 points at level 0, and a cleared round at zero lives.
expect {
    m = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    restore(snapshot({ ..m, score: 999 })) == init(0)
}
expect {
    cleared = List.fold(["challenge 120", "taps 0 500 1000 1500 2000"], init(0), |s, line| update(s, 1, line))
    restore(snapshot({ ..cleared, lives: 0 })) == init(0)
}
## A hint-debt state with no challenge round-trips through snapshots.
expect {
    m = List.fold(["challenge 120", "hint", "challenge off"], init(0), |s, line| update(s, 1, line))
    restore(snapshot(m)) == m and Str.contains(view(m), "hint debt 15 points")
}
## The seed changes the `next` step, not just the starting tempo:
## clearing 110 BPM advances to 122 at seed 0 and 126 at seed 1.
expect {
    seed_lines = ["taps 0 545 1091 1636 2182", "next"]
    a = List.fold(List.concat(["challenge 110"], seed_lines), init(0), |s, line| update(s, 1, line))
    b = List.fold(List.concat(["challenge"], seed_lines), init(1), |s, line| update(s, 1, line))
    a.target == 12200 and b.target == 12600
}
## Difficulty escalates with level: more required gaps, higher goal.
expect required_gaps({ ..init(0), level: 6 }) == 6 and goal_pct({ ..init(0), level: 6 }) == 93 and required_gaps({ ..init(0), level: 12 }) == 8 and goal_pct({ ..init(0), level: 12 }) == 95
