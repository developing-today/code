//! The custom-GUI table, as data.
//!
//! Transcribed from decision record #5853
//! (`doc/2026-11-08_decision_id5853_custom_gui_rendering_overrides.md`):
//! the per-kind interaction state sets of §2.3 — the oracle the
//! state-completeness check runs against. Per #5855 invariant 6
//! ("tables are data"), a change to a kind's state set is a change
//! to this table, never to the lowering code in
//! [`crate::lower_gui`].
//!
//! The state names are the record's (§2.3: default, hover, focus,
//! active, disabled, and error where applicable), aligned with
//! the #5850 §5 state vocabulary the parent design fixes.
//!
//! Across the reconciled 39-element portable vocabulary (`IDEA-0577`):
//! interactive kinds (`button`, `field`, `link`, `tab`, `menu-item`,
//! `preference`, and `embed-slot`) declare explicit multi-state sets in
//! [`STATE_SETS`], while all non-interactive structural, prose, and
//! layout kinds — including the six non-interactive runtime kinds
//! (`code`, `pre`, `divider`, `panel`, `split`, `status-bar`) —
//! intentionally resolve to [`DEFAULT_STATES`] (`&["default"]`).
//!
//! ABI drift audit (`2026-12-26T05:05:17Z`): pure Rust GUI state-set table with no C FFI
//! exports or Roc host shims; verified free of drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

/// The state set of a kind with no interaction states of its own:
/// only the default state exists to cover.
pub const DEFAULT_STATES: &[&str] = &["default"];

/// #5853 §2.3 state sets for interactive kinds in the 39-element vocabulary.
///
/// `field` and `preference` additionally carry `error` (their validation state
/// is part of their interaction contract); `embed-slot` carries focus and
/// disabled lifecycle states; the remaining interactive kinds share the
/// five-state set the record lists.
pub const STATE_SETS: &[(&str, &[&str])] = &[
    (
        "button",
        &["default", "hover", "focus", "active", "disabled"],
    ),
    (
        "field",
        &["default", "hover", "focus", "active", "disabled", "error"],
    ),
    ("link", &["default", "hover", "focus", "active", "disabled"]),
    ("tab", &["default", "hover", "focus", "active", "disabled"]),
    (
        "menu-item",
        &["default", "hover", "focus", "active", "disabled"],
    ),
    (
        "preference",
        &["default", "hover", "focus", "active", "disabled", "error"],
    ),
    ("embed-slot", &["default", "focus", "disabled"]),
];

/// The full interaction state set an override for `kind` must
/// cover (§2.3): the kind's row, or [`DEFAULT_STATES`] for kinds
/// with no interaction states.
#[must_use]
pub fn state_set(kind: &str) -> &'static [&'static str] {
    STATE_SETS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(DEFAULT_STATES, |(_, states)| *states)
}

/// Whether `kind` has an interactive state contract beyond [`DEFAULT_STATES`].
#[must_use]
pub fn is_interactive_kind(kind: &str) -> bool {
    STATE_SETS.iter().any(|(k, _)| *k == kind)
}

/// Required interaction states for `kind` that are absent from `covered`,
/// returned in table order (#5853 §2.3).
#[must_use]
pub fn missing_states(kind: &str, covered: &[&str]) -> Vec<&'static str> {
    state_set(kind)
        .iter()
        .copied()
        .filter(|required| !covered.contains(required))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn state_sets_are_unique_and_include_default() {
        let mut seen_kinds = std::collections::BTreeSet::new();
        for (kind, states) in STATE_SETS {
            assert!(
                seen_kinds.insert(*kind),
                "duplicate interactive kind {kind}"
            );
            assert!(
                states.contains(&"default"),
                "interactive kind {kind} must include default state"
            );
            let mut seen_states = std::collections::BTreeSet::new();
            for state in *states {
                assert!(
                    seen_states.insert(*state),
                    "duplicate state {state} in {kind}"
                );
            }
            assert!(is_interactive_kind(kind));
        }
        assert!(!is_interactive_kind("text"));
        assert_eq!(state_set("text"), DEFAULT_STATES);
    }

    #[test]
    fn missing_states_reports_uncovered_required_states_in_table_order() {
        assert_eq!(
            missing_states("field", &["default", "hover", "focus"]),
            vec!["active", "disabled", "error"]
        );
        assert!(
            missing_states(
                "button",
                &["default", "hover", "focus", "active", "disabled"]
            )
            .is_empty()
        );
        assert_eq!(missing_states("card", &[]), vec!["default"]);
        assert!(missing_states("card", &["default"]).is_empty());
    }
}
