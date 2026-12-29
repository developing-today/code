//! Property-based tests for `library_manifest` and `cap_notice` (`id-caps`).
//!
//! Covers KDL library manifest purity/kind/build-mode parsing, fail-closed
//! rejection of invalid kinds, `PlatformRequirement::is_pinned`, grant-on-use
//! honesty-line invariants, `uncomputable_notice` fail-closed guarantees, and
//! `apply_choice` per-class denial and re-baselining laws.

use std::collections::BTreeSet;

use id_caps::cap_notice::{
    CapNotice, GRANT_ON_USE_HONESTY_LINE, NoticeChoice, NoticeLine, apply_choice,
    honesty_line_for_policy, uncomputable_notice,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_semver() -> impl Strategy<Value = String> {
    (0_u16..20, 0_u16..50, 0_u16..50).prop_map(|(a, b, c)| format!("{a}.{b}.{c}"))
}

fn arb_hex() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,32}"
}

fn arb_valid_kind_mode() -> impl Strategy<Value = (LibraryKind, BuildMode)> {
    prop_oneof![
        Just((LibraryKind::DllLibrary, BuildMode::Dll)),
        Just((LibraryKind::SourceLibrary, BuildMode::CompileIn)),
        Just((LibraryKind::SourceLibrary, BuildMode::Dual)),
    ]
}

fn arb_choice() -> impl Strategy<Value = NoticeChoice> {
    prop_oneof![
        Just(NoticeChoice::ConnectOnce),
        Just(NoticeChoice::ConnectAndRemember),
        Just(NoticeChoice::DontConnect),
    ]
}

proptest! {
    /// Pure library manifests with agreeing kind/build-mode parse cleanly and report structural purity.
    #[test]
    fn pure_library_manifest_parses_with_consistent_accessors(
        name in arb_ident(),
        version in arb_semver(),
        hash_hex in arb_hex(),
        (kind, mode) in arb_valid_kind_mode(),
    ) {
        let kdl = format!(
            "library \"{name}\" version=\"{version}\" {{\n    kind \"{}\"\n    build-mode \"{}\"\n    hash \"blake3:{hash_hex}\"\n    license \"MIT\"\n}}\n",
            kind.as_str(),
            mode.as_str(),
        );
        let parsed = match LibraryManifest::parse(&kdl) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("valid manifest rejected: {err}"))),
        };
        prop_assert_eq!(parsed.name.as_str(), name.as_str());
        prop_assert_eq!(parsed.version.as_str(), version.as_str());
        prop_assert_eq!(parsed.kind, kind);
        prop_assert_eq!(parsed.build_mode, mode);
        prop_assert!(parsed.is_pure());
        prop_assert!(parsed.is_structurally_pure(&PROVIDER_REGISTRY));
        prop_assert!(parsed.requirement_names().is_empty());
        prop_assert!(!parsed.has_migrations());
        prop_assert!(!parsed.is_url_library());
        prop_assert!(!parsed.requires("time.now"));
        prop_assert_eq!(parsed.pinned_version("time.now"), None);
    }

    /// Any non-library kind (including `"world"`) is refused fail-closed by `LibraryManifest::parse`.
    #[test]
    fn library_manifest_rejects_invalid_kind(
        name in arb_ident(),
        bad_kind in prop_oneof![Just(String::from("world")), "invalid_[a-z]{3,10}"],
    ) {
        let kdl = format!(
            "library \"{name}\" version=\"1.0.0\" {{\n    kind \"{bad_kind}\"\n    build-mode \"dll\"\n    hash \"blake3:deadbeef\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&kdl).is_err());
    }

    /// `PlatformRequirement::is_pinned` agrees with `version_pin.is_some()`.
    #[test]
    fn platform_requirement_is_pinned_matches_option(
        name in arb_ident(),
        pin in prop::option::of(1_u32..=100),
    ) {
        let req = PlatformRequirement {
            name,
            version_pin: pin,
        };
        prop_assert_eq!(req.is_pinned(), pin.is_some());
    }

    /// `honesty_line_for_policy` returns the standing line exclusively for `"grant-on-use"`.
    #[test]
    fn honesty_line_only_for_grant_on_use(policy in "[a-z-]{1,20}") {
        let line = honesty_line_for_policy(&policy);
        if policy == "grant-on-use" {
            prop_assert_eq!(line, Some(GRANT_ON_USE_HONESTY_LINE));
        } else {
            prop_assert_eq!(line, None);
        }
    }

    /// `uncomputable_notice` always prompts with a load-bearing deniable client line and no server lines.
    #[test]
    fn uncomputable_notice_fails_closed(
        world_name in arb_ident(),
        is_grant_on_use in any::<bool>(),
    ) {
        let policy = if is_grant_on_use {
            "grant-on-use"
        } else {
            "strict"
        };
        let notice = uncomputable_notice(&world_name, policy);
        prop_assert_eq!(notice.world_name, world_name);
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, is_grant_on_use);
        prop_assert!(notice.server_side.is_empty());
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert!(notice.client_side[0].deniable);
        prop_assert!(notice.client_side[0].load_bearing);
        prop_assert!(notice.deniable_classes().contains(notice.client_side[0].class.as_str()));
    }

    /// `apply_choice` enforces load-bearing denial refusal, ignores server-side denials,
    /// and re-baselines strictly to `new \ denied_deniable` only on `ConnectAndRemember`.
    #[test]
    fn apply_choice_enforces_denial_and_rebaseline_rules(
        choice in arb_choice(),
        deny_load_bearing in any::<bool>(),
        deny_optional in any::<bool>(),
        deny_server in any::<bool>(),
    ) {
        let notice = CapNotice {
            world_name: String::from("test-world"),
            client_side: vec![
                NoticeLine {
                    class: String::from("client.required"),
                    message: String::from("Required client capability"),
                    deniable: true,
                    load_bearing: true,
                },
                NoticeLine {
                    class: String::from("client.optional"),
                    message: String::from("Optional client capability"),
                    deniable: true,
                    load_bearing: false,
                },
            ],
            server_side: vec![NoticeLine {
                class: String::from("server.only"),
                message: String::from("Server disclosure"),
                deniable: false,
                load_bearing: false,
            }],
            fetch_sources: Vec::new(),
            grant_on_use: false,
            uncomputable: false,
        };

        let new_set: BTreeSet<String> = [
            String::from("client.required"),
            String::from("client.optional"),
            String::from("server.only"),
        ]
        .into_iter()
        .collect();

        let mut denied: BTreeSet<&str> = BTreeSet::new();
        if deny_load_bearing {
            denied.insert("client.required");
        }
        if deny_optional {
            denied.insert("client.optional");
        }
        if deny_server {
            denied.insert("server.only");
        }

        let applied = apply_choice(choice, &notice, &new_set, &denied);
        match choice {
            NoticeChoice::DontConnect => {
                prop_assert!(!applied.connects);
                prop_assert_eq!(applied.remembered, None);
                prop_assert!(!applied.load_bearing_refusal);
            }
            NoticeChoice::ConnectOnce => {
                if deny_load_bearing {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.load_bearing_refusal);
                    prop_assert_eq!(applied.remembered, None);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                    prop_assert_eq!(applied.remembered, None);
                }
            }
            NoticeChoice::ConnectAndRemember => {
                if deny_load_bearing {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.load_bearing_refusal);
                    prop_assert_eq!(applied.remembered, None);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                    let mut expected = new_set;
                    if deny_optional {
                        expected.remove("client.optional");
                    }
                    // Server-side denials are never deniable and must not be stripped.
                    prop_assert_eq!(applied.remembered, Some(expected));
                }
            }
        }
    }
}
