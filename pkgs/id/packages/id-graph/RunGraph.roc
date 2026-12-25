import lib.Line
import Graph

## Pure id.run/v1 and id.leaderboard/v1 graph object and event proposal builders.
RunGraph := {}.{
    RunHeader : {
        run_id : Str,
        app_id : Str,
        build_sha256 : Str,
        seed : U64,
        cohort : Str,
        offline : Bool,
        started_at : U64,
    }

    RunFrame : {
        seq : U64,
        kind : Str,
        mode : Str,
        dt_ms : U64,
        seat : U64,
        state_hash : Str,
    }

    LeaderboardClaim : {
        app_id : Str,
        run_id : Str,
        player_id : Str,
        cohort : Str,
        score : U64,
        metric : Str,
        provenance : Str,
        next_tick_assisted : Bool,
    }

    ## Maximum number of run frames accepted in one plan_run_frames batch.
    max_run_frames : U64
    max_run_frames = 256

    ## Pool and Backroom Pool are scoreless multiplayer tables with no ranked leaderboard.
    ## Pool Chemistry ("pool-chemistry") is an unrelated utility and is never excluded.
    is_leaderboard_excluded : Str -> Bool
    is_leaderboard_excluded = |app_id| app_id == "pool" or app_id == "super-backroom-pool"

    ## Check whether a provenance string is one of the four canonical id.leaderboard/v1 labels.
    is_valid_provenance : Str -> Bool
    is_valid_provenance = |provenance|
        provenance == "audited"
            or provenance == "verified"
            or provenance == "self_reported"
            or provenance == "offline"

    ## Pre-validate a leaderboard claim without building or encoding graph operations.
    check_leaderboard_eligibility : LeaderboardClaim -> [Eligible, LeaderboardExcluded, AssistedRun, InvalidProvenance]
    check_leaderboard_eligibility = |claim| {
        if is_leaderboard_excluded(claim.app_id) {
            LeaderboardExcluded
        } else if claim.next_tick_assisted {
            AssistedRun
        } else if !is_valid_provenance(claim.provenance) {
            InvalidProvenance
        } else {
            Eligible
        }
    }

    ## Report whether a leaderboard claim passes all pure eligibility gates.
    can_claim_leaderboard : LeaderboardClaim -> Bool
    can_claim_leaderboard = |claim| match check_leaderboard_eligibility(claim) {
        Eligible => Bool.True
        _ => Bool.False
    }

    ## Canonical id.run/v1 header document label.
    run_doc_label : Str, Str -> Str
    run_doc_label = |app_id, run_id| "id.run/v1:${app_id}:${run_id}"

    ## Canonical id.run-frame/v1 document label for a single frame sequence number.
    frame_doc_label : Str, U64 -> Str
    frame_doc_label = |run_id, seq| "id.run-frame/v1:${run_id}:${U64.to_str(seq)}"

    ## Canonical id.leaderboard/v1 document label for a ranked claim.
    leaderboard_doc_label : Str, Str -> Str
    leaderboard_doc_label = |app_id, run_id| "id.leaderboard/v1:${app_id}:${run_id}"

    ## Propose an id.run/v1 header document and typed properties for host admission.
    plan_run_header : RunHeader -> Try(Str, [TooManyOperations, RequestTooLarge])
    plan_run_header = |header| {
        doc_body = Str.join_with([
            "{\"schema\":\"id.run/v1\"",
            "\"run_id\":${Line.json_quote(header.run_id)}",
            "\"app_id\":${Line.json_quote(header.app_id)}",
            "\"build_sha256\":${Line.json_quote(header.build_sha256)}",
            "\"seed\":${Line.json_quote(U64.to_str(header.seed))}",
            "\"cohort\":${Line.json_quote(header.cohort)}",
            "\"offline\":${if header.offline { "true" } else { "false" }}",
            "\"started_at\":${U64.to_str(header.started_at)}}",
        ], ",")
        ops = [
            Document(run_doc_label(header.app_id, header.run_id), doc_body),
            TextProperty("$0", "schema", "id.run/v1"),
            TextProperty("$0", "run_id", header.run_id),
            TextProperty("$0", "app_id", header.app_id),
            TextProperty("$0", "build_sha256", header.build_sha256),
            TextProperty("$0", "seed", U64.to_str(header.seed)),
            TextProperty("$0", "cohort", header.cohort),
            BoolProperty("$0", "offline", header.offline),
        ]
        Graph.plan(ops)
    }

    ## Propose a bounded batch of id.run/v1 frames linked to an existing run descriptor.
    plan_run_frames : Str, List(RunFrame) -> Try(Str, [TooManyOperations, RequestTooLarge])
    plan_run_frames = |run_id, frames| {
        if List.len(frames) > max_run_frames {
            Err(TooManyOperations)
        } else {
            ops = List.fold(frames, [], |acc, frame| {
                body = Str.join_with([
                    "{\"schema\":\"id.run/v1\"",
                    "\"run_id\":${Line.json_quote(run_id)}",
                    "\"seq\":${U64.to_str(frame.seq)}",
                    "\"kind\":${Line.json_quote(frame.kind)}",
                    "\"mode\":${Line.json_quote(frame.mode)}",
                    "\"dt_ms\":${U64.to_str(frame.dt_ms)}",
                    "\"seat\":${U64.to_str(frame.seat)}",
                    "\"state_hash\":${Line.json_quote(frame.state_hash)}}",
                ], ",")
                seq_s = U64.to_str(frame.seq)
                List.concat(acc, [
                    Document(frame_doc_label(run_id, frame.seq), body),
                    TextProperty(run_id, "frame_mode_${seq_s}", frame.mode),
                    TextProperty(run_id, "frame_hash_${seq_s}", frame.state_hash),
                ])
            })
            Graph.plan(ops)
        }
    }

    ## Propose an id.leaderboard/v1 claim. Refuses excluded scoreless pool apps,
    ## next_tick-assisted runs, and invalid provenance labels before emitting ops.
    plan_leaderboard_entry : LeaderboardClaim -> Try(Str, [LeaderboardExcluded, AssistedRun, InvalidProvenance, TooManyOperations, RequestTooLarge])
    plan_leaderboard_entry = |claim| {
        match check_leaderboard_eligibility(claim) {
            LeaderboardExcluded => Err(LeaderboardExcluded)
            AssistedRun => Err(AssistedRun)
            InvalidProvenance => Err(InvalidProvenance)
            Eligible => {
            body = Str.join_with([
                "{\"schema\":\"id.leaderboard/v1\"",
                "\"app_id\":${Line.json_quote(claim.app_id)}",
                "\"run_id\":${Line.json_quote(claim.run_id)}",
                "\"player_id\":${Line.json_quote(claim.player_id)}",
                "\"cohort\":${Line.json_quote(claim.cohort)}",
                "\"score\":${U64.to_str(claim.score)}",
                "\"metric\":${Line.json_quote(claim.metric)}",
                "\"provenance\":${Line.json_quote(claim.provenance)}}",
            ], ",")
            ops = [
                Document(leaderboard_doc_label(claim.app_id, claim.run_id), body),
                TextProperty("$0", "schema", "id.leaderboard/v1"),
                TextProperty("$0", "app_id", claim.app_id),
                TextProperty("$0", "run_id", claim.run_id),
                TextProperty("$0", "player_id", claim.player_id),
                TextProperty("$0", "cohort", claim.cohort),
                TextProperty("$0", "score", U64.to_str(claim.score)),
                TextProperty("$0", "metric", claim.metric),
                TextProperty("$0", "provenance", claim.provenance),
            ]
                match Graph.plan(ops) {
                    Ok(json) => Ok(json)
                    Err(TooManyOperations) => Err(TooManyOperations)
                    Err(RequestTooLarge) => Err(RequestTooLarge)
                }
            }
        }
    }
}

expect RunGraph.max_run_frames == 256

expect RunGraph.is_valid_provenance("audited")
    and RunGraph.is_valid_provenance("verified")
    and RunGraph.is_valid_provenance("self_reported")
    and RunGraph.is_valid_provenance("offline")
    and !RunGraph.is_valid_provenance("unknown")
    and !RunGraph.is_valid_provenance("")

expect RunGraph.is_leaderboard_excluded("pool")
    and RunGraph.is_leaderboard_excluded("super-backroom-pool")
    and !RunGraph.is_leaderboard_excluded("pool-chemistry")

expect RunGraph.run_doc_label("tetris", "r-1") == "id.run/v1:tetris:r-1"
    and RunGraph.frame_doc_label("r-1", 42) == "id.run-frame/v1:r-1:42"
    and RunGraph.leaderboard_doc_label("tetris", "r-1") == "id.leaderboard/v1:tetris:r-1"

expect {
    valid_claim = {
        app_id: "pool-chemistry",
        run_id: "run-7",
        player_id: "p-1",
        cohort: "default",
        score: 1200,
        metric: "points",
        provenance: "verified",
        next_tick_assisted: Bool.False,
    }
    RunGraph.can_claim_leaderboard(valid_claim)
        and RunGraph.check_leaderboard_eligibility(valid_claim) == Eligible
        and !RunGraph.can_claim_leaderboard({ ..valid_claim, app_id: "pool" })
        and RunGraph.check_leaderboard_eligibility({ ..valid_claim, app_id: "pool" }) == LeaderboardExcluded
        and RunGraph.check_leaderboard_eligibility({ ..valid_claim, next_tick_assisted: Bool.True }) == AssistedRun
        and RunGraph.check_leaderboard_eligibility({ ..valid_claim, provenance: "untrusted" }) == InvalidProvenance
}
