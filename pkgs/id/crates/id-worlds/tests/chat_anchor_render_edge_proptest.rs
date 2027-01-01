//! Deep edge-case property-based tests for [`id_worlds::chat_anchor_render`].
//!
//! Exercises control-character scrubbing across C0 (`0x00..=0x1F`), DEL (`0x7F`),
//! and C1 (`0x80..=0x9F`) ranges, exact character-count preservation on non-control
//! Unicode labels, empty-string boundary behavior for `surface`, `part_label`, and
//! `fragment`, and exact `LinkState` marker / redaction invariants.

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_active_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
    ]
}

fn expected_marker(state: LinkState) -> &'static str {
    match state {
        LinkState::Disputed => " [disputed]",
        LinkState::Tombstoned => " [tombstoned]",
        LinkState::Current | LinkState::Relocated | LinkState::Unbound => "",
    }
}

proptest! {
    #[test]
    fn c0_del_and_c1_controls_are_replaced_one_for_one_with_spaces(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
        surface_chars in prop::collection::vec(
            prop_oneof![
                (0x00_u32..=0x1F_u32).prop_filter_map("c0", char::from_u32),
                Just('\x7f'),
                (0x80_u32..=0x9F_u32).prop_filter_map("c1", char::from_u32),
                prop::sample::select(vec!['a', 'Z', '0', '§', 'é', '中']),
            ],
            0..24,
        ),
        part_chars in prop::option::of(prop::collection::vec(
            prop_oneof![
                (0x00_u32..=0x1F_u32).prop_filter_map("c0", char::from_u32),
                Just('\x7f'),
                (0x80_u32..=0x9F_u32).prop_filter_map("c1", char::from_u32),
                prop::sample::select(vec!['p', '1', '§', 'π']),
            ],
            0..16,
        )),
        fragment in prop::option::of(arb_ident()),
    ) {
        let surface: String = surface_chars.iter().copied().collect();
        let part: Option<String> = part_chars.as_ref().map(|v| v.iter().copied().collect());
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active state must render"))?;

        prop_assert!(!rendered.chars().any(char::is_control));

        let clean_surface: String = surface
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let expected_label = match &part {
            Some(p) => {
                let clean_part: String = p
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                format!("{clean_surface} {clean_part}")
            }
            None => clean_surface,
        };
        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let expected = format!(
            "anchored: [{expected_label}]({expected_ref}) ({relation}){}",
            expected_marker(state)
        );
        prop_assert_eq!(rendered, expected);
    }

    #[test]
    fn empty_string_surface_part_and_fragment_boundaries_are_exact(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
    ) {
        let marker = expected_marker(state);

        // Some("") surface emits markdown brackets, distinct from None surface.
        let empty_surface = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(""),
            None,
            None,
        );
        let none_surface = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            None,
            None,
        );
        prop_assert_eq!(
            empty_surface,
            Some(format!("anchored: [](id://{target_id}) ({relation}){marker}"))
        );
        prop_assert_eq!(
            none_surface,
            Some(format!("anchored: id://{target_id} ({relation}){marker}"))
        );

        // Some("") part_label appends a separating space inside the label brackets.
        let empty_part = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some("Doc"),
            Some(""),
            Some(""),
        );
        prop_assert_eq!(
            empty_part,
            Some(format!("anchored: [Doc ](id://{target_id}#) ({relation}){marker}"))
        );
    }

    #[test]
    fn tombstoned_and_unbound_ignore_arbitrary_surface_and_part_contents(
        target_id in arb_ident(),
        relation in arb_ident(),
        surface in prop::option::of("[\\PC\\n\\r\\t]{0,32}"),
        part_label in prop::option::of("[\\PC\\n\\r\\t]{0,20}"),
        fragment in prop::option::of(arb_ident()),
    ) {
        // Unbound always returns None regardless of inputs.
        prop_assert_eq!(
            render_anchor_header(
                &target_id,
                &relation,
                LinkState::Unbound,
                surface.as_deref(),
                part_label.as_deref(),
                fragment.as_deref(),
            ),
            None
        );

        // Tombstoned always substitutes "deleted" and suppresses any control chars from surface/part.
        let tomb = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("tombstoned must render"))?;

        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert_eq!(
            tomb,
            format!("anchored: [deleted]({expected_ref}) ({relation}) [tombstoned]")
        );
    }
}
