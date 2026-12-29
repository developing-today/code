import lib.RocJson
import kit.Campaign
import kit.Commands
import kit.Panel
import kit.Settings
import kit.RunEnvelope

Consumer := {}.{}

## Oracle: raw byte length and exact sanitized whole-line commands.
expect Commands.parse(" reset ", 7) == Reset
expect Commands.parse(" reset ", 6) == TooLong
expect Commands.parse("é", 1) == TooLong
expect Commands.parse("é", 2) == Submit(["é"])
expect Commands.parse("example", 7) == Example
expect Commands.parse("reset  now", 20) == Submit(["reset", "now"])
expect Commands.parse(" \tgo\t one  two ", 20) == Submit(["go", "one", "two"])
expect Commands.parse("", 0) == Submit([])
expect Commands.arg(["a", "b"], 2) == ""

## Oracle: only complete lines select actions. A pasted line break must
## never turn two inputs into a single amount or a destructive command.
expect Commands.parse("help", 4) == Submit(["help"])
expect Commands.read("help", 4) == Help
expect Commands.read(" ? ", 3) == Help
expect Commands.read("help me", 7) == Submit(["help", "me"])
expect Commands.read("set ?", 5) == Submit(["set", "?"])
expect Commands.read("example\n", 8) == Example
expect Commands.read("reset\r\n", 7) == Reset
expect Commands.read("reset\r\n", 6) == TooLong
expect Commands.read("split 4\n2 3 0", 160) == Multiline
expect Commands.read("re\rset", 160) == Multiline
expect Commands.read("\nreset", 160) == Multiline
expect Commands.read("reset\r\n\n", 160) == Multiline
expect Commands.read("reset\r", 160) == Multiline
expect Commands.read("é\n", 3) == Submit(["é"])
expect Commands.read("é\n", 2) == TooLong
expect Commands.read("", 0) == Submit([])
expect Commands.read("\n", 1) == Submit([])

result : Panel.Data
result = { app_id: "sample", title: "Count", message: "Saved", ok: Bool.True, lines: ["One", "Two"] }

## Oracles: line order, record contract, activity-specific action labels.
expect Panel.text(result) == "Count\nOne\nTwo\nSaved"
expect Panel.records(result) == "{\"app_id\":\"sample\",\"message\":\"Saved\",\"ok\":true,\"lines\":[\"One\",\"Two\"]}"
expect Str.contains(Panel.standard(result, "Try two"), "Try two")
expect Str.contains(Panel.render(result, [{ id: "add", action: "add 1", label: "Increment" }]), "Increment")

initial : Panel.Data
initial = { ..result, lines: [] }
failed : Panel.Data
failed = { ..result, ok: Bool.False, message: "Choose a count." }
empty_failure : Panel.Data
empty_failure = { ..failed, lines: [] }

## Oracle: the error precedes any stale rows. The previous result label
## only appears when there is something to retain. Records remain raw.
expect Panel.text(failed) == "Count\nError: Choose a count.\nPrevious result\nOne\nTwo"
expect Panel.text(empty_failure) == "Count\nError: Choose a count."
expect Panel.records(failed) == "{\"app_id\":\"sample\",\"message\":\"Choose a count.\",\"ok\":false,\"lines\":[\"One\",\"Two\"]}"
expect Str.contains(Panel.standard(failed, "Try two"), "{\"kind\":\"alert\",\"attrs\":{\"kind\":\"error\"},\"text\":\"Choose a count.\"},{\"kind\":\"heading\",\"attrs\":{\"level\":2},\"text\":\"Previous result\"}")
expect !Str.contains(Panel.standard(empty_failure, "Try two"), "Previous result")
expect !Str.contains(Panel.standard(result, "Try two"), "\"kind\":\"heading\"")

## Oracle: the two initial actions are unchanged and help can be recalled
## once results or an error have replaced the instructions.
expect Panel.with_help(initial, "Try two") == Panel.standard(initial, "Try two")
expect Str.contains(Panel.with_help(result, "Try two"), "\"action\":\"help\"")
expect Str.contains(Panel.with_help(empty_failure, "Try two"), "How to use")
expect !Str.contains(Panel.standard(result, "Try two"), "\"action\":\"help\"")

## Oracle: input metadata is additive, retains the byte limit as a number,
## and escapes arbitrary display text independently of the visible rows.
field : Panel.Entry
field = { label: "Draft", verb: "set", submit: "Save", limit: 120, value: "a \"quote\"" }
expect Panel.editable_records(initial, field) == "{\"app_id\":\"sample\",\"message\":\"Saved\",\"ok\":true,\"lines\":[],\"input\":{\"label\":\"Draft\",\"verb\":\"set\",\"submit\":\"Save\",\"limit\":120,\"value\":\"a \\\"quote\\\"\"}}"
expect !Str.contains(Panel.records(initial), "\"input\"")

## Oracle: parse_host_control handles both plain lines and JSON lifecycle commands cleanly.
expect Commands.parse_host_control("pause") == Pause
expect Commands.parse_host_control("{\"cmd\":\"resume\"}") == Resume
expect Commands.parse_host_control("next_tick") == NextTick
expect Commands.parse_host_control("restart 42") == Restart(42)
expect Commands.parse_host_control("{\"cmd\":\"restart\",\"seed\":99}") == Restart(99)
expect Commands.parse_host_control("{\"cap\":\"time.tick\",\"interval\":40}") == Tick(40)
expect Commands.parse_host_control("frame 2 32 5") == FrameStep({ one: 2, two: 32, steps: 5 })
expect Commands.parse_host_control("settings mode=endurance") == SettingsDelta("mode=endurance")
expect Commands.parse_host_control("restart bad") == Unknown
expect Commands.parse_host_control("tick bad") == Unknown
expect Commands.parse_host_control("{\"cmd\":\"tick\",\"dt\":-1}") == Unknown
expect Commands.parse_host_control("{\"cap\":\"time.tick\",\"interval\":\"bad\"}") == Unknown

## Oracle: Settings validation enforces field schemas, separates cosmetic settings from cohorts,
## and produces sorted deterministic JSON.
sample_schema : List(Settings.Field)
sample_schema = [
    { key: "mode", label: "Mode", kind: EnumField({ default: "standard", options: ["standard", "endurance"] }), affects_cohort: Bool.True },
    { key: "speed", label: "Speed", kind: IntRangeField({ default: 1, min: 1, max: 3 }), affects_cohort: Bool.True },
    { key: "theme", label: "Theme", kind: TextField({ default: "grove", max_bytes: 16 }), affects_cohort: Bool.False },
]

expect {
    d = Settings.defaults(sample_schema)
    c0 = Settings.compute_cohort(sample_schema, d)
    match Settings.apply_patch(sample_schema, d, "{\"theme\":\"tide\"}") {
        Ok(cosmetic) =>
            Settings.compute_cohort(sample_schema, cosmetic) == c0 and
            Settings.get_str(cosmetic, "theme", "") == "tide" and
            match Settings.apply_patch(sample_schema, cosmetic, "mode=endurance speed=2") {
                Ok(ranked) =>
                    Settings.compute_cohort(sample_schema, ranked) == "mode=endurance|speed=2" and
                    Settings.get_int(ranked, "speed", 0) == 2 and
                    Str.contains(Settings.encode_delta_json(1, ranked), "\"rev\":1")
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}

expect match (
    Settings.apply_patch(sample_schema, Settings.defaults(sample_schema), "{\"speed\":9}"),
    Settings.apply_patch(sample_schema, Settings.defaults(sample_schema), "{\"missing\":1}"),
) {
    (Err(InvalidValue("speed")), Err(UnknownField("missing"))) => Bool.True
    _ => Bool.False
}

## Oracle: RunEnvelope excludes pool/super-backroom-pool while keeping pool-chemistry eligible,
## gates next_tick_assisted/adjusted/offline runs, and round-trips id.snapshot/v1 envelopes.
expect RunEnvelope.is_excluded_app("pool") and
    RunEnvelope.is_excluded_app("super-backroom-pool") and
    !RunEnvelope.is_excluded_app("pool-chemistry")

expect {
    meta : RunEnvelope.RunMeta
    meta = {
        app_id: "driftline", run_schema: "id.run/v1", seed: 7, tick: 10, seq: 11, round: 1,
        paused: Bool.False, last_step_mode: "play", next_tick_assisted: Bool.False,
        adjusted: Bool.False, offline: Bool.False, settings: Settings.defaults(sample_schema),
        settings_rev: 0, cohort: "mode=standard|speed=1",
    }
    res : RunEnvelope.AppResult
    res = {
        app_id: "driftline", result_kind: Score(2700), metric: "points",
        cohort: "mode=standard|speed=1", provenance: SelfReported,
        leaderboard_eligible: Bool.True, excluded_reason: "", players: ["pilot-1"],
        outcome: "won", summary: "Won 2700",
    }
    clean_json = RunEnvelope.encode_run_records(meta, res, [])
    assisted_json = RunEnvelope.encode_run_records({ ..meta, next_tick_assisted: Bool.True }, res, [])
    pool_json = RunEnvelope.encode_run_records({ ..meta, app_id: "super-backroom-pool" }, { ..res, app_id: "super-backroom-pool" }, [])
    Str.contains(clean_json, "\"leaderboard_eligible\":true") and
        Str.contains(assisted_json, "\"leaderboard_eligible\":false") and
        Str.contains(assisted_json, "\"excluded_reason\":\"next_tick_assisted\"") and
        Str.contains(pool_json, "\"leaderboard_eligible\":false") and
        Str.contains(pool_json, "\"excluded_reason\":\"pool_has_no_score\"")
}

expect RunEnvelope.encode_wants({ time_tick_ms: 40, players: Bool.True, time_now: Bool.False, schedule: Bool.False }) ==
    "{\"subscribe\":[\"time.tick:40\",\"players\"]}"
expect RunEnvelope.encode_wants({ time_tick_ms: 0, players: Bool.False, time_now: Bool.False, schedule: Bool.False }) == "{}"

expect {
    snap : RunEnvelope.SnapshotEnvelope
    snap = {
        format: "id.snapshot/v1", app_id: "driftline", seed: 7, tick: 10, seq: 11, round: 1,
        paused: Bool.False, next_tick_assisted: Bool.False, adjusted: Bool.False, offline: Bool.False,
        rev: 0, settings_json: "{}", payload: "d2 7 10",
    }
    encoded = RunEnvelope.encode_snapshot(snap)
    starter_json = RunEnvelope.starter_records(initial, field, 42)
    RunEnvelope.decode_snapshot(encoded) == Ok(snap) and
        RunEnvelope.decode_snapshot("{}") == Err(InvalidSnapshot) and
        Str.contains(starter_json, "\"seed\":42") and
        Str.contains(starter_json, "\"ranked\":false") and
        Str.contains(starter_json, "\"input\":{")
}

prng_step : U64 -> U64
prng_step = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## Oracle (PBT): 100 seeded iterations verify Commands.parse_host_control composes with Settings.apply_patch
## for flat and nested JSON settings and kv patches, while preserving cosmetic cohort invariance.
settings_pbt_loop : List(Settings.Entry), U64, U64 -> Bool
settings_pbt_loop = |entries, rng, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        next = prng_step(rng)
        op = next % 5
        spd = ((next / 5) % 3) + 1
        spd_s = U64.to_str(spd)
        mode_s = if (next / 15) % 2 == 0 { "standard" } else { "endurance" }
        theme_s = "t${U64.to_str((next / 30) % 17)}"
        prior_cohort = Settings.compute_cohort(sample_schema, entries)
        ok = match op {
            0 => match Commands.parse_host_control("{\"cmd\":\"settings\",\"theme\":\"${theme_s}\"}") {
                SettingsDelta(delta) => match Settings.apply_patch(sample_schema, entries, delta) {
                    Ok(updated) =>
                        Settings.compute_cohort(sample_schema, updated) == prior_cohort and
                        Settings.get_str(updated, "theme", "") == theme_s
                    Err(_) => Bool.False
                }
                _ => Bool.False
            }
            1 => match Commands.parse_host_control("{\"cmd\":\"settings\",\"settings\":{\"mode\":\"${mode_s}\",\"speed\":${spd_s}}}") {
                SettingsDelta(delta) => match Settings.apply_patch(sample_schema, entries, delta) {
                    Ok(updated) =>
                        Settings.compute_cohort(sample_schema, updated) == "mode=${mode_s}|speed=${spd_s}" and
                        Settings.get_int(updated, "speed", 0) == U64.to_i64_wrap(spd)
                    Err(_) => Bool.False
                }
                _ => Bool.False
            }
            2 => match Commands.parse_host_control("settings mode=${mode_s} speed=${spd_s} theme=${theme_s}") {
                SettingsDelta(delta) => match Settings.apply_patch(sample_schema, entries, delta) {
                    Ok(updated) =>
                        Settings.compute_cohort(sample_schema, updated) == "mode=${mode_s}|speed=${spd_s}" and
                        Settings.get_str(updated, "theme", "") == theme_s
                    Err(_) => Bool.False
                }
                _ => Bool.False
            }
            3 => match Commands.parse_host_control("{\"cmd\":\"settings\",\"speed\":${U64.to_str(spd + 3)}}") {
                SettingsDelta(delta) => Settings.apply_patch(sample_schema, entries, delta) == Err(InvalidValue("speed"))
                _ => Bool.False
            }
            _ => Commands.parse_host_control("{\"cmd\":\"settings\"}") == Unknown and
                Commands.parse_host_control("{\"cmd\":\"restart\",\"seed\":\"bad\"}") == Unknown
        }
        if ok {
            next_entries = match Settings.apply_patch(sample_schema, entries, "mode=${mode_s} speed=${spd_s}") {
                Ok(u) => u
                Err(_) => entries
            }
            settings_pbt_loop(next_entries, next, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect settings_pbt_loop(Settings.defaults(sample_schema), 77777, 100)

## Oracle (PBT): 100 seeded trials verify RunEnvelope.encode_run_records aligns ranked == leaderboard_eligible,
## rejects pool/super-backroom-pool/None(_)/assisted/adjusted/offline, and round-trips id.snapshot/v1.
run_envelope_pbt_loop : U64, U64 -> Bool
run_envelope_pbt_loop = |rng, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        next = prng_step(rng)
        app_id = match next % 4 {
            0 => "pool"
            1 => "super-backroom-pool"
            2 => "pool-chemistry"
            _ => "driftline"
        }
        assisted = (next / 4) % 2 == 1
        adjusted = (next / 8) % 2 == 1
        offline = (next / 16) % 2 == 1
        rk_idx = (next / 32) % 4
        rkind : RunEnvelope.ResultKind
        rkind = match rk_idx {
            0 => Score(next % 5000)
            1 => Match
            2 => Completion
            _ => None("incomplete")
        }
        expected_eligible = (app_id == "pool-chemistry" or app_id == "driftline") and
            rk_idx != 3 and !assisted and !adjusted and !offline
        meta : RunEnvelope.RunMeta
        meta = {
            app_id, run_schema: "id.run/v1", seed: next % 65536, tick: remaining, seq: remaining, round: 1,
            paused: Bool.False, last_step_mode: "play", next_tick_assisted: assisted,
            adjusted, offline, settings: Settings.defaults(sample_schema),
            settings_rev: 0, cohort: "mode=standard|speed=1",
        }
        res : RunEnvelope.AppResult
        res = {
            app_id, result_kind: rkind, metric: "points",
            cohort: "mode=standard|speed=1", provenance: Verified,
            leaderboard_eligible: Bool.True, excluded_reason: "", players: ["p1"],
            outcome: "done", summary: "ok",
        }
        encoded = RunEnvelope.encode_run_records(meta, res, [])
        eligible_needle = if expected_eligible { "\"leaderboard_eligible\":true" } else { "\"leaderboard_eligible\":false" }
        ranked_needle = if expected_eligible { "\"ranked\":true" } else { "\"ranked\":false" }
        snap : RunEnvelope.SnapshotEnvelope
        snap = {
            format: "id.snapshot/v1", app_id, seed: meta.seed, tick: meta.tick, seq: meta.seq, round: 1,
            paused: assisted, next_tick_assisted: assisted, adjusted, offline,
            rev: remaining % 5, settings_json: "{}", payload: "state-${U64.to_str(next)}",
        }
        snap_ok = RunEnvelope.decode_snapshot(RunEnvelope.encode_snapshot(snap)) == Ok(snap)
        if Str.contains(encoded, eligible_needle) and Str.contains(encoded, ranked_needle) and snap_ok {
            run_envelope_pbt_loop(next, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect run_envelope_pbt_loop(314159, 100)

## Oracle: the guest can only suggest an offer for a completed, coherent score.
## Neither a changed cohort nor an offline provenance can bypass the wire gate.
expect {
    m = RunEnvelope.solo_run("trio-drop", 1, 0)
    final = RunEnvelope.solo_points(m, 84, Bool.True, "Finished")
    ongoing = RunEnvelope.solo_points(m, 84, Bool.False, "Playing")
    RunEnvelope.score_plan(m, ongoing) == Pending and
        RunEnvelope.score_plan(m, final) == Offer({ app_id: "trio-drop", metric: "points", cohort: "default", score: 84 }) and
        RunEnvelope.score_plan(m, { ..final, cohort: "fast" }) == PrivateOnly and
        RunEnvelope.score_plan(m, { ..final, provenance: Offline }) == PrivateOnly and
        RunEnvelope.score_plan(m, { ..final, app_id: "another" }) == PrivateOnly and
        RunEnvelope.score_plan(m, { ..final, result_kind: Completion }) == PrivateOnly and
        RunEnvelope.score_plan(m, { ..final, excluded_reason: "practice" }) == PrivateOnly and
        RunEnvelope.score_plan(m, { ..final, metric: "" }) == PrivateOnly and
        RunEnvelope.score_plan({ ..m, run_schema: "legacy" }, final) == PrivateOnly and
        RunEnvelope.score_plan({ ..m, next_tick_assisted: Bool.True }, final) == PrivateOnly and
        RunEnvelope.score_plan({ ..m, offline: Bool.True }, final) == PrivateOnly and
        RunEnvelope.score_plan({ ..m, adjusted: Bool.True }, final) == PrivateOnly and
        Str.contains(RunEnvelope.encode_run_records(m, { ..final, cohort: "fast" }, []), "\"ranked\":false")
}

expect {
    empty_data : Panel.Data
    empty_data = { app_id: "count", title: "Count", lines: [], ok: Bool.True, message: "Ready" }
    filled_data : Panel.Data
    filled_data = { app_id: "count", title: "Count", lines: ["42"], ok: Bool.True, message: "Done" }
    extra_action : Panel.Action
    extra_action = { id: "share", action: "share", label: "Share result" }
    custom_ui = Panel.with_actions(filled_data, "Try sample", [extra_action])
    !Panel.has_results(empty_data) and
        Panel.has_results(filled_data) and
        Panel.with_actions(filled_data, "Try sample", []) == Panel.standard(filled_data, "Try sample") and
        Str.contains(custom_ui, "Try sample") and
        Str.contains(custom_ui, "Start over") and
        Str.contains(custom_ui, "Share result")
}

Calc : { ok : Bool, message : Str, total : U64 }

calc_init : U64 -> Calc
calc_init = |seed| { ok: Bool.True, message: "ready", total: seed }

calc_example : Calc -> Calc
calc_example = |m| { ..m, message: "example" }

calc_apply : Calc, List(Str) -> Calc
calc_apply = |m, words| { ..m, total: List.len(words), message: "ran" }

calc_run : Calc, Str -> Calc
calc_run = |m, raw| Commands.dispatch(m, raw, 12, "Add numbers.", { reset: calc_init, example: calc_example, apply: calc_apply })

## dispatch answers the shared cases and hands the rest to the app.
expect {
    m = { ok: Bool.True, message: "", total: 5 }
    long = calc_run(m, "add 1 2 3 4 5 6")
    multi = calc_run(m, "add 1\nadd 2")
    help = calc_run(m, "help")
    ran = calc_run(m, "add 1 2")
    !long.ok and long.message == "Use at most 12 UTF-8 bytes. Enter help for an example."
        and multi.message == Commands.multiline_message and help.message == "Add numbers."
        and ran.total == 3 and calc_run(m, "example").message == "example"
        and calc_run(m, "reset").total == 0
}

Rows : { ok : Bool, message : Str, extra_lines : List(Str) }

rows_init : U64 -> Rows
rows_init = |_seed| { ok: Bool.True, message: "", extra_lines: [] }

rows_apply : Rows, List(Str) -> Rows
rows_apply = |m, words| { ..m, extra_lines: words }

## dispatch_rows also clears the rows on the shared answers.
expect {
    m = { ok: Bool.True, message: "", extra_lines: ["old"] }
    steps = { reset: rows_init, example: |x| x, apply: rows_apply }
    help = Commands.dispatch_rows(m, "help", 40, "How to.", steps)
    ran = Commands.dispatch_rows(m, "a b", 40, "How to.", steps)
    help.extra_lines == [] and help.message == "How to." and ran.extra_lines == ["a", "b"]
}

Viewer : { events : U64, last_participant : U64, last_payload : Str, seen : Str }

viewer_json : Viewer, RocJson -> Viewer
viewer_json = |m, _doc| { ..m, seen: "json" }

viewer_line : Viewer, Str -> Viewer
viewer_line = |m, text| { ..m, seen: "line ${text}" }

## route_event counts every event, ignores the host and splits JSON from text.
expect {
    m = { events: 0, last_participant: 0, last_payload: "", seen: "" }
    steps = { json: viewer_json, line: viewer_line }
    host = Commands.route_event(m, 0, "{}", steps)
    j = Commands.route_event(host, 2, "{\"cmd\":\"x\"}", steps)
    t = Commands.route_event(j, 3, "hello", steps)
    host.events == 1 and host.seen == "" and j.seen == "json" and j.last_participant == 2
        and t.seen == "line hello" and t.events == 3 and t.last_payload == "hello"
}

## Panel.seated_table keeps the last 12 journal lines and fills in an 80x24 viewport.
expect {
    journal = ["line 1", "line 2", "line 3", "line 4", "line 5", "line 6", "line 7", "line 8", "line 9", "line 10", "line 11", "line 12", "line 13", "line 14"]
    out = Panel.seated_table({ title: "Hearts", app_id: "hearts", viewer: "north", message: "Your lead.", table: ["hand: 2C"], journal, status: "round 1", width: 0, height: 0 })
    Str.contains(out, "Hearts as seen by north")
        and Str.contains(out, "round 1 vp=80x24")
        and Str.contains(out, "line 14")
        and !Str.contains(out, "\"line 2\"")
        and Str.contains(out, "\"line 3\"")
}

## Commands.fail and Commands.succeed set the message and the ok flag and keep
## every other field.
expect {
    m = { ok: Bool.True, message: "", count: 3 }
    bad = Commands.fail(m, "No.")
    good = Commands.succeed(bad, "Yes.")
    !bad.ok and bad.message == "No." and bad.count == 3 and good.ok and good.message == "Yes."
}

## Panel.journal_append keeps the newest entries; Panel.journal_read restores
## them from a save and drops what is over the limit.
expect Panel.journal_append(["a", "b"], "c", 2) == ["b", "c"]
expect {
    doc = RocJson.Object([{ key: "journal", value: RocJson.from_strings(["one", "two", "three"]) }])
    Panel.journal_read(doc, 2) == ["two", "three"] and Panel.journal_read(RocJson.Null, 5) == []
}

## Panel.table_text puts the status first, indents each row, and ends with the message.
expect Panel.table_text("TURN p1", ["hand: 2C", "trick: (empty)"], "Your lead.") == "TURN p1\n  hand: 2C\n  trick: (empty)\nYour lead."

## Oracle: a snapshot keeps the status line, older snapshots read as a bare
## body, and a body that itself has several lines survives.
expect Panel.with_status("calc 3", "Saved", Bool.True) == "calc 3\n#status 1 Saved"
expect Panel.with_status("", "a\\nb\nc", Bool.False) == "\n#status 0 a\\\\nb\\nc"
expect Panel.split_status(Panel.with_status("x", "a\\nb\nc\\", Bool.True)).message == "a\\nb\nc\\"
expect {
    kept = Panel.split_status(Panel.with_status("seed 0\nphrase 5", "Line one\nline two", Bool.False))
    kept.body == "seed 0\nphrase 5" and kept.has_status and kept.message == "Line one\nline two" and !kept.ok
}
expect {
    old = Panel.split_status("seed 0\nphrase 5")
    old.body == "seed 0\nphrase 5" and !old.has_status and old.message == "" and old.ok
}
expect Panel.split_status("calc 3\n#status not json").body == "calc 3\n#status not json"
expect Panel.split_status(Panel.with_status("", "", Bool.True)).has_status

## Campaign: the eight-job practice run shared by the household calculators.
## Starting, saving the undo slot, undoing and clearing change only the
## campaign fields, and its save line round-trips through split, the field
## check and from_words.
campaign_blank = Campaign.cleared({ game_level: 9, game_score: 9, game_lives: 9, game_tries: 9, game_pick: 9, game_hints: 9, game_streak: 9, game_status: 9, prev_level: 9, prev_score: 9, prev_lives: 9, prev_tries: 9, prev_pick: 9, prev_hints: 9, prev_streak: 9, prev_status: 9, has_prev: Bool.True, note: "kept" })

expect campaign_blank.game_status == 0 and campaign_blank.game_lives == 3 and campaign_blank.prev_pick == 1 and !campaign_blank.has_prev and campaign_blank.note == "kept"

expect {
    run = Campaign.started(campaign_blank)
    saved = Campaign.save_prev(run)
    moved = { ..saved, game_score: 40, game_tries: 2 }
    back = Campaign.undone(moved)
    run.game_level == 1 and run.game_status == 1 and saved.has_prev and back.game_score == 0 and back.game_tries == 3 and !back.has_prev
}

expect {
    saved = Campaign.save_prev(Campaign.started(campaign_blank))
    run = { ..saved, game_score: 25, game_pick: 12 }
    line = Campaign.text(run)
    parts = Campaign.split(Campaign.attach("posts 12 1.8", run))
    line == "game 1 25 3 3 12 0 0 1 1 0 3 3 1 0 0 1 1"
        and parts.base == "posts 12 1.8"
        and Campaign.valid_words(parts.game_words, 999)
        and !Campaign.valid_words(parts.game_words, 9)
        and Campaign.from_words(campaign_blank, parts.game_words) == { ..run, note: "kept" }
}

expect Campaign.attach("posts 12", campaign_blank) == "posts 12"
expect Campaign.attach("a\nb", Campaign.started(campaign_blank)) == "a\nb\ngame 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0"
expect Campaign.split("posts 12") == { base: "posts 12", game_words: [] }
expect !Campaign.valid_words(Str.split_on("game 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 x", " "), 999)
expect Campaign.score_text(campaign_blank) == "No game running. Type play to start the 8-job challenge."
expect Campaign.restore("posts 12 game 9", |base| { ..campaign_blank, note: base }, |_| Bool.False, |m, _| m, campaign_blank) == campaign_blank

## Oracle: keep_status wraps a program so its snapshot carries the status
## line; the app's own snapshot and restore are untouched, and a body that
## does not restore exactly keeps the app's own restore result.
expect {
    plain = {
        snapshot: |m| U64.to_str(m.n),
        restore: |t| match U64.from_str(t) {
            Ok(n) => { n, message: "Restored", ok: Bool.True }
            Err(_) => { n: 0, message: "Bad", ok: Bool.False }
        },
    }
    kept = Panel.keep_status(plain)
    saved = (kept.snapshot)({ n: 7, message: "Saw 7", ok: Bool.False })
    back = (kept.restore)(saved)
    saved == "7\n#status 0 Saw 7"
    and back == { n: 7, message: "Saw 7", ok: Bool.False }
    and (kept.restore)("7") == { n: 7, message: "Restored", ok: Bool.True }
    and (kept.restore)("x\n#status 1 Hi") == { n: 0, message: "Bad", ok: Bool.False }
}
