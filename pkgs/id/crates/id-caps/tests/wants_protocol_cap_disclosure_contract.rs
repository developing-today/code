//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::cap_disclosure`.
//!
//! Covers:
//! - `CapabilityDisclosure::from_scan` across all three `discovered_used` wire
//!   states: `unknown`, `certified`, and `not_certified` (`partial_scope` vs
//!   `uncertified_analysis` with `partial.non_authoritative == true`)
//! - Strict catalog validation (`DisclosureError::UnknownRequested`) and
//!   certified subset enforcement (`DisclosureError::UndeclaredUsage`)
//! - `requested_not_observed` returning `Some(requested - used)` only on
//!   certified scans and `None` on `unknown` or `not_certified` scans
//! - `ReleaseCapabilityDisclosure::from_bound_scan` wire envelope
//!   (`format: "id.release-capability-audit.v1"`, 64-hex BLAKE3 digests,
//!   `analyzer_blake3: null` when scan is absent, and `TargetMismatch`
//!   precedence over `DisclosureError`)
//! - `proptest!` algebraic invariants over arbitrary catalog subsets,
//!   uncertified scans, and BLAKE3 digest targets

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Path, PathBuf};

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::used_caps::{UsedCaps, derive_used_caps};
use id_caps::world_caps::UNKNOWN_CAP_USAGE_KEY;
use proptest::prelude::*;

const PLATFORM_FIXTURE: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

const JSON_FIXTURE: &str = r#"## JSON values.
Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
	encode : Json -> Str
	encode = |value| match value {
		String(text) => text
		_ => ""
	}
}
"#;

const CAP_FIXTURE: &str = r#"import Json
Cap := { next : U64 }.{
	empty : Cap
	empty = { next: 0 }

	issue : Cap, Str -> { session : Cap, id : Str }
	issue = |session, cap| { session: session, id: cap }
}
"#;

const APP_HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

fn certified_scan_for(caps: &[&str]) -> Result<UsedCaps, Box<dyn Error>> {
    let mut requests = Vec::new();
    for (idx, cap) in caps.iter().enumerate() {
        requests.push(format!(r#"{{\"id\":\"r{idx}\",\"cap\":\"{cap}\"}}"#));
    }
    let wants_json = format!(r#"{{\"v\":1,\"requests\":[{}]}}"#, requests.join(","));
    let body = format!(
        "init = |_seed| 0\n\nupdate = |model, _pid, _ev| model\n\nwants = |_model| \"{wants_json}\"\n"
    );
    let tree = BTreeMap::from([
        (
            PathBuf::from("/fx/pf/platform.roc"),
            PLATFORM_FIXTURE.to_owned(),
        ),
        (PathBuf::from("/fx/pf/Json.roc"), JSON_FIXTURE.to_owned()),
        (PathBuf::from("/fx/pf/Cap.roc"), CAP_FIXTURE.to_owned()),
        (
            PathBuf::from("/fx/app/main.roc"),
            format!("{APP_HEADER}{body}"),
        ),
    ]);
    let scan = derive_used_caps(&tree, Path::new("/fx/app/main.roc"), None)?;
    Ok(scan)
}

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn hex_digest(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[test]
fn disclosure_distinguishes_unknown_certified_empty_and_not_certified_wire_states()
-> Result<(), Box<dyn Error>> {
    // 1. Missing scan -> state = "unknown", no `caps` field, requested_not_observed = None.
    let unknown = CapabilityDisclosure::from_scan(cap_set(&["time.now"]), None)
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(unknown.requested_not_observed(), None);
    let unknown_json = serde_json::to_value(&unknown)?;
    assert_eq!(unknown_json["requested"]["caps"], serde_json::json!(["time.now"]));
    assert_eq!(
        unknown_json["discovered_used"],
        serde_json::json!({ "state": "unknown" })
    );

    // 2. Certified empty scan -> state = "certified", caps = [], requested_not_observed = Some(requested).
    let empty_scan = certified_scan_for(&[])?;
    assert!(empty_scan.certified());
    let certified_empty = CapabilityDisclosure::from_scan(cap_set(&["time.now"]), Some(&empty_scan))
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        certified_empty.requested_not_observed(),
        Some(cap_set(&["time.now"]))
    );
    let cert_empty_json = serde_json::to_value(&certified_empty)?;
    assert_eq!(
        cert_empty_json["discovered_used"],
        serde_json::json!({ "state": "certified", "caps": [] })
    );

    // 3. Uncertified partial-scope scan -> state = "not_certified", reason = "partial_scope".
    let partial_scan = UsedCaps::new(
        cap_set(&["time.now"]),
        false,
        cap_set(&["main.init"]),
        true,
        BTreeSet::new(),
    )?;
    let partial_disc =
        CapabilityDisclosure::from_scan(cap_set(&["time.now", "chat.say"]), Some(&partial_scan))
            .map_err(|e| format!("{e:?}"))?;
    assert_eq!(partial_disc.requested_not_observed(), None);
    let partial_json = serde_json::to_value(&partial_disc)?;
    assert_eq!(
        partial_json["discovered_used"],
        serde_json::json!({
            "state": "not_certified",
            "reason": "partial_scope",
            "partial": {
                "non_authoritative": true,
                "caps": ["time.now"]
            }
        })
    );

    // 4. Uncertified whole-world dynamic scan -> state = "not_certified", reason = "uncertified_analysis".
    let dynamic_scan = UsedCaps::new(
        cap_set(&["time.now", UNKNOWN_CAP_USAGE_KEY]),
        false,
        cap_set(&["main.init"]),
        false,
        BTreeSet::new(),
    )?;
    let dynamic_disc =
        CapabilityDisclosure::from_scan(cap_set(&["time.now"]), Some(&dynamic_scan))
            .map_err(|e| format!("{e:?}"))?;
    assert_eq!(dynamic_disc.requested_not_observed(), None);
    let dynamic_json = serde_json::to_value(&dynamic_disc)?;
    assert_eq!(dynamic_json["discovered_used"]["state"], "not_certified");
    assert_eq!(
        dynamic_json["discovered_used"]["reason"],
        "uncertified_analysis"
    );
    assert_eq!(
        dynamic_json["discovered_used"]["partial"]["non_authoritative"],
        true
    );
    assert!(dynamic_json["discovered_used"].get("caps").is_none());
    Ok(())
}

#[test]
fn disclosure_enforces_catalog_membership_and_certified_subset() -> Result<(), Box<dyn Error>> {
    // Unknown requested capability names are rejected before inspecting the scan.
    let unknown_err = CapabilityDisclosure::from_scan(
        cap_set(&["time.now", "bogus.cap.a", "bogus.cap.b"]),
        None,
    );
    assert_eq!(
        unknown_err,
        Err(DisclosureError::UnknownRequested(cap_set(&[
            "bogus.cap.a",
            "bogus.cap.b",
        ])))
    );

    // Certified scan using capabilities outside requested fails with UndeclaredUsage.
    let used_two = certified_scan_for(&["time.now", "http.fetch"])?;
    let undeclared_err =
        CapabilityDisclosure::from_scan(cap_set(&["time.now"]), Some(&used_two));
    assert_eq!(
        undeclared_err,
        Err(DisclosureError::UndeclaredUsage(cap_set(&["http.fetch"])))
    );

    // Certified scan subset of requested succeeds and reports exact requested_not_observed.
    let ok_disc = CapabilityDisclosure::from_scan(
        cap_set(&["time.now", "http.fetch", "chat.say"]),
        Some(&used_two),
    )
    .map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        ok_disc.requested_not_observed(),
        Some(cap_set(&["chat.say"]))
    );
    let ok_json = serde_json::to_value(&ok_disc)?;
    assert_eq!(
        ok_json["discovered_used"],
        serde_json::json!({
            "state": "certified",
            "caps": ["http.fetch", "time.now"]
        })
    );
    Ok(())
}

#[test]
fn release_capability_disclosure_binds_digests_and_prioritizes_target_mismatch()
-> Result<(), Box<dyn Error>> {
    let target = ReleaseAuditTarget {
        release: [0xAB; 32],
        program: [0xCD; 32],
    };

    // Missing scan: format is pinned, analyzer_blake3 is null, disclosure is unknown.
    let no_scan = ReleaseCapabilityDisclosure::from_bound_scan(
        target,
        cap_set(&["chat.say"]),
        None,
    )
    .map_err(|e| format!("{e:?}"))?;
    let no_scan_json = serde_json::to_value(&no_scan)?;
    assert_eq!(no_scan_json["format"], "id.release-capability-audit.v1");
    assert_eq!(no_scan_json["release_blake3"], hex_digest(target.release));
    assert_eq!(no_scan_json["program_blake3"], hex_digest(target.program));
    assert!(no_scan_json["analyzer_blake3"].is_null());
    assert_eq!(
        no_scan_json["disclosure"]["discovered_used"],
        serde_json::json!({ "state": "unknown" })
    );

    // Matching target with certified scan populates analyzer_blake3 and certified disclosure.
    let scan = certified_scan_for(&["chat.say"])?;
    let bound = BoundCapabilityScan {
        target,
        analyzer: [0xEF; 32],
        used: &scan,
    };
    let report = ReleaseCapabilityDisclosure::from_bound_scan(
        target,
        cap_set(&["chat.say", "time.now"]),
        Some(bound),
    )
    .map_err(|e| format!("{e:?}"))?;
    let report_json = serde_json::to_value(&report)?;
    assert_eq!(report_json["format"], "id.release-capability-audit.v1");
    assert_eq!(report_json["analyzer_blake3"], hex_digest([0xEF; 32]));
    assert_eq!(
        report_json["disclosure"]["discovered_used"],
        serde_json::json!({ "state": "certified", "caps": ["chat.say"] })
    );

    // TargetMismatch must take precedence even when requested contains unknown names.
    let wrong_target = ReleaseAuditTarget {
        release: [0x11; 32],
        program: target.program,
    };
    let mismatched_bound = BoundCapabilityScan {
        target: wrong_target,
        analyzer: [0xEF; 32],
        used: &scan,
    };
    let mismatch_err = ReleaseCapabilityDisclosure::from_bound_scan(
        target,
        cap_set(&["not.in.catalog"]),
        Some(mismatched_bound),
    );
    assert_eq!(mismatch_err, Err(ReleaseDisclosureError::TargetMismatch));

    // Matching target with unknown requested name wraps DisclosureError.
    let wrapped_err = ReleaseCapabilityDisclosure::from_bound_scan(
        target,
        cap_set(&["not.in.catalog"]),
        Some(bound),
    );
    assert_eq!(
        wrapped_err,
        Err(ReleaseDisclosureError::Disclosure(
            DisclosureError::UnknownRequested(cap_set(&["not.in.catalog"]))
        ))
    );
    Ok(())
}

const SAMPLE_CAPS: &[&str] = &[
    "layout.self",
    "time.now",
    "players",
    "chat.say",
    "records.read",
    "http.fetch",
];

fn subset_strategy(include_unknown: bool) -> impl Strategy<Value = BTreeSet<String>> {
    let mut pool: Vec<&'static str> = SAMPLE_CAPS.to_vec();
    if include_unknown {
        pool.push(UNKNOWN_CAP_USAGE_KEY);
    }
    prop::collection::btree_set(prop::sample::select(pool), 0..=5)
        .prop_map(|set| set.into_iter().map(str::to_owned).collect())
}

proptest! {
    #[test]
    fn prop_uncertified_disclosure_never_claims_authoritative_caps_or_not_observed(
        requested in subset_strategy(false),
        used in subset_strategy(true),
        partial in any::<bool>(),
    ) {
        let scan = UsedCaps::new(used.clone(), false, cap_set(&["main.init"]), partial, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let disclosure = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan))
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        prop_assert_eq!(disclosure.requested_not_observed(), None);

        let wire = serde_json::to_value(&disclosure)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let disc = &wire["discovered_used"];
        prop_assert_eq!(&disc["state"], "not_certified");
        prop_assert!(disc.get("caps").is_none());
        prop_assert_eq!(
            &disc["reason"],
            if partial { "partial_scope" } else { "uncertified_analysis" }
        );
        prop_assert_eq!(&disc["partial"]["non_authoritative"], &serde_json::json!(true));
        let expected_caps: Vec<String> = used.into_iter().collect();
        prop_assert_eq!(&disc["partial"]["caps"], &serde_json::json!(expected_caps));
    }

    #[test]
    fn prop_release_audit_digests_always_encode_as_64_lowercase_hex(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        requested in subset_strategy(false),
    ) {
        let target = ReleaseAuditTarget { release, program };
        let scan = UsedCaps::new(BTreeSet::new(), false, cap_set(&["main.init"]), true, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let bound = BoundCapabilityScan {
            target,
            analyzer,
            used: &scan,
        };
        let report = ReleaseCapabilityDisclosure::from_bound_scan(target, requested, Some(bound))
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let wire = serde_json::to_value(&report)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(&wire["format"], "id.release-capability-audit.v1");
        prop_assert_eq!(&wire["release_blake3"], &serde_json::json!(hex_digest(release)));
        prop_assert_eq!(&wire["program_blake3"], &serde_json::json!(hex_digest(program)));
        prop_assert_eq!(&wire["analyzer_blake3"], &serde_json::json!(hex_digest(analyzer)));
    }
}
