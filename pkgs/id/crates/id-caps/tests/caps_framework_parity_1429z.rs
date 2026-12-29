//! WorldMemoryBudget accounting, high-water/utilization tracking, refusal
//! deficit reporting, and limit-constant contract tests for `id-caps`
//! (Refs #4403, Refs #3447).

use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES, WorldMemoryBudget, journal_entry_charge,
};

#[test]
fn memory_budget_charge_release_high_water_and_refusal_deficit() -> Result<(), String> {
    if MAX_WORLD_MODULE_BYTES == 0
        || DEFAULT_WORLD_TOTAL_MEMORY_BYTES < WORLD_MEMORY_BASE_BYTES
        || JOURNAL_ENTRY_OVERHEAD_BYTES == 0
    {
        return Err("world memory limit constants are non-positive or inverted".to_owned());
    }

    let charge_0 = journal_entry_charge(0);
    let charge_100 = journal_entry_charge(100);
    if charge_0 != JOURNAL_ENTRY_OVERHEAD_BYTES || charge_100 != JOURNAL_ENTRY_OVERHEAD_BYTES + 100
    {
        return Err(format!(
            "unexpected journal_entry_charge values: 0->{charge_0}, 100->{charge_100}"
        ));
    }

    let mut budget = WorldMemoryBudget::new(1_000);
    if budget.limit_bytes() != 1_000
        || budget.charged_bytes() != 0
        || budget.remaining_bytes() != 1_000
        || budget.is_at_limit()
        || budget.has_refusals()
        || budget.utilization_bps() != 0
    {
        return Err("fresh WorldMemoryBudget state mismatch".to_owned());
    }

    budget
        .try_charge(600)
        .map_err(|e| format!("charge 600 failed: {e:?}"))?;
    if budget.charged_bytes() != 600
        || budget.high_water_bytes() != 600
        || budget.remaining_bytes() != 400
        || budget.utilization_bps() != 6_000
        || budget.high_water_bps() != 6_000
    {
        return Err("WorldMemoryBudget metrics after 600 B charge mismatch".to_owned());
    }

    // Over-budget charge must refuse without mutating charged_bytes and record deficit.
    match budget.try_charge(500) {
        Err(refusal) => {
            if refusal.deficit_bytes() != 100 {
                return Err(format!(
                    "expected deficit_bytes=100, got {}",
                    refusal.deficit_bytes()
                ));
            }
        }
        Ok(()) => return Err("over-budget charge of 500 B was erroneously accepted".to_owned()),
    }
    if budget.charged_bytes() != 600 || !budget.has_refusals() || budget.refusal_count() != 1 {
        return Err(
            "refused charge mutated charged_bytes or failed to increment refusal_count".to_owned(),
        );
    }

    // Fill to exact limit, then release and verify high_water persists.
    budget
        .try_charge(400)
        .map_err(|e| format!("exact-limit charge 400 failed: {e:?}"))?;
    if !budget.is_at_limit() || budget.remaining_bytes() != 0 || budget.utilization_bps() != 10_000
    {
        return Err("exact-limit budget state mismatch".to_owned());
    }

    budget.release(700);
    if budget.charged_bytes() != 300
        || budget.high_water_bytes() != 1_000
        || budget.high_water_bps() != 10_000
        || budget.utilization_bps() != 3_000
    {
        return Err("post-release charged/high_water invariant mismatch".to_owned());
    }

    // Saturating release beyond charged_bytes floors cleanly at 0.
    budget.release(9_999);
    if budget.charged_bytes() != 0 || budget.remaining_bytes() != 1_000 {
        return Err("saturating release did not floor charged_bytes at 0".to_owned());
    }

    budget.set_limit_bytes(2_000);
    if budget.limit_bytes() != 2_000 || budget.remaining_bytes() != 2_000 {
        return Err("set_limit_bytes did not update limit/remaining".to_owned());
    }
    Ok(())
}
