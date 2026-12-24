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
    lines = |m| [
        "Wake Rush  Bay ${m.stage.to_str()}  ${status(m)}  Score ${m.score.to_str()}",
        "Safe ${m.safe.to_str()}/3  Towing ${m.tow.to_str()}  Hull ${m.hull.to_str()}  Seconds ${(m.clock / 10).to_str()}",
        "Steer in Launchpad for real-time play. Enter ocean for Free Sail.",
    ]
}

Model : {
    level : U64, seed : U64, lap : U64, stage : U64, score : U64,
    clock : U64, hull : U64, tow : U64, safe : U64, pearls : U64,
    stuns : U64, turbo : U64, armor : U64, magnet : U64,
    cooldown : U64, shield : U64,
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
        pearls: 0, stuns: 0, cooldown: 0, shield: 0,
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

transition : Model, Str -> Model
transition = |m, cmd| {
    if status(m) == "upgrade" {
        if cmd == "turbo" or cmd == "armor" or cmd == "magnet" {
            launch(m.level, m.seed, m.lap, m.stage + 1, m.score,
                m.turbo + (if cmd == "turbo" { 1 } else { 0 }),
                m.armor + (if cmd == "armor" { 1 } else { 0 }),
                m.magnet + (if cmd == "magnet" { 1 } else { 0 }))
        } else { m }
    } else if status(m) == "won" and cmd == "again" {
        launch(m.level, (m.seed + 1) % 6, if m.lap < 99999 { m.lap + 1 } else { m.lap }, 1, m.score, 0, 0, 0)
    } else if status(m) != "playing" { m }
    else if cmd == "tick" { { ..m, clock: m.clock - 1, shield: dec(m.shield), cooldown: dec(m.cooldown) } }
    else if cmd == "dash" and m.cooldown == 0 { { ..m, cooldown: 23 - 6 * m.turbo } }
    else if cmd == "hit" and m.shield == 0 { { ..m, hull: m.hull - 1, shield: 18 } }
    else if cmd == "pickup" and m.safe + m.tow < 3 { { ..m, tow: m.tow + 1 } }
    else if cmd == "dock" and m.tow > 0 { bank(m) }
    else if cmd == "pearl" and m.pearls < 3 {
        { ..m, score: award(m.score, 80), pearls: m.pearls + 1, clock: m.clock + 20, cooldown: 0 }
    } else if cmd == "stun" and m.stuns < 3 {
        { ..m, score: award(m.score, 40), stuns: m.stuns + 1 }
    } else { m }
}

pack : Model -> Str
pack = |m| "WR1 ${m.level.to_str()} ${m.seed.to_str()} ${m.lap.to_str()} ${m.stage.to_str()} ${m.score.to_str()} ${m.clock.to_str()} ${m.hull.to_str()} ${m.tow.to_str()} ${m.safe.to_str()} ${m.pearls.to_str()} ${m.stuns.to_str()} ${m.turbo.to_str()} ${m.armor.to_str()} ${m.magnet.to_str()} ${m.cooldown.to_str()} ${m.shield.to_str()}"

read : List(Str), U64 -> U64
read = |words, index| match U64.from_str(List.get(words, index) ?? "") {
    Ok(v) => v
    Err(_) => 1000000000
}

valid : Model -> Bool
valid = |m| {
    m.level < 3 and m.seed < 6 and m.lap <= 99999 and m.stage >= 1 and m.stage <= 3
    and m.score <= 999999999 and m.tow <= 3 and m.safe <= 3 and m.safe + m.tow <= 3
    and m.turbo <= 2 and m.armor <= 2 and m.magnet <= 2 and m.turbo + m.armor + m.magnet == m.stage - 1
    and m.hull <= hearts(m.level) + m.armor and m.stuns <= 3 and m.pearls <= 3
    and m.clock <= duration(m.level, m.lap) + m.pearls * 20 and m.cooldown <= 23 and m.shield <= 18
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
        }
        if valid(m) and pack(m) == text { m } else { fallback }
    }
}

report : Model -> Str
report = |m| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String("aurora-reach") },
    { key: "mode", value: RocJson.String("surf") },
    { key: "status", value: RocJson.String(status(m)) },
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
])) {
    Ok(text) => text
    Err(_) => "{}"
}

expect {
    a = launch(1, 2, 0, 1, 0, 0, 0, 0)
    b = List.fold(["hit", "hit", "dash", "tick", "pearl", "pickup", "pickup", "dock"], a, transition)
    b.hull == 2 and b.shield == 17 and b.clock == 369 and b.cooldown == 0 and b.safe == 2
    and b.score == 380 and unpack(pack(b)) == b and transition(b, "dock") == b
}
expect {
    a = launch(2, 5, 0, 1, 0, 0, 0, 0)
    b = List.fold(["pickup", "pickup", "pickup", "pickup", "dock"], a, transition)
    c = transition(b, "turbo")
    d = List.fold(List.repeat("tick", 251), c, transition)
    b.score == 1000 and status(b) == "upgrade" and c.turbo == 1 and c.stage == 2
    and status(d) == "lost" and d.clock == 0 and transition(d, "pearl") == d
}
expect {
    a = launch(0, 0, 0, 1, 0, 0, 0, 0)
    List.all(["", "WR1", "WR1 0 0 0 0", "WR1 0 0 0 1 0 480 5 0 0 0 0 0 0 0 0 18446744073709551615"], |s| unpack(s) == a)
}
