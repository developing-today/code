//! Property-based and boundary audit tests for `id_worlds::chat_anchor_render`.
//!
//! Refs #20785.

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;

const fn active_state_at(idx: u8) -> LinkState {
    match idx % 3 {
        0 => LinkState::Current,
        1 => LinkState::Relocated,
        _ => LinkState::Disputed,
    }
}

const fn expected_marker(state: LinkState) -> &'static str {
    match state {
        LinkState::Disputed => " [disputed]",
        LinkState::Tombstoned => " [tombstoned]",
        LinkState::Current | LinkState::Relocated | LinkState::Unbound => "",
    }
}

fn scrub_control_chars(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

fn format_reference(target_id: &str, fragment: Option<&str>) -> String {
    match fragment {
        Some(frag) => format!("id://{target_id}#{frag}"),
        None => format!("id://{target_id}"),
    }
}

proptest! {
    #[test]
    fn prop_unbound_always_returns_none_for_arbitrary_inputs(
        target_id in ".{0,48}",
        relation in ".{0,24}",
        surface in proptest::option::of(".{0,48}"),
        part_label in proptest::option::of(".{0,32}"),
        fragment in proptest::option::of(".{0,32}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Unbound,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert!(rendered.is_none());
    }

    #[test]
    fn prop_tombstoned_ignores_display_labels_and_emits_deleted_marker(
        target_id in "[A-Za-z0-9._-]{1,32}",
        relation in "[a-z_-]{1,20}",
        surface in proptest::option::of(".{0,48}"),
        part_label in proptest::option::of(".{0,32}"),
        fragment in proptest::option::of("[A-Za-z0-9._/-]{1,24}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let reference = format_reference(&target_id, fragment.as_deref());
        let expected = format!("anchored: [deleted]({reference}) ({relation}) [tombstoned]");
        prop_assert_eq!(rendered.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn prop_missing_surface_is_opaque_and_ignores_part_label(
        target_id in "[A-Za-z0-9._-]{1,32}",
        relation in "[a-z_-]{1,20}",
        state_idx in 0u8..3u8,
        part_label in proptest::option::of(".{0,32}"),
        fragment in proptest::option::of("[A-Za-z0-9._/-]{1,24}"),
    ) {
        let state = active_state_at(state_idx);
        let with_part = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let without_part = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            None,
            fragment.as_deref(),
        );
        prop_assert_eq!(&with_part, &without_part);

        let reference = format_reference(&target_id, fragment.as_deref());
        let expected = format!(
            "anchored: {reference} ({relation}){}",
            expected_marker(state)
        );
        prop_assert_eq!(with_part.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn prop_surface_and_part_label_scrub_control_chars_and_are_deterministic(
        target_id in "[A-Za-z0-9._-]{1,24}",
        relation in "[a-z_-]{1,16}",
        state_idx in 0u8..3u8,
        surface in "[\\x00-\\x7f]{0,40}",
        part_label in proptest::option::of("[\\x00-\\x7f]{0,24}"),
        fragment in proptest::option::of("[A-Za-z0-9._/-]{1,20}"),
    ) {
        let state = active_state_at(state_idx);
        let first = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let second = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert_eq!(&first, &second);
        prop_assert!(first.is_some());

        if let Some(rendered) = first {
            prop_assert!(!rendered.chars().any(char::is_control));

            let scrubbed_surface = scrub_control_chars(&surface);
            let expected_label = match part_label.as_deref() {
                Some(part) => format!("{scrubbed_surface} {}", scrub_control_chars(part)),
                None => scrubbed_surface,
            };
            let reference = format_reference(&target_id, fragment.as_deref());
            let expected = format!(
                "anchored: [{expected_label}]({reference}) ({relation}){}",
                expected_marker(state)
            );
            prop_assert_eq!(rendered, expected);
        }
    }
}

#[test]
fn boundary_empty_strings_and_unicode_c1_control_scrubbing() {
    let rendered = render_anchor_header(
        "",
        "",
        LinkState::Current,
        Some("a\tb\nc\rd\x1be\x7ff\u{0085}g\u{009b}h"),
        Some("p\nq"),
        Some(""),
    );
    assert_eq!(
        rendered.as_deref(),
        Some("anchored: [a b c d e f g h p q](id://#) ()")
    );
}

#[test]
fn boundary_all_link_states_and_relocated_matches_current() {
    let current = render_anchor_header(
        "doc-42",
        "discusses",
        LinkState::Current,
        Some("Spec"),
        Some("s5"),
        Some("pa1/0"),
    );
    let relocated = render_anchor_header(
        "doc-42",
        "discusses",
        LinkState::Relocated,
        Some("Spec"),
        Some("s5"),
        Some("pa1/0"),
    );
    let disputed = render_anchor_header(
        "doc-42",
        "discusses",
        LinkState::Disputed,
        Some("Spec"),
        Some("s5"),
        Some("pa1/0"),
    );
    let tombstoned = render_anchor_header(
        "doc-42",
        "discusses",
        LinkState::Tombstoned,
        Some("Spec"),
        Some("s5"),
        Some("pa1/0"),
    );
    let unbound = render_anchor_header(
        "doc-42",
        "discusses",
        LinkState::Unbound,
        Some("Spec"),
        Some("s5"),
        Some("pa1/0"),
    );

    assert_eq!(
        current.as_deref(),
        Some("anchored: [Spec s5](id://doc-42#pa1/0) (discusses)")
    );
    assert_eq!(relocated, current);
    assert_eq!(
        disputed.as_deref(),
        Some("anchored: [Spec s5](id://doc-42#pa1/0) (discusses) [disputed]")
    );
    assert_eq!(
        tombstoned.as_deref(),
        Some("anchored: [deleted](id://doc-42#pa1/0) (discusses) [tombstoned]")
    );
    assert!(unbound.is_none());
}
