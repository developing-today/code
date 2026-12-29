## Pure deterministic sync log and tombstone compaction planner portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Evaluates absolute tombstone count and integer basis-point ratio (`0..10_000`) to trigger predictable compaction passes.
CompactionPlan := {}.{
    State : {
        live_entries : U64,
        tombstone_entries : U64,
        min_tombstones : U64,
        ratio_bps_threshold : U64,
    }

    ## Create a compaction planner with `min_tombstones > 0` and `ratio_bps_threshold <= 10_000`.
    init : U64, U64 -> Try(State, [InvalidPolicy])
    init = |min_tombstones, ratio_bps_threshold| {
        if min_tombstones == 0 or ratio_bps_threshold > 10_000 {
            Err(InvalidPolicy)
        } else {
            Ok({
                live_entries: 0,
                tombstone_entries: 0,
                min_tombstones: min_tombstones,
                ratio_bps_threshold: ratio_bps_threshold,
            })
        }
    }

    ## Update observed live and tombstone entry counts while preserving policy thresholds.
    with_counts : State, U64, U64 -> State
    with_counts = |state, live_entries, tombstone_entries| {
        {
            live_entries: live_entries,
            tombstone_entries: tombstone_entries,
            min_tombstones: state.min_tombstones,
            ratio_bps_threshold: state.ratio_bps_threshold,
        }
    }

    ## Total entries currently stored in the log (live + tombstones).
    total_entries : State -> U64
    total_entries = |state| state.live_entries + state.tombstone_entries

    ## Fraction of entries that are tombstones in integer basis points (`0..10_000`; `0` when empty).
    tombstone_ratio_bps : State -> U64
    tombstone_ratio_bps = |state| {
        total = total_entries(state)
        if total == 0 {
            0
        } else {
            (state.tombstone_entries * 10_000) // total
        }
    }

    ## True when both the minimum tombstone count and basis-point ratio threshold are met.
    should_compact : State -> Bool
    should_compact = |state| {
        state.tombstone_entries >= state.min_tombstones
            and tombstone_ratio_bps(state) >= state.ratio_bps_threshold
    }

    ## Entries that a compaction pass would reclaim (`tombstone_entries` when due, else `0`).
    reclaimable_entries : State -> U64
    reclaimable_entries = |state| {
        if should_compact(state) { state.tombstone_entries } else { 0 }
    }

    ## Resulting entry count after a compaction pass (equals `live_entries` when due, else unchanged).
    post_compaction_entries : State -> U64
    post_compaction_entries = |state| {
        if should_compact(state) { state.live_entries } else { total_entries(state) }
    }
}

expect CompactionPlan.init(0, 2_500) == Err(InvalidPolicy)
expect CompactionPlan.init(10, 10_001) == Err(InvalidPolicy)
expect {
    match CompactionPlan.init(10, 2_500) {
        Ok(p0) => {
            due = CompactionPlan.with_counts(p0, 30, 10)
            below_ratio = CompactionPlan.with_counts(p0, 31, 10)
            below_min = CompactionPlan.with_counts(p0, 5, 9)
            CompactionPlan.total_entries(p0) == 0
                and CompactionPlan.tombstone_ratio_bps(p0) == 0
                and CompactionPlan.should_compact(p0) == Bool.False
                and CompactionPlan.total_entries(due) == 40
                and CompactionPlan.tombstone_ratio_bps(due) == 2_500
                and CompactionPlan.should_compact(due) == Bool.True
                and CompactionPlan.reclaimable_entries(due) == 10
                and CompactionPlan.post_compaction_entries(due) == 30
                and CompactionPlan.should_compact(below_ratio) == Bool.False
                and CompactionPlan.reclaimable_entries(below_ratio) == 0
                and CompactionPlan.post_compaction_entries(below_ratio) == 41
                and CompactionPlan.should_compact(below_min) == Bool.False
        }
        Err(_) => Bool.False
    }
}
