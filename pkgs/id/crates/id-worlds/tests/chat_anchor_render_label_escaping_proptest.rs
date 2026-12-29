//! Property-based tests for [`id_worlds::chat_anchor_render::render_anchor_header`]
//! (audited in Wave 98, Refs #20785).

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,20}"
}

fn label_with_controls_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _\n\r\t\x00\x1b-]{1,24}"
}

fn link_state_strategy() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

proptest! {
    #[test]
    fn unbound_always_renders_none_regardless_of_inputs(
        target_id in token_strategy(),
        relation in token_strategy(),
        surface in proptest::option::of(label_with_controls_strategy()),
        part_label in proptest::option::of(label_with_controls_strategy()),
        fragment in proptest::option::of(token_strategy()),
    ) {
        let out = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Unbound,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert_eq!(out, None);
    }

    #[test]
    fn tombstoned_always_uses_deleted_label_and_tombstoned_marker(
        target_id in token_strategy(),
        relation in token_strategy(),
        surface in proptest::option::of(label_with_controls_strategy()),
        part_label in proptest::option::of(label_with_controls_strategy()),
        fragment in proptest::option::of(token_strategy()),
    ) {
        let Some(rendered) = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        ) else {
            return Err(TestCaseError::fail("tombstoned anchor rendered None"));
        };
        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let expected = format!("anchored: [deleted]({expected_ref}) ({relation}) [tombstoned]");
        prop_assert_eq!(rendered, expected);
    }

    #[test]
    fn control_characters_in_surface_and_part_are_always_sanitized_to_spaces(
        target_id in token_strategy(),
        relation in token_strategy(),
        state in prop_oneof![
            Just(LinkState::Current),
            Just(LinkState::Relocated),
            Just(LinkState::Disputed),
        ],
        surface in label_with_controls_strategy(),
        part_label in proptest::option::of(label_with_controls_strategy()),
        fragment in proptest::option::of(token_strategy()),
    ) {
        let Some(rendered) = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part_label.as_deref(),
            fragment.as_deref(),
        ) else {
            return Err(TestCaseError::fail("bound anchor rendered None"));
        };
        prop_assert!(!rendered.chars().any(char::is_control));
        prop_assert!(rendered.starts_with("anchored: ["));
        if state == LinkState::Disputed {
            prop_assert!(rendered.ends_with(" [disputed]"));
        } else {
            prop_assert!(!rendered.ends_with(" [disputed]"));
            prop_assert!(!rendered.ends_with(" [tombstoned]"));
        }
    }

    #[test]
    fn unresolved_surface_omits_markdown_link_and_preserves_reference_and_marker(
        target_id in token_strategy(),
        relation in token_strategy(),
        state in link_state_strategy(),
        part_label in proptest::option::of(label_with_controls_strategy()),
        fragment in proptest::option::of(token_strategy()),
    ) {
        prop_assume!(state != LinkState::Unbound && state != LinkState::Tombstoned);
        let Some(rendered) = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            part_label.as_deref(),
            fragment.as_deref(),
        ) else {
            return Err(TestCaseError::fail("non-unbound anchor rendered None"));
        };
        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let suffix = if state == LinkState::Disputed {
            " [disputed]"
        } else {
            ""
        };
        let expected = format!("anchored: {expected_ref} ({relation}){suffix}");
        prop_assert_eq!(rendered, expected);
    }
}
