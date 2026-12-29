//! Ordering and latest-pointer oracle property tests.
//!
//! Oracles: `clean-order-is-lexicographic`, `prerelease-sandwich`,
//! `latest-is-a-pointer`.

use std::cmp::Ordering;

use fleet_release::grammar::{Sha, Slug, UtcStamp};
use fleet_release::model::{MemBackend, MemWorld};
use fleet_release::plan::GhReleaseSpec;
use fleet_release::store::{Forge, GhReleasePatch};
use fleet_release::version::{BuildMeta, Core, Counter, Line, PreRelease, Tag, Version};
use proptest::prelude::*;

mod common;

proptest! {
    #[test]
    fn oracle_clean_order_is_lexicographic(
        m1 in 0u64..50,
        p1 in 0u64..50,
        m2 in 0u64..50,
        p2 in 0u64..50,
    ) {
        let a = Version::Clean(Core::new(m1, p1));
        let b = Version::Clean(Core::new(m2, p2));
        prop_assert_eq!(
            a.cmp(&b),
            (m1, p1).cmp(&(m2, p2)),
            "oracle: clean-order-is-lexicographic"
        );
        // Cross-line comparison must return None.
        let line_pm = Line::new(common::unit("pm"));
        let tag_pm = Tag { unit: common::unit("pm"), version: a };
        let tag_id = Tag { unit: common::unit("id"), version: b };
        prop_assert_eq!(
            line_pm.compare(&tag_pm, &tag_id),
            None,
            "oracle: clean-order-is-lexicographic cross-line returns None"
        );
    }

    #[test]
    fn oracle_prerelease_sandwich(
        minor in 0u64..30,
        patch in 0u64..30,
        k1 in 1u64..50,
        k2 in 1u64..50,
    ) {
        let prev = Version::Clean(Core::new(minor, patch));
        let next_core = Core::new(minor, patch + 1);
        let next_clean = Version::Clean(next_core);
        let sha1 = Sha::full(&"a".repeat(40)).unwrap();
        let sha2 = Sha::full(&"b".repeat(40)).unwrap();

        let pre1 = Version::Pre {
            core: next_core,
            pre: PreRelease {
                counter: Counter::new(k1).unwrap(),
                meta: BuildMeta {
                    branch: Slug::parse_strict("main").unwrap(),
                    sha: sha1,
                    actor: Slug::parse_strict("drew").unwrap(),
                    datetime: UtcStamp::from_unix_seconds(1_766_000_000),
                    run: None,
                    dirty: false,
                },
            },
        };
        let pre2 = Version::Pre {
            core: next_core,
            pre: PreRelease {
                counter: Counter::new(k2).unwrap(),
                meta: BuildMeta {
                    branch: Slug::parse_strict("feat-other").unwrap(),
                    sha: sha2,
                    actor: Slug::parse_strict("bot").unwrap(),
                    datetime: UtcStamp::from_unix_seconds(1_766_999_999),
                    run: Some((99, 2)),
                    dirty: false,
                },
            },
        };

        prop_assert!(prev < pre1, "oracle: prerelease-sandwich prev < pre");
        prop_assert!(pre1 < next_clean, "oracle: prerelease-sandwich pre < clean");
        prop_assert_eq!(pre1.cmp(&pre2), k1.cmp(&k2), "oracle: prerelease-sandwich numeric counter, metadata ignored");
        if k1 == k2 {
            prop_assert_eq!(pre1.cmp(&pre2), Ordering::Equal);
        }
    }
}

#[test]
fn prerelease_numeric_counter_order_dev2_before_dev10() {
    let core = Core::new(1, 0);
    let make = |k: u64| Version::Pre {
        core,
        pre: PreRelease {
            counter: Counter::new(k).unwrap(),
            meta: BuildMeta {
                branch: Slug::parse_strict("main").unwrap(),
                sha: Sha::full(&"a".repeat(40)).unwrap(),
                actor: Slug::parse_strict("drew").unwrap(),
                datetime: UtcStamp::from_unix_seconds(1_766_000_000),
                run: None,
                dirty: false,
            },
        },
    };
    assert!(
        make(2) < make(10),
        "oracle: prerelease-sandwich dev.2 < dev.10"
    );
}

#[test]
fn oracle_latest_is_a_pointer() {
    let mut world = MemWorld::new(1_766_000_000);
    let c1 = world.commit_on_main("c1");
    common::insert_attested_clean(&mut world, "repo", Core::new(1, 0), &c1, 1, None);
    let before_tags = world.tags.clone();

    let backend = MemBackend::new(world);
    let r = backend
        .create_release(&GhReleaseSpec {
            tag_name: "repo/v0.1.0".to_string(),
            name: "repo/v0.1.0".to_string(),
            body: "r1".to_string(),
            prerelease: false,
            make_latest: true,
            commit: c1.clone(),
        })
        .unwrap();
    assert!(r.make_latest);

    // Unmarking latest does not modify any tag or version ordering.
    backend
        .patch_release(
            r.id,
            &GhReleasePatch {
                prerelease: false,
                make_latest: false,
                body: "r1".to_string(),
            },
        )
        .unwrap();
    backend.with_world(|w| {
        assert_eq!(
            w.tags, before_tags,
            "oracle: latest-is-a-pointer tags untouched"
        );
    });

    // Prerelease can never be marked latest.
    let pre = backend
        .create_release(&GhReleaseSpec {
            tag_name: "repo/v0.1.1-dev.1+main.g".to_string(),
            name: "pre".to_string(),
            body: "pre".to_string(),
            prerelease: true,
            make_latest: true,
            commit: c1,
        })
        .unwrap();
    assert!(
        !pre.make_latest,
        "oracle: latest-is-a-pointer prerelease never latest"
    );
}
