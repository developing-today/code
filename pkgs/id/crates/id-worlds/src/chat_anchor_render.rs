//! Text projection for chat anchors in terminal surfaces (#5873 section 5).

use id_store::chat_anchor::LinkState;

/// Render one projected anchor as a terminal header line.
///
/// `surface` and `part_label` are local display data, not protocol state. If a
/// target cannot be resolved for this viewer, pass `None`; the output then
/// contains only the canonical reference and does not disclose why resolution
/// failed. `fragment` is the already-validated #5870 `pa1` selector.
#[must_use]
pub fn render_anchor_header(
    target_id: &str,
    relation: &str,
    state: LinkState,
    surface: Option<&str>,
    part_label: Option<&str>,
    fragment: Option<&str>,
) -> Option<String> {
    if state == LinkState::Unbound {
        return None;
    }

    let reference = match fragment {
        Some(fragment) => format!("id://{target_id}#{fragment}"),
        None => format!("id://{target_id}"),
    };
    let label = if state == LinkState::Tombstoned {
        "deleted".to_owned()
    } else if let Some(surface) = surface {
        let surface = single_line(surface);
        match part_label {
            Some(part) => format!("{surface} {}", single_line(part)),
            None => surface,
        }
    } else {
        // Do not reveal whether the target is absent or merely inaccessible.
        return Some(format!(
            "anchored: {reference} ({relation}){}",
            state_marker(state)
        ));
    };

    Some(format!(
        "anchored: [{label}]({reference}) ({relation}){}",
        state_marker(state)
    ))
}

fn state_marker(state: LinkState) -> &'static str {
    match state {
        LinkState::Disputed => " [disputed]",
        LinkState::Tombstoned => " [tombstoned]",
        LinkState::Current | LinkState::Relocated | LinkState::Unbound => "",
    }
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::render_anchor_header;
    use id_store::chat_anchor::LinkState;

    #[test]
    fn resolved_anchor_uses_the_canonical_reference_form() {
        assert_eq!(
            render_anchor_header(
                "abc",
                "about",
                LinkState::Current,
                Some("Design doc"),
                None,
                None,
            )
            .as_deref(),
            Some("anchored: [Design doc](id://abc) (about)"),
        );
    }

    #[test]
    fn unresolved_and_inaccessible_targets_have_the_same_plain_reference() {
        let missing = render_anchor_header("abc", "about", LinkState::Current, None, None, None);
        let hidden = render_anchor_header("abc", "about", LinkState::Current, None, None, None);
        assert_eq!(missing, hidden);
        assert_eq!(missing.as_deref(), Some("anchored: id://abc (about)"));
    }

    #[test]
    fn part_selectors_and_local_labels_are_rendered_as_references() {
        assert_eq!(
            render_anchor_header(
                "abc",
                "anchored-to-part",
                LinkState::Current,
                Some("Design doc"),
                Some("§3"),
                Some("pa1~b~r1~p~block"),
            )
            .as_deref(),
            Some("anchored: [Design doc §3](id://abc#pa1~b~r1~p~block) (anchored-to-part)"),
        );
    }

    #[test]
    fn disputed_and_tombstoned_links_are_never_silently_dropped() {
        assert_eq!(
            render_anchor_header("abc", "about", LinkState::Disputed, Some("Doc"), None, None)
                .as_deref(),
            Some("anchored: [Doc](id://abc) (about) [disputed]"),
        );
        assert_eq!(
            render_anchor_header(
                "abc",
                "about",
                LinkState::Tombstoned,
                Some("Doc"),
                None,
                None
            )
            .as_deref(),
            Some("anchored: [deleted](id://abc) (about) [tombstoned]"),
        );
        assert_eq!(
            render_anchor_header("abc", "about", LinkState::Unbound, Some("Doc"), None, None),
            None,
        );
    }

    #[test]
    fn local_labels_cannot_inject_terminal_lines() {
        assert_eq!(
            render_anchor_header(
                "abc",
                "about",
                LinkState::Current,
                Some("Doc\nforged"),
                None,
                None
            )
            .as_deref(),
            Some("anchored: [Doc forged](id://abc) (about)"),
        );
    }

    mod proptests {
        use super::render_anchor_header;
        use id_store::chat_anchor::LinkState;
        use proptest::prelude::*;

        fn arb_link_state() -> impl Strategy<Value = LinkState> {
            prop_oneof![
                Just(LinkState::Current),
                Just(LinkState::Relocated),
                Just(LinkState::Unbound),
                Just(LinkState::Disputed),
                Just(LinkState::Tombstoned),
            ]
        }

        fn arb_non_unbound_state() -> impl Strategy<Value = LinkState> {
            prop_oneof![
                Just(LinkState::Current),
                Just(LinkState::Relocated),
                Just(LinkState::Disputed),
                Just(LinkState::Tombstoned),
            ]
        }

        fn arb_ident() -> impl Strategy<Value = String> {
            "[a-zA-Z0-9._-]{1,24}"
        }

        proptest! {
            #[test]
            fn unbound_state_always_returns_none(
                target_id in arb_ident(),
                relation in arb_ident(),
                surface in prop::option::of(".*"),
                part_label in prop::option::of(".*"),
                fragment in prop::option::of(arb_ident()),
            ) {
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
            }

            #[test]
            fn tombstoned_never_leaks_surface_or_part_label(
                target_id in arb_ident(),
                relation in arb_ident(),
                surface in prop::option::of("[a-zA-Z0-9 _-]{1,32}"),
                part_label in prop::option::of("[a-zA-Z0-9 _-]{1,16}"),
                fragment in prop::option::of(arb_ident()),
            ) {
                let rendered = render_anchor_header(
                    &target_id,
                    &relation,
                    LinkState::Tombstoned,
                    surface.as_deref(),
                    part_label.as_deref(),
                    fragment.as_deref(),
                );
                let expected_ref = match fragment.as_deref() {
                    Some(frag) => format!("id://{target_id}#{frag}"),
                    None => format!("id://{target_id}"),
                };
                prop_assert_eq!(
                    rendered,
                    Some(format!(
                        "anchored: [deleted]({expected_ref}) ({relation}) [tombstoned]"
                    ))
                );
            }

            #[test]
            fn unresolved_surface_emits_opaque_plain_reference(
                target_id in arb_ident(),
                relation in arb_ident(),
                state in prop_oneof![
                    Just(LinkState::Current),
                    Just(LinkState::Relocated),
                    Just(LinkState::Disputed),
                ],
                part_label in prop::option::of("[a-zA-Z0-9 _-]{1,16}"),
                fragment in prop::option::of(arb_ident()),
            ) {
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
                // Missing vs. inaccessible targets must not leak local part labels or markdown links.
                prop_assert_eq!(&with_part, &without_part);
                let line = with_part.ok_or_else(|| TestCaseError::fail("non-unbound state always renders"))?;
                let expected_ref = match fragment.as_deref() {
                    Some(frag) => format!("id://{target_id}#{frag}"),
                    None => format!("id://{target_id}"),
                };
                let expected_marker = if state == LinkState::Disputed {
                    " [disputed]"
                } else {
                    ""
                };
                prop_assert_eq!(
                    line,
                    format!("anchored: {expected_ref} ({relation}){expected_marker}")
                );
            }

            #[test]
            fn surface_and_part_label_control_chars_are_scrubbed_to_spaces(
                target_id in arb_ident(),
                relation in arb_ident(),
                state in prop_oneof![
                    Just(LinkState::Current),
                    Just(LinkState::Relocated),
                    Just(LinkState::Disputed),
                ],
                surface in "[\x00-\x7f]{0,40}",
                part_label in prop::option::of("[\x00-\x7f]{0,24}"),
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
                .ok_or_else(|| TestCaseError::fail("non-unbound state always renders"))?;
                prop_assert!(
                    !line.chars().any(char::is_control),
                    "rendered header contained a control character: {line:?}"
                );
                let expected_prefix = "anchored: [";
                prop_assert!(line.starts_with(expected_prefix));
            }

            #[test]
            fn state_marker_suffix_partitions_all_link_states(
                target_id in arb_ident(),
                relation in arb_ident(),
                state in arb_link_state(),
                surface in prop::option::of("[a-zA-Z0-9 ]{1,16}"),
                fragment in prop::option::of(arb_ident()),
            ) {
                let rendered = render_anchor_header(
                    &target_id,
                    &relation,
                    state,
                    surface.as_deref(),
                    None,
                    fragment.as_deref(),
                );
                match state {
                    LinkState::Unbound => prop_assert!(rendered.is_none()),
                    LinkState::Disputed => {
                        let line = rendered.ok_or_else(|| TestCaseError::fail("disputed renders"))?;
                        prop_assert!(line.ends_with(" [disputed]"));
                    }
                    LinkState::Tombstoned => {
                        let line = rendered.ok_or_else(|| TestCaseError::fail("tombstoned renders"))?;
                        prop_assert!(line.ends_with(" [tombstoned]"));
                    }
                    LinkState::Current | LinkState::Relocated => {
                        let line = rendered.ok_or_else(|| TestCaseError::fail("current/relocated renders"))?;
                        prop_assert!(!line.ends_with(" [disputed]"));
                        prop_assert!(!line.ends_with(" [tombstoned]"));
                    }
                }
            }

            #[test]
            fn non_unbound_fragment_always_formatted_as_hash_suffix(
                target_id in arb_ident(),
                relation in arb_ident(),
                state in arb_non_unbound_state(),
                surface in prop::option::of("[a-zA-Z0-9 ]{1,16}"),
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
                .ok_or_else(|| TestCaseError::fail("non-unbound state renders"))?;
                match fragment.as_deref() {
                    Some(frag) => {
                        let expected = format!("id://{target_id}#{frag}");
                        prop_assert!(line.contains(&expected));
                    }
                    None => {
                        let expected = format!("id://{target_id}");
                        prop_assert!(line.contains(&expected));
                        prop_assert!(!line.contains(&format!("id://{target_id}#")), "fragment-less link must not carry a hash suffix");
                    }
                }
            }
        }
    }
}
