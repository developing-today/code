import kit.Tape
import kit.Record
import kit.Inspect
import kit.CommandLog
import kit.HistorySave

Consumer := {}.{}

Counter : { seed : U64, difficulty : U64, n : U64, path : Str }

limits : Tape.Limits
limits = { seeds: 90, levels: 3, budget: 600 }

begin : U64, U64 -> Counter
begin = |seed, difficulty| { seed, difficulty, n: 0, path: "" }

## Counts X presses and ignores every other key.
press : Counter, Str -> Counter
press = |m, key| if key == "x" { { ..m, n: m.n + 1, path: "${m.path}x" } } else { m }

save : Counter -> Str
save = |m| Tape.write("CT1", m.seed, m.difficulty, m.path)

expect Tape.write("CT1", 0, 2, "") == "CT1102" and Tape.write("CT1", 89, 3, "xx") == "CT1993xx"
expect Tape.read("CT1993xx", "CT1", limits) == Ok({ seed: 89, difficulty: 3, keys: "xx" })
expect Tape.read("CT1102", "CT1", limits) == Ok({ seed: 0, difficulty: 2, keys: "" })
expect Tape.read("CT1102${Str.repeat("x", 600)}", "CT1", limits) == Ok({ seed: 0, difficulty: 2, keys: Str.repeat("x", 600) })
expect Tape.read("CT1102${Str.repeat("x", 601)}", "CT1", limits) == Err(BadLength) and Tape.read("CT110", "CT1", limits) == Err(BadLength)
expect Tape.read("XX1102", "CT1", limits) == Err(WrongTag) and Tape.read("CT", "CT1", limits) == Err(BadLength)
expect Tape.read("CT1002", "CT1", limits) == Err(BadSeed) and Tape.read("CT1a02", "CT1", limits) == Err(BadSeed)
expect Tape.read("CT1152", "CT1", { ..limits, seeds: 5 }) == Err(BadSeed) and Tape.read("CT1142", "CT1", { ..limits, seeds: 5 }) == Ok({ seed: 4, difficulty: 2, keys: "" })
expect Tape.read("CT1100", "CT1", limits) == Err(BadLevel) and Tape.read("CT1104", "CT1", limits) == Err(BadLevel)
expect Tape.read("LONG7102x", "LONG7", limits) == Ok({ seed: 0, difficulty: 2, keys: "x" })
expect Tape.read("CT1999x", "CT1", { seeds: 18446744073709551615, levels: 99, budget: 18446744073709551615 }) == Ok({ seed: 89, difficulty: 9, keys: "x" })
expect Tape.read("CT1102", "CT1", { seeds: 0, levels: 3, budget: 600 }) == Err(BadSeed)
expect Tape.play(begin(4, 1), "xqx", press).n == 2 and Tape.play(begin(4, 1), "", press) == begin(4, 1)
expect {
    done = Tape.play(begin(4, 1), "xx", press)
    Tape.replay(save(done), "CT1", limits, begin, press, save) == Ok(done)
}
# A key the game ignores leaves the tape unable to save back to the same text.
expect Tape.replay("CT1141xqx", "CT1", limits, begin, press, save) == Err(Refused)
expect Tape.replay("bad", "CT1", limits, begin, press, save) == Err(Refused) and Tape.replay("CT1194", "CT1", limits, begin, press, save) == Err(Refused)

## A seed-only save has no level digit.
begin_seed : U64 -> Counter
begin_seed = |seed| begin(seed, 1)

save_seed : Counter -> Str
save_seed = |m| Tape.write_seed("SG1", m.seed, m.path)

expect Tape.write_seed("SG1", 0, "") == "SG110" and Tape.write_seed("SG1", 89, "xx") == "SG199xx"
expect {
    done = Tape.play(begin_seed(7), "xxx", press)
    Tape.replay_seed(save_seed(done), "SG1", { seeds: 90, budget: 600 }, begin_seed, press, save_seed) == Ok(done)
}
expect Tape.replay_seed("SG117xqx", "SG1", { seeds: 90, budget: 600 }, begin_seed, press, save_seed) == Err(Refused)
expect Tape.replay_seed("XX117x", "SG1", { seeds: 90, budget: 600 }, begin_seed, press, save_seed) == Err(Refused)
    and Tape.replay_seed("SG1", "SG1", { seeds: 90, budget: 600 }, begin_seed, press, save_seed) == Err(Refused)
    and Tape.replay_seed("SG109", "SG1", { seeds: 90, budget: 600 }, begin_seed, press, save_seed) == Err(Refused)
    and Tape.replay_seed("SG115", "SG1", { seeds: 5, budget: 600 }, begin_seed, press, save_seed) == Err(Refused)
    and Tape.replay_seed("SG114", "SG1", { seeds: 5, budget: 600 }, begin_seed, press, save_seed) == Ok(begin_seed(4))
    and Tape.replay_seed("SG110xxx", "SG1", { seeds: 90, budget: 2 }, begin_seed, press, save_seed) == Err(Refused)

won : Record.Completion
won = {
    app_id: "window-tax", title: "Window Tax", phase: "won", level: "Normal", difficulty: 2, score: 700,
    fields: [{ name: "marks", value: 8 }, { name: "shutters", value: 8 }, { name: "tenants", value: 5 }],
}

expect Record.completion(won) == "{\"seat\":1,\"humans\":1,\"difficulty\":2,\"cpu\":false,\"score\":700,\"p1\":700,\"marks\":8,\"shutters\":8,\"tenants\":5,\"app_result\":{\"app_id\":\"window-tax\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":700,\"outcome\":\"won\",\"summary\":\"Window Tax won on Normal, 700 points\"}}"
expect Record.completion({ ..won, fields: [], score: 0, phase: "in_progress" }) == "{\"seat\":1,\"humans\":1,\"difficulty\":2,\"cpu\":false,\"score\":0,\"p1\":0,\"app_result\":{\"app_id\":\"window-tax\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":0,\"outcome\":\"in_progress\",\"summary\":\"Window Tax in_progress on Normal, 0 points\"}}"
expect Str.contains(Record.completion({ ..won, title: "Say \"hi\"" }), "\"summary\":\"Say \\\"hi\\\" won on Normal, 700 points\"")

Toy : { seed : U64, keys : Str }

toy_init : U64 -> Toy
toy_init = |seed| { seed, keys: "" }

toy_update : Toy, U64, Str -> Toy
toy_update = |st, seat, key| { ..st, keys: "${st.keys}${seat.to_str()}${key}" }

toy_view : Toy -> Str
toy_view = |st| "board ${st.keys}"

toy_records : Toy -> Str
toy_records = |st| "records ${st.seed.to_str()}"

## The stdio adapter passes lines as player 1's keys and shows records once.
expect {
    io = Inspect.stdio({ init: toy_init, update: toy_update, view: toy_view, records: toy_records })
    a = (io.update)((io.init)(7), "x")
    b = (io.update)(a, "records")
    c = (io.update)(b, "y")
    (io.view)(a) == "board 1x" and (io.view)(b) == "records 7" and (io.view)(c) == "board 1x1y"
}

## The resettable adapter also shows records on `state` and restarts on `reset`.
expect {
    io = Inspect.stdio_resettable({ init: toy_init, update: toy_update, view: toy_view, records: toy_records })
    a = (io.update)((io.init)(7), "x")
    b = (io.update)(a, "state")
    c = (io.update)(b, "reset")
    (io.view)(b) == "records 7" and (io.view)(c) == "board " and (io.view)((io.update)(c, "records")) == "records 0"
}

## Difficulty words and the key-path cap.
expect {
    run = { phase: "in_progress", path: "xxx", n: 1 }
    Record.level_name(1) == "Easy" and Record.level_name(2) == "Normal" and Record.level_name(3) == "Hard"
        and (Tape.capped(run, 3)).phase == "lost" and (Tape.capped(run, 4)).phase == "in_progress"
        and (Tape.capped({ ..run, phase: "won" }, 1)).phase == "won" and (Tape.capped(run, 3)).n == 1
}

Logged : { seed : U64, log : List(Str) }

logged_start : U64 -> Logged
logged_start = |seed| { seed, log: [] }

logged_step : Logged, Str -> Logged
logged_step = |m, cmd| if cmd == "bad" { m } else { { ..m, log: List.append(m.log, cmd) } }

logged_save : Logged -> Str
logged_save = |m| CommandLog.write("LG1", m.seed, m.log)

## Command-log saves round-trip and refuse anything that would not save back
## the same way.
expect {
    saved = logged_save({ seed: 42, log: ["fire", "wait"] })
    back = CommandLog.restore(saved, "LG1", 10, logged_start, logged_step, logged_save)
    fresh = CommandLog.restore("LG1:9:0:", "LG1", 10, logged_start, logged_step, logged_save)
    saved == "LG1:42:2:fire;wait" and back.log == ["fire", "wait"] and back.seed == 42 and fresh.seed == 9
        and (CommandLog.restore("XX1:42:2:fire;wait", "LG1", 10, logged_start, logged_step, logged_save)).seed == 0
        and (CommandLog.restore("LG1:42:2:fire;wait", "LG1", 1, logged_start, logged_step, logged_save)).seed == 0
        and (CommandLog.restore("LG1:42:2:fire;bad", "LG1", 10, logged_start, logged_step, logged_save)).seed == 0
        and (CommandLog.restore("LG1:1000000:0:", "LG1", 10, logged_start, logged_step, logged_save)).seed == 0
        and (CommandLog.restore("LG1:42:0:x", "LG1", 10, logged_start, logged_step, logged_save)).seed == 0
}

Puzzle : { seed : U64, history : List(Str), lit : U64 }

puzzle_start : U64 -> Puzzle
puzzle_start = |seed| { seed, history: [], lit: 0 }

puzzle_step : Puzzle, Str -> Puzzle
puzzle_step = |m, cmd| if cmd == "noop" { m } else { { ..m, history: List.append(m.history, cmd), lit: m.lit + 1 } }

puzzle_hash : Puzzle -> U64
puzzle_hash = |m| m.seed * 31 + m.lit

## History saves round-trip, and refuse a wrong hash, a command that changes
## nothing, or another version.
expect {
    m = List.fold(["bulb A2", "bulb B3"], puzzle_start(7), puzzle_step)
    saved = HistorySave.write(m.seed, m.history, puzzle_hash(m))
    back = HistorySave.restore(saved, puzzle_start, puzzle_step, |p| p.history, puzzle_hash)
    tampered = HistorySave.restore(HistorySave.write(7, ["bulb A2", "bulb B3"], 220), puzzle_start, puzzle_step, |p| p.history, puzzle_hash)
    idle = HistorySave.restore(HistorySave.write(7, ["noop"], 217), puzzle_start, puzzle_step, |p| p.history, puzzle_hash)
    v2 = HistorySave.restore("{\"version\":2,\"seed\":7,\"history\":[\"bulb A2\",\"bulb B3\"],\"hash\":\"219\"}", puzzle_start, puzzle_step, |p| p.history, puzzle_hash)
    saved == "{\"version\":1,\"seed\":7,\"history\":[\"bulb A2\",\"bulb B3\"],\"hash\":\"219\"}"
        and back == m and tampered.seed == 0 and idle.seed == 0 and v2.seed == 0
}

Noted : { seed : U64, history : List(Str), lit : U64, note : Str }

noted_start : U64 -> Noted
noted_start = |seed| { seed, history: [], lit: 0, note: "" }

noted_step : Noted, Str -> Noted
noted_step = |m, cmd| if cmd == "noop" { { ..m, note: "Nothing happened." } } else { { ..m, history: List.append(m.history, cmd), lit: m.lit + 1, note: "" } }

noted_hash : Noted -> U64
noted_hash = |m| m.seed * 31 + m.lit

noted_save : Noted -> Str
noted_save = |m| HistorySave.with_note(HistorySave.write(m.seed, m.history, noted_hash(m)), "notice", m.note)

noted_restore : Str -> Noted
noted_restore = |text| HistorySave.keep_note(text, "notice", HistorySave.restore(text, noted_start, noted_step, |p| p.history, noted_hash), |p| p.note, |p, note| { ..p, note }, noted_save)

## A note rides beside the save and comes back with it; a save from before
## notes keeps the replayed note, and a refused save keeps the fresh game.
expect {
    m = List.fold(["bulb A2", "noop"], noted_start(7), noted_step)
    text = noted_save(m)
    older = noted_restore(HistorySave.write(7, ["bulb A2"], 218))
    forged = noted_restore(HistorySave.with_note(HistorySave.write(7, ["bulb A2"], 999), "notice", "Nothing happened."))
    text == "{\"version\":1,\"seed\":7,\"history\":[\"bulb A2\"],\"hash\":\"218\",\"notice\":\"Nothing happened.\"}"
        and noted_restore(text) == m and older.lit == 1 and older.note == "" and forged == noted_start(0)
}

Cued : { seed : U64, history : List(Str), lit : U64, cues : List(Str) }

cued_start : U64 -> Cued
cued_start = |seed| { seed, history: [], lit: 0, cues: [] }

cued_step : Cued, Str -> Cued
cued_step = |m, cmd| if cmd == "noop" { { ..m, cues: ["thud", "hum"] } } else { { ..m, history: List.append(m.history, cmd), lit: m.lit + 1, cues: [] } }

cued_hash : Cued -> U64
cued_hash = |m| m.seed * 31 + m.lit

cued_save : Cued -> Str
cued_save = |m| HistorySave.with_list(HistorySave.write(m.seed, m.history, cued_hash(m)), "audio_cues", m.cues)

cued_restore : Str -> Cued
cued_restore = |text| HistorySave.keep_list(text, "audio_cues", HistorySave.restore(text, cued_start, cued_step, |p| p.history, cued_hash), |p| p.cues, |p, cues| { ..p, cues }, cued_save)

## Lines ride beside the save the same way: they come back with it, an older
## save keeps the replayed lines, and a refused save keeps the fresh game.
expect {
    m = List.fold(["bulb A2", "noop"], cued_start(7), cued_step)
    text = cued_save(m)
    older = cued_restore(HistorySave.write(7, ["bulb A2"], 218))
    forged = cued_restore(HistorySave.with_list(HistorySave.write(7, ["bulb A2"], 999), "audio_cues", ["thud"]))
    text == "{\"version\":1,\"seed\":7,\"history\":[\"bulb A2\"],\"hash\":\"218\",\"audio_cues\":[\"thud\",\"hum\"]}"
        and cued_restore(text) == m and older.lit == 1 and older.cues == [] and forged == cued_start(0)
}

toy_snapshot : Toy -> Str
toy_snapshot = |st| "save ${st.seed.to_str()} ${st.keys}"

toy_restore : Str -> Toy
toy_restore = |text| { seed: 5, keys: text }

## The full adapter also shows and loads saves, and says bye.
expect {
    io = Inspect.stdio_full({ init: toy_init, update: toy_update, view: toy_view, records: toy_records, snapshot: toy_snapshot, restore: toy_restore }, "toy")
    a = (io.update)((io.init)(7), "x")
    saved = (io.update)(a, "snapshot")
    back = (io.update)(saved, "view")
    loaded = (io.update)(a, "restore 1y")
    bye = (io.update)(a, "exit")
    (io.view)(saved) == "save 7 1x" and (io.view)(back) == "board 1x" and (io.view)(loaded) == "board 1y"
        and (io.view)(bye) == "BYE toy" and (io.view)((io.update)(a, "state")) == "records 7"
}

toy_turn_update : Toy, U64, Str -> Toy
toy_turn_update = |st, seat, key| if key == "bad" { st } else { { ..st, keys: "${st.keys}${seat.to_str()}${key}" } }

toy_summary : Toy -> Str
toy_summary = |st| "keys=${st.keys}"

toy_seat : Toy -> U64
toy_seat = |st| if Str.is_empty(st.keys) { 1 } else { 2 }

## Inspect.stdio_turns answers each line with a status reply and moves for the seat on turn.
expect {
    io = Inspect.stdio_turns({ init: toy_init, update: toy_turn_update, records: toy_records, snapshot: toy_snapshot }, "toy", toy_summary, toy_seat)
    m0 = (io.init)(4)
    moved = (io.update)(m0, " a\r\n")
    again = (io.update)(moved, "b")
    refused = (io.update)(again, "bad")
    (io.view)(m0) == "READY toy keys="
        and moved.reply == "OK toy move=a keys=1a"
        and again.reply == "OK toy move=b keys=1a2b"
        and refused.reply == "ERR: move refused bad keys=1a2b"
        and ((io.update)(again, "")).reply == "OK toy keys=1a2b"
        and ((io.update)(again, "state")).reply == "records 4"
        and ((io.update)(again, "exit")).reply == "BYE toy keys=1a2b"
        and ((io.update)(again, "RESET")).reply == "RESET toy keys=1a2b1reset"
}

toy_live_status : Toy -> Str
toy_live_status = |st| "keys=${st.keys}"

## Inspect.stdio_status answers each input with the game's status line.
expect {
    io = Inspect.stdio_status({ init: toy_init, update: toy_update, view: toy_view, records: toy_records }, "toy", toy_summary, toy_live_status)
    m0 = (io.init)(3)
    moved = (io.update)(m0, " a\r\n")
    (io.view)(m0) == "READY toy keys="
        and moved.reply == "OK keys=1a"
        and ((io.update)(moved, "view")).reply == "board 1a"
        and ((io.update)(moved, "records")).reply == "records 3"
        and ((io.update)(moved, "quit")).reply == "BYE toy keys=1a"
}
