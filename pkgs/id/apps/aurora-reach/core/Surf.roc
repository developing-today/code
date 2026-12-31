import lib.RocJson

## Real-time campaign rules. The host supplies collisions and one pulse
## per tenth of a simulated second, regardless of its display frame rate.
Surf := {}.{
    State : Model

    new : U64, U64 -> Model
    new = |level, seed| launch(level % 3, seed % 6, 0, 1, 0, 0, 0, 0)

    step : Model, Str -> Model
    step = transition

    snapshot : Model -> Str
    snapshot = pack

    restore : Str -> Model
    restore = unpack

    records : Model -> Str
    records = report

    lines : Model -> List(Str)
    lines = readout
}

Model : {
    level : U64, seed : U64, lap : U64, stage : U64, score : U64,
    clock : U64, hull : U64, tow : U64, safe : U64, pearls : U64,
    stuns : U64, turbo : U64, armor : U64, magnet : U64,
    cooldown : U64, shield : U64,
    # Transient feedback for the last command; never in the WR1 pack.
    # bad marks a rejected command, shown as a loud ERROR line.
    note : Str, bad : Bool,
}

hearts : U64 -> U64
hearts = |level| if level == 0 { 5 } else if level == 1 { 3 } else { 2 }

duration : U64, U64 -> U64
duration = |level, lap| {
    base = if level == 0 { 480 } else if level == 1 { 350 } else { 250 }
    base - (if lap > 5 { 100 } else { 20 * lap })
}

launch : U64, U64, U64, U64, U64, U64, U64, U64 -> Model
launch = |level, seed, lap, stage, score, turbo, armor, magnet| {
    {
        level, seed, lap, stage, score, turbo, armor, magnet,
        clock: duration(level, lap), hull: hearts(level) + armor, tow: 0, safe: 0,
        pearls: 0, stuns: 0, cooldown: 0, shield: 0, note: "", bad: Bool.False,
    }
}

status : Model -> Str
status = |m| {
    if m.hull == 0 or m.clock == 0 { "lost" }
    else if m.safe < 3 { "playing" }
    else if m.stage < 3 { "upgrade" } else { "won" }
}

dec : U64 -> U64
dec = |n| if n > 0 { n - 1 } else { 0 }

award : U64, U64 -> U64
award = |score, bonus| if score + bonus > 999999999 { 999999999 } else { score + bonus }

bank : Model -> Model
bank = |m| {
    count = m.safe + m.tow
    cargo = if m.tow == 3 { 600 } else if m.tow == 2 { 300 } else { 100 }
    perfect = if m.hull == hearts(m.level) + m.armor { 150 } else { 0 }
    finish = if count == 3 { perfect + (m.clock / 10) * 10 } else { 0 }
    { ..m, safe: count, tow: 0, score: award(m.score, cargo + finish) }
}

readout : Model -> List(Str)
readout = |m| {
    state = status(m)
    goal = if state == "playing" {
            "GOAL: tow castaways to the ring; bank all 3 to clear bay ${m.stage.to_str()}/3, lap ${m.lap.to_str()}."
        } else if state == "upgrade" {
            "GOAL: pick an upgrade for bay ${(m.stage + 1).to_str()} of 3."
        } else if state == "won" {
            "GOAL complete! again starts a faster lap; ocean is Free Sail."
        } else {
            "GOAL failed. again retries this level and seed, score reset."
        }
    danger = if m.note != "" and m.bad { "ERROR: ${m.note} No change made." }
        else if m.note != "" { "Note: ${m.note}" }
        else if state == "playing" and m.clock <= 50 {
            "DANGER: clock low. Bank the tow or grab a pearl for +2 seconds."
        } else if state == "playing" and m.hull == 1 {
            "DANGER: one heart left. Dash through charges to stay safe."
        } else if state == "playing" {
            "DANGER: krakens charge the ring; a dash bursts through one."
        } else if state == "upgrade" {
            "DANGER: hunters speed up every bay; choose for the forecast."
        } else { "Note: rescue is Last Rescue; ocean is Free Sail." }
    buttons = if state == "upgrade" {
            "Buttons: [turbo] [armor] [magnet] [restart] [ocean]"
        } else if state == "playing" {
            "Buttons: [dash] [restart] [ocean]"
        } else { "Buttons: [again] [restart] [ocean]" }
    [
        "Wake Rush  Bay ${m.stage.to_str()}  ${state}  Score ${m.score.to_str()}  Grade ${if state == "won" and m.hull == hearts(m.level) + m.armor { "S" } else if state == "won" { "A" } else if state == "lost" { "F" } else if m.stage == 3 { "B" } else if m.stage == 2 { "C" } else { "-" }}",
        "Safe ${m.safe.to_str()}/3  Towing ${m.tow.to_str()}  Hull ${m.hull.to_str()}  Seconds ${(m.clock / 10).to_str()}",
        goal,
        danger,
        buttons,
        "Steer in Launchpad for real-time play. Enter ocean for Free Sail.",
    ]
}

## Canonicalise capitalised, bracketed and button-label forms of the
## player commands. Host events (tick, hit, pickup, dock, pearl,
## stun) are exact lowercase only, so a capitalised word can never
## forge one; unknown words are rejected whole with a note.
canon : Str -> Str
canon = |text|
    if text == "Dash" or text == "DASH" or text == "[dash]" { "dash" }
    else if text == "Turbo" or text == "TURBO" or text == "[turbo]"
        or text == "Upgrade turbo" or text == "upgrade turbo" { "turbo" }
    else if text == "Armor" or text == "ARMOR" or text == "[armor]"
        or text == "Upgrade hull" or text == "upgrade hull" { "armor" }
    else if text == "Magnet" or text == "MAGNET" or text == "[magnet]"
        or text == "Upgrade magnet" or text == "upgrade magnet" { "magnet" }
    else if text == "Again" or text == "AGAIN" or text == "[again]"
        or text == "Next lap" or text == "next lap" { "again" }
    else if text == "Restart" or text == "RESTART" or text == "[restart]"
        or text == "Retry" or text == "retry" { "restart" }
    else if text == "help" or text == "Help" or text == "HELP"
        or text == "[help]" { "help" }
    else { text }

transition : Model, Str -> Model
transition = |m, raw| {
    cmd = canon(raw)
    if cmd == "help" {
        { ..m, bad: Bool.False, note: "Commands: dash, restart, ocean; turbo/armor/magnet at upgrade, again after a finish." }
    } else if cmd == "restart" {
        # Same level, seed and lap; score resets so a restart can
        # never farm pearls, stuns or cargo from the abandoned run.
        next = launch(m.level, m.seed, m.lap, 1, 0, 0, 0, 0)
        { ..next, note: "Restarted. Bank all 3 in each of 3 bays." }
    } else if status(m) == "upgrade" {
        if cmd == "turbo" or cmd == "armor" or cmd == "magnet" {
            next = launch(m.level, m.seed, m.lap, m.stage + 1, m.score,
                m.turbo + (if cmd == "turbo" { 1 } else { 0 }),
                m.armor + (if cmd == "armor" { 1 } else { 0 }),
                m.magnet + (if cmd == "magnet" { 1 } else { 0 }))
            { ..next, note: "Bay ${next.stage.to_str()} of 3. Bank all 3 to clear it." }
        } else { { ..m, bad: Bool.True, note: "Choose an upgrade first: turbo, armor or magnet." } }
    } else if status(m) == "won" and cmd == "again" {
        next = launch(m.level, (m.seed + 1) % 6, if m.lap < 99999 { m.lap + 1 } else { m.lap }, 1, m.score, 0, 0, 0)
        { ..next, note: "Lap ${next.lap.to_str()}: less time, same score to defend." }
    } else if status(m) == "lost" and cmd == "again" {
        next = launch(m.level, m.seed, m.lap, 1, 0, 0, 0, 0)
        { ..next, note: "Retry: same level and seed, score reset." }
    } else if status(m) != "playing" {
        { ..m, bad: Bool.True, note: "Run over. again for the next lap or a retry; ocean is Free Sail." }
    } else if cmd == "tick" {
        { ..m, clock: m.clock - 1, shield: dec(m.shield), cooldown: dec(m.cooldown), note: "", bad: Bool.False }
    } else if cmd == "dash" and m.cooldown == 0 {
        { ..m, cooldown: 23 - 6 * m.turbo, note: "Dash!", bad: Bool.False }
    } else if cmd == "dash" {
        { ..m, bad: Bool.True, note: "Dash recharging. A pearl resets it at once." }
    } else if cmd == "hit" and m.shield == 0 {
        { ..m, hull: m.hull - 1, shield: 18, note: "Hit! Hull ${(m.hull - 1).to_str()} left.", bad: Bool.False }
    } else if cmd == "pickup" and m.safe + m.tow < 3 {
        { ..m, tow: m.tow + 1, note: "Towing ${(m.tow + 1).to_str()}. Bank at the ring.", bad: Bool.False }
    } else if cmd == "dock" and m.tow > 0 {
        docked = bank(m)
        { ..docked, bad: Bool.False, note: if docked.safe == 3 { "Bay clear!" } else { "Banked! ${docked.safe.to_str()} of 3 safe." } }
    } else if cmd == "pearl" and m.pearls < 3 {
        { ..m, score: award(m.score, 80), pearls: m.pearls + 1, clock: m.clock + 20, cooldown: 0, note: "Pearl! +80, +2 seconds, dash ready.", bad: Bool.False }
    } else if cmd == "stun" and m.stuns < 3 {
        { ..m, score: award(m.score, 40), stuns: m.stuns + 1, note: "Stunned! +40.", bad: Bool.False }
    } else if cmd == "hit" or cmd == "pickup" or cmd == "dock"
        or cmd == "pearl" or cmd == "stun" {
        m
    } else if cmd == "again" or cmd == "turbo" or cmd == "armor" or cmd == "magnet" {
        { ..m, bad: Bool.True, note: "Not now. Bank all 3, then pick an upgrade." }
    } else {
        { ..m, bad: Bool.True, note: "Unknown command. dash bursts; restart or ocean to leave." }
    }
}

pack : Model -> Str
pack = |m| "WR1 ${m.level.to_str()} ${m.seed.to_str()} ${m.lap.to_str()} ${m.stage.to_str()} ${m.score.to_str()} ${m.clock.to_str()} ${m.hull.to_str()} ${m.tow.to_str()} ${m.safe.to_str()} ${m.pearls.to_str()} ${m.stuns.to_str()} ${m.turbo.to_str()} ${m.armor.to_str()} ${m.magnet.to_str()} ${m.cooldown.to_str()} ${m.shield.to_str()}"

read : List(Str), U64 -> U64
read = |words, index| match U64.from_str(List.get(words, index) ?? "") {
    # Cap forged counters at the sentinel: every legit field is at
    # most 999999999 (the score saturation cap), so a larger token
    # is forged, and capping it here means no near-U64-max value
    # can ever reach the pearls * 20 / 6 * turbo arithmetic in
    # valid or score_cap, however eagerly it is evaluated. The
    # capped value still exceeds every bound in valid, and pack
    # prints it back differently from the forged token, so the
    # pack is rejected twice over.
    Ok(v) => if v > 1000000000 { 1000000000 } else { v }
    Err(_) => 1000000000
}

## Reachable score ceiling: completed bays pay at most 1650 each
## (cargo 600, perfect 150, time 540, pearls 240, stuns 120); the
## current bay can only have paid for cargo actually banked, the
## pearls/stuns actually counted, and a finish bonus only once all
## three are safe. At the lap cap, again replays that lap forever,
## so the ceiling is the award saturation cap instead.
score_cap : Model -> U64
score_cap = |m| {
    # Forged counts are rejected by valid below; never let them
    # overflow this arithmetic first.
    if m.pearls > 3 or m.stuns > 3 or m.safe > 3 { 0 } else {
    cargo = if m.safe == 3 { 600 } else if m.safe == 2 { 300 }
        else if m.safe == 1 { 100 } else { 0 }
    finish = if m.safe == 3 {
        150 + ((duration(m.level, m.lap) + m.pearls * 20) / 10) * 10
    } else { 0 }
    if m.lap >= 99999 { 999999999 }
    else { 1650 * (m.lap * 3 + m.stage - 1) + cargo + finish + m.pearls * 80 + m.stuns * 40 }
    }
}

## Reachable packs only. Every award is a multiple of 10, a cleared
## bay still has hull and clock, a sunk hull keeps its fresh shield,
## and dash cooldown shrinks with turbo.
valid : Model -> Bool
valid = |m| {
    # Bounds first, in if/else guards: forged counters near U64 max
    # must be rejected, not overflow pearls * 20 or 23 - 6 * turbo
    # in an and-chain that evaluates its arithmetic anyway.
    if m.level >= 3 or m.seed >= 6 or m.lap > 99999 or m.stage < 1 or m.stage > 3 { Bool.False }
    else if m.tow > 3 or m.safe > 3 or m.turbo > 2 or m.armor > 2 or m.magnet > 2
        or m.stuns > 3 or m.pearls > 3 or m.shield > 18 { Bool.False }
    else {
        m.score <= 999999999 and m.score % 10 == 0
        and m.score <= score_cap(m)
        and m.safe + m.tow <= 3
        and m.turbo + m.armor + m.magnet + 1 == m.stage
        and m.hull <= hearts(m.level) + m.armor
        and m.clock <= duration(m.level, m.lap) + m.pearls * 20
        # Addition form: 23 - 6 * turbo underflows for a forged
        # turbo above 3 if this chain's arithmetic is evaluated
        # before the guard above can reject it.
        and m.cooldown + 6 * m.turbo <= 23
        and (m.safe < 3 or (m.hull > 0 and m.clock > 0))
        and (m.hull > 0 or m.shield == 18)
    }
}

unpack : Str -> Model
unpack = |text| {
    fallback = launch(0, 0, 0, 1, 0, 0, 0, 0)
    if Str.count_utf8_bytes(text) > 128 { fallback }
    else {
        words = Str.split_on(text, " ")
        m = {
            level: read(words, 1),
            seed: read(words, 2),
            lap: read(words, 3),
            stage: read(words, 4),
            score: read(words, 5),
            clock: read(words, 6),
            hull: read(words, 7),
            tow: read(words, 8),
            safe: read(words, 9),
            pearls: read(words, 10),
            stuns: read(words, 11),
            turbo: read(words, 12),
            armor: read(words, 13),
            magnet: read(words, 14),
            cooldown: read(words, 15),
            shield: read(words, 16),
            note: "", bad: Bool.False,
        }
        if valid(m) and pack(m) == text { m } else { fallback }
    }
}

report : Model -> Str
report = |m| {
    ar_surf_st = status(m)
    ar_outcome = if ar_surf_st == "won" { "won" } else if ar_surf_st == "lost" { "lost" } else { "in_progress" }
    ar_summary = "Aurora Reach surf stage ${m.stage.to_str()} lap ${m.lap.to_str()} score ${m.score.to_str()} (${ar_surf_st})"
    match RocJson.encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("aurora-reach") },
        { key: "mode", value: RocJson.String("surf") },
        { key: "status", value: RocJson.String(ar_surf_st) },
        { key: "level", value: RocJson.Number(m.level.to_str()) },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "lap", value: RocJson.Number(m.lap.to_str()) },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "clock", value: RocJson.Number(m.clock.to_str()) },
        { key: "hull", value: RocJson.Number(m.hull.to_str()) },
        { key: "tow", value: RocJson.Number(m.tow.to_str()) },
        { key: "safe", value: RocJson.Number(m.safe.to_str()) },
        { key: "pearls", value: RocJson.Number(m.pearls.to_str()) },
        { key: "stuns", value: RocJson.Number(m.stuns.to_str()) },
        { key: "turbo", value: RocJson.Number(m.turbo.to_str()) },
        { key: "armor", value: RocJson.Number(m.armor.to_str()) },
        { key: "magnet", value: RocJson.Number(m.magnet.to_str()) },
        { key: "cooldown", value: RocJson.Number(m.cooldown.to_str()) },
        { key: "shield", value: RocJson.Number(m.shield.to_str()) },
        { key: "note", value: RocJson.String(m.note) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("aurora-reach") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("sailor")]) },
                { key: "score", value: RocJson.Number(m.score.to_str()) },
                { key: "outcome", value: RocJson.String(ar_outcome) },
                { key: "leaderboard_eligible", value: RocJson.Bool(Bool.True) },
                { key: "mode", value: RocJson.String("surf") },
                { key: "level", value: RocJson.Number(m.level.to_str()) },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "lap", value: RocJson.Number(m.lap.to_str()) },
                { key: "ticks", value: RocJson.Number(m.clock.to_str()) },
                { key: "summary", value: RocJson.String(ar_summary) },
            ]),
        },
    ])) {
        Ok(text) => text
        Err(_) => "{}"
    }
}

expect {
    a = launch(1, 2, 0, 1, 0, 0, 0, 0)
    b = List.fold(["hit", "hit", "dash", "tick", "pearl", "pickup", "pickup", "dock"], a, transition)
    b.hull == 2 and b.shield == 17 and b.clock == 369 and b.cooldown == 0 and b.safe == 2
    and b.score == 380 and pack(unpack(pack(b))) == pack(b) and transition(b, "dock") == b
}
expect {
    a = launch(2, 5, 0, 1, 0, 0, 0, 0)
    b = List.fold(["pickup", "pickup", "pickup", "pickup", "dock"], a, transition)
    c = transition(b, "turbo")
    d = List.fold(List.repeat("tick", 251), c, transition)
    b.score == 1000 and status(b) == "upgrade" and c.turbo == 1 and c.stage == 2
    and status(d) == "lost" and d.clock == 0
    and pack(transition(d, "pearl")) == pack(d)
    and Str.contains(transition(d, "pearl").note, "Run over")
    and transition(d, "again").score == 0 and transition(d, "again").stage == 1
    and transition(d, "again").level == 2 and transition(d, "again").seed == 5
}
expect {
    a = launch(0, 0, 0, 1, 0, 0, 0, 0)
    List.all(["", "WR1", "WR1 0 0 0 0", "WR1 0 0 0 1 0 480 5 0 0 0 0 0 0 0 0 18446744073709551615", "WR1 0 0 0 1 999990 480 5 0 0 0 0 0 0 0 0 0", "WR1 0 0 0 1 15 480 5 0 0 0 0 0 0 0 0 0", "WR1 0 0 0 1 1000 0 5 0 3 0 0 0 0 0 0 0", "WR1 0 0 0 1 0 480 0 0 0 0 0 0 0 0 0 0", "WR1 0 0 0 3 0 480 5 0 0 0 0 2 0 0 23 0"], |s| unpack(s) == a)
}

# Win bay 3, take the faster lap; capitalised player commands work,
# a capitalised host event and an unknown word never fire.
expect {
    near = { ..launch(0, 0, 0, 3, 1000, 1, 1, 0), safe: 2, tow: 1 }
    won = transition(near, "dock")
    lap = transition(won, "Next lap")
    start = launch(1, 2, 0, 1, 0, 0, 0, 0)
    won.score == 1730 and status(won) == "won"
    and lap.lap == 1 and lap.stage == 1 and lap.seed == 1
    and lap.score == 1730 and lap.clock == 460 and lap.hull == 5
    and transition(start, "Dash") == transition(start, "dash")
    and transition(start, "[dash]").cooldown == 23
    and pack(transition(start, "Pickup")) == pack(start)
    and Str.contains(transition(start, "Pickup").note, "Unknown")
    and pack(transition(won, "againx")) == pack(won)
    and transition(start, "restart").score == 0
    and List.any(readout(start), |line| Str.contains(line, "Buttons: [dash]"))
    and List.any(readout(won), |line| Str.contains(line, "GOAL complete"))
}

# A forged pack cannot start a bay with points no cargo, pearl or
# stun has paid for; rejected commands are loud zero-change ERRORs
# and help is free. One expect per claim, so a failure names the
# claim instead of the whole block.
expect {
    start = launch(0, 0, 0, 1, 0, 0, 0, 0)
    unpack("WR1 0 0 0 1 1650 480 5 0 0 0 0 0 0 0 0 0") == start
    and unpack("WR1 0 0 0 1 80 480 5 0 0 0 0 0 0 0 0 0") == start
}
expect unpack("WR1 0 0 0 1 0 480 5 0 0 18446744073709551615 0 0 0 0 0 0") == launch(0, 0, 0, 1, 0, 0, 0, 0)
expect unpack("WR1 0 0 0 1 0 480 5 0 0 0 0 18446744073709551615 0 0 0 0") == launch(0, 0, 0, 1, 0, 0, 0, 0)
expect {
    pearled = transition(launch(0, 0, 0, 1, 0, 0, 0, 0), "pearl")
    pack(pearled) == "WR1 0 0 0 1 80 500 5 0 0 1 0 0 0 0 0 0"
    and pack(unpack(pack(pearled))) == pack(pearled) and unpack(pack(pearled)).score == 80 and unpack(pack(pearled)).pearls == 1
}
expect {
    start = launch(0, 0, 0, 1, 0, 0, 0, 0)
    bad = transition(start, "bogus")
    bad.bad and pack(bad) == pack(start)
    and List.any(readout(bad), |line| Str.contains(line, "ERROR: Unknown command"))
}
expect {
    start = launch(0, 0, 0, 1, 0, 0, 0, 0)
    helped = transition(start, "help")
    !helped.bad and pack(helped) == pack(start)
    and Str.contains(helped.note, "Commands:")
}
expect List.any(readout(launch(0, 0, 0, 1, 0, 0, 0, 0)), |line| Str.contains(line, "Grade -"))

expect {
    ar_rec = report(launch(0, 0, 0, 1, 0, 0, 0, 0))
    ar_won = report(transition({ ..launch(0, 0, 0, 3, 1000, 1, 1, 0), safe: 2, tow: 1 }, "dock"))
    Str.contains(ar_rec, "\"app_result\"")
    and Str.contains(ar_rec, "\"app_id\":\"aurora-reach\"")
    and Str.contains(ar_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_won, "\"outcome\":\"won\"")
    and Str.contains(ar_won, "\"score\":1730")
}
