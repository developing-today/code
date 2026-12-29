//! Property-based integration tests for `id_worlds::chat_anchor_render`.

use std::time::Instant;

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn arb_non_unbound_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
    ]
}

fn arb_all_states() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Unbound),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
    ]
}

proptest! {
    #[test]
    fn render_anchor_header_is_deterministic_across_repeated_calls(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_all_states(),
        surface in prop::option::of("[a-zA-Z0-9 _\t\n\r-]{0,32}"),
        part_label in prop::option::of("[a-zA-Z0-9 §_\t\n\r-]{0,16}"),
        fragment in prop::option::of(arb_ident()),
    ) {
        let first = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let second = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        prop_assert_eq!(first, second);
    }

    #[test]
    fn current_and_relocated_states_render_identically(
        target_id in arb_ident(),
        relation in arb_ident(),
        surface in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
        part_label in prop::option::of("[a-zA-Z0-9 _-]{0,16}"),
        fragment in prop::option::of(arb_ident()),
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
    fn tombstoned_renders_deleted_even_when_surface_is_none(
        target_id in arb_ident(),
        relation in arb_ident(),
        surface in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
        part_label in prop::option::of("[a-zA-Z0-9 _-]{0,16}"),
        fragment in prop::option::of(arb_ident()),
    ) {
        let with_surface = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        let without_surface = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            None,
            None,
            fragment.as_deref(),
        );
        prop_assert_eq!(&with_surface, &without_surface);
        let line = with_surface.ok_or_else(|| TestCaseError::fail("tombstoned must render"))?;
        prop_assert!(line.starts_with("anchored: [deleted](id://"));
        prop_assert!(line.ends_with(" [tombstoned]"));
    }

    #[test]
    fn part_label_concatenates_with_single_space_and_scrubs_unicode_c1_controls(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in prop_oneof![
            Just(LinkState::Current),
            Just(LinkState::Relocated),
            Just(LinkState::Disputed),
        ],
        surface_prefix in "[a-zA-Z0-9]{1,8}",
        part_prefix in "[a-zA-Z0-9]{1,8}",
        c1_code in 0x80u32..=0x9Fu32,
        fragment in prop::option::of(arb_ident()),
    ) {
        let ctrl = char::from_u32(c1_code)
            .ok_or_else(|| TestCaseError::fail("valid C1 control code"))?;
        let surface = format!("{surface_prefix}{ctrl}s");
        let part = format!("{part_prefix}{ctrl}p");
        let line = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            Some(&part),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("non-unbound state must render"))?;
        prop_assert!(!line.chars().any(char::is_control));
        let expected_label = format!("[{surface_prefix} s {part_prefix} p]");
        prop_assert!(
            line.contains(&expected_label),
            "expected label {expected_label:?} in {line:?}"
        );
    }

    #[test]
    fn non_unbound_headers_always_contain_canonical_id_uri_and_relation(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_non_unbound_state(),
        surface in prop::option::of("[a-zA-Z0-9 _-]{1,16}"),
        fragment in prop::option::of(arb_ident()),
    ) {
        let line = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            None,
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("non-unbound state must render"))?;
        prop_assert!(line.starts_with("anchored: "));
        let expected_uri = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        prop_assert!(line.contains(&expected_uri));
        let expected_rel = format!("({relation})");
        prop_assert!(line.contains(&expected_rel));
    }
}

#[test]
fn render_anchor_header_batch_performance_is_bounded() {
    let start = Instant::now();
    for idx in 0..1_000usize {
        let target = format!("target-{idx}");
        let surface = format!("Surface\nTitle\t{idx}");
        let part = format!("§{idx}");
        let rendered = render_anchor_header(
            &target,
            "about",
            LinkState::Disputed,
            Some(&surface),
            Some(&part),
            Some("pa1~b~r1~p~block"),
        );
        assert!(rendered.is_some());
    }
    assert!(
        start.elapsed().as_secs() < 5,
        "rendering 1,000 anchor headers should stay well within 5s"
    );
}
