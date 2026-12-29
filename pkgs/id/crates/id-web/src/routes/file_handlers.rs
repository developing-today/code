//! File-management routes and their supporting transformations.

use super::*;

/// Response for a file name refused by the canonical-name rule.
pub(super) fn name_rejection_response(err: &FileOpError) -> Response {
    match err {
        FileOpError::EmptyName => {
            (StatusCode::BAD_REQUEST, "File name cannot be empty").into_response()
        }
        FileOpError::InvalidName(name) => (
            StatusCode::BAD_REQUEST,
            format!("Invalid file name: {name}"),
        )
            .into_response(),
        FileOpError::ReservedArchiveName(name) => (
            StatusCode::BAD_REQUEST,
            format!("File name is reserved for archives: {name}"),
        )
            .into_response(),
        _ => (StatusCode::BAD_REQUEST, "Invalid file name").into_response(),
    }
}

/// Apply the canonical-name rule to a web request's file name.
///
/// The web is a forgiving surface, so the caller's name is trimmed first;
/// the stored name is that trimmed result. What remains is then held to
/// the same rule every `FileOps` entry point enforces (#10549, #10573):
/// rooted or drive-prefixed names, empty/`.`/`..` components, padded
/// names, and the reserved archive namespace are refused with a 4xx
/// instead of entering the tag/metadata namespace.
fn canonical_web_name(name: &mut String) -> Result<(), Response> {
    *name = name.trim().to_owned();
    FileOps::validate_name(name).map_err(|err| name_rejection_response(&err))
}

/// Save the current editor document to the blob store.
///
/// Converts the `ProseMirror` JSON to the appropriate format based on filename,
/// creates a new blob and signed document revision, archives the original under
/// a timestamped name, and updates the legacy filename tag to point to the new blob.
///
/// Rate-limited: rejects saves within the cooldown period (default 5s) per file.
pub(super) async fn save_handler(
    State(state): State<AppState>,
    Json(mut req): Json<SaveRequest>,
) -> Response {
    if let Err(response) = canonical_web_name(&mut req.name) {
        return response;
    }
    tracing::info!(
        "[routes] save_handler: doc_id={}, name={}",
        req.doc_id,
        req.name
    );

    // Check save rate limit and reserve the filename for this save
    // (#2466): a second save of the same file arriving while this one is
    // in flight is refused here instead of racing to the filename tag.
    // The permit releases the reservation on every exit path below.
    let permit = match state.save_limiter.acquire(&req.name).await {
        Ok(permit) => permit,
        Err(remaining) => {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let secs = remaining.as_secs_f64().ceil() as u64;
            tracing::info!(
                "[routes] Save rate limited for '{}': {}s remaining",
                req.name,
                secs
            );
            // Structured refusal (#2244 P0-A): machine-readable reason and
            // retry value in the body, `Retry-After` header alongside.
            return (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, secs.to_string())],
                Json(serde_json::json!({
                    "error": format!("Save rate limited. Try again in {secs}s."),
                    "reason": "rate_limited",
                    "retry_after_ms": secs.saturating_mul(1_000),
                })),
            )
                .into_response();
        }
    };

    // #8407: this save claims the filename tag below. Serialize the
    // claim with the create/upload name claims (same AppState lock,
    // #2363 scope) so a create that checked the name just before this
    // save's first tag set cannot land its empty blob on top of the
    // saved content, and a save cannot interleave into a create's
    // check-then-set either. Held for the whole handler: the publish,
    // archive, tag set and metadata writes are one claim.
    let _save_name_guard = state.upload_name_lock.lock().await;

    // Stale-save conflict policy (#8524): the client's doc_id is the
    // hash its edit is based on (the hash it loaded or last saved —
    // see pkgs/id/web/src/main.ts). If the filename has since been
    // bound to a different version, this save is stale: refuse it
    // with an actionable conflict and preserve the current version,
    // instead of silently superseding it while the archive helper —
    // keyed to the stale hash — archives nothing and the displaced
    // version loses its named archive. The check runs under the
    // name lock above, so the binding it reads is the binding the
    // tag set below would displace: no check-then-set window. A name
    // with no binding yet (first save) passes, as does a doc_id that
    // names the current binding; a doc_id that does not parse as a
    // hash comes from a legacy client that cannot state a base and
    // is not second-guessed here.
    //
    // #12146: if the binding cannot be read, the check cannot run, so
    // the save is refused (503) rather than allowed to proceed as if
    // the name were unbound.
    let current_binding = match current_filename_hash(&state.store, &req.name).await {
        Ok(binding) => binding,
        Err(err) => {
            tracing::error!(
                "[routes] Save of '{}' refused: could not read its current version: {:#}",
                req.name,
                err
            );
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "error": format!(
                        "Could not check whether '{}' has a newer version, so the save was not made. Try saving again.",
                        req.name
                    ),
                    "reason": "current_version_unavailable",
                })),
            )
                .into_response();
        }
    };
    if let Some(current) = current_binding
        && let Ok(base) = id_core::iroh_hash::parse_hash(&req.doc_id)
        && base != current
    {
        tracing::info!(
            "[routes] Save conflict for '{}': base {} is stale, current is {}",
            req.name,
            base,
            current
        );
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": format!(
                    "Save conflict: '{}' has a newer version than the one this edit is based on. Reload the file and re-apply the edit.",
                    req.name
                ),
                "reason": "stale_save_conflict",
                "current_doc_id": current.to_string(),
            })),
        )
            .into_response();
    }

    // Convert ProseMirror doc to the appropriate format based on file name
    let bytes = match convert_doc_to_bytes(&req.name, &req.doc) {
        Ok(b) => b,
        Err(err) => {
            tracing::error!("[routes] Failed to convert document: {}", err);
            return (StatusCode::BAD_REQUEST, err).into_response();
        }
    };

    // Add new blob to store
    let add_result = state.store.blobs().add_bytes(bytes.clone()).await;
    let outcome = match add_result {
        Ok(outcome) => outcome,
        Err(err) => {
            tracing::error!("[routes] Failed to add blob: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save file").into_response();
        }
    };
    let new_hash = outcome.hash;
    let new_hash_str = new_hash.to_string();

    // A saved revision is durable only once its bytes are addressable and its signed event is
    // applied. The mutex protects LocalEvents' synchronous redb writes and is released before any
    // subsequent network-backed metadata operations.
    let filename_tag = [("filename".to_owned(), Some(req.name.clone()))];
    let publish_result = {
        let mut events = state.local_events.lock().await;
        events.publish(get_content_type(&req.name), &bytes, &filename_tag)
    };
    let published = match publish_result {
        Ok(published) => published,
        Err(err) => {
            tracing::error!("[routes] Failed to publish saved revision: {:#}", err);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to publish document revision",
            )
                .into_response();
        }
    };
    let document_id = published.id.to_hex();

    // Archive the original blob under a timestamped tag
    let archive_name =
        archive_original_tag(&state.store, &state.tag_store, &req.name, &req.doc_id).await;

    // Set the tag to point to the new blob
    let tag = iroh_blobs::api::Tag::from(req.name.clone());
    if let Err(err) = state.store.tags().set(tag, new_hash).await {
        tracing::error!("[routes] Failed to set tag: {}", err);
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to update tag").into_response();
    }

    // Update metadata tags: set created (if first save) and modified
    let now_str = id_store::tags::now_unix().to_string();
    // `created_fresh` gates the origin stamp below: a legacy file
    // (created before origin stamping existed) keeps an unknown
    // origin on overwrite instead of claiming this node (Codex
    // review, PR #5191).
    let created_fresh = match state
        .tag_store
        .set_if_absent(
            &state.tag_store.global,
            req.name.as_bytes(),
            b"created",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        Ok(fresh) => fresh,
        Err(err) => {
            tracing::warn!("[routes] Failed to set created tag: {:#}", err);
            false
        }
    };

    // Stamp this node as the file's origin (#4973) only on a genuine
    // first write (`created` was absent): the first writer stays the
    // origin, and legacy files keep an unknown origin.
    if created_fresh
        && let Err(err) = state
            .tag_store
            .set_if_absent(
                &state.tag_store.global,
                req.name.as_bytes(),
                b"origin",
                Some(state.node_id.as_bytes()),
                b"",
            )
            .await
    {
        tracing::warn!("[routes] Failed to set origin tag: {:#}", err);
    }
    if let Err(err) = state
        .tag_store
        .set_singleton(
            &state.tag_store.global,
            req.name.as_bytes(),
            b"modified",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        tracing::warn!("[routes] Failed to set modified tag: {:#}", err);
    }
    if let Some(ref archive) = archive_name
        && let Err(err) = state
            .tag_store
            .set_tag(
                &state.tag_store.global,
                req.name.as_bytes(),
                b"archive.save",
                Some(archive.as_bytes()),
                b"",
            )
            .await
    {
        tracing::warn!("[routes] Failed to set archive tag: {}", err);
    }

    tracing::info!(
        "[routes] File saved: name={}, hash={}, archive={:?}",
        req.name,
        new_hash_str,
        archive_name
    );

    // Notify collab clients editing the old hash about the new version.
    // External/offline saves without a matching collab version refresh
    // the live session's content from the saved bytes (#17070); in-session
    // checkpoint saves only advance the stored hash and broadcast NewVersion
    // so concurrent edits and the step version are not clobbered.
    state
        .collab
        .notify_new_version_with_collab_version(
            &req.name,
            &new_hash_str,
            &bytes,
            req.collab_version,
        )
        .await;

    // Record successful save for rate limiting (also releases the
    // in-flight reservation as the permit drops)
    permit.complete().await;

    Json(SaveResponse {
        hash: new_hash_str,
        document_id,
        name: req.name,
        archive_name,
    })
    .into_response()
}

/// Create a new empty file in the blob store.
///
/// Creates appropriate empty content based on the file extension,
/// adds it as a blob, and creates a tag for it.
pub(super) async fn new_file_handler(
    State(state): State<AppState>,
    Json(mut req): Json<NewFileRequest>,
) -> Response {
    if let Err(response) = canonical_web_name(&mut req.name) {
        return response;
    }
    tracing::info!("[routes] new_file_handler: name={}", req.name);

    // #8407: creating a name that is already in use must conflict, not
    // silently replace the existing file's content with an empty blob.
    // Hold the shared name lock across the existence check, the tag set
    // and the filename-keyed metadata writes below -- the same critical
    // section the upload handler uses (#2363) -- so concurrent creates,
    // and a create racing another name-claiming write, cannot interleave
    // between the check and the claim.
    let _create_name_guard = state.upload_name_lock.lock().await;
    match state.store.tags().get(&req.name).await {
        Ok(Some(_)) => {
            return (StatusCode::CONFLICT, "File already exists").into_response();
        }
        Ok(None) => {}
        Err(err) => {
            tracing::error!("[routes] Failed to look up tag: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to look up file").into_response();
        }
    }

    // Create appropriate empty content based on file type
    let mode = detect_mode(&req.name);
    let content = match mode {
        ContentMode::Rich => b"{}".to_vec(), // Empty PM JSON
        ContentMode::Markdown
        | ContentMode::Plain
        | ContentMode::Raw
        | ContentMode::Binary
        | ContentMode::Media(_) => b"".to_vec(),
    };

    // Add blob to store
    let add_result = state.store.blobs().add_bytes(content).await;
    let outcome = match add_result {
        Ok(outcome) => outcome,
        Err(err) => {
            tracing::error!("[routes] Failed to add blob: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to create file").into_response();
        }
    };
    let hash = outcome.hash;
    let hash_str = hash.to_string();

    // Set tag
    let tag = iroh_blobs::api::Tag::from(req.name.clone());
    if let Err(err) = state.store.tags().set(tag, hash).await {
        tracing::error!("[routes] Failed to set tag: {}", err);
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to set file name").into_response();
    }

    // Set metadata tags: created + modified
    let now_str = id_store::tags::now_unix().to_string();
    // `created_fresh` gates the origin stamp below: a legacy file
    // (created before origin stamping existed) keeps an unknown
    // origin on overwrite instead of claiming this node (Codex
    // review, PR #5191).
    let created_fresh = match state
        .tag_store
        .set_if_absent(
            &state.tag_store.global,
            req.name.as_bytes(),
            b"created",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        Ok(fresh) => fresh,
        Err(err) => {
            tracing::warn!("[routes] Failed to set created tag: {:#}", err);
            false
        }
    };

    // Stamp this node as the file's origin (#4973) only on a genuine
    // first write (`created` was absent): the first writer stays the
    // origin, and legacy files keep an unknown origin.
    if created_fresh
        && let Err(err) = state
            .tag_store
            .set_if_absent(
                &state.tag_store.global,
                req.name.as_bytes(),
                b"origin",
                Some(state.node_id.as_bytes()),
                b"",
            )
            .await
    {
        tracing::warn!("[routes] Failed to set origin tag: {:#}", err);
    }
    if let Err(err) = state
        .tag_store
        .set_singleton(
            &state.tag_store.global,
            req.name.as_bytes(),
            b"modified",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        tracing::warn!("[routes] Failed to set modified tag: {:#}", err);
    }

    tracing::info!(
        "[routes] New file created: name={}, hash={}",
        req.name,
        hash_str
    );

    Json(NewFileResponse {
        hash: hash_str,
        name: req.name,
    })
    .into_response()
}

/// Whether a multipart error is the request-body length limit firing
/// (as opposed to malformed multipart data).
///
/// This must classify via `MultipartError::status()`, NOT by matching on
/// the error's `Display`: in axum 0.8, `MultipartError`'s `Display` is the
/// constant string "Error parsing `multipart/form-data` request" for every
/// error, so a substring match can never fire (#751). axum derives the
/// status from the underlying multer error and returns
/// `413 PAYLOAD_TOO_LARGE` exactly for the length-limit cases
/// (`FieldSizeExceeded` / `StreamSizeExceeded` / a wrapped
/// `LengthLimitError`).
pub(super) fn is_body_limit_error(err: &axum::extract::multipart::MultipartError) -> bool {
    err.status() == StatusCode::PAYLOAD_TOO_LARGE
}

/// The clear `413` response for an upload that exceeds the size limits.
pub(super) fn image_too_large_response() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        format!(
            "Image too large: the upload exceeds the maximum image size of {MAX_IMAGE_SIZE} bytes (10 MiB)"
        ),
    )
        .into_response()
}

/// Upload an image file via multipart form data.
///
/// Accepts a single file field, validates the MIME type against allowed
/// image types, stores the blob, creates a named tag, and sets metadata.
/// The hash `name` currently points at, if the name is taken (#1549).
pub(super) async fn upload_name_owner(
    store: &iroh_blobs::api::Store,
    name: &str,
) -> Result<Option<iroh_blobs::Hash>, String> {
    store
        .tags()
        .get(name)
        .await
        .map(|info| info.map(|tag| tag.hash))
        .map_err(|err| err.to_string())
}

/// Choose the stored name for an upload of `hash` intended as
/// `intended` (#1549): the intended name itself when it is free or
/// already names this exact blob (an idempotent re-upload of identical
/// bytes keeps its name), otherwise `stem-N.ext` with the smallest
/// N >= 1 that is free or already names this blob — so a later upload
/// never silently un-names an earlier, different image.
pub(super) async fn uniquify_upload_name(
    store: &iroh_blobs::api::Store,
    intended: &str,
    hash: iroh_blobs::Hash,
) -> Result<String, String> {
    match upload_name_owner(store, intended).await? {
        None => return Ok(intended.to_owned()),
        Some(owner) if owner == hash => return Ok(intended.to_owned()),
        Some(_) => {}
    }
    let (stem, ext) = match intended.rfind('.') {
        Some(dot) if dot > 0 => (&intended[..dot], &intended[dot..]),
        _ => (intended, ""),
    };
    for n in 1.. {
        let candidate = format!("{stem}-{n}{ext}");
        match upload_name_owner(store, &candidate).await? {
            None => return Ok(candidate),
            Some(owner) if owner == hash => return Ok(candidate),
            Some(_) => {}
        }
    }
    unreachable!("the counter always finds a free name")
}

pub(super) async fn upload_handler(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    // Read the first field from the multipart body
    let mut field = match multipart.next_field().await {
        Ok(Some(field)) => field,
        Ok(None) => {
            return (StatusCode::BAD_REQUEST, "No file field in upload").into_response();
        }
        Err(err) => {
            tracing::error!("[routes] Failed to read multipart field: {}", err);
            if is_body_limit_error(&err) {
                return image_too_large_response();
            }
            return (
                StatusCode::BAD_REQUEST,
                format!("Invalid multipart data: {err}"),
            )
                .into_response();
        }
    };

    // Validate content type
    let content_type = field
        .content_type()
        .unwrap_or("application/octet-stream")
        .to_owned();
    if !ALLOWED_IMAGE_TYPES.contains(&content_type.as_str()) {
        return (
            StatusCode::BAD_REQUEST,
            format!("Unsupported image type: {content_type}"),
        )
            .into_response();
    }

    // Get filename from the field, or generate one. A supplied name is
    // reduced to its plain file-name form (#10585: clients can send
    // `../../x.png` or `C:\fakepath\x.png`), reconciled with the validated
    // content type (#908) so it cannot masquerade as a different type than
    // the bytes were checked as, and then held to the canonical-name rule
    // every `FileOps` entry point enforces.
    let ext = mime_to_extension(&content_type);
    let filename = match field.file_name().map(normalize_upload_filename) {
        Some(name) if !name.is_empty() => {
            let filename = reconcile_upload_filename(name, ext);
            if let Err(err) = FileOps::validate_name(&filename) {
                tracing::info!("[routes] Rejected upload filename: {err}");
                return name_rejection_response(&err);
            }
            filename
        }
        _ => {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            format!("paste-{ts}.{ext}")
        }
    };

    // Read the file bytes incrementally so an oversized upload fails 413
    // before buffering beyond MAX_IMAGE_SIZE (#716).
    let mut data = Vec::new();
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) => {
                let next_len = data.len().saturating_add(chunk.len());
                if next_len > MAX_IMAGE_SIZE {
                    return (
                        StatusCode::PAYLOAD_TOO_LARGE,
                        format!(
                            "Image too large: {next_len} bytes exceeds the maximum image size of {MAX_IMAGE_SIZE} bytes (10 MiB)"
                        ),
                    )
                        .into_response();
                }
                data.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(err) => {
                tracing::error!("[routes] Failed to read upload bytes: {}", err);
                if is_body_limit_error(&err) {
                    return image_too_large_response();
                }
                return (StatusCode::BAD_REQUEST, "Failed to read file data").into_response();
            }
        }
    }

    if data.is_empty() {
        return (StatusCode::BAD_REQUEST, "Uploaded file is empty").into_response();
    }

    // #5342: the declared Content-Type above is caller-asserted; verify
    // the bytes themselves carry that type's signature before storing,
    // so the stored name/type metadata cannot claim a format the
    // content does not have. A mismatch stores and tags nothing.
    if !image_bytes_match_declared_type(&content_type, &data) {
        return (
            StatusCode::BAD_REQUEST,
            format!("Uploaded bytes do not match the declared image type: {content_type}"),
        )
            .into_response();
    }

    tracing::info!(
        "[routes] upload_handler: name={}, content_type={}, size={}",
        filename,
        content_type,
        data.len()
    );

    // Store blob
    let outcome = match state.store.blobs().add_bytes(data).await {
        Ok(outcome) => outcome,
        Err(err) => {
            tracing::error!("[routes] Failed to add upload blob: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to store file").into_response();
        }
    };
    let hash = outcome.hash;
    let hash_str = hash.to_string();

    let (filename, url) = match register_uploaded_blob(&state, hash, &filename, &content_type).await
    {
        Ok(registered) => registered,
        Err(response) => return response,
    };

    Json(UploadResponse {
        hash: hash_str,
        name: filename,
        url,
    })
    .into_response()
}

/// Atomically claim a unique tag name for `hash`, set the blob tag, and record
/// `created`, `origin`, `modified`, and `content-type` metadata tags.
pub(super) async fn register_uploaded_blob(
    state: &AppState,
    hash: iroh_blobs::Hash,
    intended_filename: &str,
    content_type: &str,
) -> Result<(String, String), Response> {
    let hash_str = hash.to_string();

    // #2363: Keep the check, unconditional tag set and filename-keyed
    // metadata writes in one critical section across concurrent uploads.
    // This only coordinates handlers sharing this AppState, not independent
    // states/processes or other code that writes blob tags directly.
    let _upload_name_guard = state.upload_name_lock.lock().await;

    // #1549: resolve the stored name before tagging anything. The
    // intended name is kept when free or already naming this blob; a
    // name owned by a different blob is uniquified (stem-N.ext), and
    // the nameless fallback passes through the same uniquifier, so two
    // uploads can never land on the same stored name.
    let filename = match uniquify_upload_name(&state.store, intended_filename, hash).await {
        Ok(name) => name,
        Err(err) => {
            tracing::error!("[routes] Failed to resolve upload name: {}", err);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to resolve file name",
            )
                .into_response());
        }
    };

    // Set named tag
    let tag = iroh_blobs::api::Tag::from(filename.clone());
    if let Err(err) = state.store.tags().set(tag, hash).await {
        tracing::error!("[routes] Failed to set upload tag: {}", err);
        return Err((StatusCode::INTERNAL_SERVER_ERROR, "Failed to set file name").into_response());
    }

    // Set metadata tags (created, modified, content-type)
    let now_str = id_store::tags::now_unix().to_string();
    // `created_fresh` gates the origin stamp below: a legacy file
    // (created before origin stamping existed) keeps an unknown
    // origin on overwrite instead of claiming this node (Codex
    // review, PR #5191).
    let created_fresh = match state
        .tag_store
        .set_if_absent(
            &state.tag_store.global,
            filename.as_bytes(),
            b"created",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        Ok(fresh) => fresh,
        Err(err) => {
            tracing::warn!("[routes] Failed to set created tag: {:#}", err);
            false
        }
    };

    // Stamp this node as the file's origin (#4973) only on a genuine
    // first write (`created` was absent): the first writer stays the
    // origin, and legacy files keep an unknown origin.
    if created_fresh
        && let Err(err) = state
            .tag_store
            .set_if_absent(
                &state.tag_store.global,
                filename.as_bytes(),
                b"origin",
                Some(state.node_id.as_bytes()),
                b"",
            )
            .await
    {
        tracing::warn!("[routes] Failed to set origin tag: {:#}", err);
    }
    if let Err(err) = state
        .tag_store
        .set_singleton(
            &state.tag_store.global,
            filename.as_bytes(),
            b"modified",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        tracing::warn!("[routes] Failed to set modified tag: {:#}", err);
    }
    if let Err(err) = state
        .tag_store
        .set_singleton(
            &state.tag_store.global,
            filename.as_bytes(),
            b"content-type",
            Some(content_type.as_bytes()),
            b"",
        )
        .await
    {
        tracing::warn!("[routes] Failed to set content-type tag: {:#}", err);
    }

    let url = format!(
        "/blob/{hash_str}?filename={}",
        urlencoding::encode(&filename)
    );
    Ok((filename, url))
}

/// Map independent image-list lookups concurrently while preserving input
/// order for stable cursor pagination.
fn bounded_image_lookups<T, S, F, Fut>(items: S, map: F) -> impl futures::Stream<Item = Fut::Output>
where
    S: futures::Stream<Item = T>,
    F: FnMut(T) -> Fut,
    Fut: std::future::Future,
{
    use futures::stream::StreamExt;

    items.map(map).buffered(IMAGE_LOOKUP_CONCURRENCY)
}

/// List one bounded page of uploaded images.
///
/// Scans blob tags for entries with image content-type metadata, bounding
/// per-name lookups and blob-status reads. The opaque cursor resumes after the
/// last returned tag name.
pub(super) async fn images_list_handler(
    State(state): State<AppState>,
    Query(query): Query<ImageListQuery>,
) -> Response {
    use std::ops::Bound::{Excluded, Unbounded};

    use base64::Engine as _;
    use futures::stream::{self, StreamExt};
    use iroh_blobs::api::tags::ListOptions;

    const MAX_CURSOR_BYTES: usize = 4 * 1024;

    let after = match query.after {
        Some(encoded) => {
            if encoded.len() > MAX_CURSOR_BYTES {
                return (StatusCode::BAD_REQUEST, "Invalid image cursor").into_response();
            }
            match base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(encoded) {
                Ok(cursor) if cursor.len() <= MAX_CURSOR_BYTES => Some(cursor),
                _ => return (StatusCode::BAD_REQUEST, "Invalid image cursor").into_response(),
            }
        }
        None => None,
    };
    let page_size = query
        .limit
        .unwrap_or(DEFAULT_IMAGE_PAGE_SIZE)
        .clamp(1, MAX_IMAGE_PAGE_SIZE);

    let options = match after.as_deref() {
        Some(cursor) => {
            let range: (std::ops::Bound<&[u8]>, std::ops::Bound<&[u8]>) =
                (Excluded(cursor), Unbounded);
            ListOptions::range::<_, &[u8]>(range)
        }
        None => ListOptions::all(),
    };
    let tags_stream = match state.store.tags().list_with_opts(options).await {
        Ok(stream) => stream,
        Err(err) => {
            tracing::error!("[routes] Failed to list tags for images: {}", err);
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };

    struct Candidate {
        name: String,
        raw_name: Vec<u8>,
        hash: iroh_blobs::Hash,
    }

    // Each per-name metadata lookup is independent. Keep at most a small,
    // explicit number in flight instead of awaiting them serially; `buffered`
    // preserves tag order so the opaque cursor cannot skip entries.
    let mut candidate_stream = bounded_image_lookups(tags_stream, |result| async {
        let tag_info = result.map_err(|err| err.to_string())?;
        let raw_name = tag_info.name.as_ref().to_vec();
        let name = String::from_utf8_lossy(&raw_name).to_string();
        if id_store::tags::is_internal_tag(&name) {
            return Ok::<Option<Candidate>, String>(None);
        }

        let content_type_tags = state
            .tag_store
            .get_by_key(&state.tag_store.global, &raw_name, b"content-type")
            .await
            .map_err(|err| format!("{err:#}"))?;
        let content_type = content_type_tags
            .first()
            .and_then(|tag| tag.value.as_ref())
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !ALLOWED_IMAGE_TYPES.contains(&content_type) {
            return Ok(None);
        }

        Ok(Some(Candidate {
            name,
            raw_name,
            hash: tag_info.hash,
        }))
    });

    let mut candidates = Vec::with_capacity(page_size + 1);
    let mut next_cursor = None;
    while let Some(result) = candidate_stream.next().await {
        let candidate = match result {
            Ok(Some(candidate)) => candidate,
            Ok(None) => continue,
            Err(err) => {
                tracing::error!("[routes] Failed to read image metadata: {err}");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        };

        if candidates.len() == page_size {
            next_cursor = candidates.last().map(|candidate: &Candidate| {
                base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&candidate.raw_name)
            });
            break;
        }
        candidates.push(candidate);
    }

    // Blob status is needed only for this bounded page. `buffered` keeps the
    // tag order while allowing several independent status RPCs in flight.
    let images = stream::iter(candidates)
        .map(|candidate| {
            let store = state.store.clone();
            async move {
                let size = blob_size(&store, candidate.hash).await;
                let hash = candidate.hash.to_string();
                let url = format!(
                    "/blob/{hash}?filename={}",
                    urlencoding::encode(&candidate.name)
                );
                ImageEntry {
                    hash,
                    name: candidate.name,
                    url,
                    size,
                }
            }
        })
        .buffered(IMAGE_LOOKUP_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

    Json(ImageListResponse {
        images,
        next_cursor,
    })
    .into_response()
}

#[cfg(test)]
mod image_lookup_tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use futures::stream::{self, StreamExt};

    use super::*;

    #[tokio::test]
    async fn image_lookups_are_parallel_but_bounded() {
        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let output = bounded_image_lookups(stream::iter(0..IMAGE_LOOKUP_CONCURRENCY * 2), {
            let in_flight = in_flight.clone();
            let max_in_flight = max_in_flight.clone();
            move |item| {
                let in_flight = in_flight.clone();
                let max_in_flight = max_in_flight.clone();
                async move {
                    let current = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                    max_in_flight.fetch_max(current, Ordering::SeqCst);
                    tokio::task::yield_now().await;
                    in_flight.fetch_sub(1, Ordering::SeqCst);
                    item
                }
            }
        })
        .collect::<Vec<_>>()
        .await;

        assert_eq!(
            output,
            (0..IMAGE_LOOKUP_CONCURRENCY * 2).collect::<Vec<_>>()
        );
        let observed = max_in_flight.load(Ordering::SeqCst);
        assert!(observed > 1, "image metadata calls ran serially");
        assert_eq!(observed, IMAGE_LOOKUP_CONCURRENCY);
    }
}

/// Rename a file by changing its tag name.
///
/// If the target name already exists, archives it first under
/// `{new_name}.archive.{timestamp}`. Optionally archives the original name
/// as `{name}.archive.{timestamp}` (when `archive` is true) or simply
/// deletes it (when `archive` is false).
pub(super) async fn rename_handler(
    State(state): State<AppState>,
    Json(req): Json<RenameRequest>,
) -> Response {
    tracing::info!(
        "[routes] rename_handler: name={}, new_name={}, archive={}",
        req.name,
        req.new_name,
        req.archive
    );
    let new_name = req.new_name.trim().to_owned();
    let ops = FileOps::new(&state.store, &state.tag_store);
    match ops.rename(&req.name, &new_name, req.archive).await {
        Ok(outcome) => {
            tracing::info!(
                "[routes] File renamed: {} -> {}, hash={}, archived_original={:?}, archived_replaced={:?}",
                req.name,
                new_name,
                outcome.hash,
                outcome.archived_original,
                outcome.archived_replaced
            );
            Json(RenameResponse {
                name: new_name,
                hash: outcome.hash.to_string(),
                archived_original: outcome.archived_original,
                archived_replaced: outcome.archived_replaced,
            })
            .into_response()
        }
        Err(FileOpError::EmptyName) => {
            (StatusCode::BAD_REQUEST, "New name cannot be empty").into_response()
        }
        Err(err @ FileOpError::ReservedArchiveName(_)) => {
            (StatusCode::BAD_REQUEST, err.to_string()).into_response()
        }
        Err(FileOpError::SameName) => (
            StatusCode::BAD_REQUEST,
            "New name must differ from current name",
        )
            .into_response(),
        Err(FileOpError::NotFound(_)) => (StatusCode::NOT_FOUND, "File not found").into_response(),
        Err(FileOpError::InvalidName(_)) => (
            StatusCode::BAD_REQUEST,
            "New name must be a safe relative path without padding",
        )
            .into_response(),
        Err(err) => {
            tracing::error!("[routes] rename failed: {err}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Failed to rename file").into_response()
        }
    }
}

/// Copy a file by creating a new tag pointing to the same content hash.
///
/// If the destination name already exists, the existing file at that name
/// is archived as `{new_name}.archive.{timestamp}` before the copy.
pub(super) async fn copy_handler(
    State(state): State<AppState>,
    Json(req): Json<CopyRequest>,
) -> Response {
    tracing::info!(
        "[routes] copy_handler: name={}, new_name={}",
        req.name,
        req.new_name
    );
    let new_name = req.new_name.trim().to_owned();
    let ops = FileOps::new(&state.store, &state.tag_store);
    match ops.copy(&req.name, &new_name).await {
        Ok(outcome) => {
            tracing::info!(
                "[routes] File copied: {} -> {}, hash={}",
                req.name,
                new_name,
                outcome.hash
            );
            Json(CopyResponse {
                name: new_name,
                hash: outcome.hash.to_string(),
            })
            .into_response()
        }
        Err(FileOpError::EmptyName) => {
            (StatusCode::BAD_REQUEST, "New name cannot be empty").into_response()
        }
        Err(err @ FileOpError::ReservedArchiveName(_)) => {
            (StatusCode::BAD_REQUEST, err.to_string()).into_response()
        }
        Err(FileOpError::SameName) => (
            StatusCode::BAD_REQUEST,
            "New name must differ from current name",
        )
            .into_response(),
        Err(FileOpError::NotFound(_)) => {
            (StatusCode::NOT_FOUND, "Source file not found").into_response()
        }
        Err(FileOpError::InvalidName(_)) => (
            StatusCode::BAD_REQUEST,
            "New name must be a safe relative path without padding",
        )
            .into_response(),
        Err(err) => {
            tracing::error!("[routes] copy failed: {err}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Failed to copy file").into_response()
        }
    }
}

/// Send one stored file to another server (`POST /api/files/send`, #5346).
///
/// The web adapter for the #5345 transfer: the request carries only
/// references (file name, destination node ID), and this server performs
/// the transfer itself through [`id_sync::transfer::send_file`] with its
/// own endpoint identity — no bytes pass through the browser. Caller
/// authorization is the web surface's own guard (the same one every
/// file-mutation route sits behind); the destination authorizes *this
/// server* under its write policy, exactly as for a CLI/REPL send, so an
/// unallowlisted destination denies the registration and the send fails.
/// Success is answered only from the transfer receipt, which exists
/// only after the destination confirmed blob completion and name
/// registration.
pub(super) async fn send_file_handler(
    State(state): State<AppState>,
    Json(req): Json<SendFileRequest>,
) -> Response {
    let name = req.name.trim().to_owned();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "File name cannot be empty",
                "reason": "empty_name",
            })),
        )
            .into_response();
    }
    let dest_id: EndpointId = match req.dest.trim().parse() {
        Ok(id) => id,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "Destination must be a server node ID (64 hex characters)",
                    "reason": "invalid_dest",
                })),
            )
                .into_response();
        }
    };
    let dest_name = req
        .dest_name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| name.clone());
    tracing::info!(
        "[routes] send_file_handler: name={}, dest={}, dest_name={}, replace={}",
        name,
        dest_id,
        dest_name,
        req.replace
    );
    let Some(endpoint) = state.transfer_endpoint.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "error": "This server cannot initiate server-to-server transfers (no endpoint configured)",
                "reason": "transfer_unavailable",
            })),
        )
            .into_response();
    };
    let hash = match state.store.tags().get(&name).await {
        Ok(Some(tag)) => tag.hash,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({
                    "error": "File not found",
                    "reason": "not_found",
                })),
            )
                .into_response();
        }
        Err(err) => {
            tracing::error!("[routes] send lookup failed for '{name}': {err}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "error": "Failed to look up file",
                    "reason": "lookup_failed",
                })),
            )
                .into_response();
        }
    };
    match id_sync::transfer::send_file(
        &state.store,
        &endpoint,
        iroh::EndpointAddr::from(dest_id),
        &name,
        hash,
        &dest_name,
        req.replace,
    )
    .await
    {
        Ok(receipt) => {
            tracing::info!(
                "[routes] File sent: {} -> {}:{}, hash={}, already_present={}, replaced={}",
                name,
                receipt.dest,
                receipt.dest_name,
                receipt.hash,
                receipt.already_present,
                receipt.replaced
            );
            Json(SendFileResponse {
                name,
                dest_name: receipt.dest_name,
                dest: receipt.dest.to_string(),
                hash: receipt.hash.to_string(),
                already_present: receipt.already_present,
                replaced: receipt.replaced,
            })
            .into_response()
        }
        Err(err) => {
            let message = format!("{err:#}");
            // The transfer module refuses a conflicting destination name
            // before moving any bytes; that refusal is the caller's to
            // resolve (retry with replacement), not a server fault.
            let (status, reason) = if message.contains("refusing to replace") {
                (StatusCode::CONFLICT, "conflict")
            } else {
                (StatusCode::BAD_GATEWAY, "transfer_failed")
            };
            tracing::warn!("[routes] send of '{name}' to {dest_id} failed: {message}");
            (
                status,
                Json(serde_json::json!({
                    "error": message,
                    "reason": reason,
                })),
            )
                .into_response()
        }
    }
}

/// Build attachment parameters from a directory-free display name.
///
/// The quoted fallback is ASCII; the extended parameter preserves sanitized
/// UTF-8. Neither parameter can carry controls, quotes, or path components.
fn sanitize_download_basename(name: &str) -> String {
    let basename = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let sanitized: String = basename
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '\"' | '\''))
        .collect();
    let sanitized = sanitized.trim();
    if sanitized.is_empty() || matches!(sanitized, "." | "..") {
        "download".to_owned()
    } else {
        sanitized.to_owned()
    }
}

/// Return whether `byte` is permitted unescaped in an RFC 5987 attr-char.
fn is_rfc5987_attr_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
        )
}

/// Percent-encode UTF-8 bytes using RFC 5987's attr-char allowlist.
fn encode_rfc5987(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        if is_rfc5987_attr_char(byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

/// Build an attachment disposition with an ASCII fallback and optional UTF-8 name.
fn download_disposition(name: &str) -> String {
    let sanitized = sanitize_download_basename(name);
    let fallback: String = sanitized
        .chars()
        .map(|ch| if ch.is_ascii() { ch } else { '_' })
        .collect();
    let mut disposition = format!("attachment; filename=\"{fallback}\"");
    if !sanitized.is_ascii() {
        disposition.push_str("; filename*=UTF-8''");
        disposition.push_str(&encode_rfc5987(&sanitized));
    }
    disposition
}

/// Download the current editor content in the requested format.
///
/// Supports two formats:
/// - `raw`: Converts `ProseMirror` JSON to the native file format (markdown, plain text, etc.)
/// - `json`: Returns the `ProseMirror` JSON document as-is
///
/// For downloading the original stored blob, use `GET /blob/:hash` directly.
pub(super) async fn download_handler(Json(req): Json<DownloadRequest>) -> Response {
    tracing::info!(
        "[routes] download_handler: name={}, format={}",
        req.name,
        req.format
    );

    match req.format.as_str() {
        "raw" => {
            // Convert PM doc to native format
            let bytes = match convert_doc_to_bytes(&req.name, &req.doc) {
                Ok(b) => b,
                Err(err) => {
                    return (StatusCode::BAD_REQUEST, err).into_response();
                }
            };
            let content_type = get_content_type(&req.name);
            let disposition = download_disposition(&req.name);

            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CONTENT_DISPOSITION, disposition)
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build response",
                    )
                        .into_response()
                })
        }
        "json" => {
            // Return PM JSON as-is
            let json_bytes = serde_json::to_vec_pretty(&req.doc).unwrap_or_default();
            let json_name = if req.name.to_lowercase().ends_with(".pm.json") {
                req.name.clone()
            } else {
                format!("{}.pm.json", req.name)
            };
            let disposition = download_disposition(&json_name);

            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CONTENT_DISPOSITION, disposition)
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .body(Body::from(json_bytes))
                .unwrap_or_else(|_| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build response",
                    )
                        .into_response()
                })
        }
        _ => (
            StatusCode::BAD_REQUEST,
            "Invalid format. Use 'raw' or 'json'",
        )
            .into_response(),
    }
}

/// Request body for soft-deleting or hard-deleting a file.
pub(super) async fn delete_handler(
    State(state): State<AppState>,
    Json(mut req): Json<DeleteRequest>,
) -> Response {
    if let Err(response) = canonical_web_name(&mut req.name) {
        return response;
    }
    tracing::info!("[routes] delete_handler: name={}", req.name);

    // Verify the file exists
    match state.store.tags().get(&req.name).await {
        Ok(Some(_)) => {}
        Ok(None) => return (StatusCode::NOT_FOUND, "File not found").into_response(),
        Err(err) => {
            tracing::error!("[routes] Failed to look up tag: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to look up file").into_response();
        }
    }

    // Add "deleted" tag with timestamp
    let now_str = id_store::tags::now_unix().to_string();
    if let Err(err) = state
        .tag_store
        .set_singleton(
            &state.tag_store.global,
            req.name.as_bytes(),
            b"deleted",
            Some(now_str.as_bytes()),
            b"",
        )
        .await
    {
        tracing::error!("[routes] Failed to set deleted tag: {}", err);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to mark file as deleted",
        )
            .into_response();
    }

    tracing::info!("[routes] File soft-deleted: name={}", req.name);

    Json(DeleteResponse {
        name: req.name,
        hard: false,
    })
    .into_response()
}

/// Restore a soft-deleted file by removing the "deleted" tag.
pub(super) async fn restore_handler(
    State(state): State<AppState>,
    Json(mut req): Json<DeleteRequest>,
) -> Response {
    if let Err(response) = canonical_web_name(&mut req.name) {
        return response;
    }
    tracing::info!("[routes] restore_handler: name={}", req.name);

    // Verify the file exists, distinguishing an absent file from a lookup error.
    match state.store.tags().get(&req.name).await {
        Ok(Some(_)) => {}
        Ok(None) => return (StatusCode::NOT_FOUND, "File not found").into_response(),
        Err(err) => {
            tracing::error!("[routes] Failed to look up tag: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to look up file").into_response();
        }
    }

    // Remove the "deleted" tag (all values for this key).
    let removed = match state
        .tag_store
        .del_by_key(&state.tag_store.global, req.name.as_bytes(), b"deleted")
        .await
    {
        Ok(removed) => removed,
        Err(err) => {
            tracing::error!("[routes] Failed to remove deleted tag: {}", err);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to restore file").into_response();
        }
    };

    if removed == 0 {
        return (StatusCode::CONFLICT, "File is not deleted").into_response();
    }

    tracing::info!("[routes] File restored: name={}", req.name);

    Json(DeleteResponse {
        name: req.name,
        hard: false,
    })
    .into_response()
}

/// Hard-delete a file (admin only).
///
/// Removes the blob tag, all archive tags for this file, and all metadata tags.
/// The blob data itself may be garbage-collected later by iroh-blobs.
pub(super) async fn hard_delete_handler(
    State(state): State<AppState>,
    Json(mut req): Json<DeleteRequest>,
) -> Response {
    if let Err(response) = canonical_web_name(&mut req.name) {
        return response;
    }
    tracing::info!("[routes] hard_delete_handler: name={}", req.name);
    let ops = FileOps::new(&state.store, &state.tag_store);
    match ops.delete(&req.name).await {
        Ok(outcome) => {
            tracing::info!(
                "[routes] File hard-deleted: name={} (metadata={}, archives={})",
                req.name,
                outcome.metadata_removed,
                outcome.archives_removed
            );
            Json(DeleteResponse {
                name: req.name,
                hard: true,
            })
            .into_response()
        }
        Err(FileOpError::EmptyName) => {
            (StatusCode::BAD_REQUEST, "File name cannot be empty").into_response()
        }
        Err(err @ (FileOpError::InvalidName(_) | FileOpError::ReservedArchiveName(_))) => {
            name_rejection_response(&err)
        }
        Err(err) => {
            tracing::error!("[routes] hard delete failed: {err}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete file").into_response()
        }
    }
}

/// Convert a `ProseMirror` document JSON to bytes in the appropriate file format.
///
/// The format is determined by the file name extension:
/// - `.pm.json` → `ProseMirror` JSON (serialized as-is)
/// - `.md` → Markdown (via `prosemirror_to_markdown`)
/// - `.txt` → Plain text (loss-free recursive extraction; see
///   `extract_plain_text` for the per-block rendering policy)
/// - Other text files → Raw text (extracted from `code_block` nodes)
pub(super) fn convert_doc_to_bytes(name: &str, doc: &serde_json::Value) -> Result<Vec<u8>, String> {
    let mode = detect_mode(name);

    match mode {
        ContentMode::Rich => {
            // .pm.json files: store the ProseMirror JSON directly
            serde_json::to_vec_pretty(doc).map_err(|e| format!("Failed to serialize JSON: {e}"))
        }
        ContentMode::Markdown => {
            // .md files: convert PM doc to markdown
            let markdown = prosemirror_to_markdown(doc)
                .map_err(|e| format!("Failed to convert to markdown: {e}"))?;
            Ok(markdown.into_bytes())
        }
        ContentMode::Plain => {
            // .txt files: loss-free plain-text extraction (#1306)
            let text = extract_plain_text(doc);
            Ok(text.into_bytes())
        }
        ContentMode::Raw => {
            // Code/config files: extract text from code_block nodes
            let text = extract_raw_text(doc);
            Ok(text.into_bytes())
        }
        ContentMode::Binary | ContentMode::Media(_) => {
            Err("Cannot save binary/media files from editor".to_owned())
        }
    }
}

/// Extract plain text from a `ProseMirror` doc — loss-free (#1306).
///
/// Plain-text rendering policy (also documented on `convert_doc_to_bytes`):
/// every block contributes its text, one block per line, joined with
/// `"\n"`:
///
/// - `paragraph` / `heading`: their inline text (see
///   `extract_inline_text`); byte-identical to the pre-#1306 output for
///   docs containing only paragraphs and headings.
/// - Lists (`bullet_list` / `ordered_list` / `task_list`): each item
///   contributes its blocks, one item per line for the usual
///   single-paragraph item; nested lists recurse the same way.
/// - `blockquote`: its blocks, recursively.
/// - `code_block`: its raw text verbatim (internal newlines preserved).
/// - `table`: each cell contributes one line, row-major (rows in order,
///   cells in order within a row); a multi-block cell joins its blocks
///   with a single space so the one-line-per-cell shape holds.
/// - `horizontal_rule`: no text — contributes one empty line, acting as
///   a separator between the blocks around it.
/// - Any other block type: recursed into rather than dropped, so new
///   node types degrade to their text instead of vanishing.
///
/// Inline content keeps `text` and `hard_break` (as a newline) and
/// recurses into any other inline node's `content` rather than
/// dropping it. The pre-#1306 version handled only top-level
/// paragraphs/headings and silently deleted everything else on save.
///
/// Line endings: plain-mode load (`plain_text_to_prosemirror`) strips
/// the CR of CRLF endings and this join emits LF only, so a CRLF file
/// is normalized to LF on save - a deliberate, documented choice
/// (#1307), pinned by the round-trip tests below; the file's
/// trailing-newline state is preserved through the load/save pair.
/// Byte-exact CRLF round-trips remain available in Raw mode.
///
/// Inline atoms carry no `content`, so recursion alone loses them.
/// Pinned representations (#1491): an `image` contributes its `alt`
/// text verbatim when non-empty, otherwise its `src` verbatim when
/// non-empty, otherwise nothing; a `footnote_reference` contributes
/// `[^<label>]` when its label is non-empty. A `front_matter` block
/// contributes its `text` attr verbatim (#5639).
pub(crate) fn extract_plain_text(doc: &serde_json::Value) -> String {
    let mut lines = Vec::new();
    if let Some(content) = doc.get("content").and_then(|c| c.as_array()) {
        collect_plain_text_lines(content, &mut lines);
    }
    lines.join("\n")
}

/// Append the plain-text lines for a list of block nodes to `lines`.
pub(super) fn collect_plain_text_lines(nodes: &[serde_json::Value], lines: &mut Vec<String>) {
    for node in nodes {
        let node_type = node.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let content = node.get("content").and_then(|c| c.as_array());
        match node_type {
            "paragraph" | "heading" => lines.push(extract_inline_text(node)),
            "code_block" => lines.push(extract_inline_text(node)),
            "horizontal_rule" => lines.push(String::new()),
            "table" => {
                if let Some(rows) = content {
                    for row in rows {
                        if let Some(cells) = row.get("content").and_then(|c| c.as_array()) {
                            for cell in cells {
                                let mut cell_lines = Vec::new();
                                if let Some(blocks) = cell.get("content").and_then(|c| c.as_array())
                                {
                                    collect_plain_text_lines(blocks, &mut cell_lines);
                                }
                                lines.push(cell_lines.join(" "));
                            }
                        }
                    }
                }
            }
            // Front matter (#1369) carries no PM child content: its
            // payload is the `text` attr, fences included, so the
            // catch-all below (which needs a content array or a
            // top-level text field) would drop the whole block - the
            // block-level twin of the #1491 image-atom loss (#5639).
            // Render it verbatim as one block entry: the authored
            // text's trailing newline is the block terminator the
            // line join re-adds.
            "front_matter" => {
                if let Some(text) = node
                    .get("attrs")
                    .and_then(|attrs| attrs.get("text"))
                    .and_then(|text| text.as_str())
                    && !text.is_empty()
                {
                    lines.push(text.strip_suffix("\n").unwrap_or(text).to_owned());
                }
            }
            // Lists, list items, blockquote, table rows/cells reached
            // outside a table, and every other container block: recurse
            // into the block content so nothing is dropped.
            _ => {
                if let Some(blocks) = content {
                    if blocks.iter().any(|b| {
                        b.get("text").is_some()
                            || b.get("type").and_then(|t| t.as_str()) == Some("hard_break")
                    }) {
                        lines.push(extract_inline_text(node));
                    } else {
                        collect_plain_text_lines(blocks, lines);
                    }
                } else if let Some(text) = node.get("text").and_then(|t| t.as_str()) {
                    lines.push(text.to_owned());
                }
            }
        }
    }
}

/// Extract the inline text of one node: `text` verbatim, `hard_break`
/// as a newline, and any other inline node recursed into (its own
/// inline content contributes its text instead of being dropped).
/// The `image` atom has no content — its payload is `attrs`, rendered
/// per the pinned policy on `extract_plain_text` (#1491). A
/// `footnote_reference` atom similarly renders its non-empty label
/// using the Markdown footnote-reference form.
pub(super) fn extract_inline_text(node: &serde_json::Value) -> String {
    let mut out = String::new();
    if let Some(content) = node.get("content").and_then(|c| c.as_array()) {
        for inline in content {
            let inline_type = inline.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match inline_type {
                "text" => {
                    if let Some(text) = inline.get("text").and_then(|t| t.as_str()) {
                        out.push_str(text);
                    }
                }
                "hard_break" => out.push('\n'),
                "image" => {
                    let attrs = inline.get("attrs");
                    let alt = attrs
                        .and_then(|a| a.get("alt"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !alt.is_empty() {
                        out.push_str(alt);
                    } else if let Some(src) =
                        attrs.and_then(|a| a.get("src")).and_then(|v| v.as_str())
                    {
                        out.push_str(src);
                    }
                }
                "footnote_reference" => {
                    if let Some(label) = inline
                        .get("attrs")
                        .and_then(|attrs| attrs.get("label"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|label| !label.is_empty())
                    {
                        out.push_str("[^");
                        out.push_str(label);
                        out.push(']');
                    }
                }
                _ => out.push_str(&extract_inline_text(inline)),
            }
        }
    }
    out
}

/// Extract raw text from a `ProseMirror` doc with `code_block` nodes.
///
/// Used for code and config files where the content is a single `code_block`.
///
/// Text nodes within one `code_block` are concatenated with NO separator:
/// the editor and collab layer split a block's text into multiple nodes
/// (at cursor/selection boundaries, marks, or peer edit points), and those
/// splits are not line breaks — joining them with "\n" inserted spurious
/// lines on Raw-mode save (#932). A single "\n" separates distinct
/// `code_block`s, matching how the blocks were authored.
pub(super) fn extract_raw_text(doc: &serde_json::Value) -> String {
    let mut blocks = Vec::new();

    if let Some(content) = doc.get("content").and_then(|c| c.as_array()) {
        for node in content {
            let node_type = node.get("type").and_then(|t| t.as_str()).unwrap_or("");
            if node_type == "code_block"
                && let Some(inline_content) = node.get("content").and_then(|c| c.as_array())
            {
                let mut block = String::new();
                for inline in inline_content {
                    if let Some(text) = inline.get("text").and_then(|t| t.as_str()) {
                        block.push_str(text);
                    }
                }
                blocks.push(block);
            }
        }
    }

    blocks.join("\n")
}

/// The hash the filename tag currently points to: `Ok(None)` when the
/// name is not bound, `Err` when the tag store could not be read. Used
/// by the stale-save conflict check (#8524), which must not mistake a
/// read failure for "no binding" (#12146): that would skip the check
/// and let a stale save supersede the current version.
pub(super) async fn current_filename_hash(
    store: &iroh_blobs::api::Store,
    name: &str,
) -> anyhow::Result<Option<iroh_blobs::Hash>> {
    let tag = store
        .tags()
        .get(name)
        .await
        .map_err(|err| anyhow::anyhow!("reading the filename tag: {err}"))?;
    Ok(tag.map(|tag_info| tag_info.hash))
}

/// Archive the original tag by creating a timestamped copy.
///
/// If a tag with the given name exists and points to the expected hash,
/// creates a new tag `{name}.archive.{timestamp}` pointing to the same hash.
pub(super) async fn archive_original_tag(
    store: &iroh_blobs::api::Store,
    tag_store: &TagStore,
    name: &str,
    expected_hash: &str,
) -> Option<String> {
    use futures_lite::StreamExt;

    let expected: iroh_blobs::Hash = expected_hash.parse().ok()?;

    // Find the current tag
    let mut tags = store.tags().list().await.ok()?;
    let mut found = false;
    while let Some(Ok(tag_info)) = tags.next().await {
        let tag_name = String::from_utf8_lossy(tag_info.name.as_ref()).to_string();
        if tag_name == name && tag_info.hash == expected {
            found = true;
            break;
        }
    }

    if !found {
        return None;
    }

    // Create archive tag with timestamp
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Bump past an existing archive tag so two archives within the same
    // second never overwrite each other (#1612).
    // Claim (resolve + set) in one critical section: resolving a free
    // name first and setting it afterwards was check-then-act, so
    // concurrent same-second archives could collide (#2462).
    match claim_archive_name(store, name, timestamp, expected).await {
        Ok(archive_name) => {
            // The archive alias keeps the source's recorded provenance
            // (#5383), so listings report its real origin and origin
            // filtering finds it.
            if let Err(err) = snapshot_provenance_tags(tag_store, name, &archive_name).await {
                tracing::warn!(
                    "[routes] Failed to snapshot provenance {name} -> {archive_name}: {err:#}"
                );
            }
            tracing::info!(
                "[routes] Archived original: {} -> {}",
                archive_name,
                expected_hash
            );
            Some(archive_name)
        }
        Err(err) => {
            tracing::error!("[routes] Failed to create archive tag: {}", err);
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod send_file_tests {
    use std::sync::Arc;

    use axum::{body::to_bytes, extract::State};
    use iroh::address_lookup::memory::MemoryLookup;
    use iroh::endpoint::{Endpoint, RelayMode, presets};
    use iroh::protocol::Router;
    use iroh_blobs::{BlobsProtocol, api::Store, store::mem::MemStore};
    use iroh_docs::protocol::Docs;
    use iroh_gossip::net::Gossip;

    use super::*;
    use crate::AppState;

    /// An `AppState` over an in-memory store, on `endpoint`, with that
    /// endpoint wired in as the transfer identity (as `id serve` does).
    async fn state_on(endpoint: Endpoint, ns: &str) -> (AppState, Store, Docs) {
        let store: Store = MemStore::new().into();
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = Docs::memory()
            .spawn(endpoint.clone(), store.clone(), gossip)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tags = Arc::new(
            TagStore::init_in(&docs, ns, dir.path().join("meta"))
                .await
                .unwrap(),
        );
        let mut state = AppState::new(
            store.clone(),
            None,
            ns.to_owned(),
            tags,
            [7; 32],
            dir.path().join(".identity.redb"),
        )
        .await
        .unwrap();
        state.set_transfer_endpoint(Some(endpoint));
        (state, store, docs)
    }

    async fn plain_endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }

    async fn put_named(store: &Store, name: &str, data: &[u8]) -> iroh_blobs::Hash {
        let outcome = store.blobs().add_bytes(data.to_vec()).await.unwrap();
        store
            .tags()
            .set(iroh_blobs::api::Tag::from(name.to_owned()), outcome.hash)
            .await
            .unwrap();
        outcome.hash
    }

    async fn send(state: AppState, name: &str, dest: &str, replace: bool) -> Response {
        send_file_handler(
            State(state),
            Json(SendFileRequest {
                name: name.to_owned(),
                dest: dest.to_owned(),
                dest_name: None,
                replace,
            }),
        )
        .await
    }

    async fn response_json(response: Response) -> serde_json::Value {
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
    }

    const SOME_NODE: &str = "abababababababababababababababababababababababababababababababab";

    #[tokio::test]
    async fn empty_name_is_a_400() {
        let (state, _store, _docs) = state_on(plain_endpoint().await, "send-t-empty").await;
        let response = send(state, "  ", SOME_NODE, false).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_json(response).await["reason"], "empty_name");
    }

    #[tokio::test]
    async fn invalid_destination_is_a_400() {
        let (state, _store, _docs) = state_on(plain_endpoint().await, "send-t-dest").await;
        let response = send(state, "report.txt", "not-a-node-id", false).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response_json(response).await["reason"], "invalid_dest");
    }

    #[tokio::test]
    async fn no_transfer_endpoint_is_a_503() {
        let endpoint = plain_endpoint().await;
        let dest = endpoint.id().to_string();
        let (mut state, _store, _docs) = state_on(endpoint, "send-t-noep").await;
        state.set_transfer_endpoint(None);
        let response = send(state, "report.txt", &dest, false).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response_json(response).await["reason"],
            "transfer_unavailable"
        );
    }

    #[tokio::test]
    async fn missing_file_is_a_404() {
        let endpoint = plain_endpoint().await;
        let dest = endpoint.id().to_string();
        let (state, _store, _docs) = state_on(endpoint, "send-t-404").await;
        let response = send(state, "nope.txt", &dest, false).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response_json(response).await["reason"], "not_found");
    }

    /// A destination node serving the meta + blobs protocols with a
    /// write policy admitting only `allowed` — the in-process half of
    /// the two-server probe, mirroring `LocalNode::serve`.
    struct DestNode {
        endpoint: Endpoint,
        store: Store,
        router: Router,
        _docs: Docs,
    }

    async fn dest_node(lookup: &MemoryLookup, allowed: EndpointId, ns: &str) -> DestNode {
        let endpoint = plain_endpoint().await;
        let store: Store = MemStore::new().into();
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = Docs::memory()
            .spawn(endpoint.clone(), store.clone(), gossip)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tags = Arc::new(
            TagStore::init_in(&docs, ns, dir.path().join("meta"))
                .await
                .unwrap(),
        );
        let access = id_core::access::AccessPolicy::restricted([allowed]);
        let mut meta = id_sync::protocol::MetaProtocol::new(
            &store,
            None,
            tags,
            access.clone(),
            endpoint.id(),
            None,
        );
        if let Some(inner) = Arc::get_mut(&mut meta) {
            inner.endpoint = Some(endpoint.clone());
        }
        let blobs = BlobsProtocol::new(&store, Some(id_core::access::blobs_events(access)));
        let router = Router::builder(endpoint.clone())
            .accept(id_sync::protocol::META_ALPN, meta)
            .accept(iroh_blobs::ALPN, blobs)
            .spawn();
        lookup.add_endpoint_info(endpoint.addr());
        DestNode {
            endpoint,
            store,
            router,
            _docs: docs,
        }
    }

    #[tokio::test]
    async fn send_through_the_handler_copies_the_file_and_retries_safely() {
        let lookup = MemoryLookup::new();
        let source_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .address_lookup(lookup.clone())
            .bind()
            .await
            .unwrap();
        let source_id = source_endpoint.id();
        let (state, source_store, _docs) = state_on(source_endpoint, "send-t-source").await;
        let dest = dest_node(&lookup, source_id, "send-t-destnode").await;
        let dest_id = dest.endpoint.id().to_string();

        // Success: the receipt exists only after the destination
        // confirmed, and the destination now names the hash.
        let hash = put_named(&source_store, "report.txt", b"hello web send").await;
        let response = send(state.clone(), "report.txt", &dest_id, false).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["name"], "report.txt");
        assert_eq!(body["dest_name"], "report.txt");
        assert_eq!(body["dest"], dest_id);
        assert_eq!(body["hash"], hash.to_string());
        assert_eq!(body["already_present"], false);
        assert_eq!(
            dest.store
                .tags()
                .get("report.txt")
                .await
                .unwrap()
                .map(|t| t.hash),
            Some(hash)
        );
        // The source is untouched: a send is a copy, never a move.
        assert_eq!(
            source_store
                .tags()
                .get("report.txt")
                .await
                .unwrap()
                .map(|t| t.hash),
            Some(hash)
        );

        // Retry of the same send is idempotent, not a conflict.
        let response = send(state.clone(), "report.txt", &dest_id, false).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await["already_present"], true);

        // Conflict refuses by default (409, destination untouched) and
        // an explicit replacement archives and lands.
        let new_hash = put_named(&source_store, "data.bin", b"new content").await;
        let old_hash = put_named(&dest.store, "data.bin", b"old content").await;
        let response = send(state.clone(), "data.bin", &dest_id, false).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            dest.store
                .tags()
                .get("data.bin")
                .await
                .unwrap()
                .map(|t| t.hash),
            Some(old_hash)
        );
        let response = send(state.clone(), "data.bin", &dest_id, true).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["replaced"], true);
        assert_eq!(
            dest.store
                .tags()
                .get("data.bin")
                .await
                .unwrap()
                .map(|t| t.hash),
            Some(new_hash)
        );

        dest.router.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn unallowlisted_destination_denies_the_send() {
        let lookup = MemoryLookup::new();
        let source_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .address_lookup(lookup.clone())
            .bind()
            .await
            .unwrap();
        let (state, source_store, _docs) = state_on(source_endpoint, "send-t-denied-source").await;
        // The destination admits a different writer, not this server.
        let other = plain_endpoint().await;
        let dest = dest_node(&lookup, other.id(), "send-t-denied-dest").await;
        put_named(&source_store, "report.txt", b"not for you").await;

        let response = send(state, "report.txt", &dest.endpoint.id().to_string(), false).await;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            dest.store
                .tags()
                .get("report.txt")
                .await
                .unwrap()
                .map(|t| t.hash),
            None
        );

        dest.router.shutdown().await.unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod download_header_tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    async fn download(name: &str, format: &str) -> Response {
        download_handler(Json(DownloadRequest {
            doc: json!({"type": "doc", "content": []}),
            name: name.to_owned(),
            format: format.to_owned(),
        }))
        .await
    }

    #[tokio::test]
    async fn raw_and_json_downloads_emit_safe_ascii_and_utf8_filenames() {
        let raw = download("../../secret\\\\report\"\r\n雪.txt", "raw").await;
        assert_eq!(raw.status(), StatusCode::OK);
        assert_eq!(
            raw.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"report_.txt\"; filename*=UTF-8''report%E9%9B%AA.txt"
        );
        assert_eq!(raw.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

        let ascii = download("C:\\\\exports\\\\notes.txt", "raw").await;
        assert_eq!(
            ascii.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"notes.txt\""
        );

        let json = download("C:\\\\exports\\\\café*'().pm.json", "json").await;
        assert_eq!(json.status(), StatusCode::OK);
        assert_eq!(
            json.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"caf_*().pm.json\"; filename*=UTF-8''caf%C3%A9%2A%28%29.pm.json"
        );
        assert_eq!(json.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn empty_sanitized_name_uses_a_safe_ascii_fallback() {
        let response = download("/\\\\\"\r\n", "raw").await;
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"download\""
        );
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
    }

    // Oracle: arbitrary input must reduce to a non-empty display basename
    // and produce an ASCII-only header with well-formed RFC 5987 escapes.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn generated_names_keep_download_headers_safe(name in any::<String>()) {
            let sanitized = sanitize_download_basename(&name);
            prop_assert!(!sanitized.is_empty());
            prop_assert!(
                !sanitized
                    .chars()
                    .any(|ch| ch.is_control() || matches!(ch, '"' | '\'' | '/' | '\\'))
            );

            let disposition = download_disposition(&name);
            prop_assert!(disposition.is_ascii());
            prop_assert!(!disposition.contains('\r'));
            prop_assert!(!disposition.contains('\n'));
            if !sanitized.is_ascii() {
                let encoded = encode_rfc5987(&sanitized);
                let bytes = encoded.as_bytes();
                let mut index = 0;
                while index < bytes.len() {
                    if bytes[index] == b'%' {
                        prop_assert!(index + 2 < bytes.len());
                        prop_assert!(bytes[index + 1].is_ascii_hexdigit());
                        prop_assert!(bytes[index + 2].is_ascii_hexdigit());
                        index += 3;
                    } else {
                        prop_assert!(is_rfc5987_attr_char(bytes[index]));
                        index += 1;
                    }
                }
            }
        }
    }
}
