//! Group-owned document access (#32510). Supply the settled projection of
//! **verified** group events at each transition, including removals. Rebuild
//! from ordered access history on restart. A directory hint or the host's
//! own key has no special authority. Do not expose ingest errors to peers.
//!
//! The communal namespace is the graph ID of the group. The canonical name
//! has components "docs" and the descriptor ID, also carried as
//! type-1 UTF-8 terms in the signed scope. No path comes from the requester.
//! This gates access to content. It neither authorizes an unencrypted
//! private transport nor substitutes for checking historical batch evidence.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context as _, Result, ensure};
use id_core::cap_area::AreaPoint;
use id_core::graph::delegation::{
    GrantV2, ID_PROFILE, NamespaceKind, Permission, Profile, verify_revocation,
};
use id_core::graph::term::Term;
use id_core::hash_profile::ProfileDispatch;
use id_core::hex::hex_encode;
use id_core::signed_envelope::{Envelope, EnvelopeId};
use id_events::groups::{Key, Policy, Projection, Role};
use id_grants::{
    Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester, Scope, Subject,
};
use id_store::collab_graph::{Descriptor, Session};
use p2panda_core::Hash;

pub mod delivery;

/// Per-document resource bounds. Never evict a nonce or revocation to fit more.
const MAX_GRANTS: usize = 4096;
const MAX_PAYLOAD: usize = 64 * 1024;

/// A trusted caller supplies a fresh time and the authenticated principal's
/// ceiling at ingest, join, and before each delivery or mutation.
#[derive(Clone, Copy)]
pub struct Check<'a> {
    /// UTC Unix seconds.
    pub now: u64,
    /// Independently verified classification ceiling.
    pub ceiling: &'a str,
}

/// Private access projection. Serialize membership and access changes with
/// use, including the final permission check before each durable mutation.
pub struct GroupAuthority {
    group: Hash,
    descriptor: Descriptor,
    doc: String,
    members: BTreeMap<Key, Role>,
    policy: Option<Policy>,
    records: HashMap<EnvelopeId, GrantV2>,
    nonces: HashMap<(Key, Vec<u8>), EnvelopeId>,
    grants: GrantSet,
}

fn grant_id(id: EnvelopeId) -> GrantId {
    GrantId(hex_encode(id.digest()))
}

fn level(name: &str) -> Option<usize> {
    ["public", "internal", "private", "sensitive"]
        .iter()
        .position(|s| *s == name)
}

impl GroupAuthority {
    /// Bind the authenticated descriptor to the group event ID. Call
    /// `membership` with the starting projection before granting access.
    pub fn new(descriptor: &Descriptor, group: Hash) -> Result<Self> {
        let doc = descriptor.id()?;
        ensure!(
            descriptor.owner.kind == "group"
                && descriptor.owner.id == format!("content/raw-blake3-256.{}", group.to_hex()),
            "group descriptor mismatch"
        );
        Ok(Self {
            group,
            descriptor: descriptor.clone(),
            doc,
            members: BTreeMap::new(),
            policy: None,
            records: HashMap::new(),
            nonces: HashMap::new(),
            grants: GrantSet::new(),
        })
    }

    /// Advance after **each** settled membership operation. Account keys
    /// only. Never expand a device's authority to its account's full role.
    /// A departing member loses any separately held grant. Losing admin
    /// cuts that account's roots. Re-adding the key cannot revive either.
    pub fn membership(&mut self, projection: &Projection) {
        let next = projection.group(&self.group).filter(|v| v.is_active());
        let members = next.map(|v| &v.members);
        for (id, record) in &self.records {
            let grant = &record.grant;
            let lost_admin = grant.predecessor.is_none()
                && members.and_then(|m| m.get(&grant.grantor_key)) != Some(&Role::Admin);
            let lost_member = self.members.contains_key(&grant.grantee_key)
                && !members.is_some_and(|m| m.contains_key(&grant.grantee_key));
            if lost_admin || lost_member {
                self.grants.revoke(&grant_id(*id));
            }
        }
        self.members = members.cloned().unwrap_or_default();
        self.policy = next.map(|v| v.policy.clone());
    }

    fn cleared(&self, check: Check<'_>) -> bool {
        level(&self.descriptor.classification)
            .zip(level(check.ceiling))
            .is_some_and(|(stamp, ceiling)| stamp <= ceiling)
    }

    fn covers(&self, record: &GrantV2, now: u64) -> bool {
        let Ok(time) = i64::try_from(now) else {
            return false;
        };
        let grant = &record.grant;
        let point = AreaPoint {
            namespace: self.descriptor.owner.id.clone(),
            path: vec!["docs".into(), self.doc.clone()],
            time,
        };
        let path = point
            .path
            .iter()
            .map(|p| Term::typed(1, p.as_bytes().to_vec()))
            .collect::<Vec<_>>();
        record.namespace_kind == NamespaceKind::Communal
            && self.members.get(grant.space.key()) == Some(&Role::Admin)
            && grant.permissions.has(Permission::Read)
            && (grant.not_before..=grant.expires).contains(&now)
            && grant.scope.covers_path(&path)
            && record.area.includes(&point)
    }

    /// Admit a signed grant against the current group. Parent before child.
    /// The signed envelope remains the only source of scope and permissions.
    /// A repeated, live envelope is idempotent. A revoked nonce stays spent.
    pub fn admit(&mut self, envelope: &Envelope, check: Check<'_>) -> Result<EnvelopeId> {
        ensure!(
            self.cleared(check) && envelope.payload.len() <= MAX_PAYLOAD,
            "access refused"
        );
        let record = GrantV2::open(envelope, &ProfileDispatch::default())?;
        let id = envelope.id(ID_PROFILE)?;
        let grant = &record.grant;
        ensure!(self.covers(&record, check.now), "grant outside authority");
        let nonce = (grant.grantor_key, grant.nonce.clone());
        if let Some(prior) = self.nonces.get(&nonce) {
            ensure!(
                *prior == id && self.grants.is_live(&grant_id(id), check.now),
                "grant replay"
            );
            return Ok(id);
        }
        ensure!(self.records.len() < MAX_GRANTS, "grant limit");
        self.check_chain(&record)?;
        // A non-member may read and follow new batches. Even an explicit
        // Edit bit cannot elevate a guest to a group writer.
        let delegate = grant.permissions.has(Permission::Delegate);
        let projected = Grant {
            id: grant_id(id),
            issuer: hex_encode(&grant.grantor_key),
            subject: Subject::Identity(hex_encode(&grant.grantee_key)),
            scopes: BTreeSet::from([Scope::Object(self.doc.clone())]),
            operations: BTreeSet::from([Operation::Read, Operation::Subscribe]),
            duration: Duration::ExpiresAt(grant.expires),
            delegation: Delegation {
                may_delegate: delegate,
                may_redelegate: delegate,
            },
            parent: grant.predecessor.map(grant_id),
        };
        if grant.predecessor.is_some() {
            let issuer = Requester {
                identity: projected.issuer.clone(),
                ..Default::default()
            };
            self.grants
                .insert_delegated(projected, &issuer, check.now)?;
        } else {
            self.grants.insert_root(projected)?;
        }
        self.records.insert(id, record);
        self.nonces.insert(nonce, id);
        Ok(id)
    }

    fn check_chain(&self, record: &GrantV2) -> Result<()> {
        let mut seen = HashSet::from([record.grant.grantee_key]);
        let mut current = record;
        loop {
            let grant = &current.grant;
            ensure!(
                seen.len() <= Profile::INITIAL.max_depth,
                "grant chain too deep"
            );
            ensure!(seen.insert(grant.grantor_key), "delegation cycle");
            let Some(parent) = grant.predecessor else {
                ensure!(
                    &grant.grantor_key == grant.space.key(),
                    "invalid grant root"
                );
                return Ok(());
            };
            let prior = self.records.get(&parent).context("unknown parent")?;
            current.validate_child(prior, parent)?;
            current = prior;
        }
    }

    /// Authenticate a revocation by the grantor or space controller. All
    /// descendants fail the next check, including on already-open sessions.
    pub fn revoke(&mut self, envelope: &Envelope) -> Result<EnvelopeId> {
        ensure!(envelope.payload.len() <= MAX_PAYLOAD, "revocation limit");
        let target = verify_revocation(envelope, &ProfileDispatch::default(), |id| {
            self.records.get(id).map(|r| &r.grant)
        })?;
        ensure!(self.grants.revoke(&grant_id(target)), "unknown grant");
        Ok(target)
    }

    /// Apply the gate directly inside [`super::GraphHost::authorize`] for
    /// live reads and writes. Pin the opening and current access record ID
    /// from verified state, independently of the incoming batch. Creation,
    /// opening, historical replay and checkpoints require separate evidence.
    #[must_use]
    pub fn authorize_live(
        &self,
        descriptor: &Descriptor,
        opening: &Session,
        authority: &str,
        access: super::Access<'_>,
        leaf: Option<EnvelopeId>,
        check: Check<'_>,
    ) -> bool {
        if descriptor != &self.descriptor || !super::directory::graph(authority) {
            return false;
        }
        match access {
            super::Access::Read(session, viewer) => {
                session == opening && self.allows(session, viewer, Operation::Read, leaf, check)
            }
            super::Access::Write(session, batch) => {
                session == opening
                    && batch.doc == opening.doc
                    && batch.host == opening.host
                    && batch.session == opening.session
                    && batch.classification == descriptor.classification
                    && batch.authority == authority
                    && super::super::parse_note_hash(&batch.author).is_some_and(|key| {
                        self.allows(session, key.as_bytes(), Operation::Write, None, check)
                    })
            }
            _ => false,
        }
    }

    /// Recheck the principal authenticated by the transport or batch header.
    /// A missing document, missing authority, or denied operation all return
    /// false. The caller also pins the session, host and signed revision.
    #[must_use]
    pub fn allows(
        &self,
        session: &Session,
        actor: &Key,
        operation: Operation,
        leaf: Option<EnvelopeId>,
        check: Check<'_>,
    ) -> bool {
        if session.doc != self.doc || !self.cleared(check) {
            return false;
        }
        let read = matches!(operation, Operation::Read | Operation::Subscribe);
        if let Some(role) = self.members.get(actor) {
            return *role >= if read { Role::Read } else { Role::Write };
        }
        let Some(id) = leaf.filter(|_| read) else {
            return false;
        };
        let Some(record) = self.records.get(&id) else {
            return false;
        };
        // Full containment was checked before insertion. Therefore a
        // current point in the leaf is in every ancestor too. GrantSet
        // checks all revocations and expiries for exactly this lineage.
        record.grant.grantee_key == *actor
            && self.covers(record, check.now)
            && self.grants.is_live(&grant_id(id), check.now)
    }
}

pub mod history;
pub mod signed;

#[cfg(test)]
mod tests;
