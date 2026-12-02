//! Inert placeholder owned by reconciliation step 7
//! (REC-05a mirrored immutable history and one-sided backfill; plan: `planning/plans/fleet-reconciliation-9159.md`).
//!
//! Step 1 (REC-01a) created this scaffolding so every later step
//! has exactly one owned file to fill. It contains no behaviour
//! yet: the owning step writes its named failing test first, then
//! implements against the ports in the contract module. Do not add
//! behaviour here from any other step.

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 7;
