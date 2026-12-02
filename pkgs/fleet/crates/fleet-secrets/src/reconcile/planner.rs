//! Inert placeholder owned by REC step 3 (see the step plan in
//! `planning/plans/fleet-reconciliation-9159.md`). Step 1 (#18363)
//! creates this module so every later slice fills exactly its own
//! file and test; nothing here is wired to any entry point, provider,
//! or production path.

/// The implementation step that owns this module.
pub const OWNED_BY_STEP: u8 = 3;
