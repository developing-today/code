# ABI.md drift audit (2026-12-26T19:04:58Z, base 5d780b97e6da): pure Roc package
# consumer tests (`graph.Graph`, `graph.RunGraph`, `graph.Backup`); zero host
# FFI exports or Roc platform bindings. No drift against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# or `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).

import graph.Graph
import graph.RunGraph
import graph.Backup

Consumer := {}.{}

Row := { score : U8 }.{}

decode : List(U8) -> Try(Row, [InvalidRow])
decode = |bytes| match bytes {
    [value] => Ok({ score: value })
    _ => Err(InvalidRow)
}

query : Graph.GraphQuery(Row)
query = Graph.query([7, 21, 29], decode)

is_invalid : Try(Graph.GraphDelta(Row), [InvalidRow]) -> Bool
is_invalid = |result| match result {
    Err(InvalidRow) => Bool.True
    _ => Bool.False
}

expect {
    matches = match Graph.decode_delta(query, RowAdded([42])) {
        Ok(Added(row)) => row.score == 42
        _ => Bool.False
    }
    matches and query.descriptor_bytes == [7, 21, 29]
}

expect {
    is_invalid(Graph.decode_delta(query, RowAdded([]))) and
        is_invalid(Graph.decode_delta(query, RowAdded([4, 2])))
}

expect {
    is_removal = match Graph.decode_delta(query, RowRemoved("row-42")) {
        Ok(Removed(id)) => id == "row-42"
        _ => Bool.False
    }
    is_reset = match Graph.decode_delta(query, Reset) {
        Ok(ResetRequired) => Bool.True
        _ => Bool.False
    }
    is_removal and is_reset
}

expect match Graph.decode_batch(query, [RowAdded([5]), RowRemoved("row-5")]) {
    Ok(BatchDeltas([Added(row), Removed(id)])) => row.score == 5 and id == "row-5"
    _ => Bool.False
}

expect match Graph.decode_batch(query, [RowAdded([5]), RowAdded([])]) {
    Err(InvalidRow) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_batch(query, [RowAdded([]), Reset, RowAdded([5])]) {
    Ok(BatchResetRequired) => Bool.True
    _ => Bool.False
}

# Shape oracle: only lower-case 32-byte descriptor identifiers are eligible.
expect {
    Graph.is_descriptor_id("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") and
        !Graph.is_descriptor_id("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") and
        !Graph.is_descriptor_id("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaA") and
        !Graph.is_descriptor_id("id://content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
}

# Wire oracle: ordered typed operations. Quoted text stays inside its field.
expect {
    proposed = Graph.plan([
        Link("a", "cites", "b", "title \"quoted\"\nend", Bool.True),
        TextProperty("a", "topic", "α\\β"),
        IntProperty("a", "n", -3),
        BoolProperty("b", "visible", Bool.False),
    ])
    match proposed {
        Ok(json) => json == "{\"operations\":[{\"op\":\"link\",\"from\":\"a\",\"relation\":\"cites\",\"to\":\"b\",\"note\":\"title \\\"quoted\\\"\\nend\",\"undirected\":true},{\"op\":\"property\",\"subject\":\"a\",\"key\":\"topic\",\"value\":\"α\\\\β\"},{\"op\":\"property\",\"subject\":\"a\",\"key\":\"n\",\"value\":-3},{\"op\":\"property\",\"subject\":\"b\",\"key\":\"visible\",\"value\":false}]}"
        Err(_) => Bool.False
    }
}

# A request beyond the host limit must never become a truncated batch.
expect match Graph.plan(List.repeat(BoolProperty("a", "visible", Bool.True), 1025)) {
    Err(TooManyOperations) => Bool.True
    _ => Bool.False
}

# Oracle: a text proposal preserves newlines and quotes inside string fields.
expect {
    proposed = Graph.plan([Document("note", "a\n\"b")])
    match proposed {
        Ok(json) => json == "{\"operations\":[{\"op\":\"document\",\"format\":\"text\",\"label\":\"note\",\"text\":\"a\\n\\\"b\"}]}"
        Err(_) => Bool.False
    }
}

expect match Graph.decode_page(query, 5, { prior: 5, through: 12, frames: [RowAdded([7]), RowRemoved("row-4")] }) {
    Ok(PageDeltas(page)) => match page.deltas {
        [Added(row), Removed(id)] => row.score == 7 and id == "row-4" and page.next == 12
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    checkpoint = match Graph.decode_page(query, 12, { prior: 12, through: 18, frames: [] }) {
        Ok(PageDeltas(page)) => page.next == 18 and List.len(page.deltas) == 0
        _ => Bool.False
    }
    heartbeat = match Graph.decode_page(query, 18, { prior: 18, through: 18, frames: [] }) {
        Ok(PageDeltas(page)) => page.next == 18 and List.len(page.deltas) == 0
        _ => Bool.False
    }
    checkpoint and heartbeat
}

expect {
    gap = match Graph.decode_page(query, 5, { prior: 6, through: 8, frames: [] }) {
        Err(CursorMismatch) => Bool.True
        _ => Bool.False
    }
    reverse = match Graph.decode_page(query, 5, { prior: 5, through: 4, frames: [] }) {
        Err(InvertedPage) => Bool.True
        _ => Bool.False
    }
    stalled = match Graph.decode_page(query, 5, { prior: 5, through: 5, frames: [RowAdded([7])] }) {
        Err(StalledPage) => Bool.True
        _ => Bool.False
    }
    oversized = match Graph.decode_page(query, 5, { prior: 5, through: 7, frames: List.repeat(RowRemoved("row-4"), 257) }) {
        Err(TooManyFrames) => Bool.True
        _ => Bool.False
    }
    gap and reverse and stalled and oversized
}

expect {
    reset = match Graph.decode_page(query, 5, { prior: 5, through: 8, frames: [RowAdded([7]), Reset] }) {
        Ok(PageResetRequired) => Bool.True
        _ => Bool.False
    }
    refused = match Graph.decode_page(query, 5, { prior: 5, through: 8, frames: [RowAdded([7]), RowAdded([])] }) {
        Err(InvalidRow) => Bool.True
        _ => Bool.False
    }
    reset and refused
}


expect {
    ops = [Document("α", "quote: \"\n"), BoolProperty("node", "visible", Bool.True)]
    match Graph.plan(ops) {
        Err(_) => Bool.False
        Ok(json) => {
            size = List.len(Str.to_utf8(json))
            Graph.plan_with_budget(ops, size) == Ok(json) and
                Graph.plan_with_budget(ops, size - 1) == Err(RequestTooLarge)
        }
    }
}

expect {
    empty = "{\"operations\":[]}"
    size = List.len(Str.to_utf8(empty))
    Graph.plan_with_budget([], size) == Ok(empty) and
        Graph.plan_with_budget([], size - 1) == Err(RequestTooLarge) and
        Graph.plan_with_budget([Document("long", "more than six bytes")], size + 6) == Err(RequestTooLarge)
}

expect Graph.plan_with_budget(List.repeat(BoolProperty("a", "visible", Bool.True), 1025), 0) == Err(TooManyOperations)

first_page : Graph.GraphPage
first_page = { prior: 5, through: 8, frames: [RowAdded([7])] }

expect match Graph.decode_pages(query, 5, [
    first_page,
    { prior: 8, through: 10, frames: [] },
    { prior: 10, through: 12, frames: [RowRemoved("row-4"), RowAdded([9])] },
]) {
    Ok(PageDeltas(result)) => match result.deltas {
        [Added(first), Removed(id), Added(last)] =>
            result.next == 12 and first.score == 7 and id == "row-4" and last.score == 9
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Graph.decode_pages(query, 5, [
    first_page, { prior: 5, through: 10, frames: [RowRemoved("row-4")] },
]) {
    Err(CursorMismatch) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages(query, 5, [
    first_page, { prior: 8, through: 10, frames: [RowAdded([])] },
]) {
    Err(InvalidRow) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages(query, 5, [
    first_page, { prior: 8, through: 10, frames: [Reset] },
    { prior: 10, through: 12, frames: [RowAdded([9])] },
]) {
    Ok(PageResetRequired) => Bool.True
    _ => Bool.False
}

same_page : Graph.GraphPage
same_page = { prior: 5, through: 5, frames: [] }

expect {
    empty = match Graph.decode_pages(query, 5, []) {
        Ok(PageDeltas(result)) => result.next == 5 and List.len(result.deltas) == 0
        _ => Bool.False
    }
    bounded = match Graph.decode_pages(query, 5, List.repeat(same_page, 16)) {
        Ok(PageDeltas(result)) => result.next == 5 and List.len(result.deltas) == 0
        _ => Bool.False
    }
    empty and bounded
}

expect match Graph.decode_pages(query, 5, List.repeat(same_page, 17)) {
    Err(TooManyPages) => Bool.True
    _ => Bool.False
}

budget_pages : List(Graph.GraphPage)
budget_pages = [
    first_page,
    { prior: 8, through: 9, frames: [] },
    { prior: 9, through: 11, frames: [RowRemoved("x"), RowAdded([8])] },
]

expect match Graph.decode_pages_with_budget(query, 5, budget_pages, 3) {
    Ok(PageDeltas(result)) => result.next == 11 and List.len(result.deltas) == 3
    _ => Bool.False
}

expect match Graph.decode_pages_with_budget(query, 5, budget_pages, 2) {
    Err(FrameBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_budget(query, 5, [{ prior: 5, through: 8, frames: [] }], 0) {
    Ok(PageDeltas(result)) => result.next == 8 and List.len(result.deltas) == 0
    _ => Bool.False
}

expect match Graph.decode_pages_with_budget(query, 5, [{ prior: 5, through: 8, frames: [RowAdded([])] }], 0) {
    Err(FrameBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect {
    reset_page : Graph.GraphPage
    reset_page = { prior: 5, through: 8, frames: [Reset] }
    reset_refused = match Graph.decode_pages_with_budget(query, 5, [reset_page], 0) {
        Err(FrameBudgetExceeded) => Bool.True
        _ => Bool.False
    }
    reset_observed = match Graph.decode_pages_with_budget(query, 5, [reset_page], 1) {
        Ok(PageResetRequired) => Bool.True
        _ => Bool.False
    }
    reset_refused and reset_observed
}

payload_pages : List(Graph.GraphPage)
payload_pages = [
    first_page,
    { prior: 8, through: 11, frames: [RowRemoved("é")] },
]

expect match Graph.decode_pages_with_limits(query, 5, payload_pages, { frames: 2, payload_bytes: 3 }) {
    Ok(PageDeltas(result)) => result.next == 11 and List.len(result.deltas) == 2
    _ => Bool.False
}

expect match Graph.decode_pages_with_limits(query, 5, payload_pages, { frames: 2, payload_bytes: 2 }) {
    Err(PayloadBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_limits(query, 5, [{ prior: 5, through: 6, frames: [RowAdded([7, 8])] }], { frames: 1, payload_bytes: 1 }) {
    Err(PayloadBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_limits(query, 5, [{ prior: 5, through: 6, frames: [] }, { prior: 6, through: 7, frames: [Reset] }], { frames: 1, payload_bytes: 0 }) {
    Ok(PageResetRequired) => Bool.True
    _ => Bool.False
}

expect {
    too_many = { prior: 5, through: 6, frames: List.repeat(RowRemoved(""), 257) }
    match Graph.decode_pages_with_limits(query, 5, [too_many], { frames: 300, payload_bytes: 0 }) {
        Err(TooManyFrames) => Bool.True
        _ => Bool.False
    }
}

expect match Graph.decode_pages_with_page_limit(query, 5, [], { pages: 0, frames: 0, payload_bytes: 0 }) {
    Ok(PageDeltas(result)) => result.next == 5 and List.is_empty(result.deltas)
    _ => Bool.False
}

expect {
    page : Graph.GraphPage
    page = { prior: 5, through: 7, frames: [] }
    accepted = match Graph.decode_pages_with_page_limit(query, 5, [page], { pages: 1, frames: 0, payload_bytes: 0 }) {
        Ok(PageDeltas(result)) => result.next == 7 and List.is_empty(result.deltas)
        _ => Bool.False
    }
    refused = match Graph.decode_pages_with_page_limit(query, 5, [page], { pages: 0, frames: 0, payload_bytes: 0 }) {
        Err(TooManyPages) => Bool.True
        _ => Bool.False
    }
    accepted and refused
}

expect match Graph.decode_pages_with_page_limit(query, 5, [
    { prior: 5, through: 7, frames: [RowAdded([])] },
    { prior: 7, through: 8, frames: [] },
], { pages: 1, frames: 0, payload_bytes: 0 }) {
    Err(TooManyPages) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_page_limit(query, 5, List.repeat(same_page, 17),
    { pages: 18, frames: 0, payload_bytes: 0 }) {
    Err(TooManyPages) => Bool.True
    _ => Bool.False
}

expect {
    ops = [Document("notes", "é"), BoolProperty("notes", "visible", Bool.True)]
    match Graph.plan(ops) {
        Err(_) => Bool.False
        Ok(json) => {
            bytes = List.len(Str.to_utf8(json))
            Graph.plan_with_limits(ops, { operations: 2, bytes }) == Ok(json) and
                Graph.plan_with_limits(ops, { operations: 2, bytes: bytes - 1 }) == Err(RequestTooLarge)
        }
    }
}

expect Graph.plan_with_limits([], { operations: 0, bytes: 64 }) == Graph.plan([])
expect Graph.plan_with_limits([Document("one", "value")], { operations: 0, bytes: 1024 }) == Err(TooManyOperations)
expect Graph.plan_with_limits([Document("one", "value"), Document("two", "value")], { operations: 1, bytes: 0 }) == Err(TooManyOperations)
expect Graph.plan_with_limits(List.repeat(BoolProperty("a", "visible", Bool.True), 1025), { operations: 1025, bytes: 0 }) == Err(TooManyOperations)

## These purely synthetic rows must never reach their decoder.
never_decode : Graph.GraphQuery(Row)
never_decode = Graph.query([], |_| crash "over-budget Graph batch invoked its row decoder")

too_wide_batch : List(Graph.GraphPage)
too_wide_batch = [
    { prior: 5, through: 6, frames: [Graph.GraphFrame.RowAdded([42])] },
    { prior: 6, through: 7, frames: [Graph.GraphFrame.RowRemoved("é")] },
]

expect match Graph.decode_pages_with_page_limit(never_decode, 5, too_wide_batch,
        { pages: 1, frames: 2, payload_bytes: 3 }) {
    Err(TooManyPages) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_page_limit(never_decode, 5, too_wide_batch,
        { pages: 2, frames: 1, payload_bytes: 3 }) {
    Err(FrameBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_pages_with_page_limit(never_decode, 5, too_wide_batch,
        { pages: 2, frames: 2, payload_bytes: 2 }) {
    Err(PayloadBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect {
    page : Graph.GraphPage
    page = { prior: 3, through: 5, frames: [Graph.GraphFrame.RowAdded([42])] }
    match Graph.decode_to_expected_cursor(query, 3, 6, [page], { pages: 2, frames: 1, payload_bytes: 1 }) {
        Err(UnexpectedFinalCursor) => Bool.True
        _ => Bool.False
    }
}

expect match Graph.decode_to_expected_cursor(query, 3, 6, [
    { prior: 3, through: 5, frames: [Graph.GraphFrame.RowAdded([42])] },
    { prior: 5, through: 6, frames: [] },
], { pages: 2, frames: 1, payload_bytes: 1 }) {
    Ok(PageDeltas(result)) => result.next == 6 and List.len(result.deltas) == 1
    _ => Bool.False
}

expect match Graph.decode_to_expected_cursor(never_decode, 3, 6, [
    { prior: 3, through: 5, frames: [Graph.GraphFrame.Reset] },
], { pages: 1, frames: 1, payload_bytes: 0 }) {
    Ok(PageResetRequired) => Bool.True
    _ => Bool.False
}

expect match Graph.decode_batch_with_limits(query, [RowAdded([7]), RowRemoved("é")], { frames: 2, payload_bytes: 3 }) {
    Ok(BatchDeltas([Added(row), Removed(id)])) => row.score == 7 and id == "é"
    _ => Bool.False
}
expect match Graph.decode_batch_with_limits(query, [RowAdded([7]), RowRemoved("é")], { frames: 2, payload_bytes: 2 }) {
    Err(PayloadBudgetExceeded) => Bool.True
    _ => Bool.False
}
expect match Graph.decode_batch_with_limits(query, [RowAdded([]), Reset], { frames: 1, payload_bytes: 0 }) {
    Err(FrameBudgetExceeded) => Bool.True
    _ => Bool.False
}
expect match Graph.decode_batch_with_limits(query, [RowAdded([]), Reset], { frames: 2, payload_bytes: 0 }) {
    Ok(BatchResetRequired) => Bool.True
    _ => Bool.False
}
expect match Graph.decode_batch_with_limits(query, [RowAdded([1, 2])], { frames: 1, payload_bytes: 1 }) {
    Err(PayloadBudgetExceeded) => Bool.True
    _ => Bool.False
}

expect {
    ## Eight visible additions and removals collected across sixteen cursor
    ## intervals. Alternating filtered intervals consume a page but no bytes.
    pages = List.map_with_index(List.repeat(0.U64, 16), |_, i| {
        prior = 10 + i * 3
        frames = if i % 2 == 0 { [Graph.GraphFrame.RowAdded([7]), Graph.GraphFrame.RowRemoved("é")] } else { [] }
        { prior, through: prior + 3, frames }
    })
    accepted = match Graph.decode_to_expected_cursor(query, 10, 58, pages,
            { pages: 16, frames: 16, payload_bytes: 24 }) {
        Ok(PageDeltas(result)) => {
            visible = List.map(result.deltas, |delta| match delta {
                Added(row) => row.score.to_str()
                Removed(id) => id
                ResetRequired => "unexpected reset"
            })
            expected = List.fold(List.repeat(["7", "é"], 8), [], |all, pair| List.concat(all, pair))
            result.next == 58 and visible == expected
        }
        _ => Bool.False
    }
    narrow = match Graph.decode_pages_with_page_limit(never_decode, 10, pages,
            { pages: 16, frames: 16, payload_bytes: 23 }) {
        Err(PayloadBudgetExceeded) => Bool.True
        _ => Bool.False
    }
    accepted and narrow
}

# Oracle: RunGraph builds id.run/v1 plans, excludes pool/super-backroom-pool while keeping
# pool-chemistry eligible, and refuses next_tick_assisted or invalid provenance claims.
expect RunGraph.is_leaderboard_excluded("pool") and
    RunGraph.is_leaderboard_excluded("super-backroom-pool") and
    !RunGraph.is_leaderboard_excluded("pool-chemistry")

expect match RunGraph.plan_run_header({
    run_id: "run-1",
    app_id: "driftline",
    build_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    seed: 42,
    cohort: "mode=standard",
    offline: Bool.False,
    started_at: 1734500000000,
}) {
    Ok(plan_json) => Str.contains(plan_json, "id.run/v1") and Str.contains(plan_json, "\"driftline\"")
    Err(_) => Bool.False
}

expect match RunGraph.plan_run_frames("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", [
    { seq: 1, kind: "tick", mode: "play", dt_ms: 40, seat: 1, state_hash: "0123456789abcdef" },
]) {
    Ok(plan_json) => Str.contains(plan_json, "id.run-frame/v1") and Str.contains(plan_json, "\"frame_mode_1\"")
    Err(_) => Bool.False
}

expect match (
    RunGraph.plan_leaderboard_entry({
        app_id: "pool", run_id: "r1", player_id: "p1", cohort: "default",
        score: 100, metric: "points", provenance: "audited", next_tick_assisted: Bool.False,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "super-backroom-pool", run_id: "r1", player_id: "p1", cohort: "default",
        score: 100, metric: "points", provenance: "audited", next_tick_assisted: Bool.False,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "driftline", run_id: "r1", player_id: "p1", cohort: "default",
        score: 100, metric: "points", provenance: "audited", next_tick_assisted: Bool.True,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "driftline", run_id: "r1", player_id: "p1", cohort: "default",
        score: 100, metric: "points", provenance: "bogus", next_tick_assisted: Bool.False,
    }),
    RunGraph.plan_leaderboard_entry({
        app_id: "pool-chemistry", run_id: "r2", player_id: "p1", cohort: "default",
        score: 95, metric: "accuracy", provenance: "verified", next_tick_assisted: Bool.False,
    }),
) {
    (Err(LeaderboardExcluded), Err(LeaderboardExcluded), Err(AssistedRun), Err(InvalidProvenance), Ok(ok_json)) =>
        Str.contains(ok_json, "id.leaderboard/v1") and Str.contains(ok_json, "pool-chemistry")
    _ => Bool.False
}

prng_next : U64 -> U64
prng_next = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# Oracle (PBT): 100 seeded iterations verify RunGraph leaderboard gating, header/frame planning,
# and bounded frame capacity enforcement against the reference specification.
run_graph_pbt_loop : U64, U64 -> Bool
run_graph_pbt_loop = |rng, remaining| {
    if remaining == 0 {
        Bool.True
    } else {
        next = prng_next(rng)
        app_id = match next % 4 {
            0 => "pool"
            1 => "super-backroom-pool"
            2 => "pool-chemistry"
            _ => "driftline"
        }
        provenance = match (next / 4) % 5 {
            0 => "audited"
            1 => "verified"
            2 => "self_reported"
            3 => "offline"
            _ => "bogus"
        }
        assisted = (next / 20) % 2 == 1
        claim = {
            app_id,
            run_id: "run-${U64.to_str(remaining)}",
            player_id: "player-${U64.to_str(next % 99)}",
            cohort: "default",
            score: next % 10000,
            metric: "points",
            provenance,
            next_tick_assisted: assisted,
        }
        claim_ok = match RunGraph.plan_leaderboard_entry(claim) {
            Err(LeaderboardExcluded) => app_id == "pool" or app_id == "super-backroom-pool"
            Err(AssistedRun) => app_id != "pool" and app_id != "super-backroom-pool" and assisted
            Err(InvalidProvenance) => app_id != "pool" and app_id != "super-backroom-pool" and !assisted and provenance == "bogus"
            Ok(json) => app_id != "pool" and app_id != "super-backroom-pool" and !assisted and provenance != "bogus" and
                Str.contains(json, "id.leaderboard/v1") and Str.contains(json, app_id)
            _ => Bool.False
        }
        header_ok = match RunGraph.plan_run_header({
            run_id: "run-${U64.to_str(remaining)}",
            app_id,
            build_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            seed: next % 65536,
            cohort: "mode=standard",
            offline: assisted,
            started_at: 1734500000000 + remaining,
        }) {
            Ok(json) => Str.contains(json, "id.run/v1") and Str.contains(json, app_id)
            Err(_) => Bool.False
        }
        frame_count = (next % 6) + 1
        frames = List.repeat({ seq: remaining, kind: "tick", mode: "play", dt_ms: 40, seat: 1, state_hash: "0123456789abcdef" }, frame_count)
        frames_ok = match RunGraph.plan_run_frames("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", frames) {
            Ok(json) => Str.contains(json, "id.run-frame/v1")
            Err(_) => Bool.False
        }
        if claim_ok and header_ok and frames_ok {
            run_graph_pbt_loop(next, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect run_graph_pbt_loop(987654321, 100)
expect RunGraph.plan_run_frames("content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    List.repeat({ seq: 1, kind: "tick", mode: "play", dt_ms: 40, seat: 1, state_hash: "0123456789abcdef" }, 257)) == Err(TooManyOperations)

# Keep the bounded catch-up example in README.md executable.
expect {
    pages = [{ prior: 10, through: 14, frames: [] }]
    limits = { pages: 1, frames: 0, payload_bytes: 0 }
    match (
        Graph.decode_to_expected_cursor(query, 10, 14, pages, limits),
        Graph.decode_to_expected_cursor(query, 10, 15, pages, limits),
    ) {
        (Ok(PageDeltas(result)), Err(UnexpectedFinalCursor)) => result.next == 14 and List.is_empty(result.deltas)
        _ => Bool.False
    }
}

# Oracle: pure budget and reset inspection helpers match decode_batch_with_limits accounting.
expect {
    frames = [RowAdded([1, 2, 3]), RowRemoved("é"), Reset]
    Graph.frame_payload_bytes(RowAdded([1, 2, 3])) == 3 and
        Graph.frame_payload_bytes(RowRemoved("é")) == 2 and
        Graph.frame_payload_bytes(Reset) == 0 and
        Graph.batch_payload_bytes(frames) == 5 and
        Graph.batch_has_reset(frames) and
        !Graph.batch_has_reset([RowAdded([1]), RowRemoved("ok")])
}

expect {
    pages = [
        { prior: 0, through: 2, frames: [RowAdded([1]), RowRemoved("a")] },
        { prior: 2, through: 3, frames: [] },
        { prior: 3, through: 5, frames: [Reset] },
    ]
    Graph.pages_frame_count(pages) == 3 and Graph.pages_frame_count([]) == 0
}

expect {
    text = Graph.workspace_proposal({ app_id: "demo", snapshot: "demo 1", persistence_hint: "auto_saved", rev: 3, pinned: Bool.False, presets: [{ name: "a", command: "run a" }] })
    Str.contains(text, "id.workspace/v1:demo:active")
        and Str.contains(text, "id.workspace/v1:demo:preset:a")
        and Str.contains(text, "has_preset")
        and Str.contains(text, "auto_saved")
}

expect {
    many = List.map(List.repeat("p", 40), |name| { name, command: "x" })
    Graph.workspace_proposal({ app_id: "demo", snapshot: "", persistence_hint: "ephemeral", rev: 0, pinned: Bool.False, presets: many }) == "{\"operations\":[]}"
}

## Backup entries measure UTF-8 bytes, and the manifest carries its digest,
## which changes with the backup id and with each entry.
expect {
    a = Backup.artifact("instances/demo/workspace.json", "application/json", "{\"é\":1}")
    one = Backup.manifest_json("demo", "demo-rev-1", [a])
    two = Backup.manifest_json("demo", "demo-rev-2", [a])
    d1 = Backup.digest("demo-rev-1", ["demo"], [a])
    d2 = Backup.digest("demo-rev-1", ["demo"], [{ ..a, length: 9 }])
    a.length == 8 and a.kind == "instance_artifact" and Str.count_utf8_bytes(a.blake3) == 64
        and Str.starts_with(one, "{\"schema\":\"id.backup/v2\",\"node_id\":\"local-node\",\"backup_id\":\"demo-rev-1\",\"created_at_ms\":0,\"stores\":[],\"worlds\":[],\"instances\":[\"demo\"],\"entries\":[{\"name\":\"instances/demo/workspace.json\"")
        and Str.ends_with(one, "\"manifest_digest\":\"${d1}\"}")
        and one != two and d1 != d2
}
