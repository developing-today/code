import graph.Backup
import graph.Graph
import graph.RunGraph

GraphBoundary1629z := {}.{}

Item := { value : U8 }.{}

decode_item : List(U8) -> Try(Item, [InvalidRow])
decode_item = |bytes| match bytes {
    [v] => Ok({ value: v })
    _ => Err(InvalidRow)
}

item_query : Graph.GraphQuery(Item)
item_query = Graph.query([1, 2, 3], decode_item)

# Strict descriptor ID validation (exact 64-hex lowercase BLAKE3 suffix).
expect Graph.is_descriptor_id("content/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
    and !Graph.is_descriptor_id("content/raw-blake3-256.0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef")
    and !Graph.is_descriptor_id("content/raw-blake3-256.short")
    and !Graph.is_descriptor_id("")

# Planning limits: exact operation and byte-budget boundaries.
expect {
    ops = [Graph.Operation.BoolProperty("n1", "pinned", Bool.True)]
    match Graph.plan(ops) {
        Ok(json) => {
            size = List.len(Str.to_utf8(json))
            Graph.plan_with_limits(ops, { operations: 1, bytes: size }) == Ok(json)
                and Graph.plan_with_limits(ops, { operations: 1, bytes: size - 1 }) == Err(RequestTooLarge)
                and Graph.plan_with_limits(ops, { operations: 0, bytes: size }) == Err(TooManyOperations)
        }
        Err(_) => Bool.False
    }
}

# Page cursor continuity, stalled/inverted rejection, and payload byte accounting.
expect {
    ok_page = match Graph.decode_page(item_query, 10, { prior: 10, through: 15, frames: [RowAdded([9]), RowRemoved("k")] }) {
        Ok(PageDeltas(p)) => p.next == 15 and List.len(p.deltas) == 2
        _ => Bool.False
    }
    mismatch = match Graph.decode_page(item_query, 10, { prior: 11, through: 15, frames: [] }) {
        Err(CursorMismatch) => Bool.True
        _ => Bool.False
    }
    inverted = match Graph.decode_page(item_query, 10, { prior: 10, through: 9, frames: [] }) {
        Err(InvertedPage) => Bool.True
        _ => Bool.False
    }
    stalled = match Graph.decode_page(item_query, 10, { prior: 10, through: 10, frames: [RowAdded([1])] }) {
        Err(StalledPage) => Bool.True
        _ => Bool.False
    }
    ok_page and mismatch and inverted and stalled
}

expect {
    frames = [Graph.GraphFrame.RowAdded([1, 2]), Graph.GraphFrame.RowRemoved("é"), Graph.GraphFrame.Reset]
    Graph.batch_payload_bytes(frames) == 4
        and Graph.batch_has_reset(frames)
        and Graph.pages_frame_count([{ prior: 0, through: 1, frames }]) == 3
}

# RunGraph leaderboard exclusion and provenance gating.
expect RunGraph.is_leaderboard_excluded("pool")
    and RunGraph.is_leaderboard_excluded("super-backroom-pool")
    and !RunGraph.is_leaderboard_excluded("pool-chemistry")

expect match (
    RunGraph.plan_leaderboard_entry({
        app_id: "pool", run_id: "r1", player_id: "p1", cohort: "c1",
        score: 10, metric: "pts", provenance: "verified", next_tick_assisted: Bool.False,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "driftline", run_id: "r1", player_id: "p1", cohort: "c1",
        score: 10, metric: "pts", provenance: "verified", next_tick_assisted: Bool.True,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "driftline", run_id: "r1", player_id: "p1", cohort: "c1",
        score: 10, metric: "pts", provenance: "invalid", next_tick_assisted: Bool.False,
    }),
) {
    (Err(LeaderboardExcluded), Err(AssistedRun), Err(InvalidProvenance)) => Bool.True
    _ => Bool.False
}

# Backup manifest digest sensitivity to backup_id and entry byte length.
expect {
    entry = Backup.artifact("instances/app/state.json", "application/json", "{\"a\":1}")
    d1 = Backup.digest("bk-1", ["app"], [entry])
    d2 = Backup.digest("bk-2", ["app"], [entry])
    entry.length == 7 and Str.count_utf8_bytes(entry.blake3) == 64 and d1 != d2
}
