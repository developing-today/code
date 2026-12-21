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

    ## Pool and Backroom Pool are scoreless multiplayer tables with no ranked leaderboard.
    ## Pool Chemistry ("pool-chemistry") is an unrelated utility and is never excluded.
    is_leaderboard_excluded : Str -> Bool
    is_leaderboard_excluded = |app_id| app_id == "pool" or app_id == "super-backroom-pool"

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
            Document("id.run/v1:${header.app_id}:${header.run_id}", doc_body),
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
        if List.len(frames) > 256 {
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
                    Document("id.run-frame/v1:${run_id}:${seq_s}", body),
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
        if is_leaderboard_excluded(claim.app_id) {
            Err(LeaderboardExcluded)
        } else if claim.next_tick_assisted {
            Err(AssistedRun)
        } else if !(claim.provenance == "audited"
            or claim.provenance == "verified"
            or claim.provenance == "self_reported"
            or claim.provenance == "offline") {
            Err(InvalidProvenance)
        } else {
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
                Document("id.leaderboard/v1:${claim.app_id}:${claim.run_id}", body),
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
