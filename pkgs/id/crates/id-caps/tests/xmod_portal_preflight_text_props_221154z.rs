//! Cross-module property-based tests for `portal`, `preflight`, and
//! `preflight_text` invariants (Run 111 / `221154z`).

use std::collections::BTreeSet;

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, Disagreement, DisagreementKind, OfferedSide, PreflightReport,
    ScannedSide, Side, preflight,
};
use id_caps::preflight_text::render_compatibility;
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("fs.scoped".to_owned()),
            Just("http.fetch".to_owned()),
            Just("clock.now".to_owned()),
            Just("kv.store".to_owned()),
            Just("net.socket".to_owned()),
            Just("audio.out".to_owned()),
        ],
        0..=6,
    )
}

fn comp_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("wasi.io".to_owned()),
            Just("ui.canvas".to_owned()),
            Just("gpu.webgpu".to_owned()),
            Just("storage.blob".to_owned()),
        ],
        0..=4,
    )
}

proptest! {
    #[test]
    fn portal_mutual_grant_and_size_bounds_symmetry(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        message_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
    ) {
        prop_assume!(world_a != world_b);
        let mut grants_a = PortalGrants::new();
        let mut grants_b = PortalGrants::new();
        grants_a.grant(&world_b);
        grants_b.grant(&world_a);

        let ab = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, message_bytes);
        let ba = check_portal_message(&grants_b, &grants_a, &world_b, &world_a, message_bytes);

        if message_bytes <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert_eq!(ab, Ok(()));
            prop_assert_eq!(ba, Ok(()));
        } else {
            let expected = Err(PortalRefusal::MessageTooLarge {
                bytes: message_bytes,
                max: MAX_PORTAL_MESSAGE_BYTES,
            });
            prop_assert_eq!(ab, expected.clone());
            prop_assert_eq!(ba, expected);
        }
    }

    #[test]
    fn portal_grant_precedes_size_and_revocation_distinction(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        sender_state in prop_oneof![
            Just(None),
            Just(Some(PortalGrantState::Granted)),
            Just(Some(PortalGrantState::Revoked)),
        ],
        receiver_state in prop_oneof![
            Just(None),
            Just(Some(PortalGrantState::Granted)),
            Just(Some(PortalGrantState::Revoked)),
        ],
        oversize_delta in 1usize..=4096,
    ) {
        prop_assume!(world_a != world_b);
        let message_bytes = MAX_PORTAL_MESSAGE_BYTES + oversize_delta;
        let mut grants_a = PortalGrants::new();
        let mut grants_b = PortalGrants::new();

        match sender_state {
            None => {
                prop_assert!(!grants_a.revoke(&world_b));
            }
            Some(PortalGrantState::Granted) => {
                grants_a.grant(&world_b);
                prop_assert!(grants_a.allows(&world_b));
            }
            Some(PortalGrantState::Revoked) => {
                grants_a.grant(&world_b);
                prop_assert!(grants_a.revoke(&world_b));
                prop_assert!(!grants_a.revoke(&world_b));
                prop_assert!(!grants_a.allows(&world_b));
            }
        }
        grants_b.restore_state(&world_a, receiver_state);

        let result = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, message_bytes);
        match (sender_state, receiver_state) {
            (None, _) => prop_assert_eq!(
                result,
                Err(PortalRefusal::SenderNotGranted { peer: world_b })
            ),
            (Some(PortalGrantState::Revoked), _) => prop_assert_eq!(
                result,
                Err(PortalRefusal::SenderRevoked { peer: world_b })
            ),
            (Some(PortalGrantState::Granted), None) => prop_assert_eq!(
                result,
                Err(PortalRefusal::PeerNotGranted { peer: world_a })
            ),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => prop_assert_eq!(
                result,
                Err(PortalRefusal::PeerRevoked { peer: world_a })
            ),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => prop_assert_eq!(
                result,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: message_bytes,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            ),
        }
    }

    #[test]
    fn portal_self_or_blank_world_always_refused_and_restore_state_roundtrip(
        world in world_id_strategy(),
        peers in prop::collection::btree_map(
            world_id_strategy(),
            prop_oneof![
                Just(None),
                Just(Some(PortalGrantState::Granted)),
                Just(Some(PortalGrantState::Revoked)),
            ],
            0..=8,
        ),
        blank in prop_oneof![Just(String::new()), Just("   ".to_owned()), Just("\t\n".to_owned())],
    ) {
        let mut grants = PortalGrants::new();
        grants.grant(&blank);
        prop_assert_eq!(grants.state(&blank), None);
        grants.grant(&world);

        let self_res = check_portal_message(&grants, &grants, &world, &world, 16);
        prop_assert_eq!(self_res, Err(PortalRefusal::SenderNotGranted { peer: world }));

        let blank_res = check_portal_message(&grants, &grants, &blank, "peer-x", 16);
        prop_assert_eq!(
            blank_res,
            Err(PortalRefusal::SenderNotGranted {
                peer: "peer-x".to_owned(),
            })
        );

        let mut book = PortalGrants::new();
        let mut expected_present = Vec::new();
        for (peer, state) in &peers {
            book.restore_state(peer, *state);
            prop_assert_eq!(book.state(peer), *state);
            if let Some(st) = state {
                expected_present.push((peer.as_str(), *st));
            }
        }
        let actual: Vec<(&str, PortalGrantState)> = book.peers().collect();
        prop_assert_eq!(actual, expected_present);
    }

    #[test]
    fn portal_rate_window_fixed_quota_reset_and_saturation(
        start_ms in prop_oneof![
            0u64..=10_000_000u64,
            (u64::MAX - PORTAL_RATE_WINDOW_MS - 10)..=u64::MAX,
        ],
        intra_offset in 0u64..PORTAL_RATE_WINDOW_MS,
    ) {
        let mut window = PortalRateWindow::new();
        prop_assert_eq!(window.admitted(), 0);

        // Saturation corner: at ts == u64::MAX the window-end comparison
        // saturates, so every admit resets the window (admitted stays 1).
        let first_ts = start_ms.saturating_add(intra_offset / 2);
        for i in 0..PORTAL_RATE_LIMIT {
            let ts = start_ms.saturating_add(intra_offset / 2);
            prop_assert_eq!(window.admit(ts), Ok(()));
            if first_ts == u64::MAX {
                prop_assert_eq!(window.admitted(), 1);
            } else {
                prop_assert_eq!(window.admitted(), i + 1);
            }
        }

        let intra_ts = start_ms.saturating_add(intra_offset);
        if intra_ts < start_ms.saturating_add(PORTAL_RATE_WINDOW_MS) {
            prop_assert_eq!(
                window.admit(intra_ts),
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        }

        // The window anchors at the first admitted timestamp
        // (start_ms + intra_offset / 2), not at start_ms.
        if let Some(next_window_ms) = first_ts.checked_add(PORTAL_RATE_WINDOW_MS) {
            prop_assert_eq!(window.admit(next_window_ms), Ok(()));
            prop_assert_eq!(window.admitted(), 1);
        }
    }

    #[test]
    fn portal_audit_shapes_carry_exact_actions_outcomes_and_refusal_codes(
        from_world in world_id_strategy(),
        to_world in world_id_strategy(),
        bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES * 2),
        refusal_idx in 0u8..6u8,
    ) {
        let send_shape = audit_for_send(&from_world, &to_world, bytes);
        prop_assert_eq!(send_shape.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(send_shape.outcome, "accepted");
        prop_assert_eq!(send_shape.parameters["from_world"].as_str(), Some(from_world.as_str()));
        prop_assert_eq!(send_shape.parameters["to_world"].as_str(), Some(to_world.as_str()));
        prop_assert_eq!(send_shape.parameters["bytes"].as_u64(), Some(bytes as u64));
        prop_assert!(send_shape.parameters.get("refusal").is_none());

        let deliver_shape = audit_for_deliver(&from_world, &to_world, bytes);
        prop_assert_eq!(deliver_shape.action, PORTAL_DELIVER_ACTION);
        prop_assert_eq!(deliver_shape.outcome, "accepted");
        prop_assert_eq!(deliver_shape.parameters, send_shape.parameters);

        let refusal = match refusal_idx {
            0 => PortalRefusal::SenderNotGranted { peer: to_world.clone() },
            1 => PortalRefusal::PeerNotGranted { peer: from_world.clone() },
            2 => PortalRefusal::SenderRevoked { peer: to_world.clone() },
            3 => PortalRefusal::PeerRevoked { peer: from_world.clone() },
            4 => PortalRefusal::MessageTooLarge { bytes, max: MAX_PORTAL_MESSAGE_BYTES },
            _ => PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            },
        };
        let refused_shape = audit_for_refusal(
            PORTAL_SEND_ACTION,
            &refusal,
            &from_world,
            &to_world,
            bytes,
        );
        prop_assert_eq!(refused_shape.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(refused_shape.outcome, "refused");
        prop_assert_eq!(
            refused_shape.parameters["refusal"].as_str(),
            Some(refusal.code())
        );
    }

    #[test]
    fn preflight_set_algebra_and_passing_equivalence(
        decl_caps in cap_set_strategy(),
        decl_comps in comp_set_strategy(),
        scan_caps in cap_set_strategy(),
        certified in any::<bool>(),
        off_caps in cap_set_strategy(),
        off_comps in comp_set_strategy(),
    ) {
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: decl_comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: off_caps.clone(),
            components: off_comps.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);

        // Disagreements are strictly sorted and deduplicated.
        for pair in report.disagreements.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // ScanUncertified iff !certified.
        let has_uncertified = report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::ScanUncertified);
        prop_assert_eq!(has_uncertified, !certified);

        // Exact passing equivalence.
        let all_needed_offered = decl_caps
            .union(&scan_caps)
            .all(|cap| off_caps.contains(cap));
        let expected_pass = certified
            && scan_caps.is_subset(&decl_caps)
            && all_needed_offered
            && decl_comps.is_subset(&off_comps);
        prop_assert_eq!(report.passes(), expected_pass);
        prop_assert_eq!(report.blocking().count() == 0, expected_pass);

        // DeclaredNotScanned is strictly advisory and matches declared \ scanned.
        let advisory_caps: BTreeSet<String> = report
            .disagreements
            .iter()
            .filter(|d| d.kind == DisagreementKind::DeclaredNotScanned)
            .map(|d| d.subject.clone())
            .collect();
        let expected_advisory: BTreeSet<String> = decl_caps.difference(&scan_caps).cloned().collect();
        prop_assert_eq!(advisory_caps, expected_advisory);
    }

    #[test]
    fn preflight_compound_disclosure_exact_trigger_and_non_blocking(
        decl_caps in cap_set_strategy(),
        scan_caps in cap_set_strategy(),
        off_caps in cap_set_strategy(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: off_caps.clone(),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let prospective_has_fs = (decl_caps.contains("fs.scoped") || scan_caps.contains("fs.scoped"))
            && off_caps.contains("fs.scoped");
        let prospective_has_http = (decl_caps.contains("http.fetch") || scan_caps.contains("http.fetch"))
            && off_caps.contains("http.fetch");

        if prospective_has_fs && prospective_has_http {
            prop_assert_eq!(report.disclosures.as_slice(), &[CompoundDisclosure::ScopedFsPlusHttp]);
            prop_assert_eq!(
                CompoundDisclosure::ScopedFsPlusHttp.code(),
                "compound.exfiltration.scoped_fs_plus_http"
            );
            prop_assert!(!CompoundDisclosure::ScopedFsPlusHttp.message().is_empty());
        } else {
            prop_assert!(report.disclosures.is_empty());
        }

        // Disclosures never block execution on their own.
        if report.disagreements.iter().all(|d| !d.kind.is_blocking()) {
            prop_assert!(report.passes());
        }
    }

    #[test]
    fn preflight_text_compatibility_header_and_blocking_before_advisory(
        decl_caps in cap_set_strategy(),
        decl_comps in comp_set_strategy(),
        scan_caps in cap_set_strategy(),
        certified in any::<bool>(),
        off_caps in cap_set_strategy(),
        off_comps in comp_set_strategy(),
    ) {
        let report = preflight(
            &DeclaredSide {
                capabilities: decl_caps,
                components: decl_comps,
            },
            &ScannedSide {
                capabilities: scan_caps,
                certified,
            },
            &OfferedSide {
                capabilities: off_caps,
                components: off_comps,
            },
        );
        let rendered = render_compatibility(&report);
        let mut lines = rendered.lines();
        let header = lines.next();
        if report.passes() {
            prop_assert_eq!(header, Some("Capability compatibility passed."));
        } else {
            prop_assert_eq!(header, Some("Capability compatibility blocked."));
        }

        let mut seen_advisory = false;
        for line in lines {
            if line.starts_with("- Advisory: capability ") {
                seen_advisory = true;
            } else if line != "- Additional details omitted." {
                prop_assert!(
                    !seen_advisory,
                    "blocking row appeared after advisory row: {line}"
                );
            }
        }
    }

    #[test]
    fn preflight_text_compatibility_line_budget_and_omission_sentinel(
        advisory_count in 0usize..=150,
        blocking_count in 0usize..=4,
    ) {
        let mut disagreements = Vec::new();
        for i in 0..advisory_count {
            disagreements.push(Disagreement {
                subject: format!("adv.cap.{i:03}"),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            });
        }
        for i in 0..blocking_count {
            disagreements.push(Disagreement {
                subject: format!("blk.cap.{i:03}"),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Declared),
            });
        }
        disagreements.sort();

        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let total = advisory_count + blocking_count;
        let rendered = render_compatibility(&report);
        let all_lines: Vec<&str> = rendered.lines().collect();

        if total > 128 {
            prop_assert_eq!(all_lines.len(), 1 + 128 + 1);
            prop_assert_eq!(all_lines.last().copied(), Some("- Additional details omitted."));
        } else {
            prop_assert_eq!(all_lines.len(), 1 + total);
            prop_assert_ne!(all_lines.last().copied(), Some("- Additional details omitted."));
        }

        // All blocking rows (<= 4) must appear right after the header, never crowded out.
        for i in 0..blocking_count {
            prop_assert!(
                all_lines[1 + i].contains("blk.cap."),
                "blocking row missing at index {}: {}",
                1 + i,
                all_lines[1 + i]
            );
        }
    }

    #[test]
    fn preflight_text_label_escapes_controls_and_bounds_length(
        prefix in "[a-z]{1,8}",
        ctrl in prop_oneof![Just("\n"), Just("\r"), Just("\t"), Just("\0")],
        suffix in "[a-z]{1,8}",
        extra_len in 0usize..=120,
    ) {
        let mut subject = format!("{prefix}{ctrl}{suffix}");
        for _ in 0..extra_len {
            subject.push('x');
        }
        let char_count = subject.chars().count();
        let report = PreflightReport {
            disagreements: vec![Disagreement {
                subject,
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: None,
            }],
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let lines: Vec<&str> = rendered.lines().collect();
        // Header + exactly 1 diagnostic line (control chars escaped, never splitting lines).
        prop_assert_eq!(lines.len(), 2);
        let detail = lines[1];
        prop_assert!(!detail.contains('\0'));
        prop_assert!(!detail.contains('\r'));
        prop_assert!(!detail.contains('\t'));
        if char_count > 96 {
            prop_assert!(detail.contains('…'));
        }
    }
}
