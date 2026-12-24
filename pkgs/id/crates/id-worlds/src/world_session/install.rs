//! Module upload and install sessions (split from the parent module,
//! #16255): the shared upload receiver (chunk framing, offsets, and
//! bounds safeguards), the pre-join admin install, and the joined
//! builder install authorized by the session's live capability. No
//! behavior or public-path change: the parent re-exports the shared
//! items.

use super::*;

/// The wire code carried by error frames that refuse a joined
/// session's role/capability action (design #835 §5): one stable,
/// non-oracular code for invalid, expired, revoked, and insufficient
/// capabilities alike.
pub(crate) const ACTOR_DENIED: &str = "actor_denied";

/// How long an upload may sit with no frame arriving.
#[cfg(feature = "sandbox-exec")]
pub(crate) const MODULE_UPLOAD_IDLE: Duration = Duration::from_secs(30);

/// The slowest upload rate a module may arrive at, in module bytes per
/// second (#5685 row 4). With [`MODULE_UPLOAD_IDLE`] it sets the whole
/// upload's deadline: a 16 MiB module gets about 17.5 minutes.
#[cfg(feature = "sandbox-exec")]
pub(crate) const MODULE_UPLOAD_MIN_BYTES_PER_SEC: usize = 16 * 1024;

/// The whole upload's deadline for a module of `total_bytes`, counted
/// from when the upload starts: the idle bound plus the time the module
/// takes at [`MODULE_UPLOAD_MIN_BYTES_PER_SEC`]. Without it a client
/// sending one byte just inside every idle window held an upload slot
/// for as long as it liked, and two such clients blocked every install.
#[cfg(feature = "sandbox-exec")]
pub(crate) fn module_upload_deadline(total_bytes: usize) -> Duration {
    let secs = total_bytes.div_ceil(MODULE_UPLOAD_MIN_BYTES_PER_SEC);
    MODULE_UPLOAD_IDLE.saturating_add(Duration::from_secs(u64::try_from(secs).unwrap_or(u64::MAX)))
}

/// Wait for the next upload frame: at most [`MODULE_UPLOAD_IDLE`], and
/// never past the upload's `deadline`.
#[cfg(feature = "sandbox-exec")]
async fn next_upload_frame<I: SessionIo>(
    io: &mut I,
    deadline: tokio::time::Instant,
    idle_error: &'static str,
) -> Result<Inbound, &'static str> {
    let idle_until = tokio::time::Instant::now() + MODULE_UPLOAD_IDLE;
    let until = idle_until.min(deadline);
    tokio::time::timeout_at(until, io.recv())
        .await
        .map_err(|_elapsed| {
            if until < idle_until {
                "module upload exceeded its deadline"
            } else {
                idle_error
            }
        })
}

/// Receive one upload's chunks and its terminating `install_end`,
/// exactly as the install paths have always framed them. Shared by
/// the pre-join admin install and the joined builder install so the
/// upload safeguards (offsets, chunk bounds, strict frame parsing)
/// cannot drift apart.
/// Every frame waits at most [`MODULE_UPLOAD_IDLE`], and the whole
/// upload, `install_end` included, ends by [`module_upload_deadline`].
#[cfg(feature = "sandbox-exec")]
async fn receive_module_upload<I: SessionIo>(
    io: &mut I,
    total_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    let deadline = tokio::time::Instant::now() + module_upload_deadline(total_bytes);
    let mut bytes = Vec::with_capacity(total_bytes);
    while bytes.len() < total_bytes {
        let incoming = next_upload_frame(io, deadline, "timed out receiving module").await?;
        let Inbound::Text(text) = incoming else {
            return Err("invalid module chunk frame");
        };
        let Ok(ClientFrame::InstallChunk { offset, data_hex }) =
            parse_json_without_duplicate_keys(&text)
                .and_then(|value| serde_json::from_value::<ClientFrame>(value))
        else {
            return Err("expected module chunk frame");
        };
        if offset != bytes.len() || data_hex.len() > MAX_WORLD_MODULE_CHUNK_BYTES * 2 {
            return Err("invalid module chunk offset or size");
        }
        let Some(chunk) = decode_hex(&data_hex) else {
            return Err("module chunk must be hexadecimal");
        };
        if chunk.is_empty() || chunk.len() > total_bytes.saturating_sub(bytes.len()) {
            return Err("invalid module chunk length");
        }
        bytes.extend_from_slice(&chunk);
    }

    let incoming =
        next_upload_frame(io, deadline, "timed out waiting for install completion").await?;
    if !matches!(incoming, Inbound::Text(ref text) if matches!(parse_json_without_duplicate_keys(text).and_then(|value| serde_json::from_value::<ClientFrame>(value)), Ok(ClientFrame::InstallEnd)))
    {
        return Err("expected install_end frame");
    }
    Ok(bytes)
}

/// A joined builder session's module install (design #835 phase 3):
/// the same upload sequence and safeguards as the pre-join admin
/// install, but authorized by the session's live capability — an
/// early `BUILDER` check before any bytes are received, and the
/// actor's own re-check at the effect boundary inside
/// [`WorldService::install_wasm_authorized`]. Role denials carry the
/// `actor_denied` wire code. Returns whether the session continues.
pub(crate) async fn install_module_session_joined<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    token: &JoinCapability,
    total_bytes: usize,
    claimed_hash: Option<&str>,
    signature: Option<&ModuleSignature>,
    seed: u64,
) -> bool {
    if service
        .world()
        .authorize(token.clone(), WorldScopes::BUILDER)
        .await
        .is_err()
    {
        return send_error_with_code(
            service.frame_meter(),
            io,
            Some(ACTOR_DENIED),
            "module install denied",
        )
        .await;
    }
    if total_bytes == 0
        || total_bytes > MAX_WORLD_MODULE_BYTES
        || claimed_hash.is_some_and(|hash| {
            hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return send_error(
            service.frame_meter(),
            io,
            "invalid module size or content hash",
        )
        .await;
    }
    let upload_permit = match service.try_reserve_module_upload() {
        Ok(permit) => permit,
        Err(_) => {
            return send_error(
                service.frame_meter(),
                io,
                "world is busy installing another module",
            )
            .await;
        }
    };
    #[cfg(not(feature = "sandbox-exec"))]
    {
        let _ = (token, upload_permit, signature, seed);
        return send_error(
            service.frame_meter(),
            io,
            "module installation requires the sandbox feature",
        )
        .await;
    }

    #[cfg(feature = "sandbox-exec")]
    {
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::UploadReady {
                chunk_bytes: MAX_WORLD_MODULE_CHUNK_BYTES,
            },
        )
        .await
        {
            return false;
        }
        let bytes = match receive_module_upload(io, total_bytes).await {
            Ok(bytes) => bytes,
            Err(message) => return send_error(service.frame_meter(), io, message).await,
        };
        let actual_hash = module_hash(&bytes);
        if claimed_hash.is_some_and(|claimed| actual_hash != claimed.to_ascii_lowercase()) {
            return send_error(service.frame_meter(), io, "module content hash mismatch").await;
        }
        let installed = service
            .install_wasm_authorized(
                token.clone(),
                bytes,
                seed,
                &actual_hash,
                upload_permit,
                signature,
            )
            .await;
        match installed {
            Ok((module_hash, sequence)) => {
                send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::ModuleInstalled {
                        module_hash: &module_hash,
                        sequence,
                    },
                )
                .await
            }
            Err(InstallError::ActorDenied) => {
                send_error_with_code(
                    service.frame_meter(),
                    io,
                    Some(ACTOR_DENIED),
                    "module install denied",
                )
                .await
            }
            Err(error) => {
                let message = match error {
                    InstallError::Disabled => "module installation is not enabled on this host",
                    InstallError::Unauthorized | InstallError::ActorDenied => {
                        "module install denied"
                    }
                    InstallError::InvalidUpload => "invalid module upload",
                    InstallError::RawModuleDisabled => {
                        "raw module uploads are disabled by source-only policy"
                    }
                    InstallError::InvalidModule => {
                        "Wasm module failed validation or initialization"
                    }
                    InstallError::UntrustedModule => "module signature is not trusted",
                    InstallError::Unavailable => "world could not activate the module",
                    InstallError::StateNotCarried => {
                        "the running program's state did not carry into the update"
                    }
                };
                send_error(service.frame_meter(), io, message).await
            }
        }
    }
}

pub(crate) async fn install_module_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    admin_token: &str,
    total_bytes: usize,
    claimed_hash: Option<&str>,
    signature: Option<&ModuleSignature>,
    seed: u64,
) -> Result<(), &'static str> {
    if admin_token.len() > MAX_ADMIN_TOKEN_BYTES
        || service.authorize_admin(Some(admin_token)).is_err()
    {
        return Err("module install denied");
    }
    if total_bytes == 0
        || total_bytes > MAX_WORLD_MODULE_BYTES
        || claimed_hash.is_some_and(|hash| {
            hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err("invalid module size or content hash");
    }
    let upload_permit = service
        .try_reserve_module_upload()
        .map_err(|_| "world is busy installing another module")?;
    #[cfg(not(feature = "sandbox-exec"))]
    {
        let _ = (io, seed, upload_permit, signature);
        return Err("module installation requires the sandbox feature");
    }

    #[cfg(feature = "sandbox-exec")]
    {
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::UploadReady {
                chunk_bytes: MAX_WORLD_MODULE_CHUNK_BYTES,
            },
        )
        .await
        {
            return Err("connection closed");
        }
        let bytes = receive_module_upload(io, total_bytes).await?;
        let actual_hash = module_hash(&bytes);
        if claimed_hash.is_some_and(|claimed| actual_hash != claimed.to_ascii_lowercase()) {
            return Err("module content hash mismatch");
        }
        let (module_hash, sequence) = service
            .install_wasm_reserved(
                Some(admin_token),
                bytes,
                seed,
                &actual_hash,
                upload_permit,
                false,
                None,
                signature,
                None,
            )
            .await
            .map_err(|error| match error {
                InstallError::Disabled => "module installation is not enabled on this host",
                InstallError::Unauthorized | InstallError::ActorDenied => "module install denied",
                InstallError::InvalidUpload => "invalid module upload",
                InstallError::RawModuleDisabled => {
                    "raw module uploads are disabled by source-only policy"
                }
                InstallError::InvalidModule => "Wasm module failed validation or initialization",
                InstallError::UntrustedModule => "module signature is not trusted",
                InstallError::Unavailable => "world could not activate the module",
                InstallError::StateNotCarried => {
                    "the running program's state did not carry into the update"
                }
            })?;
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::ModuleInstalled {
                module_hash: &module_hash,
                sequence,
            },
        )
        .await
        {
            return Err("connection closed");
        }
        Ok(())
    }
}

pub(crate) async fn download_module_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    requested_hash: &str,
) -> Result<(), &'static str> {
    let Some(active_hash) = service.active_module_hash().await else {
        return Err("world has no installed module");
    };
    if requested_hash != active_hash {
        return Err("requested module is not the active world module");
    }
    let bytes = service
        .module_bytes(&active_hash)
        .await
        .ok()
        .ok_or("module bytes are unavailable")?;
    send_module_bytes(service, io, active_hash, &bytes).await
}

/// The admin module download (#807): any module the host holds in its blob
/// store, by hash, active or not - so `id world apply` can install the
/// module a manifest names when another module is currently active.
pub(crate) async fn download_module_admin_session<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    admin_token: &str,
    requested_hash: &str,
) -> Result<(), &'static str> {
    if admin_token.len() > MAX_ADMIN_TOKEN_BYTES
        || service.authorize_admin(Some(admin_token)).is_err()
    {
        return Err("admin denied");
    }
    // The admin credential validated: this session is authorized, so its
    // outbound chunks charge the authorized bucket, not the pre-auth one.
    io.mark_authorized();
    let bytes = service
        .stored_module_bytes(requested_hash)
        .await
        .ok()
        .ok_or("the host does not hold a module with that hash")?;
    send_module_bytes(service, io, requested_hash.to_owned(), &bytes).await
}

/// Stream one module's bytes as a begin/chunk/end transfer naming `module_hash`.
async fn send_module_bytes<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    module_hash: String,
    bytes: &[u8],
) -> Result<(), &'static str> {
    if !send_json(
        service.frame_meter(),
        io,
        &ServerFrame::ModuleBegin {
            module_hash: module_hash.clone(),
            total_bytes: bytes.len(),
        },
    )
    .await
    {
        return Err("connection closed");
    }
    for (index, chunk) in bytes.chunks(MAX_WORLD_MODULE_CHUNK_BYTES).enumerate() {
        if !send_json(
            service.frame_meter(),
            io,
            &ServerFrame::ModuleChunk {
                offset: index.saturating_mul(MAX_WORLD_MODULE_CHUNK_BYTES),
                data_hex: encode_hex(chunk),
            },
        )
        .await
        {
            return Err("connection closed");
        }
    }
    if !send_json(
        service.frame_meter(),
        io,
        &ServerFrame::ModuleEnd { module_hash },
    )
    .await
    {
        return Err("connection closed");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn module_upload_deadline_handles_zero_and_max_without_panicking() {
        assert_eq!(module_upload_deadline(0), MODULE_UPLOAD_IDLE);
        assert_eq!(
            module_upload_deadline(1),
            MODULE_UPLOAD_IDLE.saturating_add(Duration::from_secs(1))
        );
        assert_eq!(
            module_upload_deadline(MODULE_UPLOAD_MIN_BYTES_PER_SEC),
            MODULE_UPLOAD_IDLE.saturating_add(Duration::from_secs(1))
        );
        assert_eq!(
            module_upload_deadline(MODULE_UPLOAD_MIN_BYTES_PER_SEC + 1),
            MODULE_UPLOAD_IDLE.saturating_add(Duration::from_secs(2))
        );
        let max_deadline = module_upload_deadline(usize::MAX);
        assert!(max_deadline >= MODULE_UPLOAD_IDLE);
    }

    #[cfg(feature = "sandbox-exec")]
    proptest::proptest! {
        #[test]
        fn prop_module_upload_deadline_is_monotonic_and_bounded_below(
            a in proptest::prelude::any::<usize>(),
            b in proptest::prelude::any::<usize>(),
        ) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let d_lo = module_upload_deadline(lo);
            let d_hi = module_upload_deadline(hi);
            proptest::prop_assert!(d_lo >= MODULE_UPLOAD_IDLE);
            proptest::prop_assert!(d_lo <= d_hi);
            let expected_secs = u64::try_from(lo.div_ceil(MODULE_UPLOAD_MIN_BYTES_PER_SEC))
                .unwrap_or(u64::MAX);
            proptest::prop_assert_eq!(
                d_lo,
                MODULE_UPLOAD_IDLE.saturating_add(Duration::from_secs(expected_secs))
            );
        }
    }

    proptest::proptest! {
        #[test]
        fn prop_module_chunk_offsets_are_contiguous_and_lossless(
            payload in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..=20_000),
        ) {
            let mut reassembled = Vec::with_capacity(payload.len());
            for (index, chunk) in payload.chunks(MAX_WORLD_MODULE_CHUNK_BYTES).enumerate() {
                let offset = index.saturating_mul(MAX_WORLD_MODULE_CHUNK_BYTES);
                proptest::prop_assert_eq!(offset, reassembled.len());
                proptest::prop_assert!(chunk.len() <= MAX_WORLD_MODULE_CHUNK_BYTES);
                reassembled.extend_from_slice(chunk);
            }
            proptest::prop_assert_eq!(reassembled, payload);
        }

        #[test]
        fn prop_saturating_chunk_offset_never_overflows(index in proptest::prelude::any::<usize>()) {
            let offset = index.saturating_mul(MAX_WORLD_MODULE_CHUNK_BYTES);
            if index == 0 {
                proptest::prop_assert_eq!(offset, 0);
            } else {
                proptest::prop_assert!(offset >= MAX_WORLD_MODULE_CHUNK_BYTES);
            }
        }
    }
}
