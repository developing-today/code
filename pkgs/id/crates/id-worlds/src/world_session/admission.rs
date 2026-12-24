//! Admission lock and account tag frames (#21488 slice 4a): the wire
//! surface over the world handle's lock and tag calls.
//!
//! Each frame is an opening admin frame. The admin token passes as the
//! world admin; otherwise a signed request names the acting account,
//! whose world powers the actor then judges (`EDIT_LOCKS`, `SEE_LOCKS`,
//! `TAG`, or `MUTE` for the `muted` tag). A signed request covers:
//!
//! | Frame | Method and target | Body |
//! | --- | --- | --- |
//! | `set_world_lock` | `PUT /world/<w>/locks/<verb>` | the lock as compact JSON |
//! | `clear_world_lock` | `DELETE /world/<w>/locks/<verb>` | empty |
//! | `get_world_locks` | `GET /world/<w>/locks` | empty |
//! | `test_world_lock` | `GET /world/<w>/locks/<verb>/test/<subject>` | the scope names as a compact JSON array, or empty |
//! | `add_tag` | `PUT /world/<w>/tags/<subject>/<tag>` | empty |
//! | `remove_tag` | `DELETE /world/<w>/tags/<subject>/<tag>` | empty |
//!
//! [`admission_http`] answers the same frames for an HTTP carrier (slice
//! 4d), so one signed request works on either transport.

use id_caps::admission_lock::{LockExpr, Verb};
use serde::Serialize;

use super::{
    ClientFrame, MAX_ADMIN_TOKEN_BYTES, ServerFrame, SessionIo, audit_admin_frame, send_error,
    send_json,
};
use crate::directory::Refusal;
use crate::directory_auth::Signed;
use crate::world::{Authority, WorldScopes};
use crate::world_hub::{ResolveError, WorldHub, WorldLease};

/// One admission lock as a `world_locks` reply lists it.
#[derive(Debug, Serialize)]
pub(crate) struct WorldLockEntry {
    pub(crate) verb: Verb,
    pub(crate) lock: LockExpr,
    pub(crate) version: u64,
}

/// The answer to one admission frame, before it becomes a server frame.
enum AdmissionReply {
    LockSet {
        verb: Verb,
        version: u64,
    },
    LockCleared {
        verb: Verb,
        cleared: bool,
    },
    Locks(Vec<WorldLockEntry>),
    Test {
        verb: Verb,
        subject: String,
        locked: bool,
        admitted: bool,
        deciding: Option<LockExpr>,
    },
    Tag {
        subject: String,
        tag: String,
        carried: bool,
        changed: bool,
    },
}

/// The admin when the token matches; otherwise the account a signed
/// request for `method` on `target` names.
fn admission_authority(
    hub: &WorldHub,
    lease: &WorldLease,
    admin_token: Option<&str>,
    signed: Option<&Signed>,
    method: &str,
    target: &str,
    body: &str,
) -> anyhow::Result<Authority> {
    if admin_token
        .filter(|token| token.len() <= MAX_ADMIN_TOKEN_BYTES)
        .is_some_and(|token| lease.service().authorize_admin(Some(token)).is_ok())
    {
        return Ok(Authority::Admin);
    }
    let Some(signed) = signed else {
        return Err(Refusal::Unauthenticated("admin denied".to_owned()).into());
    };
    let key = hub.verify_signed(signed, method, target, body.as_bytes())?;
    Ok(Authority::Signed(key))
}

/// The action name an admission frame records in the audit stream.
const fn action_name(frame: &ClientFrame) -> &'static str {
    match frame {
        ClientFrame::SetWorldLock { .. } => "SetWorldLock",
        ClientFrame::ClearWorldLock { .. } => "ClearWorldLock",
        ClientFrame::GetWorldLocks { .. } => "GetWorldLocks",
        ClientFrame::TestWorldLock { .. } => "TestWorldLock",
        ClientFrame::AddTag { .. } => "AddTag",
        _ => "RemoveTag",
    }
}

async fn run_admission_frame(
    hub: &WorldHub,
    lease: &WorldLease,
    frame: &ClientFrame,
) -> Option<anyhow::Result<AdmissionReply>> {
    let world = lease.service().world();
    let name = lease.name();
    Some(match frame {
        ClientFrame::SetWorldLock {
            verb,
            lock,
            admin_token,
            signed,
        } => {
            let target = format!("/world/{name}/locks/{}", verb.name());
            let lock = match serde_json::from_value::<LockExpr>(lock.clone()) {
                Ok(lock) => lock,
                Err(error) => return Some(Err(anyhow::anyhow!("invalid lock: {error}"))),
            };
            let body = match serde_json::to_string(&lock) {
                Ok(body) => body,
                Err(error) => return Some(Err(error.into())),
            };
            match admission_authority(
                hub,
                lease,
                admin_token.as_deref(),
                signed.as_ref(),
                "PUT",
                &target,
                &body,
            ) {
                Ok(authority) => {
                    world
                        .set_world_lock(authority, *verb, lock)
                        .await
                        .map(|version| AdmissionReply::LockSet {
                            verb: *verb,
                            version,
                        })
                }
                Err(error) => Err(error),
            }
        }
        ClientFrame::ClearWorldLock {
            verb,
            admin_token,
            signed,
        } => {
            let target = format!("/world/{name}/locks/{}", verb.name());
            match admission_authority(
                hub,
                lease,
                admin_token.as_deref(),
                signed.as_ref(),
                "DELETE",
                &target,
                "",
            ) {
                Ok(authority) => world
                    .clear_world_lock(authority, *verb)
                    .await
                    .map(|cleared| AdmissionReply::LockCleared {
                        verb: *verb,
                        cleared,
                    }),
                Err(error) => Err(error),
            }
        }
        ClientFrame::GetWorldLocks {
            admin_token,
            signed,
        } => {
            let target = format!("/world/{name}/locks");
            match admission_authority(
                hub,
                lease,
                admin_token.as_deref(),
                signed.as_ref(),
                "GET",
                &target,
                "",
            ) {
                Ok(authority) => world.world_locks(authority).await.map(|locks| {
                    AdmissionReply::Locks(
                        locks
                            .into_iter()
                            .map(|info| WorldLockEntry {
                                verb: info.verb,
                                lock: info.lock,
                                version: info.version,
                            })
                            .collect(),
                    )
                }),
                Err(error) => Err(error),
            }
        }
        ClientFrame::TestWorldLock {
            verb,
            subject,
            scopes,
            admin_token,
            signed,
        } => {
            let target = format!("/world/{name}/locks/{}/test/{subject}", verb.name());
            let parsed = match scopes {
                Some(names) => match WorldScopes::from_names(names.iter().map(String::as_str)) {
                    Some(parsed) => Some(parsed),
                    None => return Some(Err(anyhow::anyhow!("unknown scope in {names:?}"))),
                },
                None => None,
            };
            let body = match scopes {
                Some(names) => match serde_json::to_string(names) {
                    Ok(body) => body,
                    Err(error) => return Some(Err(error.into())),
                },
                None => String::new(),
            };
            match admission_authority(
                hub,
                lease,
                admin_token.as_deref(),
                signed.as_ref(),
                "GET",
                &target,
                &body,
            ) {
                Ok(authority) => world
                    .test_world_lock(authority, *verb, subject.clone(), parsed)
                    .await
                    .map(|test| AdmissionReply::Test {
                        verb: *verb,
                        subject: subject.clone(),
                        locked: test.locked,
                        admitted: test.admitted,
                        deciding: test.deciding,
                    }),
                Err(error) => Err(error),
            }
        }
        ClientFrame::AddTag {
            subject,
            tag,
            admin_token,
            signed,
        }
        | ClientFrame::RemoveTag {
            subject,
            tag,
            admin_token,
            signed,
        } => {
            let adding = matches!(frame, ClientFrame::AddTag { .. });
            let target = format!("/world/{name}/tags/{subject}/{tag}");
            let method = if adding { "PUT" } else { "DELETE" };
            match admission_authority(
                hub,
                lease,
                admin_token.as_deref(),
                signed.as_ref(),
                method,
                &target,
                "",
            ) {
                Ok(authority) => {
                    let changed = if adding {
                        world.add_tag(authority, subject, tag).await
                    } else {
                        world.remove_tag(authority, subject, tag).await
                    };
                    changed.map(|changed| AdmissionReply::Tag {
                        subject: subject.clone(),
                        tag: tag.clone(),
                        carried: adding,
                        changed,
                    })
                }
                Err(error) => Err(error),
            }
        }
        _ => return None,
    })
}

/// Answer an admission lock or tag frame. Returns `false` for any other
/// frame, which the caller then handles.
pub(super) async fn admission_session<I: SessionIo>(
    hub: &WorldHub,
    lease: &WorldLease,
    frame: &ClientFrame,
    io: &mut I,
) -> bool {
    let Some(result) = run_admission_frame(hub, lease, frame).await else {
        return false;
    };
    let meter = lease.service().frame_meter();
    let world = lease.name();
    let action = action_name(frame);
    match result {
        Ok(reply) => {
            io.mark_authorized();
            audit_admin_frame(world, action, "accepted", serde_json::json!({}));
            let _ = send_json(meter, io, &reply_frame(world, reply)).await;
        }
        Err(error) => {
            audit_admin_frame(world, action, "refused", serde_json::json!({}));
            let _ = send_error(meter, io, &format!("{error:#}")).await;
        }
    }
    true
}

/// The server frame that carries `reply` for `world`.
fn reply_frame(world: &str, reply: AdmissionReply) -> ServerFrame<'_> {
    match reply {
        AdmissionReply::LockSet { verb, version } => ServerFrame::WorldLock {
            world,
            verb,
            version,
        },
        AdmissionReply::LockCleared { verb, cleared } => ServerFrame::WorldLockCleared {
            world,
            verb,
            cleared,
        },
        AdmissionReply::Locks(locks) => ServerFrame::WorldLocks { world, locks },
        AdmissionReply::Test {
            verb,
            subject,
            locked,
            admitted,
            deciding,
        } => ServerFrame::WorldLockTest {
            world,
            verb,
            subject,
            locked,
            admitted,
            deciding,
        },
        AdmissionReply::Tag {
            subject,
            tag,
            carried,
            changed,
        } => ServerFrame::Tag {
            world,
            subject,
            tag,
            carried,
            changed,
        },
    }
}

/// Why [`admission_http`] gave no answer.
#[derive(Debug)]
pub enum AdmissionHttpError {
    /// The named world could not be leased.
    Lease(ResolveError),
    /// The request was malformed or refused. A refusal carries a
    /// [`Refusal`], so a transport can choose a status without parsing
    /// the message.
    Refused(anyhow::Error),
}

/// Answer one admission lock or tag frame for an HTTP carrier (#21488
/// slice 4d).
///
/// `frame` is the client frame as the session carrier takes it, for
/// example `{"type": "get_world_locks", "admin_token": "..."}`. The
/// world is leased without creating it, the frame is judged exactly as
/// on a session (admin token, or a signed request over the table's
/// method and target), and the answer is the server frame as JSON. A
/// frame that is not one of the six admission frames is refused before
/// any world is leased.
///
/// # Errors
///
/// [`AdmissionHttpError::Lease`] when the world cannot be leased, and
/// [`AdmissionHttpError::Refused`] for a malformed or refused frame.
pub async fn admission_http(
    hub: &WorldHub,
    world: Option<&str>,
    frame: serde_json::Value,
) -> Result<serde_json::Value, AdmissionHttpError> {
    let frame: ClientFrame = serde_json::from_value(frame).map_err(|error| {
        AdmissionHttpError::Refused(anyhow::anyhow!("invalid request: {error}"))
    })?;
    if !matches!(
        frame,
        ClientFrame::SetWorldLock { .. }
            | ClientFrame::ClearWorldLock { .. }
            | ClientFrame::GetWorldLocks { .. }
            | ClientFrame::TestWorldLock { .. }
            | ClientFrame::AddTag { .. }
            | ClientFrame::RemoveTag { .. }
    ) {
        return Err(AdmissionHttpError::Refused(anyhow::anyhow!(
            "not an admission lock or tag request"
        )));
    }
    let lease = hub
        .lease(world, None)
        .await
        .map_err(AdmissionHttpError::Lease)?;
    let Some(result) = run_admission_frame(hub, &lease, &frame).await else {
        return Err(AdmissionHttpError::Refused(anyhow::anyhow!(
            "not an admission lock or tag request"
        )));
    };
    let world = lease.name();
    let action = action_name(&frame);
    match result {
        Ok(reply) => {
            audit_admin_frame(world, action, "accepted", serde_json::json!({}));
            serde_json::to_value(reply_frame(world, reply))
                .map_err(|error| AdmissionHttpError::Refused(error.into()))
        }
        Err(error) => {
            audit_admin_frame(world, action, "refused", serde_json::json!({}));
            Err(AdmissionHttpError::Refused(error))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::directory::{Actor, Level, Member};
    use crate::directory_auth::sign_request;
    use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes, hex_encode, unix_ms};
    use crate::world_session::WorldService;

    /// A hub over one world whose admin secret is `secret`, with a keyed
    /// account `Mo` made a moderator through a staff group. Returns the
    /// hub, Mo's signing key and Mo's account id.
    fn moderated_hub() -> (WorldHub, SigningKey, String) {
        let key = SigningKey::from_bytes(&[7; 32]);
        let moderator = hex_encode(&key.verifying_key().to_bytes());
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.directory_mut()
            .sign_up_keyed(&moderator, "Mo")
            .unwrap();
        let (credential, _) = core.directory_mut().sign_up("Founder").unwrap();
        let founder = core.directory().account_for(&credential).unwrap();
        let (group, _) = core
            .directory_mut()
            .create_group(&founder, "staff", "", WorldScopes::GUEST)
            .unwrap();
        core.directory_mut()
            .set_member(
                Actor::Server,
                group,
                Member::Account {
                    id: moderator.clone(),
                },
                Some(Level::Moderator),
            )
            .unwrap();
        let hub = WorldHub::single(WorldService::new(
            WorldHandle::spawn(core),
            Some("secret".to_owned()),
        ));
        (hub, key, moderator)
    }

    fn signed_json(signed: &Signed) -> serde_json::Value {
        serde_json::json!({
            "key": signed.key,
            "at": signed.at,
            "nonce": signed.nonce,
            "signature": signed.signature,
        })
    }

    fn frame(value: serde_json::Value) -> ClientFrame {
        serde_json::from_value(value).unwrap()
    }

    async fn run(
        hub: &WorldHub,
        lease: &WorldLease,
        value: serde_json::Value,
    ) -> anyhow::Result<AdmissionReply> {
        run_admission_frame(hub, lease, &frame(value))
            .await
            .expect("an admission frame")
    }

    #[tokio::test]
    async fn the_admin_sets_lists_and_clears_a_world_lock() {
        let (hub, _, _) = moderated_hub();
        let lease = hub.lease(None, None).await.unwrap();
        let set = serde_json::json!({
            "type": "set_world_lock",
            "verb": "speak",
            "lock": {"not": {"tag": "muted"}},
            "admin_token": "secret",
        });
        for expected in [1, 2] {
            match run(&hub, &lease, set.clone()).await.unwrap() {
                AdmissionReply::LockSet { verb, version } => {
                    assert_eq!(verb, Verb::Speak);
                    assert_eq!(version, expected);
                }
                _ => panic!("expected a lock-set reply"),
            }
        }
        let list = serde_json::json!({"type": "get_world_locks", "admin_token": "secret"});
        match run(&hub, &lease, list.clone()).await.unwrap() {
            AdmissionReply::Locks(locks) => {
                assert_eq!(locks.len(), 1);
                assert_eq!(locks[0].verb, Verb::Speak);
                assert_eq!(locks[0].version, 2);
                assert_eq!(
                    serde_json::to_value(&locks[0].lock).unwrap(),
                    serde_json::json!({"not": {"tag": "muted"}})
                );
            }
            _ => panic!("expected a lock list"),
        }
        let clear = serde_json::json!({
            "type": "clear_world_lock",
            "verb": "speak",
            "admin_token": "secret",
        });
        for expected in [true, false] {
            match run(&hub, &lease, clear.clone()).await.unwrap() {
                AdmissionReply::LockCleared { cleared, .. } => assert_eq!(cleared, expected),
                _ => panic!("expected a lock-cleared reply"),
            }
        }
    }

    #[tokio::test]
    async fn the_http_carrier_answers_with_the_session_frames() {
        let (hub, _, _) = moderated_hub();
        let set = serde_json::json!({
            "type": "set_world_lock",
            "verb": "speak",
            "lock": {"not": {"tag": "muted"}},
            "admin_token": "secret",
        });
        let answer = admission_http(&hub, Some("lobby"), set).await.unwrap();
        assert_eq!(
            answer,
            serde_json::json!({
                "type": "world_lock",
                "world": "lobby",
                "verb": "speak",
                "version": 1,
            })
        );
        let list = serde_json::json!({"type": "get_world_locks", "admin_token": "secret"});
        let answer = admission_http(&hub, Some("lobby"), list).await.unwrap();
        assert_eq!(answer["type"], "world_locks");
        assert_eq!(answer["locks"][0]["verb"], "speak");
    }

    #[tokio::test]
    async fn the_http_carrier_refuses_other_frames_unknown_worlds_and_strangers() {
        let (hub, _, _) = moderated_hub();
        let other = serde_json::json!({"type": "info", "capability": "anything"});
        assert!(matches!(
            admission_http(&hub, Some("lobby"), other).await,
            Err(AdmissionHttpError::Refused(_))
        ));
        let list = serde_json::json!({"type": "get_world_locks", "admin_token": "secret"});
        assert!(matches!(
            admission_http(&hub, Some("nowhere"), list).await,
            Err(AdmissionHttpError::Lease(_))
        ));
        let stranger = serde_json::json!({"type": "get_world_locks"});
        match admission_http(&hub, Some("lobby"), stranger).await {
            Err(AdmissionHttpError::Refused(error)) => assert!(matches!(
                error.downcast_ref::<Refusal>(),
                Some(Refusal::Unauthenticated(_))
            )),
            other => panic!("expected an unauthenticated refusal, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_bad_token_or_a_malformed_lock_is_refused() {
        let (hub, _, _) = moderated_hub();
        let lease = hub.lease(None, None).await.unwrap();
        let guess = serde_json::json!({
            "type": "set_world_lock",
            "verb": "enter",
            "lock": {"role": "moderator"},
            "admin_token": "guess",
        });
        let error = run(&hub, &lease, guess).await.err().unwrap();
        assert!(format!("{error:#}").contains("admin denied"), "{error:#}");
        let malformed = serde_json::json!({
            "type": "set_world_lock",
            "verb": "enter",
            "lock": {},
            "admin_token": "secret",
        });
        let error = run(&hub, &lease, malformed).await.err().unwrap();
        assert!(format!("{error:#}").contains("invalid lock"), "{error:#}");
        let list = serde_json::json!({"type": "get_world_locks", "admin_token": "secret"});
        match run(&hub, &lease, list).await.unwrap() {
            AdmissionReply::Locks(locks) => assert!(locks.is_empty()),
            _ => panic!("expected a lock list"),
        }
    }

    #[tokio::test]
    async fn a_signed_moderator_mutes_but_cannot_edit_locks() {
        let (hub, key, moderator) = moderated_hub();
        let lease = hub.lease(None, None).await.unwrap();
        let now = unix_ms();
        let tag_target = format!("/world/{}/tags/{moderator}/muted", lease.name());

        // A signature over the other method does not cover the frame.
        let wrong_method = sign_request(&key, "DELETE", &tag_target, b"", now, "wrong").unwrap();
        let add = |signed| {
            serde_json::json!({
                "type": "add_tag",
                "subject": moderator,
                "tag": "muted",
                "signed": signed,
            })
        };
        assert!(
            run(&hub, &lease, add(signed_json(&wrong_method)))
                .await
                .is_err()
        );

        let signed = sign_request(&key, "PUT", &tag_target, b"", now, "add").unwrap();
        match run(&hub, &lease, add(signed_json(&signed))).await.unwrap() {
            AdmissionReply::Tag {
                carried, changed, ..
            } => assert!(carried && changed),
            _ => panic!("expected a tag reply"),
        }

        let removed = sign_request(&key, "DELETE", &tag_target, b"", now, "remove").unwrap();
        let remove = serde_json::json!({
            "type": "remove_tag",
            "subject": moderator,
            "tag": "muted",
            "signed": signed_json(&removed),
        });
        match run(&hub, &lease, remove).await.unwrap() {
            AdmissionReply::Tag {
                carried, changed, ..
            } => assert!(!carried && changed),
            _ => panic!("expected a tag reply"),
        }

        let lock = serde_json::json!({"role": "moderator"});
        let body =
            serde_json::to_string(&serde_json::from_value::<LockExpr>(lock.clone()).unwrap())
                .unwrap();
        let lock_target = format!("/world/{}/locks/enter", lease.name());
        let signed = sign_request(&key, "PUT", &lock_target, body.as_bytes(), now, "lock").unwrap();
        let set = serde_json::json!({
            "type": "set_world_lock",
            "verb": "enter",
            "lock": lock,
            "signed": signed_json(&signed),
        });
        let error = run(&hub, &lease, set).await.err().unwrap();
        assert!(format!("{error:#}").contains("edit"), "{error:#}");
    }

    #[tokio::test]
    async fn the_admin_dry_runs_a_lock_against_an_account() {
        let (hub, _, moderator) = moderated_hub();
        let lease = hub.lease(None, None).await.unwrap();
        let test = |verb: &str, subject: &str, scopes: Option<Vec<&str>>| {
            serde_json::json!({
                "type": "test_world_lock",
                "verb": verb,
                "subject": subject,
                "scopes": scopes,
                "admin_token": "secret",
            })
        };
        let outcome = |reply: AdmissionReply| match reply {
            AdmissionReply::Test {
                locked,
                admitted,
                deciding,
                ..
            } => (locked, admitted, deciding.is_some()),
            _ => panic!("expected a lock-test reply"),
        };

        // A verb with no lock admits.
        let reply = run(&hub, &lease, test("speak", &moderator, None))
            .await
            .unwrap();
        assert_eq!(outcome(reply), (false, true, false));

        let set = serde_json::json!({
            "type": "set_world_lock",
            "verb": "speak",
            "lock": {"not": {"tag": "muted"}},
            "admin_token": "secret",
        });
        run(&hub, &lease, set).await.unwrap();
        let reply = run(&hub, &lease, test("speak", &moderator, None))
            .await
            .unwrap();
        assert!(outcome(reply).1, "an untagged account speaks");

        let mute = serde_json::json!({
            "type": "add_tag",
            "subject": moderator,
            "tag": "muted",
            "admin_token": "secret",
        });
        run(&hub, &lease, mute).await.unwrap();
        let reply = run(&hub, &lease, test("speak", &moderator, None))
            .await
            .unwrap();
        assert_eq!(outcome(reply), (true, false, true));

        // A scope lock reads the scopes the frame stands in for.
        let set = serde_json::json!({
            "type": "set_world_lock",
            "verb": "enter",
            "lock": {"scope": "builder"},
            "admin_token": "secret",
        });
        run(&hub, &lease, set).await.unwrap();
        let reply = run(&hub, &lease, test("enter", &moderator, None))
            .await
            .unwrap();
        assert!(!outcome(reply).1, "no scopes fail a scope atom");
        let reply = run(
            &hub,
            &lease,
            test("enter", &moderator, Some(vec!["builder"])),
        )
        .await
        .unwrap();
        assert!(outcome(reply).1, "the builder scope passes");

        let error = run(
            &hub,
            &lease,
            test("enter", &moderator, Some(vec!["wizard"])),
        )
        .await
        .err()
        .unwrap();
        assert!(format!("{error:#}").contains("unknown scope"), "{error:#}");
        let error = run(&hub, &lease, test("enter", "nobody", None))
            .await
            .err()
            .unwrap();
        assert!(
            format!("{error:#}").contains("unknown account"),
            "{error:#}"
        );
    }

    mod admission_proptests {
        use proptest::prelude::*;

        use super::*;

        fn small_rt() -> tokio::runtime::Runtime {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build current-thread tokio runtime")
        }

        fn arb_verb_str() -> impl Strategy<Value = &'static str> {
            prop_oneof![Just("speak"), Just("enter")]
        }

        fn arb_tag_name() -> impl Strategy<Value = String> {
            "[a-z][a-z0-9_-]{0,15}"
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(24))]

            #[test]
            fn bad_or_oversized_admin_token_without_signature_is_always_refused(
                token in prop_oneof![
                    "[a-zA-Z0-9_-]{0,32}".prop_filter("must not match secret", |s| s != "secret"),
                    Just("x".repeat(MAX_ADMIN_TOKEN_BYTES + 1)),
                ],
                verb in arb_verb_str(),
            ) {
                let rt = small_rt();
                let res = rt.block_on(async {
                    let (hub, _, _) = moderated_hub();
                    let req = serde_json::json!({
                        "type": "clear_world_lock",
                        "verb": verb,
                        "admin_token": token,
                    });
                    admission_http(&hub, Some("lobby"), req).await
                });
                match res {
                    Err(AdmissionHttpError::Refused(err)) => {
                        prop_assert!(
                            matches!(err.downcast_ref::<Refusal>(), Some(Refusal::Unauthenticated(_))),
                            "expected Unauthenticated refusal, got {err:#}"
                        );
                    }
                    other => prop_assert!(false, "expected Refused, got {other:?}"),
                }
            }

            #[test]
            fn non_admission_frames_are_refused_before_world_lease(
                world_name in "[a-z][a-z0-9-]{1,12}",
                cap in "[a-z]{1,12}",
            ) {
                let rt = small_rt();
                let res = rt.block_on(async {
                    let (hub, _, _) = moderated_hub();
                    let other = serde_json::json!({
                        "type": "info",
                        "capability": cap,
                    });
                    admission_http(&hub, Some(&world_name), other).await
                });
                prop_assert!(matches!(res, Err(AdmissionHttpError::Refused(_))));
            }

            #[test]
            fn unknown_world_names_always_return_lease_error(
                world_name in "[a-z][a-z0-9-]{1,12}".prop_filter("must not be lobby", |s| s != "lobby"),
            ) {
                let rt = small_rt();
                let res = rt.block_on(async {
                    let (hub, _, _) = moderated_hub();
                    let list = serde_json::json!({
                        "type": "get_world_locks",
                        "admin_token": "secret",
                    });
                    admission_http(&hub, Some(&world_name), list).await
                });
                prop_assert!(matches!(res, Err(AdmissionHttpError::Lease(_))));
            }

            #[test]
            fn set_and_clear_world_lock_state_machine_invariants(
                verb in arb_verb_str(),
                ops in prop::collection::vec(any::<bool>(), 1..10),
                tag in arb_tag_name(),
            ) {
                let rt = small_rt();
                rt.block_on(async {
                    let (hub, _, _) = moderated_hub();
                    let lease = hub.lease(None, None).await.unwrap();
                    let mut expected_version = 0u64;
                    let mut is_locked = false;

                    for do_set in ops {
                        if do_set {
                            let set = serde_json::json!({
                                "type": "set_world_lock",
                                "verb": verb,
                                "lock": {"not": {"tag": tag}},
                                "admin_token": "secret",
                            });
                            match run(&hub, &lease, set).await.unwrap() {
                                AdmissionReply::LockSet { version, .. } => {
                                    expected_version = if is_locked {
                                        expected_version + 1
                                    } else {
                                        1
                                    };
                                    assert_eq!(version, expected_version);
                                    is_locked = true;
                                }
                                _ => panic!("expected LockSet reply"),
                            }
                        } else {
                            let clear = serde_json::json!({
                                "type": "clear_world_lock",
                                "verb": verb,
                                "admin_token": "secret",
                            });
                            match run(&hub, &lease, clear).await.unwrap() {
                                AdmissionReply::LockCleared { cleared, .. } => {
                                    assert_eq!(cleared, is_locked);
                                    is_locked = false;
                                    expected_version = 0;
                                }
                                _ => panic!("expected LockCleared reply"),
                            }
                        }

                        let list = serde_json::json!({
                            "type": "get_world_locks",
                            "admin_token": "secret",
                        });
                        match run(&hub, &lease, list).await.unwrap() {
                            AdmissionReply::Locks(locks) => {
                                assert_eq!(locks.len(), usize::from(is_locked));
                            }
                            _ => panic!("expected Locks reply"),
                        }
                    }
                });
            }

            #[test]
            fn tag_idempotence_and_lock_dry_run_consistency(
                tag in arb_tag_name(),
                ops in prop::collection::vec(any::<bool>(), 1..8),
            ) {
                let rt = small_rt();
                rt.block_on(async {
                    let (hub, _, moderator) = moderated_hub();
                    let lease = hub.lease(None, None).await.unwrap();
                    let set = serde_json::json!({
                        "type": "set_world_lock",
                        "verb": "speak",
                        "lock": {"not": {"tag": tag}},
                        "admin_token": "secret",
                    });
                    run(&hub, &lease, set).await.unwrap();

                    let mut carried_state = false;
                    for do_add in ops {
                        let req = serde_json::json!({
                            "type": if do_add { "add_tag" } else { "remove_tag" },
                            "subject": moderator,
                            "tag": tag,
                            "admin_token": "secret",
                        });
                        match run(&hub, &lease, req).await.unwrap() {
                            AdmissionReply::Tag { carried, changed, .. } => {
                                assert_eq!(carried, do_add);
                                assert_eq!(changed, carried_state != do_add);
                                carried_state = do_add;
                            }
                            _ => panic!("expected Tag reply"),
                        }

                        let dry_run = serde_json::json!({
                            "type": "test_world_lock",
                            "verb": "speak",
                            "subject": moderator,
                            "admin_token": "secret",
                        });
                        match run(&hub, &lease, dry_run).await.unwrap() {
                            AdmissionReply::Test { locked, admitted, deciding, .. } => {
                                assert!(locked);
                                assert_eq!(admitted, !carried_state);
                                assert!(deciding.is_some());
                            }
                            _ => panic!("expected Test reply"),
                        }
                    }
                });
            }
        }
    }
}
