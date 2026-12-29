//! World-service constructors and module lifecycle.
//!
//! Split from `mod.rs` (#4717): the `WorldService` implementation lived in
//! the session-driver module and pushed it over the F11.10 2,500-line
//! production limit. The type itself stays in `types.rs`; this module only
//! hosts the `impl` block so `mod.rs` keeps the wire-protocol driver. No
//! behavior or visibility change: methods resolve through the same
//! `crate::world_session::WorldService` path.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::Context as _;
use iroh_blobs::{
    BlobFormat, Hash,
    api::{Store, blobs::AddBytesOptions},
};
#[cfg(feature = "sandbox-exec")]
use tokio::sync::OwnedMutexGuard;
use tokio::sync::{Mutex, OwnedSemaphorePermit, RwLock, Semaphore};

use crate::time::unix_ms;
use crate::world::{JoinCapability, SessionId, WorldHandle, WorldMetrics, WorldScopes};
use crate::world_compile::Compiler;
#[cfg(feature = "sandbox-exec")]
use crate::world_compile::{COMPILE_TIMEOUT, CompileSpec};

use super::types::{
    InstallError, InviteError, InviteResponse, MAX_ADMIN_TOKEN_BYTES, MAX_WORLD_MODULE_BYTES,
    ModuleSignature, WorldService,
};
use super::{
    MAX_CONCURRENT_MODULE_UPLOADS, enqueue_all, invite_bounds, module_hash, secret_eq,
    verify_module_signature, withdraw_all,
};

/// How an install takes over from the running program.
#[cfg(feature = "sandbox-exec")]
enum InstallAct<'a> {
    /// A fresh install: the program starts from its own initial state.
    Install,
    /// A program update (#8546): the running program's state carries into
    /// the replacement, or the world refuses the act and keeps the running
    /// program. On refusal, `failure` receives the world's reason.
    CarryState {
        /// Where the world's refusal reason is written.
        failure: &'a mut Option<String>,
    },
}

/// RAII cleanup guard for a module file newly created in [`crate::world_store::ModuleDir`]
/// before the world journal commits `ProgramInstalled`.
///
/// Dropping while armed deletes the orphaned `.wasm` file so failed upgrades
/// (including F12.9 `StateNotCarried` rollbacks, actor denials, unavailable
/// world actors, and cancelled async futures) cannot leak disk space or poison
/// F12.10 `already_stored` deduplication checks. Disarming immediately once
/// `ProgramInstalled` commits preserves durable journal replay integrity.
#[cfg(feature = "sandbox-exec")]
pub(super) struct ModuleFileCleanupGuard {
    path: std::path::PathBuf,
    armed: bool,
}

#[cfg(feature = "sandbox-exec")]
impl ModuleFileCleanupGuard {
    const fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(feature = "sandbox-exec")]
impl Drop for ModuleFileCleanupGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// RAII rollback guard for an F12.10 per-account storage quota charge reserved
/// before mutating disk, blobs, or world state during a bundle update (#1067,
/// #8546).
///
/// Dropping while armed releases the charged bytes back to the ledger. Moving
/// this guard into the non-cancellable actor commit task ensures it is
/// disarmed immediately once `ProgramInstalled` commits and released only if
/// the commit fails or is never reached.
#[cfg(feature = "sandbox-exec")]
struct StorageChargeGuard {
    quota: Arc<std::sync::Mutex<crate::account_charge::AccountStorageQuota>>,
    account: String,
    bytes: u64,
    armed: bool,
}

#[cfg(feature = "sandbox-exec")]
impl StorageChargeGuard {
    const fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(feature = "sandbox-exec")]
impl Drop for StorageChargeGuard {
    fn drop(&mut self) {
        if self.armed
            && self.bytes > 0
            && let Ok(mut ledger) = self.quota.lock()
        {
            ledger.release(&self.account, self.bytes);
        }
    }
}

/// Durably write `bytes` into `modules` and return an armed
/// [`ModuleFileCleanupGuard`] whenever this call newly created
/// `<expected_hash>.wasm` on disk.
///
/// The guard is constructed inside `spawn_blocking` before writing so even if
/// the caller cancels the outer async future while the blocking save is still
/// running, Tokio drops the returned guard on task completion and immediately
/// deletes the newly-created `<expected_hash>.wasm`.
///
/// Returns `Ok(None)` when `<expected_hash>.wasm` already existed prior to
/// this call so rollback never deletes a module already referenced by another
/// world or prior journal entry.
#[cfg(feature = "sandbox-exec")]
pub(super) async fn save_module_with_cleanup_guard(
    modules: crate::world_store::ModuleDir,
    bytes: Vec<u8>,
    expected_hash: &str,
) -> Result<Option<ModuleFileCleanupGuard>, InstallError> {
    let expected = expected_hash.to_owned();
    let (saved, guard) = tokio::task::spawn_blocking(move || {
        let path = modules.path_of(&expected)?;
        let existed_before = path.exists();
        let guard = (!existed_before).then_some(ModuleFileCleanupGuard { path, armed: true });
        let saved = modules.save(&bytes)?;
        anyhow::Ok((saved, guard))
    })
    .await
    .map_err(|error| {
        tracing::error!("module save task failed: {error:#}");
        InstallError::Unavailable
    })?
    .map_err(|error| {
        tracing::error!("saving module to ModuleDir failed: {error:#}");
        InstallError::Unavailable
    })?;
    if saved != expected_hash {
        return Err(InstallError::Unavailable);
    }
    Ok(guard)
}

impl WorldService {
    /// Allocate an ephemeral identity for one accepted connection.
    pub(crate) fn next_session_id(&self) -> SessionId {
        SessionId::new(self.next_session_id.fetch_add(1, Ordering::Relaxed))
    }

    /// Require module artifacts to carry a valid signature from one of these
    /// Ed25519 public keys. An empty list preserves the legacy unsigned path.
    #[must_use]
    pub fn with_module_trust_keys(mut self, keys: Vec<[u8; 32]>) -> Self {
        self.trusted_module_keys = keys;
        self
    }

    /// Accept native (ELF) module installs. Wasm stays the default tier.
    #[must_use]
    pub const fn with_native_enabled(mut self) -> Self {
        self.native = true;
        self
    }

    /// Require new Wasm programs to be compiled from source by this server.
    /// This disables raw artifact installation, but not the compiled output path.
    #[must_use]
    pub const fn with_source_only(mut self, enabled: bool) -> Self {
        self.source_only = enabled;
        self
    }

    /// Whether raw Wasm/native uploads are disabled for this world.
    #[must_use]
    pub(crate) const fn source_only(&self) -> bool {
        self.source_only
    }

    /// Read or change this world's directory as the caller.
    ///
    /// # Errors
    ///
    /// Fails for an unknown credential or a refused change.
    pub async fn directory(
        &self,
        caller: crate::directory_auth::Caller,
        action: crate::directory_view::DirectoryAction,
    ) -> anyhow::Result<crate::directory_view::DirectoryOutcome> {
        if action.sends_mail() && self.mail.is_none() {
            return Err(crate::directory::Refusal::Forbidden(
                "this server has no mail configured".to_owned(),
            )
            .into());
        }
        if let (Some(outbox), Some(gate)) = (&self.outbox, &self.envelope_boundary_gate) {
            outbox.lock().await.set_boundary_gate(Arc::clone(gate));
        }
        // The actor refuses an outbox-less server only when the change would queue for another server.
        let mut outcome = self
            .world
            .directory_with_boundary_gate(
                caller.clone(),
                action,
                self.outbox.is_some(),
                self.envelope_boundary_gate.clone(),
            )
            .await?;
        if let (Some(sink), Some(mail)) = (&self.mail, outcome.mail.take()) {
            let sink = Arc::clone(sink);
            tokio::task::spawn_blocking(move || sink.send(&mail))
                .await
                .context("mail task stopped")??;
            outcome.mailed = true;
        }
        if let Some(outbox) = &self.outbox {
            let outbound = std::mem::take(&mut outcome.outbound);
            match outcome.pending.take() {
                Some(entry) => {
                    self.queue_then_apply(outbox, outbound, entry).await?;
                    outcome = self
                        .world
                        .directory(caller, crate::directory_view::DirectoryAction::View, true)
                        .await?;
                }
                None => {
                    enqueue_all(&mut *outbox.lock().await, outbound)?;
                }
            }
            let queue = outbox.lock().await;
            outcome.view.deliveries =
                crate::directory_view::deliveries(&queue, &outcome.view.viewer);
        }
        Ok(outcome)
    }

    /// Queue the outbound payloads, then apply the change. The outbox lock is
    /// held across the apply so a flush cannot send anything before the change
    /// is in. If the apply is refused, the payloads are withdrawn.
    async fn queue_then_apply(
        &self,
        outbox: &Mutex<crate::envelope_outbox::Outbox>,
        outbound: Vec<crate::directory_view::Outbound>,
        entry: crate::directory::DirectoryEntry,
    ) -> anyhow::Result<()> {
        let mut queue = outbox.lock().await;
        let keys = enqueue_all(&mut queue, outbound)?;
        if let Err(error) = self.world.apply_directory_entry(entry).await {
            withdraw_all(&mut queue, &keys);
            return Err(error);
        }
        Ok(())
    }

    /// Attempt every due outbox envelope once. Returns how many were attempted.
    ///
    /// # Errors
    ///
    /// Fails when the outbox file cannot be written.
    pub async fn flush_outbox(&self, endpoint: &iroh::Endpoint, now: u64) -> anyhow::Result<usize> {
        match &self.outbox {
            Some(outbox) => {
                if let Some(gate) = &self.envelope_boundary_gate {
                    outbox.lock().await.set_boundary_gate(Arc::clone(gate));
                }
                crate::envelope_outbox::flush(outbox, endpoint, now).await
            }
            None => Ok(0),
        }
    }

    /// Wrap a world. `admin_token: None` disables invites.
    #[must_use]
    pub fn new(world: WorldHandle, admin_token: Option<String>) -> Self {
        Self {
            metrics: world.shared_metrics(),
            world,
            member_read_replica: None,
            admin_token,
            blobs: None,
            module_pin: Arc::new(Mutex::new(None)),
            module_hash: Arc::new(RwLock::new(None)),
            module_provenance: Arc::new(RwLock::new(None)),
            upload_slots: Arc::new(Semaphore::new(MAX_CONCURRENT_MODULE_UPLOADS)),
            module_dir: None,
            records: None,
            compiler: None,
            native: false,
            source_only: false,
            trusted_module_keys: Vec::new(),
            runtime: crate::world_limits::RuntimeLimits::default(),
            mail: None,
            outbox: None,
            envelope_boundary_gate: None,
            profile_operation: Arc::new(Mutex::new(())),
            next_session_id: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            resume_baselines: Arc::new(Mutex::new(super::resume::BaselineCache::default())),
            storage_quota: Arc::new(std::sync::Mutex::new(None)),
            storage_account: None,
            tombstones: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    /// Configure a read-only service for member joins on this hosted world.
    /// Keeping it as a separate service keeps its world, module store, and
    /// read-only actor together at the routing boundary. Hub-level admin and
    /// creation requests still use the primary service; join sessions strip
    /// the replica service's admin token.
    pub fn with_member_read_replica(mut self, replica: WorldService) -> anyhow::Result<Self> {
        anyhow::ensure!(
            replica.world.is_read_only(),
            "member read replica must use a read-only world handle"
        );
        anyhow::ensure!(
            replica.member_read_replica.is_none(),
            "member read replica service cannot configure a nested replica"
        );
        self.member_read_replica = Some(Arc::new(replica));
        Ok(self)
    }

    /// Return the configured replica service for a member join. The caller
    /// passes the returned service only for the lifetime of that join; world
    /// creation and admin frames continue to use the hub's primary service.
    pub(crate) fn member_join_replica(&self) -> Option<WorldService> {
        self.member_read_replica.as_deref().map(|replica| {
            let mut replica = replica.clone();
            // A member read session never inherits admin authority from the
            // replica service's construction context.
            replica.admin_token = None;
            replica
        })
    }

    /// The world's host metrics registry (F11.7), for metering the
    /// frames this service sends.
    pub(crate) fn frame_meter(&self) -> &WorldMetrics {
        &self.metrics
    }

    /// Bound the programs this world runs by the admin's limits.
    #[must_use]
    pub const fn with_runtime_limits(
        mut self,
        runtime: crate::world_limits::RuntimeLimits,
    ) -> Self {
        self.runtime = runtime;
        self
    }

    /// Attach a shared F12.10 per-account storage quota ledger and default
    /// billing account for apply-time update checks (#1067, #8546).
    #[must_use]
    pub fn with_storage_quota(
        mut self,
        quota: Arc<std::sync::Mutex<crate::account_charge::AccountStorageQuota>>,
        account: impl Into<String>,
    ) -> Self {
        if let Ok(mut slot) = self.storage_quota.lock() {
            *slot = Some(quota);
        }
        self.storage_account = Some(account.into());
        self
    }

    /// Attach a dedicated F12.10 per-account storage quota ledger capped at
    /// `max_bytes` (`0` = unbounded) and a default billing account (#1067,
    /// #8546).
    #[must_use]
    pub fn with_storage_limit(self, max_bytes: u64, account: impl Into<String>) -> Self {
        self.with_storage_quota(
            Arc::new(std::sync::Mutex::new(
                crate::account_charge::AccountStorageQuota::new(max_bytes),
            )),
            account,
        )
    }

    /// Install a hub's shared F12.10 storage quota ledger if this service does
    /// not already carry one (install-if-absent so explicit overrides via
    /// [`Self::with_storage_quota`] are preserved).
    pub(crate) fn install_storage_quota(
        &self,
        quota: Arc<std::sync::Mutex<crate::account_charge::AccountStorageQuota>>,
    ) {
        if let Ok(mut slot) = self.storage_quota.lock()
            && slot.is_none()
        {
            *slot = Some(quota);
        }
    }

    /// Replace the optional tombstone set enforced on direct bundle sideloads
    /// and updates (#28216 item 3). Passing `None` clears the check.
    pub fn set_tombstones(&self, set: Option<crate::program_gallery_admission::TombstoneSet>) {
        *self
            .tombstones
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = set;
    }

    /// Attach a tombstone set enforced on direct bundle sideloads and updates
    /// (#28216 item 3).
    #[must_use]
    pub fn with_tombstones(mut self, set: crate::program_gallery_admission::TombstoneSet) -> Self {
        self.tombstones = Arc::new(std::sync::RwLock::new(Some(set)));
        self
    }

    /// Refuse a verified bundle covered by the attached [`TombstoneSet`], if
    /// any (#28216 item 3).
    pub(crate) fn check_bundle_tombstone(
        &self,
        bundle: &crate::program_bundle::ProgramBundle,
    ) -> Result<(), crate::program_gallery_admission::TombstoneError> {
        let guard = self
            .tombstones
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tombstones) = guard.as_ref() {
            tombstones.check_install_allowed(bundle)?;
        }
        Ok(())
    }

    /// A snapshot of the world's retained audit records (F12.6),
    /// oldest first.
    #[must_use]
    pub fn audit_records(&self) -> Vec<crate::world::AuditRecord> {
        self.world.audit_records()
    }

    /// The world's retained audit records as an OpenTelemetry
    /// OTLP/JSON logs payload (F12.6).
    #[must_use]
    pub fn audit_otlp_json(&self) -> serde_json::Value {
        crate::world::export_otlp_json(&self.world.audit_records())
    }

    /// Replace the world's capability ceiling, admin only. Unlike a profile,
    /// the ceiling applies at once: the next use or subscription sees it.
    ///
    /// # Errors
    ///
    /// Fails with `admin denied` for a wrong token, and with the world's
    /// message for an invalid or unstorable ceiling.
    pub async fn set_caps_ceiling(
        &self,
        supplied_admin: Option<&str>,
        ceiling: Vec<String>,
    ) -> anyhow::Result<crate::world_caps::CapsReport> {
        anyhow::ensure!(self.authorize_admin(supplied_admin).is_ok(), "admin denied");
        self.world.set_caps_ceiling(ceiling).await
    }

    /// Pend one schedule for this world, admin only, journaled before the
    /// reply. Replaces any pending schedule with the same id. Returns the
    /// full pending map (id to fire time, unix ms).
    ///
    /// # Errors
    ///
    /// Fails with `admin denied` for a wrong token, and with the world's
    /// message for an invalid or unstorable schedule.
    pub async fn set_schedule(
        &self,
        supplied_admin: Option<&str>,
        id: String,
        at_ms: u64,
    ) -> anyhow::Result<std::collections::BTreeMap<String, u64>> {
        anyhow::ensure!(self.authorize_admin(supplied_admin).is_ok(), "admin denied");
        self.world.admin_schedule_at(id, at_ms).await
    }

    /// Cancel a pending schedule for this world, admin only, journaled
    /// before the reply. A no-op when the id is not pending. Returns the
    /// full pending map.
    ///
    /// # Errors
    ///
    /// Fails with `admin denied` for a wrong token, and with the world's
    /// message for a malformed id or storage failure.
    pub async fn cancel_schedule(
        &self,
        supplied_admin: Option<&str>,
        id: String,
    ) -> anyhow::Result<std::collections::BTreeMap<String, u64>> {
        anyhow::ensure!(self.authorize_admin(supplied_admin).is_ok(), "admin denied");
        self.world.admin_cancel_schedule(id).await
    }

    /// Persist a per-world resource profile. The running program keeps its
    /// existing limits; the request applies on the next install or restart.
    pub async fn set_execution_profile(
        &self,
        supplied_admin: Option<&str>,
        profile: crate::world_limits::WorldExecutionProfile,
    ) -> anyhow::Result<crate::world::ExecutionProfileUpdate> {
        self.authorize_admin(supplied_admin)
            .map_err(|_| anyhow::anyhow!("admin denied"))?;
        // Resolve now for validation and to ensure this request is valid under
        // this process's hard ceilings. The stored request remains unclamped,
        // so a later server with lower ceilings still wins at instantiation.
        profile.resolve(self.runtime)?;
        let _operation = self.profile_operation.lock().await;
        self.world.set_execution_profile(profile).await
    }

    /// Replace this world's presentation policy, admin only, journaled
    /// before the reply (#14731 slice 2b).
    ///
    /// # Errors
    ///
    /// Fails with `admin denied` for a wrong token, and with the world's
    /// message for a policy past its bounds or a storage failure.
    pub async fn set_presentation_policy(
        &self,
        supplied_admin: Option<&str>,
        policy: id_core::presentation_policy::PresentationPolicy,
    ) -> anyhow::Result<id_core::presentation_policy::PresentationPolicy> {
        self.authorize_admin(supplied_admin)
            .map_err(|_| anyhow::anyhow!("admin denied"))?;
        self.world.set_presentation_policy(policy).await
    }

    /// Read this world's presentation policy. No token: the policy is
    /// public pre-join metadata (#5970 §5).
    ///
    /// # Errors
    ///
    /// Fails only when the world actor is closed.
    pub async fn presentation_policy(
        &self,
    ) -> anyhow::Result<id_core::presentation_policy::PresentationPolicy> {
        self.world.presentation_policy().await
    }

    /// Let admins compile Roc sources into this world on the fly.
    #[must_use]
    pub fn with_compiler(mut self, compiler: Compiler) -> Self {
        self.compiler = Some(Arc::new(compiler));
        self
    }

    /// Compile `spec` on the server and install the result exactly like an
    /// admin upload (validated, pinned, journaled). Returns the module hash,
    /// the install sequence and the compiler's diagnostics.
    ///
    /// # Errors
    ///
    /// A human-readable refusal: unauthorized, disabled, or the compiler's
    /// own failure text (so an admin sees why their program did not build).
    #[cfg(feature = "sandbox-exec")]
    pub async fn compile_and_install(
        &self,
        supplied_admin: Option<&str>,
        spec: &CompileSpec,
    ) -> Result<(String, u64, String), String> {
        if self.authorize_admin(supplied_admin).is_err() {
            return Err("compile denied".to_owned());
        }
        let Some(compiler) = self.compiler.as_ref() else {
            return Err("compilation is not enabled on this server".to_owned());
        };
        if spec.native && !self.native {
            return Err("native modules are not enabled on this server".to_owned());
        }
        // The effective list, not the raw grants: a platform module outside a
        // server or world ceiling is refused at compile time too.
        let granted = self
            .world
            .caps_report()
            .await
            .map_err(|error| format!("compile failed: {error:#}"))?
            .effective;
        // Through the shared compiled-world cache when the operator
        // configured one (design #5965 section 2, P1 in #6235): every
        // compile is an admin compile today, so entries are attributed
        // to the house author at author scope — unpublished source's
        // default (section 2.3) — and identical recompiles skip the
        // compiler entirely.
        let compiled = if compiler.cache().is_some() {
            crate::world_compile::compile_with_cache(
                spec,
                compiler,
                &granted,
                COMPILE_TIMEOUT,
                crate::world_compile::ADMIN_CACHE_AUTHOR,
                crate::world_cache::CacheScope::Author,
            )
            .await
        } else {
            crate::world_compile::compile(spec, compiler, &granted, COMPILE_TIMEOUT).await
        };
        let (wasm, diagnostics, provenance) = compiled.map_err(|error| {
            tracing::warn!("world compile failed: {error:#}");
            format!("compile failed: {error:#}")
        })?;
        let hash = module_hash(&wasm);
        let permit = self
            .try_reserve_module_upload()
            .map_err(|error| format!("install failed: {error:?}"))?;
        let (_, sequence) = self
            .install_wasm_reserved(
                supplied_admin,
                wasm,
                spec.seed,
                &hash,
                permit,
                true,
                Some(provenance),
                None,
                None,
            )
            .await
            .map_err(|error| format!("install failed: {error:?}"))?;
        Ok((hash, sequence, diagnostics))
    }

    /// Compile source for an existing per-user binding on this server.
    /// This trusted-host surface requires the world admin credential; it does
    /// not grant players authority to select another user's binding.
    /// Publication is pending until the next actor-owned function tick.
    ///
    /// # Errors
    /// Refuses unauthorized, disabled, invalid, or failed compilations and
    /// publications without replacing the previously active function.
    #[cfg(feature = "sandbox-exec")]
    pub async fn compile_and_publish_function(
        &self,
        supplied_admin: Option<&str>,
        user: &str,
        spec: &crate::world_compile::FunctionSpec,
    ) -> Result<crate::world_functions::PublishAccepted, String> {
        self.authorize_admin(supplied_admin)
            .map_err(|_| "compile denied".to_owned())?;
        let compiler = self
            .compiler
            .as_ref()
            .ok_or("compilation is not enabled on this server")?;
        // Bound compiler concurrency before spawning, shared with uploads.
        let _permit = self
            .try_reserve_module_upload()
            .map_err(|error| format!("compile admission refused: {error:?}"))?;
        let effective = self
            .world
            .caps_report()
            .await
            .map_err(|error| format!("compile failed: {error:#}"))?
            .effective;
        if spec.granted.iter().any(|grant| !effective.contains(grant)) {
            return Err("function grants exceed the world's effective capabilities".to_owned());
        }
        let platform = crate::world_compile::FunctionPlatform::new(compiler.platform_dir.clone())
            .map_err(|error| format!("function platform unavailable: {error:#}"))?;
        // No artifact, platform path or executable comes from the submission.
        // Compile outside the actor: its normal ticks continue throughout.
        let artifact = if let Some(cache) = compiler.cache() {
            crate::world_compile::compile_function_cached(
                spec,
                &platform,
                &compiler.roc_bin,
                COMPILE_TIMEOUT,
                cache,
                user,
                crate::world_cache::CacheScope::Author,
            )
            .await
        } else {
            crate::world_compile::compile_function(
                spec,
                &platform,
                &compiler.roc_bin,
                COMPILE_TIMEOUT,
            )
            .await
        }
        .map_err(|error| format!("compile failed: {error:#}"))?;
        self.world
            .publish_compiled_function(user, artifact, spec.seed)
            .await
            .map_err(|error| format!("publish failed: {error:#}"))
    }

    /// Attach the world's records document and start mirroring program
    /// records into it.
    #[must_use]
    pub fn with_records_store(mut self, records: crate::world_records::RecordsStore) -> Self {
        let records = Arc::new(records);
        records.spawn_publisher(&self.world);
        self.records = Some(records);
        self
    }

    /// The world's records document, if it has one.
    #[must_use]
    pub const fn records_store(&self) -> Option<&Arc<crate::world_records::RecordsStore>> {
        self.records.as_ref()
    }

    /// Persist installed modules here so a durable world can re-instantiate
    /// its program after a restart.
    #[must_use]
    pub fn with_module_dir(mut self, modules: crate::world_store::ModuleDir) -> Self {
        self.module_dir = Some(modules);
        self
    }

    /// Mark `wasm` as the active module after a restore: pin it in the blob
    /// store (when attached) so peers can download it again, and take the
    /// install record the world journaled for those bytes.
    ///
    /// # Errors
    ///
    /// Fails if the blob store refuses the bytes or the world actor is
    /// closed.
    pub async fn adopt_module(&self, wasm: Vec<u8>) -> anyhow::Result<()> {
        let hash = module_hash(&wasm);
        if let Some(blobs) = self.blobs.as_ref() {
            let pin = blobs
                .add_bytes_with_opts(AddBytesOptions {
                    data: wasm.into(),
                    format: BlobFormat::Raw,
                })
                .temp_tag()
                .await?;
            *self.module_pin.lock().await = Some(pin);
        }
        // The install record is the one the world journaled for these
        // bytes (#8546), so an update after a restart still sees the bundle
        // line it continues. Bytes the world does not record as its active
        // install carry no record, and the query honestly reports none.
        let (active, provenance) = self.world.active_install().await?;
        let provenance = provenance.filter(|_| active.as_deref() == Some(hash.as_str()));
        *self.module_hash.write().await = Some(hash);
        *self.module_provenance.write().await = provenance;
        Ok(())
    }

    /// Attach this node's blob store so uploaded modules survive as pinned
    /// Iroh content for the life of the running world.
    #[must_use]
    pub fn with_blob_store(mut self, blobs: Store) -> Self {
        self.blobs = Some(blobs);
        self
    }

    /// Send confirmation and sign-in codes through this sink. Without one,
    /// email actions are refused.
    #[must_use]
    pub fn with_mail(mut self, sink: Arc<dyn crate::directory_mail::MailSink>) -> Self {
        self.mail = Some(sink);
        self
    }

    /// Queue envelopes for other servers in this outbox. Without one, remote
    /// friend actions are refused.
    #[must_use]
    pub fn with_outbox(mut self, outbox: crate::envelope_outbox::Outbox) -> Self {
        let mut outbox = outbox;
        if let Some(gate) = &self.envelope_boundary_gate {
            outbox.set_boundary_gate(Arc::clone(gate));
        }
        self.outbox = Some(Arc::new(Mutex::new(outbox)));
        self
    }

    /// Gate direct envelope egress before outbox enqueue and on every retry.
    #[must_use]
    pub fn with_envelope_boundary_gate(
        mut self,
        gate: Arc<dyn id_sync::envelope_net::EnvelopeBoundaryGate>,
    ) -> Self {
        self.envelope_boundary_gate = Some(gate);
        self
    }

    /// Reserve one upload slot before accepting a potentially large body.
    pub(super) fn try_reserve_module_upload(&self) -> Result<OwnedSemaphorePermit, InstallError> {
        Arc::clone(&self.upload_slots)
            .try_acquire_owned()
            .map_err(|_| InstallError::Unavailable)
    }

    /// The underlying world actor.
    #[must_use]
    pub const fn world(&self) -> &WorldHandle {
        &self.world
    }

    /// Mint a guest capability if `supplied` matches the admin secret.
    ///
    /// # Errors
    ///
    /// See [`InviteError`].
    pub async fn invite(
        &self,
        supplied: Option<&str>,
        display_name: String,
        expires_in_secs: Option<u64>,
        uses: Option<u32>,
    ) -> Result<InviteResponse, InviteError> {
        self.invite_scoped(
            supplied,
            display_name,
            expires_in_secs,
            uses,
            WorldScopes::GUEST,
        )
        .await
    }

    /// Like [`Self::invite`], with the invited participant's scopes chosen by
    /// the caller (see `WorldScopes::from_role`).
    pub async fn invite_scoped(
        &self,
        supplied: Option<&str>,
        display_name: String,
        expires_in_secs: Option<u64>,
        uses: Option<u32>,
        scopes: WorldScopes,
    ) -> Result<InviteResponse, InviteError> {
        self.authorize_admin(supplied)?;
        let bounds =
            invite_bounds(expires_in_secs, uses, unix_ms()).map_err(InviteError::InvalidBounds)?;
        match self.world.issue_bounded(display_name, scopes, bounds).await {
            Ok((participant, capability)) => Ok(InviteResponse {
                capability: capability.expose().to_owned(),
                participant_id: participant.id,
                display_name: participant.display_name,
            }),
            Err(_) => Err(InviteError::Unavailable),
        }
    }

    /// The configured admin secret, for a hub that shares it process-wide.
    pub(crate) fn admin_token(&self) -> Option<&str> {
        self.admin_token.as_deref()
    }

    /// Validate the separately configured world-administrator token.
    pub fn authorize_admin(&self, supplied: Option<&str>) -> Result<(), InviteError> {
        let Some(expected) = self.admin_token.as_deref().filter(|t| !t.is_empty()) else {
            return Err(InviteError::Disabled);
        };
        if !supplied.is_some_and(|s| {
            s.len() <= MAX_ADMIN_TOKEN_BYTES && secret_eq(expected.as_bytes(), s.as_bytes())
        }) {
            return Err(InviteError::Unauthorized);
        }
        Ok(())
    }

    /// Compile, instantiate and atomically install a Wasm program. The module
    /// is first pinned in Iroh's blob store; only then does the actor activate
    /// it. A failed compile or write leaves the running program unchanged.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_wasm(
        &self,
        supplied_admin: Option<&str>,
        wasm: Vec<u8>,
        seed: u64,
        claimed_hash: &str,
    ) -> Result<(String, u64), InstallError> {
        self.install_wasm_with_signature(supplied_admin, wasm, seed, claimed_hash, None)
            .await
    }

    /// As [`Self::install_wasm`], with an optional signer signature for
    /// servers that configure a non-empty module trust list.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_wasm_with_signature(
        &self,
        supplied_admin: Option<&str>,
        wasm: Vec<u8>,
        seed: u64,
        claimed_hash: &str,
        signature: Option<&ModuleSignature>,
    ) -> Result<(String, u64), InstallError> {
        let permit = self.try_reserve_module_upload()?;
        self.install_wasm_reserved(
            supplied_admin,
            wasm,
            seed,
            claimed_hash,
            permit,
            false,
            None,
            signature,
            None,
        )
        .await
    }

    /// Sideload a program bundle file (#8280, design D2/D4), fully offline.
    ///
    /// The bundle is verified first (framing, manifest, ABI, lineage,
    /// content hash and both signatures), then its payload installs through
    /// the same path as a signed upload: the admin check, the source-only
    /// policy and the module trust list apply unchanged, with the bundle's
    /// F12.17 module signature presented to the trust gate. The install
    /// event records the bundle's identity, lineage, signature and pinned
    /// policy as [`crate::world::ModuleProvenance::Bundle`].
    ///
    /// # Errors
    ///
    /// [`BundleInstallError::Bundle`] naming the failed check when the file
    /// does not verify, [`BundleInstallError::Tombstoned`] when an attached
    /// tombstone set delists the bundle, or [`BundleInstallError::Install`]
    /// when the world refuses the verified payload.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_bundle(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
    ) -> Result<(String, u64), crate::program_bundle::BundleInstallError> {
        self.install_bundle_with_policy(
            supplied_admin,
            bundle,
            seed,
            crate::world::InstallPolicy::Pinned,
        )
        .await
    }

    /// Sideload a program bundle as [`Self::install_bundle`] does, with the
    /// owner's choice of how the install follows later versions (#8546).
    ///
    /// The policy is part of the install record the world journals, so it
    /// survives a restart: [`crate::world::InstallPolicy::Tracking`] lets a
    /// later in-envelope [`Self::update_bundle`] on the same version line
    /// apply without approval, and [`crate::world::InstallPolicy::Pinned`]
    /// keeps every update behind the owner's approval.
    ///
    /// # Errors
    ///
    /// As for [`Self::install_bundle`].
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_bundle_with_policy(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
        policy: crate::world::InstallPolicy,
    ) -> Result<(String, u64), crate::program_bundle::BundleInstallError> {
        self.install_bundle_with_policy_and_scan(supplied_admin, bundle, seed, policy, None)
            .await
    }

    /// Install a verified bundle and persist the locally derived capability
    /// audit with the same install event. The scan must come from the static
    /// analyzer run for this bundle; the audit remains evidence, not a grant.
    ///
    /// # Errors
    /// As for [`Self::install_bundle_with_policy`], plus a bundle error when
    /// the declaration and scan are inconsistent.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_bundle_with_capability_scan(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
        used: &id_caps::used_caps::UsedCaps,
        analyzer: [u8; 32],
    ) -> Result<(String, u64), crate::program_bundle::BundleInstallError> {
        self.install_bundle_with_policy_and_scan(
            supplied_admin,
            bundle,
            seed,
            crate::world::InstallPolicy::Pinned,
            Some((used, analyzer)),
        )
        .await
    }

    #[cfg(feature = "sandbox-exec")]
    async fn install_bundle_with_policy_and_scan(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
        policy: crate::world::InstallPolicy,
        scan: Option<(&id_caps::used_caps::UsedCaps, [u8; 32])>,
    ) -> Result<(String, u64), crate::program_bundle::BundleInstallError> {
        use crate::program_bundle::{BundleInstallError, ProgramBundle};

        let bundle = ProgramBundle::decode(bundle).map_err(BundleInstallError::Bundle)?;
        self.check_bundle_tombstone(&bundle)
            .map_err(BundleInstallError::Tombstoned)?;
        let signature = bundle.module_signature();
        let mut record = match scan {
            Some((used, analyzer)) => bundle
                .provenance_with_capability_scan(used, analyzer)
                .map_err(BundleInstallError::Bundle)?,
            None => bundle.provenance(),
        };
        record.policy = policy;
        let provenance = crate::world::ModuleProvenance::Bundle(record);
        let hash = bundle.manifest().content_hash.clone();
        // The bundle's signed `http.fetch` declaration (#18746) takes
        // effect with the install and is journaled (#18887).
        let http_fetch_sources = Some(bundle.manifest().http_fetch_sources.clone());
        let permit = self
            .try_reserve_module_upload()
            .map_err(BundleInstallError::Install)?;
        self.install_wasm_reserved(
            supplied_admin,
            bundle.payload().to_vec(),
            seed,
            &hash,
            permit,
            false,
            Some(provenance),
            Some(&signature),
            http_fetch_sources,
        )
        .await
        .map_err(BundleInstallError::Install)
    }

    /// Change how the active bundle install follows later versions
    /// (#8546), admin only. The change is journaled with the world before
    /// the reply, so it survives a restart, and the next
    /// [`Self::update_bundle`] decides under the new policy. Returns
    /// whether the policy changed; the current policy journals nothing.
    ///
    /// # Errors
    ///
    /// Fails with `admin denied` for a wrong token, and with the world's
    /// message when no bundle install is active, the world is read-only,
    /// or storage fails.
    pub async fn set_install_policy(
        &self,
        supplied_admin: Option<&str>,
        policy: crate::world::InstallPolicy,
    ) -> anyhow::Result<bool> {
        self.authorize_admin(supplied_admin)
            .map_err(|_| anyhow::anyhow!("admin denied"))?;
        let changed = self.world.set_install_policy(policy).await?;
        if let Some(crate::world::ModuleProvenance::Bundle(record)) =
            self.module_provenance.write().await.as_mut()
        {
            record.policy = policy;
        }
        Ok(changed)
    }

    /// Apply a program bundle update to the active bundle install (#8546,
    /// design v2 §5), fully offline.
    ///
    /// The candidate verifies first, and the active install must be a
    /// bundle install whose version line it continues. The decision is
    /// [`crate::program_update::decide_update`] on the verified manifest,
    /// with the declared `http.fetch` sources as the compared capabilities:
    /// a pinned install, or a candidate outside the update envelope,
    /// returns [`BundleUpdate::ApprovalRequired`] and changes nothing unless
    /// `approved` is set. An update that proceeds installs through the same
    /// gates as [`Self::install_bundle`], carrying the running program's
    /// state into the candidate, and records the candidate's identity with
    /// the owner's policy kept.
    ///
    /// # Errors
    ///
    /// [`BundleUpdateError`] for a bundle that does not verify, an active
    /// program that is not a bundle install, a candidate that is not an
    /// update to it, a state that does not carry
    /// ([`BundleUpdateError::RolledBack`]), or an install the world
    /// refuses. Every error leaves the active install as it was.
    ///
    /// [`BundleUpdate::ApprovalRequired`]: crate::program_update::BundleUpdate::ApprovalRequired
    /// [`BundleUpdateError`]: crate::program_update::BundleUpdateError
    /// [`BundleUpdateError::RolledBack`]: crate::program_update::BundleUpdateError::RolledBack
    #[cfg(feature = "sandbox-exec")]
    #[allow(clippy::result_large_err)]
    pub async fn update_bundle(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
        approved: bool,
    ) -> Result<crate::program_update::BundleUpdate, crate::program_update::BundleUpdateError> {
        self.update_bundle_as(supplied_admin, bundle, seed, approved, None)
            .await
    }

    /// Apply a verified signed program bundle update to the active bundle
    /// install, attributing any F12.10 storage quota charge to
    /// `caller_account` (or the service's default billing account if `None`).
    ///
    /// # Errors
    ///
    /// Returns [`crate::program_update::BundleUpdateError`] for verification
    /// failures, non-bundle installs, wrong-line/non-newer refusals, F12.10
    /// storage quota refusals, F12.9 carried-state rollbacks, or install
    /// refusals. Every error leaves the prior bundle, provenance, policy,
    /// running state, and storage quota ledger untouched.
    #[cfg(feature = "sandbox-exec")]
    #[allow(clippy::result_large_err)]
    pub async fn update_bundle_as(
        &self,
        supplied_admin: Option<&str>,
        bundle: &[u8],
        seed: u64,
        approved: bool,
        caller_account: Option<&str>,
    ) -> Result<crate::program_update::BundleUpdate, crate::program_update::BundleUpdateError> {
        use crate::program_bundle::ProgramBundle;
        use crate::program_update::{
            BundleUpdate, BundleUpdateError, MigrationProbe, RequiredCapabilities, UpdateDecision,
            decide_update, http_fetch_capabilities, updated_install_record,
        };

        // Nothing about the install, not even whether an update would need
        // approval, is told to a caller who is not the admin.
        self.authorize_admin(supplied_admin).map_err(|error| {
            BundleUpdateError::Install(match error {
                InviteError::Disabled => InstallError::Disabled,
                InviteError::Unauthorized => InstallError::Unauthorized,
                InviteError::Unavailable => InstallError::Unavailable,
                InviteError::InvalidBounds(_) => InstallError::InvalidUpload,
            })
        })?;
        let bundle = ProgramBundle::decode(bundle).map_err(BundleUpdateError::Bundle)?;
        self.check_bundle_tombstone(&bundle)
            .map_err(BundleUpdateError::Tombstoned)?;
        // Serialize provenance reads, `decide_update`, `already_stored`, F12.10
        // quota charging, disk persistence, commit, and rollback under one
        // unbroken `profile_operation` critical section so concurrent updates
        // never race against in-flight saves or rolling-back cleanup guards.
        let profile_operation = Arc::clone(&self.profile_operation).lock_owned().await;
        let installed = self
            .active_bundle_provenance()
            .await
            .ok_or(BundleUpdateError::NotABundleInstall)?;
        let installed_sources = self.world.http_fetch_sources().await.map_err(|error| {
            tracing::error!("reading declared http fetch sources failed: {error:#}");
            BundleUpdateError::Install(InstallError::Unavailable)
        })?;
        let installed_capabilities = http_fetch_capabilities(installed_sources.as_deref());
        let candidate_capabilities =
            http_fetch_capabilities(Some(&bundle.manifest().http_fetch_sources));
        let capabilities = RequiredCapabilities {
            installed: &installed_capabilities,
            candidate: &candidate_capabilities,
        };
        let summary = match decide_update(
            &installed,
            bundle.manifest(),
            capabilities,
            &MigrationProbe::Passed,
        )
        .map_err(BundleUpdateError::Refused)?
        {
            UpdateDecision::Applies(summary) => summary,
            UpdateDecision::ApprovalRequired(summary) if approved => summary,
            UpdateDecision::ApprovalRequired(summary) => {
                return Ok(BundleUpdate::ApprovalRequired(summary));
            }
        };

        let signature = bundle.module_signature();
        let provenance =
            crate::world::ModuleProvenance::Bundle(updated_install_record(&installed, &bundle));
        let hash = bundle.manifest().content_hash.clone();
        let http_fetch_sources = Some(bundle.manifest().http_fetch_sources.clone());
        let permit = self
            .try_reserve_module_upload()
            .map_err(BundleUpdateError::Install)?;

        // F12.10 apply-time storage quota re-check (#1067, #8546): charge the
        // candidate's additional storage bytes before mutating disk, blobs, or
        // world state, and roll back the charge automatically on any failure.
        let billing_account = caller_account.or(self.storage_account.as_deref());
        let quota_ledger = self
            .storage_quota
            .lock()
            .ok()
            .ok_or(BundleUpdateError::Install(InstallError::Unavailable))?
            .as_ref()
            .map(Arc::clone);
        let storage_guard = if let (Some(quota), Some(account)) = (quota_ledger, billing_account) {
            let already_stored = self
                .module_dir
                .as_ref()
                .is_some_and(|modules| modules.path_of(&hash).is_ok_and(|path| path.exists()));
            let additional_bytes = if already_stored {
                0
            } else {
                u64::try_from(bundle.payload().len()).unwrap_or(u64::MAX)
            };
            {
                let mut ledger = quota
                    .lock()
                    .ok()
                    .ok_or(BundleUpdateError::Install(InstallError::Unavailable))?;
                ledger
                    .try_charge(account, additional_bytes)
                    .map_err(BundleUpdateError::QuotaExceeded)?;
            }
            Some(StorageChargeGuard {
                quota,
                account: account.to_owned(),
                bytes: additional_bytes,
                armed: true,
            })
        } else {
            None
        };

        let mut failure = None;
        let installed_update = self
            .install_wasm_locked(
                profile_operation,
                permit,
                storage_guard,
                supplied_admin,
                bundle.payload().to_vec(),
                seed,
                &hash,
                false,
                Some(provenance),
                Some(&signature),
                http_fetch_sources,
                InstallAct::CarryState {
                    failure: &mut failure,
                },
            )
            .await;
        match installed_update {
            Ok((module_hash, sequence)) => Ok(BundleUpdate::Applied {
                module_hash,
                sequence,
                summary,
            }),
            Err(InstallError::StateNotCarried) => {
                let reason =
                    failure.unwrap_or_else(|| "the running state did not carry".to_owned());
                let rolled_back = decide_update(
                    &installed,
                    bundle.manifest(),
                    capabilities,
                    &MigrationProbe::Failed(reason),
                )
                .map_err(BundleUpdateError::Refused)?;
                Err(BundleUpdateError::RolledBack(rolled_back.summary().clone()))
            }
            Err(error) => Err(BundleUpdateError::Install(error)),
        }
    }

    #[cfg(feature = "sandbox-exec")]
    pub(super) async fn install_wasm_reserved(
        &self,
        supplied_admin: Option<&str>,
        wasm: Vec<u8>,
        seed: u64,
        claimed_hash: &str,
        permit: OwnedSemaphorePermit,
        compiled_from_source: bool,
        provenance: Option<crate::world::ModuleProvenance>,
        signature: Option<&ModuleSignature>,
        http_fetch_sources: Option<Vec<crate::world_caps::HttpFetchSource>>,
    ) -> Result<(String, u64), InstallError> {
        let profile_operation = Arc::clone(&self.profile_operation).lock_owned().await;
        self.install_wasm_locked(
            profile_operation,
            permit,
            None,
            supplied_admin,
            wasm,
            seed,
            claimed_hash,
            compiled_from_source,
            provenance,
            signature,
            http_fetch_sources,
            InstallAct::Install,
        )
        .await
    }

    #[cfg(feature = "sandbox-exec")]
    async fn install_wasm_locked(
        &self,
        profile_operation: OwnedMutexGuard<()>,
        permit: OwnedSemaphorePermit,
        storage_guard: Option<StorageChargeGuard>,
        supplied_admin: Option<&str>,
        wasm: Vec<u8>,
        seed: u64,
        claimed_hash: &str,
        compiled_from_source: bool,
        mut provenance: Option<crate::world::ModuleProvenance>,
        signature: Option<&ModuleSignature>,
        http_fetch_sources: Option<Vec<crate::world_caps::HttpFetchSource>>,
        act: InstallAct<'_>,
    ) -> Result<(String, u64), InstallError> {
        // Phase 1 (pre-spawn, zero disk/blob/actor side effects): bind
        // lifecycle guards in exact declaration order so any early return or
        // pre-spawn cancellation drops `storage_guard` -> `permit` ->
        // `profile_operation` in reverse declaration order.
        let profile_operation = profile_operation;
        let permit = permit;
        let storage_guard = storage_guard;

        self.authorize_admin(supplied_admin)
            .map_err(|error| match error {
                InviteError::Disabled => InstallError::Disabled,
                InviteError::Unauthorized => InstallError::Unauthorized,
                InviteError::Unavailable => InstallError::Unavailable,
                InviteError::InvalidBounds(_) => InstallError::InvalidUpload,
            })?;
        if self.source_only && !compiled_from_source {
            return Err(InstallError::RawModuleDisabled);
        }
        if compiled_from_source && provenance.is_none() {
            return Err(InstallError::InvalidModule);
        }
        if wasm.is_empty() || wasm.len() > MAX_WORLD_MODULE_BYTES {
            return Err(InstallError::InvalidUpload);
        }
        let hash = Hash::new(&wasm);
        let module_hash = hash.to_string();
        if claimed_hash != module_hash {
            return Err(InstallError::InvalidUpload);
        }
        // The trust gate governs uploaded artifacts. A module the server
        // compiled itself from source (`compiled_from_source`) never crosses
        // the upload path, so it needs no publisher signature — requiring one
        // would disable source-only program updates entirely (Codex review
        // on PR #4088).
        let trust_decision = if compiled_from_source {
            crate::world::TrustDecision {
                basis: crate::world::TrustBasis::ServerCompiled,
                publisher: None,
            }
        } else {
            verify_module_signature(&self.trusted_module_keys, &wasm, signature)?;
            if self.trusted_module_keys.is_empty() {
                crate::world::TrustDecision {
                    basis: crate::world::TrustBasis::NoTrustList,
                    publisher: None,
                }
            } else {
                crate::world::TrustDecision {
                    basis: crate::world::TrustBasis::SignatureVerified,
                    publisher: signature.map(|sig| sig.public_key.clone()),
                }
            }
        };
        if let Some(crate::world::ModuleProvenance::Bundle(bundle)) = provenance.as_mut() {
            bundle.publisher_trust = Some(trust_decision.clone());
        }
        let is_native = crate::world_native::is_native_module(&wasm);
        if is_native && !self.native {
            return Err(InstallError::InvalidModule);
        }
        if is_native && self.module_dir.is_none() {
            return Err(InstallError::Disabled);
        }
        let runtime = self
            .world
            .execution_profile()
            .await
            .map_err(|error| {
                tracing::error!("reading execution profile failed: {error:#}");
                InstallError::Unavailable
            })?
            .resolve(self.runtime)
            .map_err(|error| {
                tracing::error!("resolving execution profile failed: {error:#}");
                InstallError::InvalidModule
            })?;
        let wasm_guest: Option<Box<dyn crate::world::WorldProgram>> = if is_native {
            None
        } else {
            let limits = runtime.sandbox;
            let compile_bytes = wasm.clone();
            let program = tokio::task::spawn_blocking(move || {
                let mut guest =
                    crate::sandbox::Sandbox::compile(&compile_bytes, limits)?.instantiate(seed)?;
                crate::world_store::admit_guest_under(&mut guest, &runtime);
                anyhow::Ok(guest)
            })
            .await
            .map_err(|error| {
                tracing::error!("wasm compile join failed: {error:#}");
                InstallError::InvalidModule
            })?
            .map_err(|error| {
                tracing::error!("wasm compile failed: {error:#}");
                InstallError::InvalidModule
            })?;
            Some(Box::new(program))
        };

        let native_limits = runtime.native;
        let provenance = provenance.unwrap_or(crate::world::ModuleProvenance::Artifact);
        let carry_state = matches!(act, InstallAct::CarryState { .. });
        let module_dir = self.module_dir.clone();
        let blobs = self.blobs.clone();
        let world = self.world.clone();
        let module_pin_slot = Arc::clone(&self.module_pin);
        let module_hash_slot = Arc::clone(&self.module_hash);
        let module_provenance_slot = Arc::clone(&self.module_provenance);
        // Phase 2 (single unified non-cancellable mutation-to-commit boundary):
        // Execute `ModuleDir::save`, native worker launch / blob pinning,
        // actor commit (`upgrade_program` / `install_program_with_trust`),
        // synchronous guard disarming, metadata updates, and `http.fetch`
        // source journaling inside one spawned task so caller cancellation at
        // any suspension point never releases locks, quota, or cleanup guards
        // prematurely.
        let commit_result = tokio::spawn(async move {
            // Strict rollback/cleanup drop order (Rust reverse declaration order):
            // 1. `module_file_guard` unlinks any newly-created `<hash>.wasm`
            // 2. `storage_guard` releases the F12.10 storage quota charge
            // 3. `_permit` returns the upload semaphore slot
            // 4. `_profile_operation` unlocks the world LAST so no concurrent
            //    request or barrier can observe a half-cleaned file, quota, or slot.
            let _profile_operation = profile_operation;
            let _permit = permit;
            let mut storage_guard = storage_guard;
            let mut module_file_guard = None;

            let guest: Box<dyn crate::world::WorldProgram> = if is_native {
                // A durable world must have the worker on disk before the journal
                // references it; native modules spawn from their stored file.
                let modules = module_dir.ok_or((InstallError::Disabled, None))?;
                let path = modules.path_of(&module_hash).map_err(|error| {
                    tracing::error!("resolving native module path failed: {error:#}");
                    (InstallError::Unavailable, None)
                })?;
                module_file_guard =
                    save_module_with_cleanup_guard(modules, wasm.clone(), &module_hash)
                        .await
                        .map_err(|error| (error, None))?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                        .await
                        .map_err(|error| {
                            tracing::error!("setting native module permissions failed: {error:#}");
                            (InstallError::Unavailable, None)
                        })?;
                }
                let program = tokio::task::spawn_blocking(move || {
                    crate::world_native::NativeProgram::new(&path, seed, native_limits, None)
                })
                .await
                .map_err(|error| {
                    tracing::error!("native install join failed: {error:#}");
                    (InstallError::InvalidModule, None)
                })?
                .map_err(|error| {
                    tracing::error!("native install failed: {error:#}");
                    (InstallError::InvalidModule, None)
                })?;
                Box::new(program)
            } else {
                // A durable world must be able to reload this module before the
                // journal may reference it (native was saved above).
                if let Some(modules) = module_dir {
                    module_file_guard =
                        save_module_with_cleanup_guard(modules, wasm.clone(), &module_hash)
                            .await
                            .map_err(|error| (error, None))?;
                }
                wasm_guest.ok_or((InstallError::InvalidModule, None))?
            };

            // Native workers are not pinned in the blob store the way the Wasm
            // tier is; a native module is still downloadable by
            // join-capability holders via the module-directory fallback in
            // `module_bytes` — download is not install (install needs an
            // admin token plus a native-enabled server).
            let blobs = blobs.ok_or((InstallError::Disabled, None))?;
            let pin = if is_native {
                None
            } else {
                let pin = blobs
                    .add_bytes_with_opts(AddBytesOptions {
                        data: wasm.into(),
                        format: BlobFormat::Raw,
                    })
                    .temp_tag()
                    .await
                    .map_err(|error| {
                        tracing::error!("pinning module blob failed: {error:#}");
                        (InstallError::Unavailable, None)
                    })?;
                if pin.hash() != hash {
                    return Err((InstallError::Unavailable, None));
                }
                Some(pin)
            };

            let installed = if carry_state {
                // An update carries the running program's state into the
                // replacement (#8546). The world refuses the whole act, and
                // keeps the running program, when the state does not carry.
                world
                    .upgrade_program(
                        module_hash.clone(),
                        seed,
                        Some(provenance.clone()),
                        None,
                        Some(trust_decision),
                        guest,
                    )
                    .await
                    .map_err(|error| (InstallError::StateNotCarried, Some(format!("{error:#}"))))?
            } else {
                world
                    .install_program_with_trust(
                        module_hash.clone(),
                        seed,
                        Some(provenance.clone()),
                        None,
                        Some(trust_decision),
                        guest,
                    )
                    .await
                    .map_err(|error| {
                        tracing::error!("program install failed: {error:#}");
                        (InstallError::Unavailable, None)
                    })?
            };
            if !matches!(
                installed.kind,
                crate::world::WorldEventKind::ProgramInstalled { .. }
            ) {
                return Err((InstallError::Unavailable, None));
            }
            // `ProgramInstalled` is now committed to the world journal, so any
            // newly-saved module file is permanently referenced and its F12.10
            // storage charge is earned; disarm BOTH guards immediately before
            // any subsequent `.await`.
            if let Some(guard) = module_file_guard.as_mut() {
                guard.disarm();
            }
            if let Some(guard) = storage_guard.as_mut() {
                guard.disarm();
            }
            *module_pin_slot.lock().await = pin;
            *module_hash_slot.write().await = Some(module_hash.clone());
            *module_provenance_slot.write().await = Some(provenance);
            // The installed program's declared `http.fetch` source set
            // (#18746) replaces the previous program's, and is journaled
            // when it changes (#18887): a bundle's signed declaration, or
            // none for any other module. Until this lands, a fetch is still
            // bounded by the operator allowlist.
            world
                .set_http_fetch_sources(http_fetch_sources)
                .await
                .map_err(|error| {
                    tracing::error!("recording the declared http fetch sources failed: {error:#}");
                    (InstallError::Unavailable, None)
                })?;
            Ok((module_hash, installed.sequence))
        })
        .await
        .map_err(|error| {
            tracing::error!("program install commit task failed: {error:#}");
            InstallError::Unavailable
        })?;
        match commit_result {
            Ok(installed) => Ok(installed),
            Err((error, reason)) => {
                if let (InstallAct::CarryState { failure }, Some(reason)) = (act, reason) {
                    *failure = Some(reason);
                }
                Err(error)
            }
        }
    }

    /// Install an uploaded Wasm module on the authority of a joined
    /// builder's live capability (design #835 phase 3). The upload
    /// safeguards are the admin path's — size and hash bounds, the
    /// module trust gate, source-only refusal — with two differences:
    /// no admin token is involved (the world actor authorizes the
    /// capability at the effect boundary and derives the
    /// `BuilderInstalled { by }` audit actor from it), and builder
    /// installs are **Wasm-only**: a native artifact is refused even
    /// when this host enables native execution, so builder authority
    /// can never reach the native installer.
    #[cfg(feature = "sandbox-exec")]
    pub async fn install_wasm_authorized(
        &self,
        token: JoinCapability,
        wasm: Vec<u8>,
        seed: u64,
        claimed_hash: &str,
        permit: OwnedSemaphorePermit,
        signature: Option<&ModuleSignature>,
    ) -> Result<(String, u64), InstallError> {
        // Phase 1 (pre-spawn, zero disk/blob/actor side effects): bind `permit`
        // after `profile_operation` so even Phase 1 early return / cancellation
        // drops `permit` before releasing `profile_operation`.
        let profile_operation = Arc::clone(&self.profile_operation).lock_owned().await;
        let permit = permit;
        if self.source_only {
            return Err(InstallError::RawModuleDisabled);
        }
        if wasm.is_empty() || wasm.len() > MAX_WORLD_MODULE_BYTES {
            return Err(InstallError::InvalidUpload);
        }
        let hash = Hash::new(&wasm);
        let module_hash = hash.to_string();
        if claimed_hash != module_hash {
            return Err(InstallError::InvalidUpload);
        }
        // The same publisher trust gate as an admin upload, and the
        // same trust decision recorded for it: a builder install the
        // gate admitted on a verified signature must journal that
        // decision (basis + publisher) in its install event, exactly
        // as the admin path's does (#1069).
        verify_module_signature(&self.trusted_module_keys, &wasm, signature)?;
        let trust_decision = if self.trusted_module_keys.is_empty() {
            crate::world::TrustDecision {
                basis: crate::world::TrustBasis::NoTrustList,
                publisher: None,
            }
        } else {
            crate::world::TrustDecision {
                basis: crate::world::TrustBasis::SignatureVerified,
                publisher: signature.map(|sig| sig.public_key.clone()),
            }
        };
        if crate::world_native::is_native_module(&wasm) {
            return Err(InstallError::InvalidModule);
        }
        let runtime = self
            .world
            .execution_profile()
            .await
            .map_err(|error| {
                tracing::error!("reading execution profile failed: {error:#}");
                InstallError::Unavailable
            })?
            .resolve(self.runtime)
            .map_err(|error| {
                tracing::error!("resolving execution profile failed: {error:#}");
                InstallError::InvalidModule
            })?;
        let limits = runtime.sandbox;
        let compile_bytes = wasm.clone();
        let program = tokio::task::spawn_blocking(move || {
            let mut guest =
                crate::sandbox::Sandbox::compile(&compile_bytes, limits)?.instantiate(seed)?;
            crate::world_store::admit_guest_under(&mut guest, &runtime);
            anyhow::Ok(guest)
        })
        .await
        .map_err(|error| {
            tracing::error!("authorized wasm compile join failed: {error:#}");
            InstallError::InvalidModule
        })?
        .map_err(|error| {
            tracing::error!("authorized wasm compile failed: {error:#}");
            InstallError::InvalidModule
        })?;
        let guest: Box<dyn crate::world::WorldProgram> = Box::new(program);

        let module_dir = self.module_dir.clone();
        let blobs = self.blobs.clone();
        let world = self.world.clone();
        let module_pin_slot = Arc::clone(&self.module_pin);
        let module_hash_slot = Arc::clone(&self.module_hash);
        let module_provenance_slot = Arc::clone(&self.module_provenance);
        // Phase 2 (single unified non-cancellable mutation-to-commit boundary):
        // Spans `ModuleDir::save`, blob pinning, capability authorization,
        // actor install commit, synchronous guard disarming, metadata updates,
        // and `http.fetch` clearing under strict reverse-declaration drop order.
        tokio::spawn(async move {
            // Strict rollback/cleanup drop order (Rust reverse declaration order):
            // 1. `module_file_guard` unlinks any newly-created `<hash>.wasm`
            // 2. `_permit` returns the upload semaphore slot
            // 3. `_profile_operation` unlocks the world LAST.
            let _profile_operation = profile_operation;
            let _permit = permit;
            // A durable world must be able to reload this module before
            // the journal may reference it.
            let mut module_file_guard = if let Some(modules) = module_dir {
                save_module_with_cleanup_guard(modules, wasm.clone(), &module_hash).await?
            } else {
                None
            };

            let blobs = blobs.ok_or(InstallError::Disabled)?;
            let pin = blobs
                .add_bytes_with_opts(AddBytesOptions {
                    data: wasm.into(),
                    format: BlobFormat::Raw,
                })
                .temp_tag()
                .await
                .map_err(|error| {
                    tracing::error!("pinning authorized module blob failed: {error:#}");
                    InstallError::Unavailable
                })?;
            if pin.hash() != hash {
                return Err(InstallError::Unavailable);
            }

            // The effect boundary: the authorized command re-checks the
            // capability inside the actor, and its own answer classifies
            // the outcome — a denial the command itself returns (the
            // capability expired, or a revocation landed, after the early
            // check below) carries the stable `actor_denied` code, told
            // apart from an activation failure by the typed denial in the
            // command's error. The early check only avoids receiving an
            // upload the command would certainly refuse; it never widens
            // what the command allows (fail-closed).
            world
                .authorize(token.clone(), WorldScopes::BUILDER)
                .await
                .map_err(|error| {
                    tracing::debug!("builder capability check denied: {error:#}");
                    InstallError::ActorDenied
                })?;

            let installed = world
                .install_program_authorized(
                    token,
                    module_hash.clone(),
                    seed,
                    Some(crate::world::ModuleProvenance::Artifact),
                    Some(trust_decision),
                    guest,
                )
                .await
                .map_err(|error| {
                    if crate::world::is_capability_denied(&error) {
                        InstallError::ActorDenied
                    } else {
                        InstallError::Unavailable
                    }
                })?;
            if !matches!(
                installed.kind,
                crate::world::WorldEventKind::ProgramInstalled { .. }
            ) {
                return Err(InstallError::Unavailable);
            }
            if let Some(guard) = module_file_guard.as_mut() {
                guard.disarm();
            }
            *module_pin_slot.lock().await = Some(pin);
            *module_hash_slot.write().await = Some(module_hash.clone());
            *module_provenance_slot.write().await = Some(crate::world::ModuleProvenance::Artifact);
            // A builder install is never a bundle, so it declares no
            // `http.fetch` sources and clears the previous program's
            // declaration (#18887); an unchanged `None` journals nothing.
            world.set_http_fetch_sources(None).await.map_err(|error| {
                tracing::error!("clearing the declared http fetch sources failed: {error:#}");
                InstallError::Unavailable
            })?;
            Ok((module_hash, installed.sequence))
        })
        .await
        .map_err(|error| {
            tracing::error!("authorized program install commit task failed: {error:#}");
            InstallError::Unavailable
        })?
    }

    /// Read the currently pinned module artifact for peer download.
    /// The caller must already have authenticated as a world participant
    /// (a join-capability holder); guest program code cannot invoke a
    /// download — only session frames can.
    ///
    /// Falls back to the module directory when there is no blob pin to
    /// serve from. A read-only replica clears its blob store so module
    /// uploads stay refused, but the module it restored was loaded out of
    /// its module directory, so spectators can still download it from
    /// there (PR #4708 Codex P2).
    pub async fn module_bytes(&self, expected_hash: &str) -> Result<Vec<u8>, InstallError> {
        if let Some(blobs) = self.blobs.as_ref() {
            let pin = self.module_pin.lock().await;
            match pin.as_ref() {
                Some(pin) if pin.hash().to_string() == expected_hash => {
                    let bytes = blobs
                        .blobs()
                        .get_bytes(pin.hash())
                        .await
                        .map_err(|_| InstallError::Unavailable)?;
                    if bytes.len() > MAX_WORLD_MODULE_BYTES || module_hash(&bytes) != expected_hash
                    {
                        return Err(InstallError::Unavailable);
                    }
                    return Ok(bytes.to_vec());
                }
                Some(_) => return Err(InstallError::InvalidUpload),
                None => {}
            }
        }
        if let Some(modules) = self.module_dir.clone() {
            let requested = expected_hash.to_owned();
            let loaded = tokio::task::spawn_blocking(move || modules.load(&requested))
                .await
                .map_err(|_| InstallError::Unavailable)?
                .map_err(|_| InstallError::Unavailable)?;
            if loaded.len() <= MAX_WORLD_MODULE_BYTES {
                return Ok(loaded);
            }
            return Err(InstallError::Unavailable);
        }
        if self.blobs.is_none() {
            return Err(InstallError::Disabled);
        }
        Err(InstallError::Unavailable)
    }

    /// Read a stored module's bytes by hash, active or not: from the blob
    /// store Wasm installs pin into, or from the module directory native
    /// installs are saved to. The caller must already have
    /// authenticated as an admin. A hash the host never installed is
    /// unavailable: the bytes of a module it does not hold cannot be
    /// conjured, and the error says so by kind.
    pub async fn stored_module_bytes(&self, expected_hash: &str) -> Result<Vec<u8>, InstallError> {
        let hash: iroh_blobs::Hash = expected_hash
            .parse()
            .map_err(|_| InstallError::InvalidUpload)?;
        // Wasm installs are pinned in the blob store; native installs are
        // saved only in the module directory and served from there for
        // join-capability-holder downloads (download is not install:
        // install needs an admin token plus a native-enabled server),
        if let Some(blobs) = self.blobs.as_ref()
            && let Ok(bytes) = blobs.blobs().get_bytes(hash).await
            && bytes.len() <= MAX_WORLD_MODULE_BYTES
            && module_hash(&bytes) == expected_hash
        {
            return Ok(bytes.to_vec());
        }
        if let Some(modules) = self.module_dir.clone() {
            let requested = expected_hash.to_owned();
            let loaded = tokio::task::spawn_blocking(move || modules.load(&requested))
                .await
                .map_err(|_| InstallError::Unavailable)?
                .map_err(|_| InstallError::Unavailable)?;
            if loaded.len() <= MAX_WORLD_MODULE_BYTES {
                return Ok(loaded);
            }
        }
        if self.blobs.is_none() && self.module_dir.is_none() {
            return Err(InstallError::Disabled);
        }
        Err(InstallError::Unavailable)
    }

    /// Hash of the currently active module, if the world runs one.
    pub async fn active_module_hash(&self) -> Option<String> {
        self.module_hash.read().await.clone()
    }

    /// The active install record (#8546): how the currently active module
    /// entered the world, as recorded on its install event. `None` when no
    /// module is active, or when the active module was adopted from
    /// restored bytes whose install this service did not observe.
    pub async fn active_module_provenance(&self) -> Option<crate::world::ModuleProvenance> {
        self.module_provenance.read().await.clone()
    }

    /// The active install's bundle provenance, when the active module was
    /// sideloaded from a verified program bundle (#8280). This is the
    /// record an update flow (#8546) feeds to
    /// [`crate::program_update::decide_update`].
    pub async fn active_bundle_provenance(&self) -> Option<crate::world::BundleProvenance> {
        match self.module_provenance.read().await.clone() {
            Some(crate::world::ModuleProvenance::Bundle(provenance)) => Some(provenance),
            _ => None,
        }
    }

    /// Check offered bundle records for later releases of the active bundle
    /// install's line (#8546, design v2 §4), at the owner's action.
    ///
    /// The records may come from any path (a registry listing, pkarr, a
    /// local file's record) and are verified first. Discovery is the same
    /// for both policies and changes nothing: it reports availability, and
    /// applying a candidate is [`Self::update_bundle`]'s act.
    ///
    /// # Errors
    ///
    /// [`crate::program_update::BundleUpdateError::NotABundleInstall`] when
    /// the active program is not a bundle install, so it has no line.
    pub async fn discover_updates(
        &self,
        offered: &[crate::program_bundle::BundleRecord],
    ) -> Result<crate::program_update::Discovery, crate::program_update::BundleUpdateError> {
        let installed = self
            .active_bundle_provenance()
            .await
            .ok_or(crate::program_update::BundleUpdateError::NotABundleInstall)?;
        Ok(crate::program_update::discover(&installed, offered))
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use crate::world::{WorldCore, WorldLimits};
    use proptest::prelude::*;
    use std::collections::HashSet;

    proptest! {
        #[test]
        fn authorize_admin_enforces_exact_match_and_disabled_empty_secret(
            world_id in "[a-z0-9-]{1,20}",
            secret in "[A-Za-z0-9_-]{1,64}",
            wrong in "[A-Za-z0-9_-]{1,64}",
            extra_len in 1usize..=16usize
        ) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            prop_assert!(rt.is_ok());
            if let Ok(rt) = rt {
                let _guard = rt.enter();
                let core_disabled = WorldCore::new(world_id.clone(), WorldLimits::default());
                prop_assert!(core_disabled.is_ok());
                if let Ok(core) = core_disabled {
                    let svc_none = WorldService::new(WorldHandle::spawn(core), None);
                    prop_assert_eq!(svc_none.authorize_admin(None), Err(InviteError::Disabled));
                    prop_assert_eq!(
                        svc_none.authorize_admin(Some(secret.as_str())),
                        Err(InviteError::Disabled)
                    );
                }

                let core_empty = WorldCore::new(world_id.clone(), WorldLimits::default());
                prop_assert!(core_empty.is_ok());
                if let Ok(core) = core_empty {
                    let svc_empty =
                        WorldService::new(WorldHandle::spawn(core), Some(String::new()));
                    prop_assert_eq!(
                        svc_empty.authorize_admin(Some("")),
                        Err(InviteError::Disabled)
                    );
                }

                let core_enabled = WorldCore::new(world_id, WorldLimits::default());
                prop_assert!(core_enabled.is_ok());
                if let Ok(core) = core_enabled {
                    let svc = WorldService::new(WorldHandle::spawn(core), Some(secret.clone()));
                    prop_assert_eq!(svc.admin_token(), Some(secret.as_str()));
                    prop_assert_eq!(svc.authorize_admin(Some(secret.as_str())), Ok(()));
                    prop_assert_eq!(svc.authorize_admin(None), Err(InviteError::Unauthorized));

                    if wrong != secret {
                        prop_assert_eq!(
                            svc.authorize_admin(Some(wrong.as_str())),
                            Err(InviteError::Unauthorized)
                        );
                    }

                    let oversized = "x".repeat(MAX_ADMIN_TOKEN_BYTES + extra_len);
                    prop_assert_eq!(
                        svc.authorize_admin(Some(oversized.as_str())),
                        Err(InviteError::Unauthorized)
                    );
                }
            }
        }

        #[test]
        fn next_session_id_allocates_unique_identities(
            world_id in "[a-z0-9-]{1,20}",
            count in 2usize..=32usize
        ) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            prop_assert!(rt.is_ok());
            if let Ok(rt) = rt {
                let _guard = rt.enter();
                let core = WorldCore::new(world_id, WorldLimits::default());
                prop_assert!(core.is_ok());
                if let Ok(core) = core {
                    let svc = WorldService::new(WorldHandle::spawn(core), None);
                    let mut seen = HashSet::with_capacity(count);
                    for _ in 0..count {
                        let id = svc.next_session_id();
                        prop_assert!(seen.insert(id));
                    }
                    prop_assert_eq!(seen.len(), count);
                }
            }
        }

        #[test]
        fn with_member_read_replica_rejects_non_read_only_handle(
            primary_id in "[a-z0-9-]{1,20}",
            replica_id in "[a-z0-9-]{1,20}"
        ) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            prop_assert!(rt.is_ok());
            if let Ok(rt) = rt {
                let _guard = rt.enter();
                let p_core = WorldCore::new(primary_id, WorldLimits::default());
                let r_core = WorldCore::new(replica_id, WorldLimits::default());
                prop_assert!(p_core.is_ok() && r_core.is_ok());
                if let (Ok(p_core), Ok(r_core)) = (p_core, r_core) {
                    let primary = WorldService::new(WorldHandle::spawn(p_core), None);
                    let non_ro_replica = WorldService::new(WorldHandle::spawn(r_core), None);
                    prop_assert!(primary.with_member_read_replica(non_ro_replica).is_err());
                }
            }
        }
    }
}
