//! Grammar, domain, and build-metadata oracle property tests.
//!
//! Oracles: `major-pinned-zero`, `single-tag-form`, `clean-tag-shape`,
//! `metadata-field-order`.

use std::collections::BTreeSet;

use fleet_release::grammar::{
    Sha, Slug, TagParseError, UnitName, UtcStamp, format_build_meta, format_tag, is_clean_tag,
    parse_build_meta, parse_core, parse_tag, slugify,
};
use fleet_release::ledger::LedgerState;
use fleet_release::plan::TagState;
use fleet_release::store::{RawTag, RepoSnapshot};
use fleet_release::version::{BuildMeta, Core, Counter, PreRelease, Tag, Version};
use proptest::prelude::*;

mod common;

fn arb_unit_str() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("repo".to_string()),
        Just("fleet".to_string()),
        Just("pm".to_string()),
        Just("id".to_string()),
        Just("mcpx".to_string()),
        Just("ledger-svc".to_string()),
    ]
}

fn arb_sha40() -> impl Strategy<Value = String> {
    "[0-9a-f]{40}".prop_map(|s| s)
}

fn arb_slug_safe() -> impl Strategy<Value = Slug> {
    prop_oneof![
        Just("main"),
        Just("drew"),
        Just("feat-flags-ui"),
        Just("dirty"),
        Just("dt20261215t121500z"),
        Just("g1234567"),
        Just("run99"),
        Just("a1"),
        Just("agent-next-20"),
    ]
    .prop_map(|s| Slug::parse_strict(s).unwrap())
}

proptest! {
    #[test]
    fn oracle_major_pinned_zero(major in 1u64..1000, minor in 0u64..100, patch in 0u64..100) {
        let non_zero = format!("{major}.{minor}.{patch}");
        prop_assert_eq!(
            parse_core(&non_zero),
            Err(TagParseError::MajorNotZero(major.to_string())),
            "oracle: major-pinned-zero must reject non-zero major '{}'",
            non_zero
        );
        let zero = format!("0.{minor}.{patch}");
        let parsed = parse_core(&zero).expect("oracle: major-pinned-zero accepts 0.m.p");
        prop_assert_eq!(parsed, Core { minor, patch });
        // Overflow check never wraps to a different major.
        prop_assert_eq!(Core::new(u64::MAX, patch).bump_minor(), None);
        prop_assert_eq!(Core::new(minor, u64::MAX).bump_patch(), None);
    }

    #[test]
    fn oracle_clean_tag_shape(
        unit in arb_unit_str(),
        minor in 0u64..500,
        patch in 0u64..500,
        suffix in prop_oneof![
            Just(""),
            Just("-dev.1+main.g1234567.drew.dt20261215t121500z"),
            Just("+build"),
            Just("-rc.1"),
        ]
    ) {
        let raw = format!("{unit}/v0.{minor}.{patch}{suffix}");
        let clean = is_clean_tag(&raw);
        prop_assert_eq!(
            clean,
            suffix.is_empty(),
            "oracle: clean-tag-shape mismatch for '{}'",
            raw
        );
        if suffix.is_empty() {
            let parsed = parse_tag(&raw).expect("clean tag parses");
            prop_assert_eq!(format_tag(&parsed), raw, "oracle: clean-tag-shape round-trip");
        }
    }

    #[test]
    fn oracle_metadata_field_order(
        branch in arb_slug_safe(),
        sha_hex in arb_sha40(),
        actor in arb_slug_safe(),
        secs in 1_700_000_000u64..1_800_000_000u64,
        run in prop::option::of((1u64..100_000, 1u32..5)),
        dirty in any::<bool>(),
    ) {
        let meta = BuildMeta {
            branch: branch.clone(),
            sha: Sha::full(&sha_hex).unwrap(),
            actor: actor.clone(),
            datetime: UtcStamp::from_unix_seconds(secs),
            run,
            dirty,
        };
        let canonical = format_build_meta(&meta);
        let parsed = parse_build_meta(&canonical)
            .expect("oracle: metadata-field-order canonical form parses");
        prop_assert_eq!(parsed, meta.clone(), "oracle: metadata-field-order round-trip");

        // Full tag round-trip with positional metadata.
        let tag = Tag {
            unit: UnitName::new("pm").unwrap(),
            version: Version::Pre {
                core: Core::new(1, 0),
                pre: PreRelease {
                    counter: Counter::ONE,
                    meta: meta.clone(),
                },
            },
        };
        let rendered = format_tag(&tag);
        prop_assert_eq!(parse_tag(&rendered).unwrap(), tag);

        // Swapping actor and timestamp (out of order) must be rejected.
        let swapped = format!(
            "{}.g{}.dt{}.{}",
            branch.as_str(),
            sha_hex,
            meta.datetime.as_str(),
            actor.as_str()
        );
        prop_assert!(
            parse_build_meta(&swapped).is_err(),
            "oracle: metadata-field-order must reject swapped order '{}'",
            swapped
        );

        // Duplicated dirty marker must be rejected.
        if dirty {
            let dup = format!("{canonical}.dirty");
            prop_assert!(
                parse_build_meta(&dup).is_err(),
                "oracle: metadata-field-order must reject duplicate dirty '{}'",
                dup
            );
        }

        // Omitting timestamp must be rejected.
        let missing_dt = format!("{}.g{}.{}", branch.as_str(), sha_hex, actor.as_str());
        prop_assert!(
            parse_build_meta(&missing_dt).is_err(),
            "oracle: metadata-field-order must reject missing timestamp"
        );
    }

    #[test]
    fn oracle_single_tag_form(minor in 0u64..20, patch in 0u64..20) {
        let mut world = fleet_release::model::MemWorld::new(1_766_000_000);
        let sha = world.commit_on_main("c1");
        common::insert_attested_clean(&mut world, "fleet", Core::new(minor, patch), &sha, 1, None);
        let clean_snap = RepoSnapshot {
            tags: world.tags.clone(),
            main_head: sha.clone(),
            ledger_tip: None,
            ledger: LedgerState::empty(),
        };

        // Add non-conforming decoys (bare vX.Y.Z, fleet-static-*, id-launchpad-v*, leading zeros, major!=0).
        let decoys = [
            "v1.2.7",
            "0.9.9",
            "fleet-static-dcfb358",
            "id-launchpad-v0.10.1",
            "pm-console-android-v21958568",
            "fleet/v1.0.0",
            "fleet/v01.2.3",
            "fleet/v0.1",
            "v1.2.3-test.beta-1",
            "archive/2026-10-27/overlaypkg",
        ];
        let mut noisy_tags = world.tags.clone();
        for d in decoys {
            noisy_tags.insert(
                d.to_string(),
                RawTag {
                    tag_oid: sha.to_string(),
                    commit: sha.clone(),
                    annotated: true,
                    annotation: Some("decoy".to_string()),
                },
            );
        }
        let noisy_snap = RepoSnapshot {
            tags: noisy_tags,
            main_head: sha,
            ledger_tip: None,
            ledger: LedgerState::empty(),
        };

        let known: BTreeSet<UnitName> = [common::unit("fleet")].into_iter().collect();
        let (ts_clean, _) = TagState::build(&clean_snap, &known, &[]);
        let (ts_noisy, _) = TagState::build(&noisy_snap, &known, &[]);
        prop_assert_eq!(
            ts_clean.last_clean(&common::unit("fleet")).map(|(c, _)| c),
            ts_noisy.last_clean(&common::unit("fleet")).map(|(c, _)| c),
            "oracle: single-tag-form decoy tags must be ignored"
        );
        prop_assert_eq!(ts_clean.total_tag_count(), ts_noisy.total_tag_count());
    }
}

#[test]
fn slugify_examples_and_empty_refusal() {
    assert_eq!(slugify("feat/flags-ui").unwrap(), "feat-flags-ui");
    assert_eq!(slugify("Drew").unwrap(), "drew");
    assert_eq!(slugify("agent-next/20").unwrap(), "agent-next-20");
    assert_eq!(slugify("a".repeat(80).as_str()).unwrap().len(), 39);
    assert_eq!(slugify("///___---"), Err(TagParseError::EmptySlug));
    assert_eq!(slugify(""), Err(TagParseError::EmptySlug));
}

#[test]
fn leading_zeros_and_uppercase_rejected() {
    assert!(parse_tag("fleet/v0.01.0").is_err());
    assert!(parse_tag("fleet/v0.1.00").is_err());
    assert!(parse_tag("Fleet/v0.1.0").is_err());
    assert!(parse_tag("fleet/v0.1.0-dev.0+main.g1234567.drew.dt20261215T121500Z").is_err());
    assert!(parse_tag("fleet/v0.1.0-dev.01+main.g1234567.drew.dt20261215T121500Z").is_err());
    assert!(parse_tag("fleet/v0.1.0-dev.1+main.g1234567.drew.dt20261215T121500Z").is_ok());
}
