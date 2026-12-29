//! Cross-module property-based tests for `library_manifest` and `cap_agreement`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T09:46:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T03:46:57-06:00
//! - Randomization seed: Gemini|2026-12-27T09:46:57Z|2026-12-27T03:46:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, evaluate_requirements,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

/// The catalog version a `time.now` requirement may pin: the manifest
/// parser refuses any pin that differs from the catalog's own version
/// (#5956 §1), so the only admissible pin is the catalog version itself.
fn time_now_catalog_version() -> u32 {
    PRODUCTION_CATALOG_ENTRIES
        .iter()
        .find(|e| e.name == "time.now")
        .map_or(1, |e| e.version)
}

fn render_manifest(
    name: &str,
    version: &str,
    include_time: bool,
    time_pin: Option<u32>,
    include_records: bool,
) -> String {
    let mut reqs = Vec::new();
    if include_time {
        if let Some(pin) = time_pin {
            reqs.push(format!("        requires \"time.now\" version={pin}"));
        } else {
            reqs.push("        requires \"time.now\"".to_owned());
        }
    }
    if include_records {
        reqs.push("        requires \"records.read\"".to_owned());
    }
    let platform_block = if reqs.is_empty() {
        String::new()
    } else {
        format!("    platform {{\n{}\n    }}\n", reqs.join("\n"))
    };
    format!(
        "library \"{name}\" version=\"{version}\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"blake3:9f2\"\n    license \"MIT\"\n{platform_block}}}\n"
    )
}

proptest! {
    #[test]
    fn library_manifest_parse_purity_and_pin_invariants(
        name in "[a-z][a-z0-9-]{1,12}",
        major in 0_u32..10_u32,
        minor in 0_u32..20_u32,
        include_time in any::<bool>(),
        pin in prop::option::of(Just(time_now_catalog_version())),
        include_records in any::<bool>(),
    ) {
        let version = format!("{major}.{minor}.0");
        let text = render_manifest(&name, &version, include_time, pin, include_records);
        let parsed = LibraryManifest::parse(&text);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.as_str(), name.as_str());
            prop_assert_eq!(m.kind, LibraryKind::SourceLibrary);
            prop_assert_eq!(m.build_mode, BuildMode::CompileIn);
            prop_assert_eq!(m.is_pure(), !include_time && !include_records);
            prop_assert_eq!(m.requires("time.now"), include_time);
            prop_assert_eq!(m.requires("records.read"), include_records);
            if include_time {
                prop_assert_eq!(m.pinned_version("time.now"), pin);
            } else {
                prop_assert_eq!(m.pinned_version("time.now"), None);
            }
            prop_assert!(!m.is_url_library());
            prop_assert!(!m.has_migrations());
        }
    }

    #[test]
    fn cross_module_manifest_requirements_negotiate_symmetric_agreement(
        name in "[a-z][a-z0-9-]{1,10}",
        include_time in any::<bool>(),
        include_records in any::<bool>(),
        seq in 1_u64..10_000_u64,
        session_seed in any::<[u8; 32]>(),
    ) {
        let text = render_manifest(&name, "1.0.0", include_time, Some(1), include_records);
        let manifest = LibraryManifest::parse(&text).unwrap();

        let mut atoms = vec![CapExpr::atom("Screen")];
        for req_name in manifest.requirement_names() {
            atoms.push(CapExpr::atom(req_name));
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(atoms),
            optional: Vec::new(),
        };

        let mut offer_names = vec!["Screen"];
        if include_time {
            offer_names.push("time.now");
        }
        if include_records {
            offer_names.push("records.read");
        }
        let offer_set = CapOfferSet::from_names(offer_names);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer_set,
            client_offers: &offer_set,
            user_denied: &denied,
            release_digest: "sha256:rel-prop-v1",
        };
        let outcome = evaluate_requirements(&doc, &ctx);

        let agreement_a = SessionCapabilityAgreement::from_outcome(
            &name,
            "sha256:rel-prop-v1",
            "prop-profile",
            &outcome,
            vec!["spec-b".to_owned(), "spec-a".to_owned(), "spec-a".to_owned()],
            Some(session_seed),
            seq,
        );
        let agreement_b = SessionCapabilityAgreement::from_outcome(
            &name,
            "sha256:rel-prop-v1",
            "prop-profile",
            &outcome,
            vec!["spec-a".to_owned(), "spec-b".to_owned()],
            Some(session_seed),
            seq,
        );
        prop_assert!(agreement_a.is_ok());
        prop_assert!(agreement_b.is_ok());
        if let (Ok(a), Ok(b)) = (agreement_a, agreement_b) {
            prop_assert_eq!(a.verify_integrity(), Ok(()));
            prop_assert_eq!(a.matches_peer(&b), Ok(()));
            prop_assert_eq!(a.agreement_hash_hex().len(), 64);
            prop_assert_eq!(a.agreement_hash_hex(), b.agreement_hash_hex());

            let diff = diff_agreements(&a, &b, None);
            prop_assert!(diff.is_equivalent());
            prop_assert!(!diff.has_widening());
            prop_assert!(!diff.has_narrowing());
            prop_assert!(diff.is_strictly_narrower_or_equal());

            let decision = evaluate_approval_policy(
                &a,
                &b,
                None,
                None,
                None,
                &SilentNarrowingPolicy::default(),
            );
            prop_assert!(decision.is_auto_approved());
        }
    }
}
