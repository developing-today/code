//! Property-based tests for `storage_needs` and `roc_cap_req` invariants.
//!
//! Covers `NeedKind`/`JournalOrdering` parsing, location-field refusal,
//! need-name bounds, blob/scratch validation in `storage_needs`, and tag
//! injectivity, pure-empty omission, order/duplicate invariance, and atomic
//! pair composition in `roc_cap_req`.

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, STORAGE_NEEDS_SCHEMA,
    StorageNeedsError, storage_needs_from_app_toml,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn doc_from_caps(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: Vec::new(),
    }
}

proptest! {
    #[test]
    fn storage_needs_location_fields_always_refused(
        need_name in "[a-z][a-z0-9_]{0,16}",
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        max_bytes in 1u64..=1_048_576u64,
    ) {
        let loc_field = LOCATION_FIELDS[loc_idx];
        let toml = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n{loc_field} = \"/tmp/forbidden\"\n"
        );
        let res = storage_needs_from_app_toml(&toml);
        prop_assert!(matches!(
            res,
            Err(StorageNeedsError::LocationField { ref need, ref field })
                if need == &need_name && field == loc_field
        ));
    }

    #[test]
    fn storage_needs_valid_scratch_and_blob_bounds(
        need_name in "[a-z][a-z0-9_]{0,20}",
        max_total in 1u64..=1_000_000u64,
        extra in 1u64..=1_000u64,
        required in any::<bool>(),
    ) {
        // Valid ephemeral scratch parses and respects required flag.
        let scratch_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_total}\nrequired = {required}\n"
        );
        let parsed = match storage_needs_from_app_toml(&scratch_toml) {
            Ok(parsed) => parsed,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected parse error: {err}"))),
        };
        prop_assert_eq!(parsed.needs.len(), 1);
        let entry = match parsed.needs.get(&need_name) {
            Some(entry) => entry,
            None => return Err(TestCaseError::fail("expected parsed need entry")),
        };
        prop_assert_eq!(entry.required, required);
        prop_assert_eq!(entry.spec.kind(), NeedKind::EphemeralSessionScratch);
        prop_assert!(!entry.spec.kind().is_durable());

        // BlobQuota with max_object_bytes > max_total_bytes fails closed.
        let bad_obj = max_total.saturating_add(extra);
        let bad_blob_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {max_total}\nmax_object_bytes = {bad_obj}\naccess = \"private_world\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_blob_toml),
            Err(StorageNeedsError::ObjectExceedsTotal { ref need }) if need == &need_name
        ));

        // Scratch declaring survives_restart = true fails closed.
        let bad_scratch_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_total}\nsurvives_restart = true\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_scratch_toml),
            Err(StorageNeedsError::ScratchSurvivesRestart { ref need }) if need == &need_name
        ));
    }

    #[test]
    fn storage_needs_invalid_names_fail_closed(
        bad_prefix in "[A-Z0-9_]",
        tail in "[a-z0-9_]{0,10}",
        too_long in "[a-z]{65,80}",
    ) {
        let bad_name = format!("{bad_prefix}{tail}");
        let toml_bad = format!(
            "[storage.needs.\"{bad_name}\"]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&toml_bad),
            Err(StorageNeedsError::InvalidName(_))
        ));

        prop_assert!(too_long.len() > MAX_NEED_NAME_BYTES);
        let toml_long = format!(
            "[storage.needs.{too_long}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&toml_long),
            Err(StorageNeedsError::InvalidName(_))
        ));
    }

    #[test]
    fn roc_cap_req_compose_is_order_and_duplicate_invariant(
        caps in prop::collection::vec(
            prop::sample::select(vec!["time.now", "random.u64"]),
            1..12,
        )
    ) {
        let mut canonical = caps.clone();
        canonical.sort_unstable();
        canonical.dedup();

        let composed = match compose_capability_declarations(
            &doc_from_caps(&caps),
            PurityLevel::UnscopedImpure,
        ) {
            Ok(Some(decls)) => decls,
            Ok(None) => return Err(TestCaseError::fail("non-empty surface must not return None")),
            Err(err) => return Err(TestCaseError::fail(format!("unexpected compose error: {err}"))),
        };
        let canonical_composed = match compose_capability_declarations(
            &doc_from_caps(&canonical),
            PurityLevel::UnscopedImpure,
        ) {
            Ok(Some(decls)) => decls,
            Ok(None) => return Err(TestCaseError::fail("canonical non-empty surface must not return None")),
            Err(err) => return Err(TestCaseError::fail(format!("unexpected canonical compose error: {err}"))),
        };

        prop_assert_eq!(&composed, &canonical_composed);
        prop_assert!(composed.cap_result.contains("Refused({ code : Str })"));

        for name in ["time.now", "random.u64"] {
            let cap = match CapName::parse(name) {
                Ok(cap) => cap,
                Err(err) => return Err(TestCaseError::fail(format!("CapName::parse failed: {err}"))),
            };
            let present = canonical.contains(&name);
            prop_assert_eq!(composed.has_request_tag(cap), present);
            prop_assert_eq!(composed.has_result_tag(cap), present);
        }
    }
}

#[test]
fn storage_needs_enums_and_roc_cap_req_tag_injectivity_and_atomicity() {
    assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");
    for kind in NeedKind::ALL {
        assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        assert_eq!(kind.is_durable(), kind != NeedKind::EphemeralSessionScratch);
    }
    assert_eq!(NeedKind::parse("nonexistent_kind"), None);

    for ordering in JournalOrdering::ALL {
        assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
    }
    assert_eq!(JournalOrdering::parse("nonexistent_ordering"), None);

    // Tag injectivity and prefix disjointness across all registered capabilities.
    let mut req_tags = BTreeSet::new();
    let mut res_tags = BTreeSet::new();
    for entry in PROVIDER_REGISTRY.entries() {
        if entry.name == "RegistryProbe" {
            continue;
        }
        let Ok(cap) = CapName::parse(entry.name) else {
            assert!(false, "registered non-probe provider must parse as CapName");
            return;
        };
        let req = request_tag_name(cap);
        let res = result_tag_name(cap);
        assert!(req.starts_with("Req"));
        assert!(res.starts_with("Got"));
        assert!(req_tags.insert(req));
        assert!(res_tags.insert(res));
    }
    assert!(req_tags.is_disjoint(&res_tags));

    // Empty pure surface omits declarations; non-pure empty fails closed.
    let empty = doc_from_caps(&[]);
    assert!(matches!(
        compose_capability_declarations(&empty, PurityLevel::L1Pure),
        Ok(None)
    ));
    assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());

    // Unsupported result schema fails closed atomically (no partial pair).
    let mixed = doc_from_caps(&["time.now", "http.fetch"]);
    assert!(compose_capability_declarations(&mixed, PurityLevel::UnscopedImpure).is_err());
    assert!(generate_cap_req(&doc_from_caps(&["RegistryProbe"]), PurityLevel::UnscopedImpure).is_err());
}
