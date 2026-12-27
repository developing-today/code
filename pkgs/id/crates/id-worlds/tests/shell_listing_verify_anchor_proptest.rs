//! Property-based invariant tests for `shell_listing::verification` and `chat_anchor_render`.
//!
//! Guards strict `ShellVerification` parsing, `blake3:` digest validation,
//! `deny_unknown_fields` rejection, and `render_anchor_header` non-leakage,
//! control-character sanitization, fragment formatting, and state markers.

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, REPRODUCED_OUTCOME, SHELL_VERIFICATION_CATEGORY,
    SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification,
};
use proptest::prelude::*;

fn blake3_digest_str() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(|hex| format!("blake3:{hex}"))
}

fn non_empty_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,23}".prop_map(String::from)
}

fn active_link_state() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
    ]
}

proptest! {
    #[test]
    fn shell_verification_roundtrips_through_to_bytes_and_parse(
        name in non_empty_name(),
        version in non_empty_name(),
        art_digest in blake3_digest_str(),
        contract_ver in 1u32..100u32,
        contract_rev in 0u32..100u32,
        contract_digest in blake3_digest_str(),
        report_digest in blake3_digest_str(),
    ) {
        prop_assert_eq!(SHELL_VERIFICATION_CATEGORY, "id-shell-verification-v1");
        prop_assert_eq!(SHELL_VERIFICATION_PROFILE, "id-shell-verification");
        prop_assert_eq!(SHELL_VERIFICATION_PROFILE_VERSION, 1);
        prop_assert_eq!(REPRODUCED_OUTCOME, "reproduced");

        let ver = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version,
                digest: art_digest,
            },
            contract: ListingContractPin {
                version: contract_ver,
                revision: contract_rev,
                digest: contract_digest,
            },
            report: report_digest,
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };

        let bytes = ver
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes valid verification: {err}")))?;
        let parsed = ShellVerification::parse(&bytes)
            .map_err(|err| TestCaseError::fail(format!("parse valid verification: {err}")))?;
        prop_assert_eq!(parsed, ver);
    }

    #[test]
    fn shell_verification_parse_fails_closed_on_invalid_fields_or_unknown_keys(
        name in non_empty_name(),
        version in non_empty_name(),
        art_digest in blake3_digest_str(),
        contract_digest in blake3_digest_str(),
        report_digest in blake3_digest_str(),
        bad_profile in "[a-z]{1,12}",
        bad_outcome in "[a-z]{1,12}",
        bad_hex in "[A-F0-9]{1,32}",
    ) {
        prop_assume!(bad_profile != SHELL_VERIFICATION_PROFILE);
        prop_assume!(bad_outcome != REPRODUCED_OUTCOME);

        let base = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version,
                digest: art_digest,
            },
            contract: ListingContractPin {
                version: 1,
                revision: 0,
                digest: contract_digest,
            },
            report: report_digest,
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };

        // Wrong profile rejected
        let mut wrong_profile = base.clone();
        wrong_profile.profile = bad_profile;
        let b = wrong_profile
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize wrong_profile: {err}")))?;
        prop_assert!(ShellVerification::parse(&b).is_err());

        // Wrong outcome rejected
        let mut wrong_outcome = base.clone();
        wrong_outcome.outcome = bad_outcome;
        let b = wrong_outcome
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize wrong_outcome: {err}")))?;
        prop_assert!(ShellVerification::parse(&b).is_err());

        // Malformed report digest rejected
        let mut bad_digest = base.clone();
        bad_digest.report = format!("blake3:{bad_hex}");
        let b = bad_digest
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize bad_digest: {err}")))?;
        prop_assert!(ShellVerification::parse(&b).is_err());

        // Unknown top-level field rejected (deny_unknown_fields)
        let mut val = serde_json::to_value(&base)
            .map_err(|err| TestCaseError::fail(format!("to_value base: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("extra_field".to_owned(), serde_json::Value::Bool(true));
        }
        let extra_bytes = serde_json::to_vec(&val)
            .map_err(|err| TestCaseError::fail(format!("to_vec extra: {err}")))?;
        prop_assert!(ShellVerification::parse(&extra_bytes).is_err());
    }

    #[test]
    fn render_anchor_header_unbound_always_returns_none(
        target_id in non_empty_name(),
        relation in non_empty_name(),
        surface in prop::option::of("[ -~]{1,24}"),
        part in prop::option::of("[ -~]{1,16}"),
        fragment in prop::option::of("[a-z0-9_-]{1,16}"),
    ) {
        let out = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Unbound,
            surface.as_deref(),
            part.as_deref(),
            fragment.as_deref(),
        );
        prop_assert!(out.is_none());
    }

    #[test]
    fn render_anchor_header_tombstoned_hides_surface_and_unresolved_omits_label(
        target_id in non_empty_name(),
        relation in non_empty_name(),
        secret_surface in "secret_[a-z0-9]{8,16}",
        fragment in prop::option::of("[a-z0-9_-]{1,16}"),
        state in active_link_state(),
    ) {
        let tomb = render_anchor_header(
            &target_id,
            &relation,
            LinkState::Tombstoned,
            Some(&secret_surface),
            Some("part-1"),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("tombstoned header unexpectedly None"))?;
        prop_assert!(tomb.contains("[deleted]("));
        prop_assert!(tomb.ends_with(" [tombstoned]"));
        prop_assert!(!tomb.contains(&secret_surface));

        let unresolved = render_anchor_header(
            &target_id,
            &relation,
            state,
            None,
            Some("ignored-part"),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("unresolved header unexpectedly None"))?;
        prop_assert!(unresolved.starts_with(&format!("anchored: id://{}", target_id)), "assertion failed");
        prop_assert!(!unresolved.contains("ignored-part"));
        prop_assert_eq!(unresolved.ends_with(" [disputed]"), state == LinkState::Disputed);
    }

    #[test]
    fn render_anchor_header_sanitizes_control_chars_and_formats_fragment(
        target_id in non_empty_name(),
        relation in non_empty_name(),
        prefix in "[a-zA-Z0-9]{1,12}",
        suffix in "[a-zA-Z0-9]{1,12}",
        part in prop::option::of("[a-zA-Z0-9]{1,12}"),
        fragment in prop::option::of("[a-z0-9_-]{1,16}"),
        state in active_link_state(),
    ) {
        let dirty_surface = format!("{prefix}\n\r\t{suffix}");
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            Some(&dirty_surface),
            part.as_deref(),
            fragment.as_deref(),
        )
        .ok_or_else(|| TestCaseError::fail("active header unexpectedly None"))?;

        prop_assert!(!rendered.chars().any(char::is_control));
        match &fragment {
            Some(frag) => prop_assert!(rendered.contains(&format!("id://{}#{}", target_id, frag)), "assertion failed"),
            None => prop_assert!(rendered.contains(&format!("id://{})", target_id)), "assertion failed"),
        }
        prop_assert_eq!(rendered.ends_with(" [disputed]"), state == LinkState::Disputed);
    }
}
