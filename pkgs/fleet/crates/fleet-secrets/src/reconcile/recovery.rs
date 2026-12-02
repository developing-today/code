//! Inert placeholder owned by reconciliation step 10
//! (REC-07b backup/replay/isolated restore acceptance corpus; plan: `planning/plans/fleet-reconciliation-9159.md`).
//!
//! Step 1 (REC-01a) created this scaffolding so every later step
//! has exactly one owned file to fill. It contains no behaviour
//! yet: the owning step writes its named failing test first, then
//! implements against the ports in the contract module. Do not add
//! behaviour here from any other step.

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 10;
