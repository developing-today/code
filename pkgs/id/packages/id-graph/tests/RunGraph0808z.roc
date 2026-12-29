import graph.RunGraph

RunGraph0808z := {}.{}

# Provenance validation accepts only the four canonical lowercase labels.
expect RunGraph.is_valid_provenance("audited")
    and RunGraph.is_valid_provenance("verified")
    and RunGraph.is_valid_provenance("self_reported")
    and RunGraph.is_valid_provenance("offline")
    and !RunGraph.is_valid_provenance("Audited")
    and !RunGraph.is_valid_provenance("unknown")
    and !RunGraph.is_valid_provenance("")

# Eligibility precedence: LeaderboardExcluded > AssistedRun > InvalidProvenance > Eligible.
expect {
    excluded_and_assisted = {
        app_id: "pool",
        run_id: "r1",
        player_id: "p1",
        cohort: "daily",
        score: 100,
        metric: "score",
        provenance: "bogus",
        next_tick_assisted: Bool.True,
    }
    assisted_and_bad_prov = {
        app_id: "pool-chemistry",
        run_id: "r2",
        player_id: "p1",
        cohort: "daily",
        score: 100,
        metric: "score",
        provenance: "bogus",
        next_tick_assisted: Bool.True,
    }
    bad_prov_only = {
        app_id: "pool-chemistry",
        run_id: "r3",
        player_id: "p1",
        cohort: "daily",
        score: 100,
        metric: "score",
        provenance: "manual",
        next_tick_assisted: Bool.False,
    }
    eligible = {
        app_id: "pool-chemistry",
        run_id: "r4",
        player_id: "p1",
        cohort: "daily",
        score: 100,
        metric: "score",
        provenance: "audited",
        next_tick_assisted: Bool.False,
    }
    RunGraph.check_leaderboard_eligibility(excluded_and_assisted) == LeaderboardExcluded
        and RunGraph.check_leaderboard_eligibility(assisted_and_bad_prov) == AssistedRun
        and RunGraph.check_leaderboard_eligibility(bad_prov_only) == InvalidProvenance
        and RunGraph.check_leaderboard_eligibility(eligible) == Eligible
        and !RunGraph.can_claim_leaderboard(excluded_and_assisted)
        and !RunGraph.can_claim_leaderboard(assisted_and_bad_prov)
        and !RunGraph.can_claim_leaderboard(bad_prov_only)
        and RunGraph.can_claim_leaderboard(eligible)
}

# Canonical document label formatting across run, frame, and leaderboard schemas.
expect RunGraph.run_doc_label("arcade", "run-42") == "id.run/v1:arcade:run-42"
    and RunGraph.frame_doc_label("run-42", 0) == "id.run-frame/v1:run-42:0"
    and RunGraph.frame_doc_label("run-42", 99) == "id.run-frame/v1:run-42:99"
    and RunGraph.leaderboard_doc_label("arcade", "run-42") == "id.leaderboard/v1:arcade:run-42"

# plan_run_header produces valid graph JSON for both offline and online runs.
expect match (
    RunGraph.plan_run_header({
        run_id: "r-off",
        app_id: "tetris",
        build_sha256: "abc123",
        seed: 7,
        cohort: "main",
        offline: Bool.True,
        started_at: 1735286400,
    }),
    RunGraph.plan_run_header({
        run_id: "r-on",
        app_id: "tetris",
        build_sha256: "def456",
        seed: 8,
        cohort: "main",
        offline: Bool.False,
        started_at: 1735286401,
    }),
) {
    (Ok(off_json), Ok(on_json)) =>
        Str.contains(off_json, "id.run/v1:tetris:r-off")
            and Str.contains(on_json, "id.run/v1:tetris:r-on")
            and off_json != on_json
    _ => Bool.False
}

# plan_run_frames accepts empty/small batches and rejects batches exceeding max_run_frames.
expect {
    sample = {
        seq: 1,
        kind: "tick",
        mode: "play",
        dt_ms: 16,
        seat: 0,
        state_hash: "0123456789abcdef",
    }
    too_many = List.repeat(sample, RunGraph.max_run_frames + 1)
    RunGraph.max_run_frames == 256
        and match RunGraph.plan_run_frames("run-1", []) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        and match RunGraph.plan_run_frames("run-1", [sample]) {
            Ok(json) => Str.contains(json, "id.run-frame/v1:run-1:1")
            Err(_) => Bool.False
        }
        and RunGraph.plan_run_frames("run-1", too_many) == Err(TooManyOperations)
}
