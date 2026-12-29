#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `world_telnet` and `world_template`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/world_telnet.rs`
//! - `pkgs/id/crates/id-worlds/src/world_template.rs`

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::world::{JournalEntry, Participant};
use id_worlds::world_telnet::{
    DO, IAC, OPT_ECHO, OPT_NAWS, OPT_SGA, OPT_TTYPE, SB, SE, TTYPE_IS, TelnetClientState,
    TelnetSecurityPolicy, WILL, format_telnet_view, initial_iac_greeting, parse_iac_stream,
};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateError, TemplateImportError, TemplateProjectionError, TemplateSource,
    export_template, import_template, retained_entries, stripped_entries,
    template_source_from_journal,
};
use proptest::prelude::*;

fn escape_iac(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &b in bytes {
        out.push(b);
        if b == IAC {
            out.push(IAC);
        }
    }
    out
}

fn signed_bundle(seed_byte: u8, name: &str, version: u64, payload: &[u8]) -> ProgramBundle {
    let key = SigningKey::from_bytes(&[seed_byte; 32]);
    let spec = ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    match export(payload.to_vec(), spec, &key) {
        Ok(bundle) => bundle,
        Err(err) => {
            assert!(false, "fixture bundle export failed: {err}");
            unreachable!()
        }
    }
}

fn bundle_string_values(bundle: &TemplateBundle) -> Vec<String> {
    let m = &bundle.manifest;
    let mut out = Vec::new();
    for p in &m.programs {
        out.push(p.author.clone());
        out.push(p.name.clone());
        out.push(p.content_hash.clone());
    }
    for r in &m.roles {
        out.push(r.name.clone());
        if !r.description.is_empty() {
            out.push(r.description.clone());
        }
    }
    for (k, v) in &m.state {
        out.push(k.clone());
        out.push(v.clone());
    }
    out.extend(m.stripped.iter().cloned());
    out.extend(m.retained.iter().cloned());
    out
}

proptest! {
    #[test]
    fn telnet_security_policy_enforces_loopback_gate_v4(
        octets in any::<[u8; 4]>(),
        allow_overlay in any::<bool>(),
    ) {
        let addr = IpAddr::V4(Ipv4Addr::from(octets));
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let res = policy.check_peer(addr);
        prop_assert_eq!(res.is_ok(), addr.is_loopback() || allow_overlay);
    }

    #[test]
    fn telnet_security_policy_enforces_loopback_gate_v6(
        segments in any::<[u16; 8]>(),
        allow_overlay in any::<bool>(),
    ) {
        let addr = IpAddr::V6(Ipv6Addr::from(segments));
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: allow_overlay,
        };
        let res = policy.check_peer(addr);
        prop_assert_eq!(res.is_ok(), addr.is_loopback() || allow_overlay);
    }

    #[test]
    fn telnet_parse_iac_stream_strips_naws_and_clamps_dimensions(
        prefix in proptest::collection::vec(0u8..255u8, 0..32),
        suffix in proptest::collection::vec(0u8..255u8, 0..32),
        width in any::<u16>(),
        height in any::<u16>(),
        ttype in "[A-Za-z0-9_-]{1,24}",
    ) {
        let mut raw = Vec::new();
        raw.extend_from_slice(&prefix);
        raw.extend_from_slice(&[IAC, SB, OPT_NAWS]);
        raw.extend_from_slice(&escape_iac(&width.to_be_bytes()));
        raw.extend_from_slice(&escape_iac(&height.to_be_bytes()));
        raw.extend_from_slice(&[IAC, SE]);
        raw.extend_from_slice(&[IAC, SB, OPT_TTYPE, TTYPE_IS]);
        raw.extend_from_slice(&escape_iac(ttype.as_bytes()));
        raw.extend_from_slice(&[IAC, SE]);
        raw.extend_from_slice(&suffix);

        let mut state = TelnetClientState::default();
        let initial_w = state.width;
        let initial_h = state.height;
        let payload = parse_iac_stream(&raw, &mut state);

        let mut expected_payload = prefix;
        expected_payload.extend_from_slice(&suffix);
        prop_assert_eq!(payload, expected_payload);

        let expected_w = if width > 0 { width.min(240) } else { initial_w };
        let expected_h = if height > 0 { height.min(100) } else { initial_h };
        prop_assert_eq!(state.width, expected_w);
        prop_assert_eq!(state.height, expected_h);
        prop_assert_eq!(state.ttype.as_deref(), Some(ttype.as_str()));
    }

    #[test]
    fn telnet_format_view_line_mode_is_escape_free_and_crlf(
        prefix in "[A-Za-z0-9 ]{0,24}",
        csi_code in 0u8..108u8,
        middle in "[A-Za-z0-9 ]{0,24}",
        osc_title in "[A-Za-z0-9_-]{0,16}",
        tail in "[A-Za-z0-9 ]{0,24}",
    ) {
        let raw = format!(
            "{prefix}\x1b[{csi_code}m{middle}\x1b]0;{osc_title}\x07\n\u{009b}31m{tail}\x1b]2;{osc_title}\x1b\\"
        );
        let formatted = format_telnet_view(&raw, true);
        prop_assert!(!formatted.contains('\x1b'));
        prop_assert!(!formatted.contains('\u{009b}'), "expected match");
        prop_assert!(!formatted.contains('\x07'));
        // Every newline must be CRLF (never bare LF).
        for (idx, b) in formatted.as_bytes().iter().enumerate() {
            if *b == b'\n' {
                prop_assert!(idx > 0 && formatted.as_bytes()[idx - 1] == b'\r');
            }
        }
    }

    #[test]
    fn template_export_strips_identity_material_and_matches_accounting(
        role_names in proptest::collection::btree_set("[a-z]{3,10}", 0..4),
        member_count in 0usize..4,
        cred_count in 0usize..4,
        user_datum_count in 0usize..4,
        grant_count in 0usize..4,
        state_keys in proptest::collection::btree_set("[a-z]{3,10}", 0..4),
    ) {
        let mut roles = Vec::new();
        let mut markers = Vec::new();
        for (ri, rname) in role_names.iter().enumerate() {
            let mut members = Vec::new();
            for mi in 0..member_count {
                let marker = format!("MEMBER_SECRET_{ri}_{mi}");
                markers.push(marker.clone());
                members.push(marker);
            }
            roles.push(SourcedRole {
                definition: RoleDefinition {
                    name: rname.clone(),
                    description: format!("desc-{ri}"),
                },
                members,
            });
        }
        let mut credentials = Vec::new();
        for ci in 0..cred_count {
            let id = format!("CRED_ID_{ci}");
            let secret = format!("CRED_SECRET_{ci}");
            markers.push(id.clone());
            markers.push(secret.clone());
            credentials.push(SourcedCredential { id, secret });
        }
        let mut per_user_data = Vec::new();
        for ui in 0..user_datum_count {
            let owner = format!("USER_OWNER_{ui}");
            let key = format!("USER_KEY_{ui}");
            let value = format!("USER_VAL_{ui}");
            markers.push(owner.clone());
            markers.push(key.clone());
            markers.push(value.clone());
            per_user_data.push(SourcedUserDatum { owner, key, value });
        }
        let mut grants = Vec::new();
        for gi in 0..grant_count {
            let g = format!("GRANT_TOKEN_{gi}");
            markers.push(g.clone());
            grants.push(g);
        }
        let mut state = BTreeMap::new();
        for (si, k) in state_keys.iter().enumerate() {
            state.insert(k.clone(), format!("val-{si}"));
        }
        let source = TemplateSource {
            programs: vec![ProgramIdentity {
                author: "aa".repeat(32),
                name: "plaza".to_owned(),
                version: 1,
                content_hash: "bb".repeat(32),
            }],
            roles,
            credentials,
            per_user_data,
            grants,
            state,
        };

        let bundle = export_template(&source);
        prop_assert!(bundle.is_ok());
        if let Ok(bundle) = bundle {
            prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
            prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
            prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));
            let values = bundle_string_values(&bundle);
            for marker in &markers {
                prop_assert!(!values.iter().any(|v| v == marker));
            }
        }
    }

    #[test]
    fn template_projection_from_journal_tracks_live_kv_and_active_grants(
        k1 in "[a-z]{3,8}",
        v1 in "[a-z0-9]{1,12}",
        k2 in "[a-z]{3,8}",
        v2 in "[a-z0-9]{1,12}",
        portal_live in any::<bool>(),
        sched_send in any::<bool>(),
        sched_recv in any::<bool>(),
    ) {
        prop_assume!(k1 != k2);
        let entries = vec![
            JournalEntry::Created {
                world_id: "w-proj".to_owned(),
                version: 1,
            },
            JournalEntry::Issued {
                participant: Participant {
                    id: 1,
                    display_name: "p1".to_owned(),
                },
                digest: "01".repeat(32),
                scopes: 1,
                parent: None,
                expires_at: None,
                uses: None,
                used: 0,
                subject: Some("acct1".to_owned()),
                issued_at: None,
            },
            JournalEntry::KvSet {
                key: k1.clone(),
                value: v1.clone(),
            },
            JournalEntry::KvSet {
                key: k2.clone(),
                value: v2.clone(),
            },
            JournalEntry::KvDeleted { key: k2.clone() },
            JournalEntry::PortalGrantSet {
                peer: "peer-a".to_owned(),
                granted: portal_live,
            },
            JournalEntry::ScheduleGrantSet {
                peer: "peer-b".to_owned(),
                send: sched_send,
                receive: sched_recv,
            },
        ];

        let projected = template_source_from_journal(&entries, &[k1.clone()]);
        prop_assert!(projected.is_ok());
        if let Ok(src) = projected {
            prop_assert_eq!(src.state.get(&k1), Some(&v1));
            prop_assert!(!src.state.contains_key(&k2));
            let expected_grants = usize::from(portal_live) + usize::from(sched_send || sched_recv);
            prop_assert_eq!(src.grants.len(), expected_grants);
            prop_assert_eq!(src.credentials.len(), 1);
        }

        let missing_kv = template_source_from_journal(&entries, &[k2.clone()]);
        prop_assert_eq!(
            missing_kv,
            Err(TemplateProjectionError::UnknownStateKey { key: k2 })
        );
    }
}

#[test]
fn telnet_initial_iac_greeting_matches_mode_contract() {
    assert_eq!(
        initial_iac_greeting(true),
        vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]
    );
    assert_eq!(
        initial_iac_greeting(false),
        vec![
            IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE
        ]
    );
}

#[test]
fn template_export_import_roundtrip_and_gap_resolution() {
    let b1 = signed_bundle(1, "alpha", 1, b"\0asm\x01\0\0\0 alpha");
    let b2 = signed_bundle(2, "beta", 2, b"\0asm\x01\0\0\0 beta");
    let b2_tampered = signed_bundle(2, "beta", 2, b"\0asm\x01\0\0\0 beta-tampered");

    let source = TemplateSource {
        programs: vec![b1.identity(), b2.identity()],
        roles: vec![SourcedRole {
            definition: RoleDefinition {
                name: "editor".to_owned(),
                description: "can edit".to_owned(),
            },
            members: vec!["alice".to_owned()],
        }],
        credentials: vec![SourcedCredential {
            id: "k".to_owned(),
            secret: "s".to_owned(),
        }],
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: [("motd".to_owned(), "welcome".to_owned())]
            .into_iter()
            .collect(),
    };

    let exported = export_template(&source);
    assert!(exported.is_ok());
    let Ok(bundle) = exported else { return };

    let wire = serde_json::to_string(&bundle);
    assert!(wire.is_ok());
    let Ok(json) = wire else { return };
    let decoded: Result<TemplateBundle, _> = serde_json::from_str(&json);
    assert!(decoded.is_ok());
    let Ok(bundle) = decoded else { return };

    let imported = import_template(&bundle, "fresh-world-1", &[b1.clone()]);
    assert!(imported.is_ok());
    let Ok(mut state) = imported else { return };
    assert_eq!(state.world_id, "fresh-world-1");
    assert_eq!(state.installs.len(), 1);
    assert_eq!(state.gaps.len(), 1);
    assert_eq!(state.gaps[0], b2.identity());

    // Tampered hash with matching author/name/version triggers ProvenanceViolation
    // and leaves installs/gaps untouched.
    let conflict = state.resolve_gaps(&[b2_tampered]);
    assert!(matches!(
        conflict,
        Err(TemplateImportError::ProvenanceViolation { .. })
    ));
    if let Err(err) = conflict {
        assert_eq!(err.check(), "provenance_violation");
    }
    assert_eq!(state.gaps.len(), 1);
    assert_eq!(state.installs.len(), 1);

    // Resolving with the verified bundle clears the gap.
    let resolved = state.resolve_gaps(&[b2]);
    assert_eq!(resolved, Ok(1));
    assert!(state.gaps.is_empty());
    assert_eq!(state.installs.len(), 2);
}

#[test]
fn template_error_and_import_refusal_checks_are_stable() {
    let empty_role_src = TemplateSource {
        programs: Vec::new(),
        roles: vec![SourcedRole {
            definition: RoleDefinition {
                name: String::new(),
                description: String::new(),
            },
            members: Vec::new(),
        }],
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    assert_eq!(
        export_template(&empty_role_src),
        Err(TemplateError::EmptyRoleName)
    );

    let empty_hash_src = TemplateSource {
        programs: vec![ProgramIdentity {
            author: "a".to_owned(),
            name: "p".to_owned(),
            version: 1,
            content_hash: String::new(),
        }],
        roles: Vec::new(),
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    assert!(matches!(
        export_template(&empty_hash_src),
        Err(TemplateError::EmptyProgramHash { .. })
    ));

    let valid_src = TemplateSource {
        programs: Vec::new(),
        roles: Vec::new(),
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    let Ok(mut bundle) = export_template(&valid_src) else {
        assert!(false, "empty valid template must export");
        return;
    };

    assert!(matches!(
        import_template(&bundle, "", &[]).map_err(|e| e.check()),
        Err("world_id")
    ));

    bundle.manifest.format = TEMPLATE_FORMAT_VERSION + 99;
    assert!(matches!(
        import_template(&bundle, "w1", &[]).map_err(|e| e.check()),
        Err("format")
    ));
    bundle.manifest.format = TEMPLATE_FORMAT_VERSION;

    bundle.manifest.stripped = vec!["grants:0".to_owned()];
    assert!(matches!(
        import_template(&bundle, "w1", &[]).map_err(|e| e.check()),
        Err("accounting")
    ));
    bundle.manifest.stripped.clear();

    assert_eq!(
        template_source_from_journal(&[], &[]),
        Err(TemplateProjectionError::MissingHeader)
    );
}
