//! Capability framework world memory budget boundary and dynamic limit tightening tests
//! for `id-caps` (Refs #4403, #3447).

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, journal_entry_charge,
};

#[test]
fn zero_limit_budget_refuses_nonzero_charges_and_tracks_cumulative_refusals() -> Result<(), String>
{
    if MAX_WORLD_MODULE_BYTES == 0
        || DEFAULT_WORLD_TOTAL_MEMORY_BYTES < WORLD_MEMORY_BASE_BYTES
        || JOURNAL_ENTRY_OVERHEAD_BYTES == 0
    {
        return Err("world memory limit constants are invalid".to_owned());
    }

    let mut budget = WorldMemoryBudget::new(0);
    if !budget.is_at_limit() || budget.remaining_bytes() != 0 || budget.charged_bytes() != 0 {
        return Err("zero-limit budget initial state mismatch".to_owned());
    }

    budget
        .try_charge(0)
        .map_err(|err| format!("zero-byte charge on zero-limit budget failed: {err:?}"))?;

    for (expected_count, req) in [(1_u64, 64_u64), (2_u64, 128_u64)] {
        match budget.try_charge(req) {
            Err(refusal) if refusal.deficit_bytes() == req => {}
            other => {
                return Err(format!(
                    "expected deficit_bytes={req}, got {other:?}"
                ));
            }
        }
        if budget.refusal_count() != expected_count || !budget.has_refusals() {
            return Err(format!(
                "expected refusal_count={expected_count}, got {}",
                budget.refusal_count()
            ));
        }
    }

    if budget.charged_bytes() != 0 || budget.high_water_bytes() != 0 {
        return Err("refused charges mutated charged or high_water bytes".to_owned());
    }

    // Expanding the limit allows charging a journal entry while keeping refusal history.
    let entry_cost = journal_entry_charge(32);
    budget.set_limit_bytes(entry_cost.saturating_add(64));
    budget
        .try_charge(entry_cost)
        .map_err(|err| format!("charge after limit expansion failed: {err:?}"))?;
    if budget.charged_bytes() != entry_cost
        || budget.remaining_bytes() != 64
        || budget.refusal_count() != 2
    {
        return Err("post-expansion budget accounting mismatch".to_owned());
    }
    Ok(())
}

#[test]
fn dynamic_limit_tightening_below_charged_bytes_blocks_growth_until_released() -> Result<(), String>
{
    let mut budget = WorldMemoryBudget::new(1_000);
    budget
        .try_charge(800)
        .map_err(|err| format!("initial 800B charge failed: {err:?}"))?;
    if budget.utilization_bps() != 8_000 || budget.high_water_bytes() != 800 {
        return Err("unexpected utilization/high-water after 800B charge".to_owned());
    }

    // Tightening the ceiling below current usage puts the budget at limit immediately.
    budget.set_limit_bytes(500);
    if !budget.is_at_limit() || budget.remaining_bytes() != 0 || budget.charged_bytes() != 800 {
        return Err("tightened budget did not report at-limit with preserved charged_bytes".to_owned());
    }

    match budget.try_charge(1) {
        Err(_) => {}
        Ok(()) => return Err("charge succeeded while over tightened limit".to_owned()),
    }
    if budget.charged_bytes() != 800 || budget.refusal_count() != 1 {
        return Err("over-tightened refusal corrupted charged_bytes or refusal_count".to_owned());
    }

    // Releasing below the new 500B ceiling restores headroom while preserving 800B high-water.
    budget.release(400);
    if budget.charged_bytes() != 400
        || budget.remaining_bytes() != 100
        || budget.high_water_bytes() != 800
    {
        return Err("release after tightening did not restore headroom cleanly".to_owned());
    }

    budget
        .try_charge(100)
        .map_err(|err| format!("filling restored 100B headroom failed: {err:?}"))?;
    if !budget.is_at_limit() || budget.charged_bytes() != 500 || budget.remaining_bytes() != 0 {
        return Err("final tightened-ceiling state mismatch".to_owned());
    }
    Ok(())
}
