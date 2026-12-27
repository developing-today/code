use ed25519_dalek::SigningKey;
use id_core::cap_area::{Area, TimeRange};
use id_core::graph::delegation::{self, Permissions, sign_revocation};
use id_core::graph::space_binding::SpaceAddress;
use id_events::groups::{Body, Create, Event, MemberOp, Policy, RemoveMode, Template, fold};
use id_grants::Operation::{Append, Read, Subscribe, Write};

use super::*;

fn signer(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

fn key(n: u8) -> Key {
    signer(n).verifying_key().to_bytes()
}

fn group() -> Hash {
    Hash::digest(b"verified create")
}

fn projection(changes: &[MemberOp]) -> Result<Projection> {
    let mut events = vec![Event {
        id: group(),
        group: None,
        author: key(1),
        after: vec![],
        at: Some(1),
        body: Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: vec![(key(2), Role::Write), (key(3), Role::Read), (key(4), Role::Pull)],
            admins_on_create: false,
        }),
    }];
    let mut prior = group();
    for (i, change) in changes.iter().enumerate() {
        let id = Hash::digest(i.to_be_bytes());
        events.push(Event {
            id,
            author: key(1),
            group: Some(group()),
            after: vec![prior],
            at: Some(u64::try_from(i)? + 2),
            body: Body::Member(*change),
        });
        prior = id;
    }
    fold(&events).map_err(|err| anyhow::anyhow!("group projection failed {err:?}"))
}

fn setup() -> Result<(GroupAuthority, Session)> {
    let owner = format!("content/raw-blake3-256.{}", group().to_hex());
    let descriptor = Descriptor::new(&"11".repeat(32), "group", &owner, "rich", &owner, "private")?;
    let session = Session {
        doc: descriptor.id()?,
        session: "one".into(),
        host: hex_encode(&key(99)),
        initial_head: "22".repeat(32),
        initial_version: 0,
    };
    let mut access = GroupAuthority::new(&descriptor, group())?;
    access.membership(&projection(&[])?);
    Ok((access, session))
}

fn check(now: u64) -> Check<'static> {
    Check { now, ceiling: "private" }
}

fn root() -> Result<GrantV2> {
    Ok(GrantV2 {
        grant: delegation::Grant {
            space: SpaceAddress::for_key(key(1))?,
            grantor_key: key(1),
            grantee_key: key(6),
            scope: delegation::Scope::new(vec![vec![Term::typed(1, b"docs".to_vec())]])?,
            permissions: Permissions::of(&[Permission::Read, Permission::Delegate]),
            not_before: 10,
            expires: 100,
            nonce: vec![1],
            predecessor: None,
        },
        namespace_kind: NamespaceKind::Communal,
        area: Area {
            namespace: format!("content/raw-blake3-256.{}", group().to_hex()),
            path_prefix: vec!["docs".into()],
            time: TimeRange { start: Some(20), end: Some(90) },
        },
    })
}

fn child(parent: EnvelopeId, doc: &str) -> Result<GrantV2> {
    let mut grant = root()?;
    grant.grant.grantor_key = key(6);
    grant.grant.grantee_key = key(7);
    grant.grant.predecessor = Some(parent);
    grant.grant.permissions = Permissions::of(&[Permission::Read]);
    grant.area.path_prefix.push(doc.into());
    grant.area.time.end = Some(70);
    Ok(grant)
}

#[test]
fn live_fold_enforces_roles_ceiling_and_session_binding() -> Result<()> {
    let (mut access, mut session) = setup()?;
    assert!(GroupAuthority::new(&access.descriptor, Hash::digest(b"other")).is_err());
    let mut namespace = access.descriptor.clone();
    namespace.owner.kind = "namespace".into();
    assert!(GroupAuthority::new(&namespace, group()).is_err());
    for op in [Read, Subscribe, Write, Append] {
        for n in [1, 2] {
            assert!(access.allows(&session, &key(n), op, None, check(30)));
        }
        assert_eq!(access.allows(&session, &key(3), op, None, check(30)), matches!(op, Read | Subscribe));
        for n in [4, 6, 99] {
            assert!(!access.allows(&session, &key(n), op, None, check(30)));
        }
    }
    for ceiling in ["internal", "unknown"] {
        assert!(!access.allows(&session, &key(1), Read, None, Check { now: 30, ceiling }));
    }
    let downgrade = MemberOp::SetRole { member: key(2), role: Role::Read };
    access.membership(&projection(&[downgrade])?);
    assert!(!access.allows(&session, &key(2), Write, None, check(30)));
    assert!(access.allows(&session, &key(2), Read, None, check(30)));
    let remove = MemberOp::Remove { member: key(2), mode: RemoveMode::Revoke };
    access.membership(&projection(&[downgrade, remove])?);
    assert!(!access.allows(&session, &key(2), Subscribe, None, check(30)));
    session.doc.push('0');
    assert!(!access.allows(&session, &key(1), Read, None, check(30)));
    Ok(())
}

#[test]
fn signed_grants_are_scoped_to_one_group_and_checked_again_at_use() -> Result<()> {
    let (mut access, session) = setup()?;
    let mut grant = root()?;
    grant.grant.permissions = Permissions::of(&[Permission::Read, Permission::Edit]);
    let signed = grant.sign("admin", &signer(1))?;
    let mut invalid = signed.clone();
    invalid.signature[1] ^= 1;
    assert!(access.admit(&invalid, check(30)).is_err());
    let low = Check { now: 30, ceiling: "internal" };
    assert!(access.admit(&signed, low).is_err());
    assert!(access.admit(&signed, check(19)).is_err());
    let id = access.admit(&signed, check(20))?;
    assert_eq!(access.admit(&signed, check(30))?, id);
    assert!(access.allows(&session, &key(6), Read, Some(id), check(20)));
    assert!(access.allows(&session, &key(6), Subscribe, Some(id), check(89)));
    for bad in [low, check(19), check(90), check(u64::MAX)] {
        assert!(!access.allows(&session, &key(6), Read, Some(id), bad));
    }
    assert!(!access.allows(&session, &key(7), Read, Some(id), check(30)));
    assert!(!access.allows(&session, &key(6), Write, Some(id), check(30)));
    grant.grant.grantee_key = key(7);
    assert!(access.admit(&grant.sign("nonce conflict", &signer(1))?, check(30)).is_err());
    Ok(())
}

#[test]
fn rejects_forged_authority_and_each_wrong_path_or_namespace() -> Result<()> {
    let (mut access, _) = setup()?;
    let mut outsider = root()?;
    outsider.grant.space = SpaceAddress::for_key(key(99))?;
    outsider.grant.grantor_key = key(99);
    assert!(access.admit(&outsider.sign("host", &signer(99))?, check(30)).is_err());
    let mut wrong_kind = root()?;
    wrong_kind.namespace_kind = NamespaceKind::Owned;
    let mut wrong_group = root()?;
    wrong_group.area.namespace.push('0');
    let mut wrong_name = root()?;
    wrong_name.area.path_prefix[0] = "doc".into();
    let mut wrong_scope = root()?;
    wrong_scope.grant.scope = delegation::Scope::new(vec![vec![Term::typed(2, b"docs".to_vec())]])?;
    for bad in [wrong_kind, wrong_group, wrong_name, wrong_scope] {
        assert!(access.admit(&bad.sign("admin", &signer(1))?, check(30)).is_err());
    }
    Ok(())
}

#[test]
fn delegation_cannot_widen_even_when_the_current_point_would_match() -> Result<()> {
    let (mut access, session) = setup()?;
    let parent = access.admit(&root()?.sign("admin", &signer(1))?, check(30))?;
    let grant = child(parent, &session.doc)?;
    let mut wider_time = grant.clone();
    wider_time.area.time.start = Some(19);
    let mut wider_area = grant.clone();
    wider_area.area.path_prefix.clear();
    let mut wider_scope = grant.clone();
    wider_scope.grant.scope = delegation::Scope::new(vec![vec![]])?;
    let mut wider_permission = grant.clone();
    wider_permission.grant.permissions = Permissions::of(&[Permission::Read, Permission::Edit]);
    let mut wider_window = grant.clone();
    wider_window.grant.expires += 1;
    for bad in [wider_time, wider_area, wider_scope, wider_permission, wider_window] {
        assert!(access.admit(&bad.sign("guest", &signer(6))?, check(30)).is_err());
    }
    let leaf = access.admit(&grant.sign("guest", &signer(6))?, check(30))?;
    assert!(access.allows(&session, &key(7), Read, Some(leaf), check(69)));
    assert!(!access.allows(&session, &key(7), Read, Some(leaf), check(70)));
    assert!(!access.allows(&session, &key(7), Write, Some(leaf), check(30)));
    Ok(())
}

#[test]
fn authenticated_revocation_cascades_and_replay_does_not_resurrect() -> Result<()> {
    let (mut access, session) = setup()?;
    let signed = root()?.sign("admin", &signer(1))?;
    let parent = access.admit(&signed, check(30))?;
    let child = child(parent, &session.doc)?.sign("guest", &signer(6))?;
    let leaf = access.admit(&child, check(30))?;
    assert!(access.revoke(&sign_revocation(parent, "host", &signer(99))?).is_err());
    assert!(access.revoke(&signed).is_err());
    assert!(access.allows(&session, &key(7), Subscribe, Some(leaf), check(30)));
    assert_eq!(access.revoke(&sign_revocation(parent, "admin", &signer(1))?)?, parent);
    assert!(!access.allows(&session, &key(7), Subscribe, Some(leaf), check(30)));
    assert!(access.admit(&signed, check(30)).is_err());
    assert!(access.admit(&child, check(30)).is_err());
    Ok(())
}

#[test]
fn removing_a_member_also_cuts_separate_grants_and_their_descendants() -> Result<()> {
    let (mut access, session) = setup()?;
    let parent = access.admit(&root()?.sign("admin", &signer(1))?, check(30))?;
    let signed = child(parent, &session.doc)?.sign("guest", &signer(6))?;
    let leaf = access.admit(&signed, check(30))?;
    let add = MemberOp::Add { member: key(6), role: Role::Write };
    access.membership(&projection(&[add])?);
    assert!(access.allows(&session, &key(6), Write, None, check(30)));
    let remove = MemberOp::Remove { member: key(6), mode: RemoveMode::Revoke };
    access.membership(&projection(&[add, remove])?);
    assert!(!access.allows(&session, &key(6), Read, Some(parent), check(30)));
    assert!(!access.allows(&session, &key(6), Write, None, check(30)));
    assert!(!access.allows(&session, &key(7), Read, Some(leaf), check(30)));
    access.membership(&projection(&[add, remove, add])?);
    assert!(!access.allows(&session, &key(7), Read, Some(leaf), check(30)));
    Ok(())
}
