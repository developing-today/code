//! Cross-module property-based tests for [`id_store::location_index`],
//! [`id_store::location_policy`], [`id_store::talk_page`], and
//! [`id_store::thread_resolution`].
//!
//! Covers:
//! - `location_index` token round-trips, Ed25519-signed `LocationTombstoneV1`
//!   canonical CBOR round-trip/verification, and `LocationIndex` persistence
//!   and cursor validation.
//! - `location_policy` scope isolation, public/unverified visibility toggles,
//!   and internal-vs-external acknowledgement coalescing.
//! - `talk_page` `BodyMaterial` / `TalkPost` signing, verification, canonical
//!   CBOR round-trips, supersession checks, changelog chain verification, and
//!   redaction tombstones.
//! - `thread_resolution` kind/body validation, blob-link checks, and
//!   permutation-/duplicate-invariant `project_threads` projection.
//! - End-to-end cross-module bridge from signed `TalkPost` -> indexed
//!   `LocationIndex` + `ScopeAuthorization` -> `ChatResolution` thread
//!   projection -> signed delete `LocationTombstoneV1` external coalescing.
//!
//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! cross-module property-test suite exercises in-process `id-store` modules
//! (`pkgs/id/crates/id-store/src/location_index.rs`,
//! `pkgs/id/crates/id-store/src/location_policy.rs`,
//! `pkgs/id/crates/id-store/src/talk_page.rs`, and
//! `pkgs/id/crates/id-store/src/thread_resolution.rs`) with zero
//! `extern "C"`, `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI
//! contracts remain governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::SUITE_ED25519;
use id_core::waiting::AuthorKey;
use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationIndexError, LocationState,
    LocationTombstoneV1, ScopeCursor, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::sidecar_snapshot::SnapshotId;
use id_store::talk_page::{
    BodyMaterial, ChainError, ChangeKind, EntryDraft, EntryRef, PostDraft, Redaction,
    RedactionReason, RedactionTarget, Rendered, SignedEntry, TalkPost, render_post, verify_chain,
    verify_chain_to_head,
};
use id_store::thread_resolution::{
    AcceptingEdit, CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal,
    ChatResolution, ProposalState, ThreadAuthority, ThreadEvent, ThreadEventError,
    ThreadEventRecord, check_thread_event, is_thread_event_kind, project_threads,
};
use p2panda_core::Hash;
use proptest::prelude::*;

struct AllowAllAuthority;

impl ThreadAuthority for AllowAllAuthority {
    fn may_resolve(&self, _thread: &Hash, _author: &AuthorKey) -> bool {
        true
    }

    fn may_write(&self, _object: &ObjectRef, _author: &AuthorKey) -> bool {
        true
    }
}

fn access_class_from_idx(idx: usize) -> AccessClass {
    match idx % 3 {
        0 => AccessClass::Public,
        1 => AccessClass::Scope,
        _ => AccessClass::StoredUnverified,
    }
}

fn location_state_from_idx(idx: usize) -> LocationState {
    match idx % 4 {
        0 => LocationState::Fresh,
        1 => LocationState::Stale,
        2 => LocationState::Deleted,
        _ => LocationState::Unverified,
    }
}

fn make_locator(slug: &str) -> Result<TypedLocator, TestCaseError> {
    TypedLocator::parse_tagged(&format!("r2/acct/bucket/{slug}"))
        .map_err(|err| TestCaseError::fail(format!("locator parse failed: {err}")))
}

fn make_entry(
    content_id: ContentId,
    locator: TypedLocator,
    access_class: AccessClass,
    state: LocationState,
    observed_at: u64,
) -> LocationEntry {
    LocationEntry {
        content_id,
        locator,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        observed_at,
        access_class: Some(access_class),
        signer: "signer-1".to_owned(),
        asserted_by: None,
        asserted_generation: None,
        tombstoned_by: None,
    }
}

proptest! {
    #[test]
    fn location_index_tokens_tombstone_sign_verify_and_cbor_round_trip(
        ns in "[a-z0-9_-]{1,20}",
        tenant in "[a-z0-9_-]{1,20}",
        key_slug in "[a-z0-9_-]{1,20}",
        digest in prop::array::uniform32(any::<u8>()),
        signer_seed in any::<u8>(),
        basis_gen in 0u64..1000,
        seq in 0u64..1000,
        observed_at in any::<u64>(),
        is_delete in any::<bool>(),
    ) {
        for class in [AccessClass::Public, AccessClass::Scope, AccessClass::StoredUnverified] {
            let parsed = AccessClass::from_token(class.token())
                .map_err(|err| TestCaseError::fail(format!("access class round-trip: {err}")))?;
            prop_assert_eq!(parsed, class);
        }
        prop_assert!(matches!(
            AccessClass::from_token("unknown-class"),
            Err(LocationIndexError::Field { field: "access_class", .. })
        ), "assertion failed");

        for state in [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ] {
            let parsed = LocationState::from_token(state.token())
                .map_err(|err| TestCaseError::fail(format!("state round-trip: {err}")))?;
            prop_assert_eq!(parsed, state);
        }
        prop_assert!(matches!(
            LocationState::from_token("unknown-state"),
            Err(LocationIndexError::Field { field: "state", .. })
        ), "assertion failed");

        for kind in [TombstoneKind::Stale, TombstoneKind::Delete] {
            let parsed = TombstoneKind::from_token(kind.token())
                .map_err(|err| TestCaseError::fail(format!("tombstone kind round-trip: {err}")))?;
            prop_assert_eq!(parsed, kind);
        }
        prop_assert!(matches!(
            TombstoneKind::from_token("unknown-kind"),
            Err(LocationIndexError::Field { field: "kind", .. })
        ), "assertion failed");

        prop_assert!(matches!(
            LocationIndex::new("", &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        ), "assertion failed");
        prop_assert!(matches!(
            LocationIndex::new(&ns, ""),
            Err(LocationIndexError::Field { field: "tenant_scope", .. })
        ), "assertion failed");

        let signing_key = SigningKey::from_bytes(&[signer_seed; 32]);
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let locator = make_locator(&key_slug)?;
        let kind = if is_delete {
            TombstoneKind::Delete
        } else {
            TombstoneKind::Stale
        };

        let body = TombstoneBodyV1 {
            basis_generation: basis_gen,
            content_id,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator: locator.clone(),
            namespace_id: ns.clone(),
            observed_at,
            sequence: seq,
            signer_id: "auditor-1".to_owned(),
            key: signing_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            tenant_scope: tenant.clone(),
        };
        let tombstone = LocationTombstoneV1::sign(body, &signing_key)
            .map_err(|err| TestCaseError::fail(format!("tombstone sign failed: {err}")))?;
        tombstone
            .verify()
            .map_err(|err| TestCaseError::fail(format!("tombstone verify failed: {err}")))?;

        let wire = tombstone
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("tombstone encode failed: {err}")))?;
        let decoded = LocationTombstoneV1::decode(&wire)
            .map_err(|err| TestCaseError::fail(format!("tombstone decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &tombstone);
        let id_a = tombstone
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id a failed: {err}")))?;
        let id_b = decoded
            .tombstone_id()
            .map_err(|err| TestCaseError::fail(format!("tombstone_id b failed: {err}")))?;
        prop_assert_eq!(id_a, id_b);

        let entry = make_entry(content_id, locator, AccessClass::Scope, LocationState::Fresh, observed_at);
        let cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries(&ns, &tenant, cursor, None, vec![entry])
            .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;
        let encoded_index = index
            .encode()
            .map_err(|err| TestCaseError::fail(format!("index encode failed: {err}")))?;
        let decoded_index = LocationIndex::decode(&encoded_index)
            .map_err(|err| TestCaseError::fail(format!("index decode failed: {err}")))?;
        prop_assert_eq!(decoded_index.namespace_id(), ns.as_str());
        prop_assert_eq!(decoded_index.tenant_scope(), tenant.as_str());
        prop_assert_eq!(decoded_index.len(), 1);

        let bad_cursor = ScopeCursor {
            head_generation: Some(1),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        prop_assert!(matches!(
            LocationIndex::from_entries(&ns, &tenant, bad_cursor, None, Vec::new()),
            Err(LocationIndexError::Field { field: "head_snapshot_id", .. })
        ), "assertion failed");
    }

    #[test]
    fn location_policy_visibility_and_external_ack_coalescing(
        ns in "[a-z0-9_-]{1,16}",
        tenant in "[a-z0-9_-]{1,16}",
        key_slug in "[a-z0-9_-]{1,16}",
        digest in prop::array::uniform32(any::<u8>()),
        class_idx in 0usize..3,
        state_idx in 0usize..4,
        observed_at in any::<u64>(),
    ) {
        prop_assert!(matches!(
            ScopeAuthorization::for_scope("", &tenant),
            Err(LocationIndexError::Field { field: "namespace", .. })
        ), "assertion failed");

        let class = access_class_from_idx(class_idx);
        let state = location_state_from_idx(state_idx);
        let content_id = ContentId::new(HashProfile::RawBlake3_256, digest);
        let locator = make_locator(&key_slug)?;
        let entry = make_entry(content_id, locator.clone(), class, state, observed_at);
        let cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = LocationIndex::from_entries(&ns, &tenant, cursor, None, vec![entry])
            .map_err(|err| TestCaseError::fail(format!("index build failed: {err}")))?;

        let anon = ScopeAuthorization::anonymous();
        let anon_view = anon.view(&index);
        prop_assert!(anon_view.is_visibly_empty());
        prop_assert_eq!(anon_view.acknowledge(&content_id, &locator), AckResult::NotPresent);
        prop_assert_eq!(
            anon_view.acknowledge_external(&content_id, &locator),
            ExternalAck::NotVerifiedPresent
        );

        let public_reader = ScopeAuthorization::anonymous().with_public_visible(true);
        let public_view = public_reader.view(&index);
        prop_assert_eq!(public_view.visible_len(), usize::from(class == AccessClass::Public));

        let same_scope = ScopeAuthorization::for_scope(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err}")))?;
        let same_view = same_scope.view(&index);
        prop_assert_eq!(same_view.visible_len(), 1);
        let expected_ack = match state {
            LocationState::Fresh => AckResult::VerifiedPresent,
            LocationState::Unverified => AckResult::Indeterminate,
            LocationState::Stale | LocationState::Deleted => AckResult::NotPresent,
        };
        prop_assert_eq!(same_view.acknowledge(&content_id, &locator), expected_ack);
        let expected_ext = match expected_ack {
            AckResult::VerifiedPresent => ExternalAck::VerifiedPresent,
            AckResult::NotPresent | AckResult::Indeterminate => ExternalAck::NotVerifiedPresent,
        };
        prop_assert_eq!(same_view.acknowledge_external(&content_id, &locator), expected_ext);

        let hide_unverified = same_scope.with_unverified_visible(false);
        let hidden_view = hide_unverified.view(&index);
        prop_assert_eq!(
            hidden_view.visible_len(),
            usize::from(class != AccessClass::StoredUnverified)
        );

        let other_scope = ScopeAuthorization::for_scope(format!("{ns}-other"), &tenant)
            .map_err(|err| TestCaseError::fail(format!("other_scope failed: {err}")))?;
        prop_assert!(other_scope.view(&index).is_visibly_empty());
    }

    #[test]
    fn talk_page_post_body_material_sign_verify_and_supersede(
        object_id in prop::collection::vec(any::<u8>(), 1..=32),
        body_a in "[a-zA-Z0-9 .,_-]{1,64}",
        body_b in "[a-zA-Z0-9 .,_-]{1,64}",
        authored_at in 1u64..10_000_000,
        author_seed in any::<u8>(),
        salt in prop::array::uniform32(any::<u8>()),
    ) {
        for kind in ChangeKind::ALL {
            prop_assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
        }
        for reason in RedactionReason::ALL {
            prop_assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
        }

        let mat = BodyMaterial::from_parts(body_a.clone(), salt)
            .map_err(|err| TestCaseError::fail(format!("BodyMaterial::from_parts failed: {err}")))?;
        let mat_bytes = mat
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("BodyMaterial encode failed: {err}")))?;
        let mat_decoded = BodyMaterial::from_canonical_bytes(&mat_bytes)
            .map_err(|err| TestCaseError::fail(format!("BodyMaterial decode failed: {err}")))?;
        prop_assert_eq!(&mat_decoded, &mat);
        prop_assert_eq!(
            mat.commitment()
                .map_err(|err| TestCaseError::fail(format!("commitment a failed: {err}")))?,
            mat_decoded
                .commitment()
                .map_err(|err| TestCaseError::fail(format!("commitment b failed: {err}")))?
        );

        let author_key = SigningKey::from_bytes(&[author_seed; 32]);
        let other_key = SigningKey::from_bytes(&[author_seed.wrapping_add(1); 32]);

        let post1 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body_a.clone(),
            },
            &author_key,
        )
        .map_err(|err| TestCaseError::fail(format!("TalkPost::sign 1 failed: {err}")))?;
        post1
            .verify()
            .map_err(|err| TestCaseError::fail(format!("post1 verify failed: {err}")))?;
        prop_assert_eq!(post1.body(), Some(body_a.as_str()));

        let post1_bytes = post1
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("post1 encode failed: {err}")))?;
        let post1_decoded = TalkPost::from_canonical_bytes(&post1_bytes)
            .map_err(|err| TestCaseError::fail(format!("post1 decode failed: {err}")))?;
        prop_assert_eq!(
            post1
                .post_id()
                .map_err(|err| TestCaseError::fail(format!("post_id 1 failed: {err}")))?,
            post1_decoded
                .post_id()
                .map_err(|err| TestCaseError::fail(format!("post_id decoded failed: {err}")))?
        );

        let post1_id = post1
            .post_id()
            .map_err(|err| TestCaseError::fail(format!("post1_id failed: {err}")))?;
        let post2 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: Some(post1_id),
                authored_at: authored_at.saturating_add(1),
                body: body_b.clone(),
            },
            &author_key,
        )
        .map_err(|err| TestCaseError::fail(format!("TalkPost::sign 2 failed: {err}")))?;
        post2
            .check_supersedes(&post1)
            .map_err(|err| TestCaseError::fail(format!("same-author supersede failed: {err}")))?;

        let cross_author_post = TalkPost::sign(
            PostDraft {
                object_id,
                parent_post_id: None,
                supersedes: Some(post1_id),
                authored_at: authored_at.saturating_add(2),
                body: body_b,
            },
            &other_key,
        )
        .map_err(|err| TestCaseError::fail(format!("cross-author sign failed: {err}")))?;
        prop_assert!(cross_author_post.check_supersedes(&post1).is_err());
    }

    #[test]
    fn talk_page_changelog_chain_verify_and_redaction_tombstone(
        object_id in prop::collection::vec(any::<u8>(), 1..=24),
        body_text in "[a-zA-Z0-9 _-]{1,48}",
        reason_idx in 0usize..6,
        actor_seed in any::<u8>(),
        authored_at in 1u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&[actor_seed; 32]);
        let post = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body_text,
            },
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("post sign failed: {err}")))?;
        let post_id = post
            .post_id()
            .map_err(|err| TestCaseError::fail(format!("post_id failed: {err}")))?;

        let e0 = SignedEntry::sign(
            EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, authored_at)
                .with_refs(vec![EntryRef::Content(post_id)])
                .with_summary("initial edit"),
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("e0 sign failed: {err}")))?
        .receive(authored_at + 10);

        let reason = RedactionReason::ALL[reason_idx % RedactionReason::ALL.len()];
        let redaction = Redaction {
            target: RedactionTarget::Post(post_id),
            reason,
        };
        let e1_draft = EntryDraft::after(&e0, ChangeKind::Redact, authored_at + 20)
            .map_err(|err| TestCaseError::fail(format!("e1 draft failed: {err}")))?
            .with_redaction(redaction);
        let e1 = SignedEntry::sign(e1_draft, &key)
            .map_err(|err| TestCaseError::fail(format!("e1 sign failed: {err}")))?
            .receive(authored_at + 30);

        let entries = vec![e0, e1.clone()];
        let head = verify_chain(&object_id, None, &entries)
            .map_err(|err| TestCaseError::fail(format!("verify_chain failed: {err}")))?;
        let expected_head = e1
            .checkpoint()
            .map_err(|err| TestCaseError::fail(format!("checkpoint failed: {err}")))?;
        prop_assert_eq!(head, Some(expected_head));
        verify_chain_to_head(&object_id, None, &entries, Some(expected_head))
            .map_err(|err| TestCaseError::fail(format!("verify_chain_to_head failed: {err}")))?;

        let mut foreign_obj = object_id;
        foreign_obj[0] = foreign_obj[0].wrapping_add(1);
        prop_assert!(matches!(
            verify_chain(&foreign_obj, None, &entries),
            Err(ChainError::ForeignEntry { seq: 0 })
        ), "assertion failed");
        prop_assert!(matches!(
            verify_chain(e1.signed().object_id(), None, &entries[1..]),
            Err(ChainError::Gap { expected: 0, found: 1 })
        ), "assertion failed");

        let redacted_post = post
            .redacted(&e1)
            .map_err(|err| TestCaseError::fail(format!("post.redacted failed: {err}")))?;
        prop_assert!(redacted_post.body().is_none());
        let received = post.receive(authored_at + 5);
        prop_assert!(matches!(
            render_post(received.post(), &entries),
            Ok(Rendered::Removed(_))
        ));
    }

    #[test]
    fn thread_resolution_check_and_permutation_invariant_projection(
        thread_bytes in prop::array::uniform32(any::<u8>()),
        obj_bytes in prop::array::uniform32(any::<u8>()),
        edit_bytes in prop::array::uniform32(any::<u8>()),
        prop_event_bytes in prop::array::uniform32(any::<u8>()),
        res_event_bytes in prop::array::uniform32(any::<u8>()),
        blob_bytes in prop::array::uniform32(any::<u8>()),
        author_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
        prop_assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
        prop_assert!(!is_thread_event_kind("chat.unknown.v1"));

        let thread = Hash::from_bytes(thread_bytes);
        let obj_hash = Hash::from_bytes(obj_bytes);
        let edit_hash = Hash::from_bytes(edit_bytes);
        let prop_id = Hash::from_bytes(prop_event_bytes);
        let mut res_bytes = res_event_bytes;
        if res_bytes == prop_event_bytes {
            res_bytes[0] = res_bytes[0].wrapping_add(1);
        }
        let res_id = Hash::from_bytes(res_bytes);
        let author: AuthorKey = author_bytes;
        let object = ObjectRef::new(obj_hash, author);

        let blob_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::from_bytes(blob_bytes),
            author,
            hint: None,
        };
        let bad_link = ChatLink {
            kind: ChatLinkKind::Event,
            hash: Hash::from_bytes(blob_bytes),
            author,
            hint: None,
        };

        let proposal = ChatProposal {
            object: object.clone(),
            base: obj_hash,
            content: blob_link.clone(),
            thread,
            supersedes: None,
        };
        let prop_event = ThreadEvent::Proposal(proposal);
        check_thread_event(CHAT_PROPOSAL_KIND, &prop_event)
            .map_err(|err| TestCaseError::fail(format!("proposal check failed: {err}")))?;
        prop_assert!(matches!(
            check_thread_event(CHAT_RESOLUTION_KIND, &prop_event),
            Err(ThreadEventError::KindMismatch { .. })
        ), "assertion failed");

        let bad_decision = ChatResolution::decision(thread, bad_link);
        prop_assert!(matches!(bad_decision, Err(ThreadEventError::Field(_))));

        let resolution = ChatResolution::edit(thread, object.clone(), edit_hash);
        let res_event = ThreadEvent::Resolution(resolution);
        check_thread_event(CHAT_RESOLUTION_KIND, &res_event)
            .map_err(|err| TestCaseError::fail(format!("resolution check failed: {err}")))?;

        let rejection = ThreadEvent::Rejection(ChatProposalRejection {
            proposal: prop_id,
            reason: blob_link,
        });
        check_thread_event(CHAT_PROPOSAL_REJECTION_KIND, &rejection)
            .map_err(|err| TestCaseError::fail(format!("rejection check failed: {err}")))?;

        let withdrawal = ThreadEvent::Withdrawal(ChatProposalWithdrawal { proposal: prop_id });
        check_thread_event(CHAT_PROPOSAL_WITHDRAWAL_KIND, &withdrawal)
            .map_err(|err| TestCaseError::fail(format!("withdrawal check failed: {err}")))?;

        let rec_prop = ThreadEventRecord {
            id: prop_id,
            author,
            after: Vec::new(),
            backlink: None,
            event: prop_event,
        };
        let rec_res = ThreadEventRecord {
            id: res_id,
            author,
            after: vec![prop_id],
            backlink: None,
            event: res_event,
        };
        let accept_edit = AcceptingEdit {
            id: edit_hash,
            author,
            object: object.clone(),
            proposal: prop_id,
        };

        let auth = AllowAllAuthority;
        let forward = project_threads(
            vec![rec_prop.clone(), rec_res.clone()],
            vec![accept_edit.clone()],
            &auth,
        );
        let reversed_duped = project_threads(
            vec![rec_res, rec_prop.clone(), rec_prop],
            vec![accept_edit.clone(), accept_edit],
            &auth,
        );
        prop_assert_eq!(&forward, &reversed_duped);
        prop_assert!(forward.resolution_of(&thread).is_some());
        let proposals = forward.proposals_for(&object);
        prop_assert_eq!(proposals.len(), 1);
        prop_assert!(matches!(proposals[0].state, ProposalState::Accepted { .. }), "assertion failed");
    }

    #[test]
    fn xmod_talk_page_location_policy_and_thread_resolution_bridge(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        slug in "[a-z0-9_-]{1,12}",
        body_text in "[a-zA-Z0-9 _-]{1,40}",
        seed in any::<u8>(),
        authored_at in 1u64..100_000,
    ) {
        let signing_key = SigningKey::from_bytes(&[seed; 32]);
        let obj_hash_bytes = *blake3::hash(format!("{ns}/{tenant}/{slug}").as_bytes()).as_bytes();
        let post = TalkPost::sign(
            PostDraft {
                object_id: obj_hash_bytes.to_vec(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body_text,
            },
            &signing_key,
        )
        .map_err(|err| TestCaseError::fail(format!("bridge post sign failed: {err}")))?;
        let post_id = post
            .post_id()
            .map_err(|err| TestCaseError::fail(format!("bridge post_id failed: {err}")))?;

        let locator = make_locator(&slug)?;
        let entry = make_entry(post_id, locator.clone(), AccessClass::Scope, LocationState::Fresh, authored_at);
        let cursor = ScopeCursor {
            head_generation: Some(0),
            head_snapshot_id: Some(SnapshotId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [7u8; 32],
            ))),
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let mut index = LocationIndex::from_entries(&ns, &tenant, cursor, None, vec![entry])
            .map_err(|err| TestCaseError::fail(format!("bridge index failed: {err}")))?;

        let scope_auth = ScopeAuthorization::for_scope(&ns, &tenant)
            .map_err(|err| TestCaseError::fail(format!("bridge scope_auth failed: {err}")))?;
        prop_assert_eq!(
            scope_auth.view(&index).acknowledge(&post_id, &locator),
            AckResult::VerifiedPresent
        );
        prop_assert_eq!(
            scope_auth.view(&index).acknowledge_external(&post_id, &locator),
            ExternalAck::VerifiedPresent
        );

        let author: AuthorKey = signing_key.verifying_key().to_bytes();
        let obj_ref = ObjectRef::new(Hash::from_bytes(obj_hash_bytes), author);
        let thread_hash = Hash::from_bytes(*blake3::hash(b"bridge-thread").as_bytes());
        let edit_hash = Hash::from_bytes(*blake3::hash(b"bridge-edit").as_bytes());
        let res_hash = Hash::from_bytes(*blake3::hash(b"bridge-res").as_bytes());
        let proj = project_threads(
            vec![ThreadEventRecord {
                id: res_hash,
                author,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::edit(thread_hash, obj_ref.clone(), edit_hash)),
            }],
            Vec::new(),
            &AllowAllAuthority,
        );
        prop_assert_eq!(proj.resolutions_producing(&obj_ref, &edit_hash).len(), 1);

        let delete_tombstone = LocationTombstoneV1::sign(
            TombstoneBodyV1 {
                basis_generation: 0,
                content_id: post_id,
                domain_context: TOMBSTONE_DOMAIN.to_owned(),
                kind: TombstoneKind::Delete,
                locator: locator.clone(),
                namespace_id: ns,
                observed_at: authored_at + 1,
                sequence: 0,
                signer_id: "bridge-signer".to_owned(),
                key: signing_key.verifying_key().to_bytes(),
                suite: SUITE_ED25519.to_owned(),
                tenant_scope: tenant,
            },
            &signing_key,
        )
        .map_err(|err| TestCaseError::fail(format!("delete tombstone sign failed: {err}")))?;
        index
            .apply_tombstone(&delete_tombstone)
            .map_err(|err| TestCaseError::fail(format!("apply_tombstone failed: {err}")))?;

        prop_assert_eq!(
            scope_auth.view(&index).acknowledge(&post_id, &locator),
            AckResult::NotPresent
        );
        prop_assert_eq!(
            scope_auth.view(&index).acknowledge_external(&post_id, &locator),
            ExternalAck::NotVerifiedPresent
        );
    }
}
