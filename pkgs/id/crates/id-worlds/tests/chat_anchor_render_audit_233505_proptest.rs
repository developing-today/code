//! Property-based audit tests for `id_worlds::chat_anchor_render` (Run 20261227-233505).

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;

fn arb_clean_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_active_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
    ]
}

fn arb_any_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

fn arb_control_heavy_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            prop::char::range('\u{0000}', '\u{001f}'),
            prop::char::range('\u{007f}', '\u{009f}'),
            prop::char::range(' ', '~'),
        ],
        0..32,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn scrub_controls(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn resolved_surface_and_part_label_match_exact_scrubbed_format(
        target_id in arb_clean_ident(),
        relation in arb_clean_ident(),
        state in arb_active_state(),
        surface in arb_control_heavy_text(),
        part_label in prop::option::of(arb_control_heavy_text()),
        fragment in prop::option::of(arb_clean_ident()),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active state must render"))?;

        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let expected_label = match part_label.as_deref() {
            Some(part) => format!("{} {}", scrub_controls(&surface), scrub_controls(part)),
            None => scrub_controls(&surface),
        };
        let expected_marker = if state == LinkState::Disputed {
            " [disputed]"
        } else {
            ""
        };
        prop_assert_eq!(
            &rendered,
            &format!("anchored: [{expected_label}]({expected_ref}) ({relation}){expected_marker}")
        );
        prop_assert!(
            !rendered.chars().any(char::is_control),
            "control char leaked from surface/part_label: {rendered:?}"
        );
    }

    #[test]
    fn current_and_relocated_render_byte_identically(
        target_id in arb_clean_ident(),
        relation in arb_clean_ident(),
        surface in prop::option::of(arb_control_heavy_text()),
        part_label in prop::option::of(arb_control_heavy_text()),
        fragment in prop::option::of(arb_clean_ident()),
    ) {
        let current = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Current,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let relocated = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Relocated,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert_eq!(current, relocated);
    }

    #[test]
    fn tombstoned_is_invariant_to_surface_and_part_label(
        target_id in arb_clean_ident(),
        relation in arb_clean_ident(),
        surface in prop::option::of(arb_control_heavy_text()),
        part_label in prop::option::of(arb_control_heavy_text()),
        fragment in prop::option::of(arb_clean_ident()),
    ) {
        let with_locals = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let without_locals = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            None,
            None,
            fragment.as_deref(),
        );
        prop_assert_eq!(with_locals, without_locals);
    }

    #[test]
    fn unresolved_surface_ignores_part_label_and_never_emits_link_brackets(
        target_id in arb_clean_ident(),
        relation in arb_clean_ident(),
        state in arb_active_state(),
        part_label in prop::option::of(arb_control_heavy_text()),
        fragment in prop::option::of(arb_clean_ident()),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active state with None surface must render"))?;
        prop_assert!(rendered.starts_with("anchored: id://"));
        prop_assert!(!rendered.starts_with("anchored: ["));
    }

    #[test]
    fn unbound_always_none_and_non_unbound_always_some(
        target_id in arb_clean_ident(),
        relation in arb_clean_ident(),
        state in arb_any_state(),
        surface in prop::option::of(arb_control_heavy_text()),
        part_label in prop::option::of(arb_control_heavy_text()),
        fragment in prop::option::of(arb_clean_ident()),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert_eq!(rendered.is_none(), state == LinkState::Unbound);
    }
}
