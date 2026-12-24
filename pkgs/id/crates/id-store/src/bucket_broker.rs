//! Shared-bucket broker authorization (slice C9136-02, issue #10168;
//! design part C §"#9136 shared bucket (S2.10–S2.13, S2.18)").
//!
//! A shared bucket holds many tenants' objects in one physical store.
//! The broker is the only path to that store, and it authorizes every
//! request **before** the storage call: a request that is refused never
//! reaches storage, so a refused `head` or `list` cannot tell its caller
//! whether an object exists (no presence probe), and a refused `put` or
//! `delete` changes nothing.
//!
//! The rules, in the order they are checked:
//!
//! 1. **Isolation is mandatory.** The [`BucketRef`] must name a bucket and
//!    a trust domain; a broker without them is not built
//!    ([`BrokerError::MissingIsolation`]). Every request must name its
//!    tenant and principal; a request without either is refused the same
//!    way, never served with a permissive default.
//! 2. **The tenant must live in this bucket's trust domain.** A tenant
//!    the broker does not know, or one registered in another trust
//!    domain, is [`BrokerError::Unauthorized`]. The two cases answer
//!    alike, so the refusal does not reveal which tenants exist.
//! 3. **The principal needs a grant for this operation on this tenant.**
//!    Grants are per (principal, tenant, operation); a grant on one
//!    tenant says nothing about another, and a grant for `get` says
//!    nothing about `head`, `list`, `put` or `delete`.
//!
//! Only then does the broker call storage, and always inside the
//! request's own tenant namespace: `list` returns that namespace's keys
//! and nothing else, and a key from another tenant's namespace does not
//! address that tenant's object.
//!
//! The broker passes opaque bytes. Encryption is a separate interface
//! (the design keeps broker and encryption apart; see
//! [`crate::bucket_locator`] for the locator and ciphertext model), so
//! nothing here sees plaintext or a content ID.
//!
//! Rollback (per the issue): disable the brokered shared bucket and route
//! tenants to isolated bucket configuration. Authorization is never
//! loosened to get there.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use id_core::port::{ObjectBucketPort, Port, PortDescriptor, PortKind};

use crate::bucket_locator::{Locator, TenantId};

/// The bucket operations the broker authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BucketOp {
    /// Read an object's bytes.
    Get,
    /// List the keys in a tenant namespace.
    List,
    /// Probe whether an object exists, and its length.
    Head,
    /// Write an object.
    Put,
    /// Remove an object.
    Delete,
}

impl BucketOp {
    /// Every operation, in a fixed order.
    pub const ALL: [Self; 5] = [Self::Get, Self::List, Self::Head, Self::Put, Self::Delete];

    /// A stable lowercase name for logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::List => "list",
            Self::Head => "head",
            Self::Put => "put",
            Self::Delete => "delete",
        }
    }

    /// Whether this operation mutates bucket state (`put` or `delete`).
    #[must_use]
    pub const fn is_mutating(self) -> bool {
        matches!(self, Self::Put | Self::Delete)
    }
}

/// How far the bucket trusts its co-tenants (design §"#9136").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustMode {
    /// Every tenant of the bucket is in one trust domain.
    Trusted,
    /// Co-tenants are untrusted: they see ciphertext only, behind
    /// broker-enforced opaque keys.
    BrokeredUntrusted,
}

/// The bucket's isolation configuration. `bucket_id` and `trust_domain`
/// are mandatory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketRef {
    /// The physical bucket's identity.
    pub bucket_id: String,
    /// The trust domain every tenant of this bucket must belong to.
    pub trust_domain: String,
    /// Co-tenant trust mode.
    pub mode: TrustMode,
}

/// An opaque object key inside one tenant namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectKey([u8; 32]);

impl ObjectKey {
    /// A key from its 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key a tenant-opaque [`Locator`] names.
    pub const fn from_locator(locator: &Locator) -> Self {
        Self(*locator.as_bytes())
    }

    /// The key's raw bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// One brokered request: who is asking, for which tenant namespace.
/// Both are required; `None` is refused as missing isolation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerRequest {
    /// The tenant namespace the request addresses.
    pub tenant: Option<TenantId>,
    /// The principal making the request. Empty counts as missing.
    pub principal: Option<String>,
}

impl BrokerRequest {
    /// A request naming both tenant and principal.
    pub fn new(tenant: TenantId, principal: impl Into<String>) -> Self {
        Self {
            tenant: Some(tenant),
            principal: Some(principal.into()),
        }
    }
}

/// A storage backend's own failure, passed through unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    /// The backend could not be reached or did not answer.
    Unavailable(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "storage unavailable: {why}"),
        }
    }
}

impl std::error::Error for StorageError {}

/// Why the broker refused or failed a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrokerError {
    /// A mandatory isolation field is missing: the named one.
    MissingIsolation(&'static str),
    /// The request is not authorized. Refused before any storage call,
    /// with no detail about why, so the answer leaks nothing.
    Unauthorized,
    /// Authorized, but the object is not in the tenant's namespace.
    NotFound,
    /// Authorized, but storage failed.
    Storage(StorageError),
}

impl fmt::Display for BrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingIsolation(field) => write!(f, "missing isolation field {field}"),
            Self::Unauthorized => f.write_str("unauthorized"),
            Self::NotFound => f.write_str("not found"),
            Self::Storage(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for BrokerError {}

impl From<StorageError> for BrokerError {
    fn from(err: StorageError) -> Self {
        Self::Storage(err)
    }
}

/// The physical store behind the broker. Every call names the tenant
/// namespace it acts in; the broker only ever passes the request's own,
/// already authorized, tenant.
pub trait ObjectStorage {
    /// The object's bytes, or `None` when absent.
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError>;
    /// The object's length, or `None` when absent.
    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError>;
    /// Every key in the namespace, in ascending order.
    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError>;
    /// Write the object, replacing any previous bytes.
    fn put(&mut self, tenant: TenantId, key: ObjectKey, bytes: Vec<u8>)
    -> Result<(), StorageError>;
    /// Remove the object; `true` when it existed.
    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError>;
}

/// An in-memory [`ObjectStorage`], namespaced by tenant.
#[derive(Debug, Clone, Default)]
pub struct MemoryStorage {
    objects: BTreeMap<(TenantId, ObjectKey), Vec<u8>>,
}

impl MemoryStorage {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored objects across all tenants.
    #[must_use]
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Whether the store holds zero objects.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Total stored payload bytes across all tenants.
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.objects.values().map(Vec::len).sum()
    }
}

impl ObjectStorage for MemoryStorage {
    fn get(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<Vec<u8>>, StorageError> {
        Ok(self.objects.get(&(tenant, *key)).cloned())
    }

    fn head(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<Option<u64>, StorageError> {
        Ok(self
            .objects
            .get(&(tenant, *key))
            .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX)))
    }

    fn list(&mut self, tenant: TenantId) -> Result<Vec<ObjectKey>, StorageError> {
        Ok(self
            .objects
            .range((tenant, ObjectKey([0; 32]))..=(tenant, ObjectKey([u8::MAX; 32])))
            .map(|((_, key), _)| *key)
            .collect())
    }

    fn put(
        &mut self,
        tenant: TenantId,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), StorageError> {
        self.objects.insert((tenant, key), bytes);
        Ok(())
    }

    fn delete(&mut self, tenant: TenantId, key: &ObjectKey) -> Result<bool, StorageError> {
        Ok(self.objects.remove(&(tenant, *key)).is_some())
    }
}

/// The shared-bucket broker: isolation config, tenant registry, grants,
/// and the storage it guards.
#[derive(Debug)]
pub struct BucketBroker<S> {
    bucket: BucketRef,
    port_descriptor: PortDescriptor,
    /// Tenant → the trust domain it was registered in.
    tenants: BTreeMap<TenantId, String>,
    /// (principal, tenant) → granted operations.
    grants: BTreeMap<(String, TenantId), BTreeSet<BucketOp>>,
    storage: S,
}

impl<S: ObjectStorage> BucketBroker<S> {
    /// A broker over `storage` for `bucket`.
    ///
    /// # Errors
    ///
    /// [`BrokerError::MissingIsolation`] when the bucket ID or trust
    /// domain is empty.
    pub fn new(bucket: BucketRef, storage: S) -> Result<Self, BrokerError> {
        if bucket.bucket_id.is_empty() {
            return Err(BrokerError::MissingIsolation("bucket_id"));
        }
        if bucket.trust_domain.is_empty() {
            return Err(BrokerError::MissingIsolation("trust_domain"));
        }
        let port_descriptor = PortDescriptor {
            kind: PortKind::ObjectBucket,
            contract_version: id_core::port::PORT_CONTRACT_VERSION,
            resource_id: bucket.bucket_id.clone(),
            scope: bucket.trust_domain.clone(),
            required_capabilities: Vec::new(),
            optional_capabilities: Vec::new(),
            guarantees: Default::default(),
            limits: Default::default(),
        };
        Ok(Self {
            bucket,
            port_descriptor,
            tenants: BTreeMap::new(),
            grants: BTreeMap::new(),
            storage,
        })
    }

    /// The bucket's isolation configuration.
    pub const fn bucket(&self) -> &BucketRef {
        &self.bucket
    }

    /// The guarded storage, for inspection.
    pub const fn storage(&self) -> &S {
        &self.storage
    }

    /// Register a tenant in a trust domain. A tenant registered in
    /// another domain than the bucket's is known but never authorized.
    pub fn register_tenant(&mut self, tenant: TenantId, trust_domain: impl Into<String>) {
        self.tenants.insert(tenant, trust_domain.into());
    }

    /// Grant `principal` the listed operations on `tenant`, adding to
    /// any earlier grant.
    pub fn grant(
        &mut self,
        principal: impl Into<String>,
        tenant: TenantId,
        ops: impl IntoIterator<Item = BucketOp>,
    ) {
        self.grants
            .entry((principal.into(), tenant))
            .or_default()
            .extend(ops);
    }

    /// Withdraw every grant `principal` holds on `tenant`.
    pub fn revoke(&mut self, principal: &str, tenant: TenantId) {
        self.grants.remove(&(principal.to_owned(), tenant));
    }

    /// Withdraw only the listed operations from `principal` on `tenant`,
    /// pruning the grant entry if no operations remain.
    pub fn revoke_ops(
        &mut self,
        principal: &str,
        tenant: TenantId,
        ops: impl IntoIterator<Item = BucketOp>,
    ) {
        let key = (principal.to_owned(), tenant);
        let empty = if let Some(granted) = self.grants.get_mut(&key) {
            for op in ops {
                granted.remove(&op);
            }
            granted.is_empty()
        } else {
            false
        };
        if empty {
            self.grants.remove(&key);
        }
    }

    /// Total number of registered tenants (across all trust domains).
    #[must_use]
    pub fn tenant_count(&self) -> usize {
        self.tenants.len()
    }

    /// Number of registered tenants that belong to this bucket's trust domain.
    #[must_use]
    pub fn in_domain_tenant_count(&self) -> usize {
        self.tenants
            .values()
            .filter(|domain| **domain == self.bucket.trust_domain)
            .count()
    }

    /// Number of active `(principal, tenant)` grant entries.
    #[must_use]
    pub fn grant_entry_count(&self) -> usize {
        self.grants.len()
    }

    /// Decide a request without touching storage. Returns the tenant
    /// namespace the request may act in.
    ///
    /// # Errors
    ///
    /// [`BrokerError::MissingIsolation`] or [`BrokerError::Unauthorized`].
    pub fn authorize(
        &self,
        request: &BrokerRequest,
        op: BucketOp,
    ) -> Result<TenantId, BrokerError> {
        let tenant = request
            .tenant
            .ok_or(BrokerError::MissingIsolation("tenant"))?;
        let principal = request
            .principal
            .as_deref()
            .filter(|principal| !principal.is_empty())
            .ok_or(BrokerError::MissingIsolation("principal"))?;
        let in_domain = self
            .tenants
            .get(&tenant)
            .is_some_and(|domain| *domain == self.bucket.trust_domain);
        if !in_domain {
            return Err(BrokerError::Unauthorized);
        }
        let granted = self
            .grants
            .get(&(principal.to_owned(), tenant))
            .is_some_and(|ops| ops.contains(&op));
        if granted {
            Ok(tenant)
        } else {
            Err(BrokerError::Unauthorized)
        }
    }

    /// Brokered `get`.
    ///
    /// # Errors
    ///
    /// Any refusal from [`Self::authorize`], [`BrokerError::NotFound`],
    /// or a storage failure.
    pub fn get(
        &mut self,
        request: &BrokerRequest,
        key: &ObjectKey,
    ) -> Result<Vec<u8>, BrokerError> {
        let tenant = self.authorize(request, BucketOp::Get)?;
        self.storage.get(tenant, key)?.ok_or(BrokerError::NotFound)
    }

    /// Brokered `head`: the object's length.
    ///
    /// # Errors
    ///
    /// Any refusal from [`Self::authorize`], [`BrokerError::NotFound`],
    /// or a storage failure.
    pub fn head(&mut self, request: &BrokerRequest, key: &ObjectKey) -> Result<u64, BrokerError> {
        let tenant = self.authorize(request, BucketOp::Head)?;
        self.storage.head(tenant, key)?.ok_or(BrokerError::NotFound)
    }

    /// Brokered `list` of the request's own tenant namespace.
    ///
    /// # Errors
    ///
    /// Any refusal from [`Self::authorize`], or a storage failure.
    pub fn list(&mut self, request: &BrokerRequest) -> Result<Vec<ObjectKey>, BrokerError> {
        let tenant = self.authorize(request, BucketOp::List)?;
        Ok(self.storage.list(tenant)?)
    }

    /// Brokered `put`.
    ///
    /// # Errors
    ///
    /// Any refusal from [`Self::authorize`], or a storage failure.
    pub fn put(
        &mut self,
        request: &BrokerRequest,
        key: ObjectKey,
        bytes: Vec<u8>,
    ) -> Result<(), BrokerError> {
        let tenant = self.authorize(request, BucketOp::Put)?;
        Ok(self.storage.put(tenant, key, bytes)?)
    }

    /// Brokered `delete`.
    ///
    /// # Errors
    ///
    /// Any refusal from [`Self::authorize`], [`BrokerError::NotFound`],
    /// or a storage failure.
    pub fn delete(&mut self, request: &BrokerRequest, key: &ObjectKey) -> Result<(), BrokerError> {
        let tenant = self.authorize(request, BucketOp::Delete)?;
        if self.storage.delete(tenant, key)? {
            Ok(())
        } else {
            Err(BrokerError::NotFound)
        }
    }
}

impl<S: ObjectStorage> Port for BucketBroker<S> {
    fn descriptor(&self) -> &PortDescriptor {
        &self.port_descriptor
    }
}

impl<S: ObjectStorage> ObjectBucketPort for BucketBroker<S> {}

#[cfg(test)]
mod port_tests {
    use super::*;
    use id_core::port::{
        CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortError, PortKind,
    };

    #[test]
    #[expect(clippy::unwrap_used)]
    fn shared_bucket_is_an_isolated_object_bucket_port() {
        let bucket = BucketRef {
            bucket_id: "shared-prod".into(),
            trust_domain: "collaboration".into(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let broker = BucketBroker::new(bucket, MemoryStorage::new()).unwrap();

        assert_eq!(broker.descriptor().kind, PortKind::ObjectBucket);
        assert_eq!(broker.descriptor().contract_version, PORT_CONTRACT_VERSION);
        assert_eq!(broker.descriptor().resource_id, "shared-prod");
        assert_eq!(broker.descriptor().scope, "collaboration");
        assert!(matches!(
            broker.negotiate(&OperationRequest {
                required_capabilities: vec![CapabilityId::RANGE_READ],
                protocol_version: PORT_CONTRACT_VERSION,
            }),
            Err(PortError::UnsupportedCapability {
                capability: CapabilityId::RANGE_READ,
                port: PortKind::ObjectBucket,
            })
        ));
    }

    #[test]
    fn observability_helpers_and_fine_grained_revoke_ops_work() {
        assert!(!BucketOp::Get.is_mutating());
        assert!(!BucketOp::List.is_mutating());
        assert!(!BucketOp::Head.is_mutating());
        assert!(BucketOp::Put.is_mutating());
        assert!(BucketOp::Delete.is_mutating());

        let bucket = BucketRef {
            bucket_id: "shared-obs".into(),
            trust_domain: "prod".into(),
            mode: TrustMode::BrokeredUntrusted,
        };
        let mut broker = BucketBroker::new(bucket, MemoryStorage::new()).unwrap();
        let t1 = TenantId::from_bytes([1; 16]);
        let t2 = TenantId::from_bytes([2; 16]);
        broker.register_tenant(t1, "prod");
        broker.register_tenant(t2, "staging");
        assert_eq!(broker.tenant_count(), 2);
        assert_eq!(broker.in_domain_tenant_count(), 1);
        assert!(broker.storage().is_empty());

        broker.grant("alice", t1, [BucketOp::Get, BucketOp::Put]);
        assert_eq!(broker.grant_entry_count(), 1);

        let req = BrokerRequest::new(t1, "alice");
        let key = ObjectKey::from_bytes([9; 32]);
        broker.put(&req, key, vec![1, 2, 3, 4]).unwrap();
        assert_eq!(broker.storage().len(), 1);
        assert_eq!(broker.storage().total_bytes(), 4);

        broker.revoke_ops("alice", t1, [BucketOp::Put]);
        assert_eq!(broker.grant_entry_count(), 1);
        assert!(broker.authorize(&req, BucketOp::Get).is_ok());
        assert_eq!(
            broker.authorize(&req, BucketOp::Put),
            Err(BrokerError::Unauthorized)
        );

        broker.revoke_ops("alice", t1, [BucketOp::Get]);
        assert_eq!(broker.grant_entry_count(), 0);
        assert_eq!(
            broker.authorize(&req, BucketOp::Get),
            Err(BrokerError::Unauthorized)
        );
    }
}
