//! Complementary property-based sanitization and state-transition tests for
//! `id_worlds::chat_anchor_render` (Refs #20785).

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

fn arb_c0_or_del_char() -> impl Strategy<Value = char> {
    prop_oneof![
        (0x00u32..=0x1Fu32).prop_filter_map("valid C0 char", char::from_u32),
        Just('\x7f'),
    ]
}

fn arb_non_control_unicode_segment() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('α'),
            Just('β'),
            Just('§'),
            Just('é'),
            Just('日'),
            Just('本'),
            Just('—'),
            Just('•'),
            Just('A'),
            Just('z'),
            Just('0'),
            Just(' '),
        ],
        1..20,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    /// C0 control characters (`0x00..=0x1F`) and DEL (`0x7F`) in `surface` and
    /// `part_label` are replaced 1-to-1 with `' '`, preserving character count
    /// and never emitting any control character.
    #[test]
    fn c0_and_del_controls_replaced_one_to_one_with_spaces(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
        prefix in "[a-zA-Z0-9]{1,8}",
        suffix in "[a-zA-Z0-9]{1,8}",
        ctrl_a in arb_c0_or_del_char(),
        ctrl_b in arb_c0_or_del_char(),
        part_prefix in "[a-zA-Z0-9]{1,6}",
        fragment in prop::option::of(arb_ident()),
    ) {
        let surface = format!("{prefix}{ctrl_a}{suffix}");
        let part = format!("{part_prefix}{ctrl_b}1");
        let line = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            Some(&part),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active state must render"))?;

        prop_assert!(!line.chars().any(char::is_control));

        let expected_label = format!("{prefix} {suffix} {part_prefix} 1");
        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let expected_marker = if state == LinkState::Disputed {
            " [disputed]"
        } else {
            ""
        };
        let expected_line =
            format!("anchored: [{expected_label}]({expected_ref}) ({relation}){expected_marker}");
        prop_assert_eq!(line, expected_line);
        prop_assert_eq!(
            expected_label.chars().count(),
            surface.chars().count() + 1 + part.chars().count()
        );
    }

    /// Non-control Unicode text in `surface` and `part_label` passes through
    /// verbatim without mangling or byte truncation.
    #[test]
    fn non_control_unicode_passes_through_verbatim(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
        surface in arb_non_control_unicode_segment(),
        part_label in prop::option::of(arb_non_control_unicode_segment()),
        fragment in prop::option::of(arb_ident()),
    ) {
        let line = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&surface),
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active state must render"))?;

        let expected_label = match part_label.as_deref() {
            Some(part) => format!("{surface} {part}"),
            None => surface.clone(),
        };
        let expected_prefix = format!("anchored: [{expected_label}](id://{target_id}");
        prop_assert!(
            line.starts_with(&expected_prefix),
            "expected prefix {expected_prefix:?} in {line:?}"
        );
    }

    /// `LinkState::Disputed` is strictly identical to `LinkState::Current` plus
    /// the exact `" [disputed]"` suffix across all input combinations.
    #[test]
    fn disputed_is_strictly_current_plus_disputed_suffix(
        target_id in arb_ident(),
        relation in arb_ident(),
        surface in prop::option::of("[a-zA-Z0-9 _\t\n-]{0,24}"),
        part_label in prop::option::of("[a-zA-Z0-9 §_\t\n-]{0,16}"),
        fragment in prop::option::of(arb_ident()),
    ) {
        let current = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Current,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("Current state must render"))?;
        let disputed = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Disputed,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("Disputed state must render"))?;

        let expected_disputed = format!("{current} [disputed]");
        prop_assert_eq!(disputed, expected_disputed);
    }

    /// When `surface` is `None` on non-tombstoned states, `part_label` is
    /// ignored even when it contains control characters, and no Markdown link
    /// wrapper is emitted.
    #[test]
    fn unresolved_surface_ignores_control_part_label_and_omits_markdown_link(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
        ctrl in arb_c0_or_del_char(),
        part_body in "[a-zA-Z0-9]{1,12}",
        fragment in prop::option::of(arb_ident()),
    ) {
        let noisy_part = format!("{part_body}{ctrl}injected");
        let with_part = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            Some(&noisy_part),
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
        let line = with_part.ok_or_else(|| TestCaseError::fail("active state must render"))?;
        prop_assert!(!line.chars().any(char::is_control));
        prop_assert!(line.starts_with("anchored: id://"));
        // No separate `!line.contains(&part_body)` check: the equality
        // assertion above is the exact oracle for "part_label ignored",
        // and a bare substring check is unsound — a generated part_body
        // can coincide with the static header text (e.g. "n" in
        // "anchored") or with the target/relation/fragment text.
    }

    /// Empty `surface` and `part_label` strings render well-formed headers, and
    /// `LinkState::Unbound` returns `None` even for empty or control-heavy text.
    #[test]
    fn empty_labels_and_unbound_edge_cases(
        target_id in arb_ident(),
        relation in arb_ident(),
        state in arb_active_state(),
        ctrl in arb_c0_or_del_char(),
        fragment in prop::option::of(arb_ident()),
    ) {
        let expected_ref = match fragment.as_deref() {
            Some(frag) => format!("id://{target_id}#{frag}"),
            None => format!("id://{target_id}"),
        };
        let expected_marker = if state == LinkState::Disputed {
            " [disputed]"
        } else {
            ""
        };

        let empty_surface = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(""),
            None,
            fragment.as_deref(),
        );
        prop_assert_eq!(
            empty_surface,
            Some(format!(
                "anchored: []({expected_ref}) ({relation}){expected_marker}"
            ))
        );

        let both_empty = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(""),
            Some(""),
            fragment.as_deref(),
        );
        prop_assert_eq!(
            both_empty,
            Some(format!(
                "anchored: [ ]({expected_ref}) ({relation}){expected_marker}"
            ))
        );

        let ctrl_str = ctrl.to_string();
        let unbound = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Unbound,
            Some(&ctrl_str),
            Some(""),
            fragment.as_deref(),
        );
        prop_assert_eq!(unbound, None);
    }
}
