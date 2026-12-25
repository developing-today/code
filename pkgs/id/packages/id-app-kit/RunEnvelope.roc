import lib.RocJson
import foundation.Decimal
import Panel
import Settings

## Canonical id.run/v1 lifecycle, app_result, wants, and total snapshot codecs.
RunEnvelope := {}.{
    Provenance : [Audited, Verified, SelfReported, Offline]
    ResultKind : [Score(U64), Match, Completion, None(Str)]

    RunMeta : {
        app_id : Str,
        run_schema : Str,
        seed : U64,
        tick : U64,
        seq : U64,
        round : U64,
        paused : Bool,
        last_step_mode : Str,
        next_tick_assisted : Bool,
        adjusted : Bool,
        offline : Bool,
        settings : List(Settings.Entry),
        settings_rev : U64,
        cohort : Str,
    }

    AppResult : {
        app_id : Str,
        result_kind : ResultKind,
        metric : Str,
        cohort : Str,
        provenance : Provenance,
        leaderboard_eligible : Bool,
        excluded_reason : Str,
        players : List(Str),
        outcome : Str,
        summary : Str,
    }

    WantsSpec : {
        time_tick_ms : U64,
        players : Bool,
        time_now : Bool,
        schedule : Bool,
    }

    SnapshotEnvelope : {
        format : Str,
        app_id : Str,
        seed : U64,
        tick : U64,
        seq : U64,
        round : U64,
        paused : Bool,
        next_tick_assisted : Bool,
        adjusted : Bool,
        offline : Bool,
        rev : U64,
        settings_json : Str,
        payload : Str,
    }

    ## Exact match exclusion for scoreless pool tables. Never excludes pool-chemistry.
    is_excluded_app : Str -> Bool
    is_excluded_app = |app_id| app_id == "pool" or app_id == "super-backroom-pool"

    provenance_label : Provenance -> Str
    provenance_label = |prov| match prov {
        Audited => "audited"
        Verified => "verified"
        SelfReported => "self_reported"
        Offline => "offline"
    }

    result_kind_label : ResultKind -> Str
    result_kind_label = |kind| match kind {
        Score(_) => "score"
        Match => "match"
        Completion => "completion"
        None(_) => "none"
    }

    ## Build canonical app_result JSON while enforcing pool exclusion and assistance gates.
    encode_app_result : AppResult -> RocJson
    encode_app_result = |result| {
        pool_excluded = is_excluded_app(result.app_id)
        none_reason = match result.result_kind {
            None(r) => r
            _ => ""
        }
        eligible = !pool_excluded and result.leaderboard_eligible and match result.result_kind {
            None(_) => Bool.False
            _ => Bool.True
        }
        reason = if pool_excluded {
            "pool_has_no_score"
        } else if none_reason != "" {
            none_reason
        } else {
            result.excluded_reason
        }
        effective_kind = if pool_excluded { None("pool_has_no_score") } else { result.result_kind }
        base = [
            { key: "app_id", value: RocJson.String(result.app_id) },
            { key: "result_kind", value: RocJson.String(result_kind_label(effective_kind)) },
            { key: "metric", value: RocJson.String(result.metric) },
            { key: "cohort", value: RocJson.String(result.cohort) },
            { key: "provenance", value: RocJson.String(provenance_label(result.provenance)) },
            { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
            { key: "players", value: RocJson.from_strings(result.players) },
            { key: "outcome", value: RocJson.String(result.outcome) },
            { key: "summary", value: RocJson.String(result.summary) },
        ]
        with_score = match effective_kind {
            Score(points) => List.append(base, { key: "score", value: RocJson.Number(U64.to_str(points)) })
            _ => base
        }
        with_reason = if reason != "" {
            List.append(with_score, { key: "excluded_reason", value: RocJson.String(reason) })
        } else {
            with_score
        }
        RocJson.Object(with_reason)
    }

    ## A solo points game can supply a deterministic result without owning any host services.
    ## The wrapper supplies its own session ID and event order. A tick count can repeat.
    solo_run : Str, U64, U64 -> RunMeta
    solo_run = |app_id, seed, tick| {
        app_id, seed, tick, run_schema: "id.run/v1", seq: tick, round: 1,
        paused: Bool.False, last_step_mode: "play", next_tick_assisted: Bool.False,
        adjusted: Bool.False, offline: Bool.False, settings: [], settings_rev: 0, cohort: "default",
    }

    ## Advance both tick and monotonic sequence number by one deterministic step.
    advance_tick : RunMeta -> RunMeta
    advance_tick = |meta| { ..meta, tick: meta.tick + 1, seq: meta.seq + 1 }

    ## Update the paused flag on a run metadata record.
    with_paused : RunMeta, Bool -> RunMeta
    with_paused = |meta, paused| { ..meta, paused }

    ## Update the offline flag on a run metadata record.
    with_offline : RunMeta, Bool -> RunMeta
    with_offline = |meta, offline| { ..meta, offline }

    ## Update the adjusted flag on a run metadata record.
    with_adjusted : RunMeta, Bool -> RunMeta
    with_adjusted = |meta, adjusted| { ..meta, adjusted }

    ## Only a completed run can produce a score offer. The guest supplies no authority.
    solo_points : RunMeta, U64, Bool, Str -> AppResult
    solo_points = |meta, points, finished, summary| {
        app_id: meta.app_id, result_kind: Score(points), metric: "points",
        cohort: meta.cohort, provenance: SelfReported, leaderboard_eligible: finished,
        excluded_reason: if finished { "" } else { "in_progress" },
        players: ["player"], outcome: if finished { "finished" } else { "in_progress" }, summary,
    }

    ## One policy for both the wire record and native service adapters.
    gated_result : RunMeta, AppResult -> AppResult
    gated_result = |meta, result| {
        reason = if is_excluded_app(meta.app_id) or is_excluded_app(result.app_id) {
            "pool_has_no_score"
        } else if meta.run_schema != "id.run/v1" or meta.app_id == "" or meta.app_id != result.app_id {
            "invalid_run"
        } else if meta.cohort == "" or meta.cohort != result.cohort {
            "cohort_mismatch"
        } else if meta.next_tick_assisted {
            "next_tick_assisted"
        } else if meta.adjusted {
            "adjusted"
        } else if meta.offline or result.provenance == Offline {
            "offline"
        } else if result.outcome == "in_progress" or result.outcome == "" {
            "in_progress"
        } else {
            match result.result_kind {
                None(r) => if r == "" { "no_result" } else { r }
                Score(_) if result.metric == "" => "missing_metric"
                _ => result.excluded_reason
            }
        }
        {
            ..result,
            leaderboard_eligible: result.leaderboard_eligible and reason == "",
            excluded_reason: reason,
        }
    }

    ## True when the run metadata and result pass all leaderboard eligibility gates.
    is_ranked : RunMeta, AppResult -> Bool
    is_ranked = |meta, result| gated_result(meta, result).leaderboard_eligible

    ## True when a run has been assisted or adjusted, disqualifying ranked offers.
    is_assisted_or_adjusted : RunMeta -> Bool
    is_assisted_or_adjusted = |meta| meta.next_tick_assisted or meta.adjusted

    ## True when a WantsSpec subscribes to at least one host world capability.
    has_wants : WantsSpec -> Bool
    has_wants = |spec| spec.time_tick_ms > 0 or spec.players or spec.time_now or spec.schedule

    ## True when a ScorePlan carries an actionable Offer rather than Pending or PrivateOnly.
    is_offer : ScorePlan -> Bool
    is_offer = |plan| match plan {
        Offer(_) => Bool.True
        _ => Bool.False
    }
    ## Convenience subscription spec requesting only periodic ticks at `ms` milliseconds.
    wants_tick : U64 -> WantsSpec
    wants_tick = |ms| { ..wants_none, time_tick_ms: ms }

    ## Whether a capability subscription spec requests no host subscriptions.
    wants_is_empty : WantsSpec -> Bool
    wants_is_empty = |spec| spec.time_tick_ms == 0 and !spec.players and !spec.time_now and !spec.schedule

    ## Return a copy of `meta` with its `paused` flag updated.
    mark_paused : RunMeta, Bool -> RunMeta
    mark_paused = |meta, paused| { ..meta, paused }

    ## Return a copy of `meta` with its `offline` flag updated.
    mark_offline : RunMeta, Bool -> RunMeta
    mark_offline = |meta, offline| { ..meta, offline }
}

    ## Effects are descriptions, never posts. The host still needs an enabled
    ## service, a fresh completion, an authenticated player and explicit consent.
    ScoreOffer : { app_id : Str, metric : Str, cohort : Str, score : U64 }
    ScorePlan : [Pending, PrivateOnly, Offer(ScoreOffer)]
    score_plan : RunMeta, AppResult -> ScorePlan
    score_plan = |meta, result| {
        checked = gated_result(meta, result)
        if result.outcome == "in_progress" or result.outcome == "" {
            Pending
        } else {
            match checked.result_kind {
                Score(n) if checked.leaderboard_eligible =>
                    Offer({ app_id: meta.app_id, metric: checked.metric, cohort: meta.cohort, score: n })
                _ => PrivateOnly
            }
        }
    }

    ## Combine app-specific fields with canonical id.run/v1 metadata and gated app_result.
    encode_run_records : RunMeta, AppResult, List({ key : Str, value : RocJson }) -> Str
    encode_run_records = |meta, result, extra| {
        checked = gated_result(meta, result)
        settings_val = match RocJson.decode(Settings.encode_settings_json(meta.settings)) {
            Ok(v) => v
            Err(_) => RocJson.Object([])
        }
        run_fields = [
            { key: "run_schema", value: RocJson.String(meta.run_schema) },
            { key: "seed", value: RocJson.Number(U64.to_str(meta.seed)) },
            { key: "tick", value: RocJson.Number(U64.to_str(meta.tick)) },
            { key: "seq", value: RocJson.Number(U64.to_str(meta.seq)) },
            { key: "round", value: RocJson.Number(U64.to_str(meta.round)) },
            { key: "paused", value: RocJson.Bool(meta.paused) },
            { key: "last_step_mode", value: RocJson.String(meta.last_step_mode) },
            { key: "next_tick_assisted", value: RocJson.Bool(meta.next_tick_assisted) },
            { key: "adjusted", value: RocJson.Bool(meta.adjusted) },
            { key: "offline", value: RocJson.Bool(meta.offline) },
            { key: "settings_rev", value: RocJson.Number(U64.to_str(meta.settings_rev)) },
            { key: "cohort", value: RocJson.String(meta.cohort) },
            { key: "settings", value: settings_val },
            { key: "ranked", value: RocJson.Bool(checked.leaderboard_eligible) },
            { key: "app_result", value: encode_app_result(checked) },
        ]
        # An extension must never shadow the canonical run fields.
        extras = List.keep_if(extra, |entry| match List.find_first(run_fields, |field| field.key == entry.key) {
            Ok(_) => Bool.False
            Err(_) => entry.key != "app_id"
        })
        header = [{ key: "app_id", value: RocJson.String(meta.app_id) }]
        merged = List.concat(header, List.concat(extras, run_fields))
        match RocJson.encode_document(RocJson.Object(merged)) {
            Ok(json) => json
            Err(_) => "{}"
        }
    }

    ## Minimal-boilerplate records helper for editable Panel starter apps, keeping
    ## Panel.editable_records keys exact while adding seed/ranked/app_result metadata.
    starter_records : Panel.Data, Panel.Entry, U64 -> Str
    starter_records = |data, entry, seed| {
        input = RocJson.Object([
            { key: "label", value: RocJson.String(entry.label) },
            { key: "verb", value: RocJson.String(entry.verb) },
            { key: "submit", value: RocJson.String(entry.submit) },
            { key: "limit", value: RocJson.Number(entry.limit.to_str()) },
            { key: "value", value: RocJson.String(entry.value) },
        ])
        payload = [
            { key: "app_id", value: RocJson.String(data.app_id) },
            { key: "message", value: RocJson.String(data.message) },
            { key: "ok", value: RocJson.Bool(data.ok) },
            { key: "lines", value: RocJson.from_strings(data.lines) },
            { key: "input", value: input },
            { key: "seed", value: RocJson.Number(U64.to_str(seed)) },
            { key: "seed_used", value: RocJson.Bool(Bool.False) },
            { key: "ranked", value: RocJson.Bool(Bool.False) },
            { key: "app_result", value: RocJson.Null },
        ]
        match RocJson.encode(RocJson.Object(payload)) {
            Ok(json) => json
            Err(_) => "{}"
        }
    }

    ## Empty world capability subscription spec for pure/offline apps.
    wants_none : WantsSpec
    wants_none = { time_tick_ms: 0, players: Bool.False, time_now: Bool.False, schedule: Bool.False }

    ## True when at least one host world capability is requested.
    has_any_wants : WantsSpec -> Bool
    has_any_wants = |spec| spec.time_tick_ms > 0 or spec.players or spec.time_now or spec.schedule

    ## Set the periodic tick interval in milliseconds on a WantsSpec.
    wants_with_tick : WantsSpec, U64 -> WantsSpec
    wants_with_tick = |spec, time_tick_ms| { ..spec, time_tick_ms }

    ## Emit canonical world capability subscription JSON for wants().
    encode_wants : WantsSpec -> Str
    encode_wants = |spec| {
        subs0 = if spec.time_tick_ms > 0 { ["time.tick:${U64.to_str(spec.time_tick_ms)}"] } else { [] }
        subs1 = if spec.players { List.append(subs0, "players") } else { subs0 }
        subs2 = if spec.time_now { List.append(subs1, "time.now") } else { subs1 }
        subs3 = if spec.schedule { List.append(subs2, "schedule") } else { subs2 }
        if List.is_empty(subs3) {
            "{}"
        } else {
            obj = RocJson.Object([{ key: "subscribe", value: RocJson.from_strings(subs3) }])
            match RocJson.encode(obj) {
                Ok(json) => json
                Err(_) => "{}"
            }
        }
    }

    ## Construct a canonical id.snapshot/v1 envelope directly from RunMeta, revision, and payload.
    snapshot_from_meta : RunMeta, U64, Str -> SnapshotEnvelope
    snapshot_from_meta = |meta, rev, payload| {
        format: "id.snapshot/v1",
        app_id: meta.app_id,
        seed: meta.seed,
        tick: meta.tick,
        seq: meta.seq,
        round: meta.round,
        paused: meta.paused,
        next_tick_assisted: meta.next_tick_assisted,
        adjusted: meta.adjusted,
        offline: meta.offline,
        rev,
        settings_json: Settings.encode_settings_json(meta.settings),
        payload,
    }

    ## True when a decoded snapshot envelope uses id.snapshot/v1 and belongs to `app_id`.
    is_snapshot_for : SnapshotEnvelope, Str -> Bool
    is_snapshot_for = |env, app_id| app_id != "" and env.format == "id.snapshot/v1" and env.app_id == app_id

    ## Encode a versioned id.snapshot/v1 envelope with lifecycle and settings metadata.
    encode_snapshot : SnapshotEnvelope -> Str
    encode_snapshot = |env| {
        obj = RocJson.Object([
            { key: "format", value: RocJson.String("id.snapshot/v1") },
            { key: "app_id", value: RocJson.String(env.app_id) },
            { key: "seed", value: RocJson.Number(U64.to_str(env.seed)) },
            { key: "tick", value: RocJson.Number(U64.to_str(env.tick)) },
            { key: "seq", value: RocJson.Number(U64.to_str(env.seq)) },
            { key: "round", value: RocJson.Number(U64.to_str(env.round)) },
            { key: "paused", value: RocJson.Bool(env.paused) },
            { key: "next_tick_assisted", value: RocJson.Bool(env.next_tick_assisted) },
            { key: "adjusted", value: RocJson.Bool(env.adjusted) },
            { key: "offline", value: RocJson.Bool(env.offline) },
            { key: "rev", value: RocJson.Number(U64.to_str(env.rev)) },
            { key: "settings_json", value: RocJson.String(env.settings_json) },
            { key: "payload", value: RocJson.String(env.payload) },
        ])
        match RocJson.encode_document(obj) {
            Ok(json) => json
            Err(_) => "{}"
        }
    }

    ## Total id.snapshot/v1 decoder. Rejects malformed, oversized, or mismatched inputs.
    decode_snapshot : Str -> Try(SnapshotEnvelope, [InvalidSnapshot])
    decode_snapshot = |raw| match RocJson.decode_bounded(raw, 65536) {
        Err(_) => Err(InvalidSnapshot)
        Ok(doc) => match (field_str(doc, "format"), field_str(doc, "app_id")) {
            (Ok("id.snapshot/v1"), Ok(app_id)) if app_id != "" =>
                decode_snapshot_fields(doc, app_id)
            _ => Err(InvalidSnapshot)
        }
    }

    ## Decode an id.snapshot/v1 envelope only when it belongs to the expected `app_id`.
    decode_snapshot_for : Str, Str -> Try(SnapshotEnvelope, [InvalidSnapshot])
    decode_snapshot_for = |raw, app_id| match decode_snapshot(raw) {
        Ok(env) if is_snapshot_for(env, app_id) => Ok(env)
        _ => Err(InvalidSnapshot)
    }
}

decode_snapshot_fields : RocJson, Str -> Try(RunEnvelope.SnapshotEnvelope, [InvalidSnapshot])
decode_snapshot_fields = |doc, app_id| {
    match (field_u64(doc, "seed"), field_u64(doc, "tick"), field_u64(doc, "seq"), field_u64(doc, "round")) {
        (Ok(seed), Ok(tick), Ok(seq), Ok(round)) =>
            match (field_bool(doc, "paused"), field_bool(doc, "next_tick_assisted"), field_bool(doc, "adjusted"), field_bool(doc, "offline")) {
                (Ok(paused), Ok(next_tick_assisted), Ok(adjusted), Ok(offline)) =>
                    match (field_u64(doc, "rev"), field_str(doc, "settings_json"), field_str(doc, "payload")) {
                        (Ok(rev), Ok(settings_json), Ok(payload)) =>
                            Ok({
                                format: "id.snapshot/v1",
                                app_id,
                                seed,
                                tick,
                                seq,
                                round,
                                paused,
                                next_tick_assisted,
                                adjusted,
                                offline,
                                rev,
                                settings_json,
                                payload,
                            })
                        _ => Err(InvalidSnapshot)
                    }
                _ => Err(InvalidSnapshot)
            }
        _ => Err(InvalidSnapshot)
    }
}

field_str : RocJson, Str -> Try(Str, [Invalid])
field_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Invalid)
    }
    Err(_) => Err(Invalid)
}

field_bool : RocJson, Str -> Try(Bool, [Invalid])
field_bool = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Invalid)
    }
    Err(_) => Err(Invalid)
}

field_u64 : RocJson, Str -> Try(U64, [Invalid])
field_u64 = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(text) => match Decimal.parse(text, 0) {
            Ok(u) if u.to_str() == text => Ok(u)
            _ => Err(Invalid)
        }
        Err(_) => Err(Invalid)
    }
    Err(_) => Err(Invalid)
}

expect RunEnvelope.encode_wants(RunEnvelope.wants_none) == "{}"

expect {
    meta = RunEnvelope.solo_run("super-app", 42, 7)
    snap = RunEnvelope.snapshot_from_meta(meta, 3, "state-v1")
    raw = RunEnvelope.encode_snapshot(snap)
    match RunEnvelope.decode_snapshot(raw) {
        Ok(decoded) =>
            RunEnvelope.is_snapshot_for(decoded, "super-app") and
            !RunEnvelope.is_snapshot_for(decoded, "other-app") and
            !RunEnvelope.is_snapshot_for(decoded, "") and
            decoded.seed == 42 and
            decoded.tick == 7 and
            decoded.rev == 3 and
            decoded.payload == "state-v1"
        Err(_) => Bool.False
    }
}

expect {
    meta = RunEnvelope.solo_run("arcade-dash", 9, 12)
    finished = RunEnvelope.solo_points(meta, 500, Bool.True, "cleared")
    in_progress = RunEnvelope.solo_points(meta, 100, Bool.False, "running")
    assisted = { ..meta, next_tick_assisted: Bool.True }
    adjusted = { ..meta, adjusted: Bool.True }
    pool_meta = RunEnvelope.solo_run("pool", 9, 12)
    pool_res = RunEnvelope.solo_points(pool_meta, 500, Bool.True, "frame")

    RunEnvelope.is_ranked(meta, finished) and
    !RunEnvelope.is_ranked(meta, in_progress) and
    !RunEnvelope.is_ranked(assisted, finished) and
    !RunEnvelope.is_ranked(pool_meta, pool_res) and
    !RunEnvelope.is_assisted_or_adjusted(meta) and
    RunEnvelope.is_assisted_or_adjusted(assisted) and
    RunEnvelope.is_assisted_or_adjusted(adjusted) and
    RunEnvelope.is_offer(RunEnvelope.score_plan(meta, finished)) and
    !RunEnvelope.is_offer(RunEnvelope.score_plan(meta, in_progress)) and
    !RunEnvelope.is_offer(RunEnvelope.score_plan(assisted, finished))
}

expect !RunEnvelope.has_wants(RunEnvelope.wants_none) and
    RunEnvelope.has_wants({ ..RunEnvelope.wants_none, time_tick_ms: 250 }) and
    RunEnvelope.has_wants({ ..RunEnvelope.wants_none, players: Bool.True })
expect RunEnvelope.wants_is_empty(RunEnvelope.wants_none)
expect !RunEnvelope.wants_is_empty(RunEnvelope.wants_tick(250))
expect RunEnvelope.wants_is_empty(RunEnvelope.wants_tick(0))

expect {
    meta = RunEnvelope.solo_run("arcade-app", 99, 10)
    finished = RunEnvelope.solo_points(meta, 500, Bool.True, "cleared")
    in_progress = RunEnvelope.solo_points(meta, 100, Bool.False, "playing")
    offline_meta = RunEnvelope.mark_offline(meta, Bool.True)
    paused_meta = RunEnvelope.mark_paused(meta, Bool.True)
    pool_meta = RunEnvelope.solo_run("pool", 99, 10)
    pool_res = RunEnvelope.solo_points(pool_meta, 500, Bool.True, "racked")
    RunEnvelope.is_ranked(meta, finished) and
    !RunEnvelope.is_ranked(meta, in_progress) and
    !RunEnvelope.is_ranked(offline_meta, finished) and
    paused_meta.paused and
    !meta.paused and
    !RunEnvelope.is_ranked(pool_meta, pool_res)
}

expect RunEnvelope.is_excluded_app("pool")
expect RunEnvelope.is_excluded_app("super-backroom-pool")
expect !RunEnvelope.is_excluded_app("pool-chemistry")
expect !RunEnvelope.has_any_wants(RunEnvelope.wants_none)
expect RunEnvelope.has_any_wants(RunEnvelope.wants_with_tick(RunEnvelope.wants_none, 250))

expect {
    meta0 = RunEnvelope.solo_run("arcade-app", 99, 10)
    meta1 = RunEnvelope.advance_tick(meta0)
    res_done = RunEnvelope.solo_points(meta1, 500, Bool.True, "cleared")
    res_live = RunEnvelope.solo_points(meta1, 100, Bool.False, "playing")
    off_meta = RunEnvelope.with_offline(meta1, Bool.True)
    adj_meta = RunEnvelope.with_adjusted(meta1, Bool.True)
    paused_meta = RunEnvelope.with_paused(meta1, Bool.True)

    meta1.tick == 11 and
    meta1.seq == 11 and
    paused_meta.paused and
    RunEnvelope.is_ranked(meta1, res_done) and
    !RunEnvelope.is_ranked(meta1, res_live) and
    !RunEnvelope.is_ranked(off_meta, res_done) and
    !RunEnvelope.is_ranked(adj_meta, res_done) and
    RunEnvelope.gated_result(off_meta, res_done).excluded_reason == "offline" and
    RunEnvelope.gated_result(adj_meta, res_done).excluded_reason == "adjusted" and
    match RunEnvelope.score_plan(meta1, res_done) {
        Offer(offer) => offer.app_id == "arcade-app" and offer.score == 500
        _ => Bool.False
    } and
    match RunEnvelope.score_plan(meta1, res_live) {
        Pending => Bool.True
        _ => Bool.False
    } and
    match RunEnvelope.score_plan(off_meta, res_done) {
        PrivateOnly => Bool.True
        _ => Bool.False
    }
}

expect {
    meta = RunEnvelope.solo_run("super-app", 7, 2)
    raw = RunEnvelope.encode_snapshot(RunEnvelope.snapshot_from_meta(meta, 1, "ok"))
    same_ok = match RunEnvelope.decode_snapshot_for(raw, "super-app") {
        Ok(env) => env.payload == "ok" and env.rev == 1
        Err(_) => Bool.False
    }
    wrong_err = match RunEnvelope.decode_snapshot_for(raw, "other-app") {
        Err(InvalidSnapshot) => Bool.True
        Ok(_) => Bool.False
    }
    bad_json = match RunEnvelope.decode_snapshot_for("{not-json", "super-app") {
        Err(InvalidSnapshot) => Bool.True
        Ok(_) => Bool.False
    }
    same_ok and wrong_err and bad_json
}
