//! Small JNI surface for the Kotlin Android shell.
//!
//! UnwindSafe justification (#25959): every `catch_unwind` here is a
//! JNI/thread boundary guard. On panic the closure's state is
//! discarded (a sentinel 0/null is returned to Java, or the session
//! thread ends); shared session state is only touched through
//! mutexes whose poisoning is handled via `.lock().ok()`, so no
//! broken logical invariant is observed after an unwind.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicI64, Ordering},
};
use std::thread;
use std::time::Instant;

use anyhow::Context as _;
use jni::JNIEnv;
use jni::objects::{JByteArray, JObject, JString};
use jni::sys::{jboolean, jdouble, jint, jlong, jstring};
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::sync::watch;
use zeroize::{Zeroize, Zeroizing};

use id_core::id_uri::IdUri;
use id_worlds::world_session::{AndroidGestures, TouchInput};

use crate::blobs::{BlobReceipt, blob_put_frame};
use crate::chat::{ChatLine, ChatLog, chat_frame};
use crate::documents::{DocumentText, DocumentsPage, document_text, documents_page};
use crate::file_read::{CLIENT_FILE_READ, FileReadAsk, FileReadProvider, FileReadStep};
use crate::form::{ActiveForm, FormTracker, form_result_frame};
use crate::provider::{NotifyProvider, needs_resync, offer_providers_frame};
use crate::records::{RecordsPage, records_page};
use crate::share::{ShareKind, SharedCapability, share_frame};
use crate::styled::{StyledRun, styled_rows};
use crate::text_input::{RemoteKey, grid_for_surface, key_frame, resize_frame, text_frame};
use crate::{
    RESUME_BACKOFF, RemoteSessionUpdate, RemoteView, RemoteWorldSession,
    android_input::AndroidInputQueue, bind_public_client_endpoint, is_session_drop,
    join_world_session, join_world_session_from, parse_endpoint_addr, resume_with_backoff,
};

static NEXT_SESSION_ID: AtomicI64 = AtomicI64::new(1);
static SESSIONS: LazyLock<Mutex<HashMap<jlong, Arc<SessionControl>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Host directory reads the app started (`nativeDirectory`, #32081), by
/// id, until the app takes the result.
static DIRECTORIES: LazyLock<Mutex<HashMap<jlong, DirectoryRead>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Most directory reads kept at once; a new read past it is refused.
const MAX_DIRECTORY_READS: usize = 8;

/// Where one host directory read stands, as `nativeDirectoryResult`
/// reports it.
#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum DirectoryRead {
    Reading,
    Done {
        directory: crate::directory::HostDirectory,
    },
    Error {
        error: String,
    },
}

#[derive(Clone, Debug, Serialize)]
struct SessionSnapshot {
    status: String,
    view: Option<RemoteView>,
    error: Option<String>,
    /// The last gesture the v1 subset refused producer-side (for
    /// example a second finger), so the shell can say why nothing
    /// happened instead of leaving the user to guess.
    notice: Option<String>,
    /// The view's `screen` surface as rows of styled runs (#29663), or
    /// `None` when the view has no well-formed screen; the shell then
    /// shows the view's text projection.
    styled: Option<Vec<Vec<StyledRun>>>,
    /// The form in force, when the view presents one the host has not
    /// settled (#29878); the shell renders its fields and actions and
    /// answers through `nativeFormResult`.
    form: Option<ActiveForm>,
    /// The world's recent chat, oldest first (#30232); empty until the
    /// join's snapshot or a chat event names some.
    chat: Vec<ChatLine>,
    /// The last page of records the app asked for (#30665), or `None`
    /// before the first reply.
    records: Option<RecordsPage>,
    /// The last page of document names the app asked for (#30953), or
    /// `None` before the first reply.
    documents: Option<DocumentsPage>,
    /// The document the app last opened (#30953), or `None` before the
    /// first reply.
    document: Option<DocumentText>,
    /// The last blob the world stored for the app (#32029), or `None`
    /// before the first receipt.
    blob: Option<BlobReceipt>,
    /// The last capability the world minted for a share (#32141), for the
    /// app's share sheet; `None` before the first. A secret, kept in memory
    /// only.
    shared: Option<SharedCapability>,
    /// The world's open `client.file.read` (#32203): the names the app
    /// looks up in the picked folder, answered with `nativeFileReply`.
    /// `None` when no read is open.
    file_read: Option<FileReadAsk>,
}

struct SessionControl {
    snapshot: Mutex<SessionSnapshot>,
    cancel: watch::Sender<bool>,
    /// Raw touch samples queued by the UI thread (`nativeTouch`),
    /// drained in order by the session worker thread, which owns the
    /// gesture translator and the live session.
    touches: Mutex<AndroidInputQueue>,
    /// Contract-checked text, key and grid frames queued by the UI
    /// thread (`nativeText`, `nativeKey`, `nativeResize`, #29615), sent
    /// in order by the session worker.
    outgoing: Mutex<VecDeque<Value>>,
    /// The session's monotonic clock origin: `Down` and `Up` samples
    /// and the long-press timer are stamped against it.
    started: Instant,
    /// The records page the app asked for (`nativeRecords`, #30665): a
    /// key prefix and a page cursor, sent by the worker with the
    /// in-memory join capability.
    records_request: Mutex<Option<(Option<String>, Option<String>)>>,
    /// The documents page the app asked for (`nativeDocuments`, #30953):
    /// a name prefix and a page cursor.
    documents_request: Mutex<Option<(Option<String>, Option<String>)>>,
    /// The document the app asked to open (`nativeDocument`, #30953).
    document_request: Mutex<Option<String>>,
    /// A change to whether the world may nudge the phone with
    /// `client.notify` hints (`nativeSetNotify`, #31492).
    notify_request: Mutex<Option<bool>>,
    /// A change to whether the world may read files from the folder the
    /// user picked (`nativeSetFileRead`, #32203).
    file_read_request: Mutex<Option<bool>>,
    /// The app's answers to open reads, by nonce (`nativeFileReply`).
    file_replies: Mutex<VecDeque<(String, Result<Vec<u8>, String>)>>,
}

impl SessionControl {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// `nativeTouch` action codes, mirrored in `NativeBridge.kt`.
const TOUCH_DOWN: jint = 0;
const TOUCH_MOVE: jint = 1;
const TOUCH_UP: jint = 2;
const TOUCH_CANCEL: jint = 3;

/// The raw touch sample one `nativeTouch` call describes, or `None`
/// for an unknown action or out-of-range coordinates. `TOUCH_CANCEL`
/// ignores `x`/`y` so off-screen or synthetic Android cancellations
/// (`ACTION_CANCEL`) cannot leave a stuck pressed contact.
fn touch_sample(
    action: jint,
    pointer_id: jint,
    x: jint,
    y: jint,
    at_ms: u64,
) -> Option<TouchInput> {
    let pointer_id = u32::try_from(pointer_id).ok()?;
    if action == TOUCH_CANCEL {
        return Some(TouchInput::Cancel { pointer_id });
    }
    let (x, y) = (u16::try_from(x).ok()?, u16::try_from(y).ok()?);
    match action {
        TOUCH_DOWN => Some(TouchInput::Down {
            pointer_id,
            x,
            y,
            at_ms,
        }),
        TOUCH_MOVE => Some(TouchInput::Move { pointer_id, x, y }),
        TOUCH_UP => Some(TouchInput::Up {
            pointer_id,
            x,
            y,
            at_ms,
        }),
        _ => None,
    }
}

fn note_refusals(control: &SessionControl, refusals: Vec<String>) {
    if let Some(last) = refusals.into_iter().last() {
        if let Ok(mut snapshot) = control.snapshot.lock() {
            snapshot.notice = Some(last);
        }
    }
}

fn update(control: &SessionControl, status: &str, view: Option<RemoteView>, error: Option<String>) {
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.status = status.to_owned();
        if let Some(view) = view {
            snapshot.styled = view.surface.as_ref().and_then(styled_rows);
            snapshot.view = Some(view);
        }
        snapshot.error = error;
    }
}

fn java_string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    env.get_string(value).ok().map(Into::into)
}

fn spawn_session(address: String, world: String, capability: String) -> jlong {
    let mut capability = Zeroizing::new(capability);
    let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    if id <= 0 {
        return 0;
    }
    let (cancel, cancel_rx) = watch::channel(false);
    let control = Arc::new(SessionControl {
        snapshot: Mutex::new(SessionSnapshot {
            status: "connecting".to_owned(),
            view: None,
            error: None,
            notice: None,
            styled: None,
            form: None,
            chat: Vec::new(),
            records: None,
            documents: None,
            document: None,
            blob: None,
            shared: None,
            file_read: None,
        }),
        cancel,
        touches: Mutex::new(AndroidInputQueue::default()),
        outgoing: Mutex::new(VecDeque::new()),
        started: Instant::now(),
        records_request: Mutex::new(None),
        documents_request: Mutex::new(None),
        document_request: Mutex::new(None),
        notify_request: Mutex::new(None),
        file_read_request: Mutex::new(None),
        file_replies: Mutex::new(VecDeque::new()),
    });
    let Ok(mut sessions) = SESSIONS.lock() else {
        return 0;
    };
    sessions.insert(id, Arc::clone(&control));
    drop(sessions);

    let worker_control = Arc::clone(&control);
    let spawned = thread::Builder::new()
        .name("id-android-remote-session".to_owned())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                let session_control = Arc::clone(&worker_control);
                runtime.block_on(async move {
                    let endpoint = bind_public_client_endpoint().await?;
                    let addr = parse_endpoint_addr(&address)?;
                    let world_name = (!world.trim().is_empty()).then_some(world.as_str());
                    let joined = tokio::select! {
                        result = join_world_session(
                            &endpoint,
                            addr.clone(),
                            world_name,
                            capability.as_str(),
                        ) => Some(result),
                        _ = wait_for_cancel(cancel_rx) => None,
                    };
                    let Some(joined) = joined else {
                        capability.zeroize();
                        endpoint.close().await;
                        return Ok::<(), anyhow::Error>(());
                    };
                    let (mut session, first_view) = joined?;
                    update(&session_control, "connected", Some(first_view), None);
                    let mut cancel_rx = session_control.cancel.subscribe();
                    // #26044: the join descriptor (address, world and the
                    // in-memory capability) is kept for the session's
                    // life, so a relay drop rejoins with backoff instead
                    // of ending the session. A refusal or contract error
                    // still ends it: joining again would meet the same
                    // answer.
                    // Chat and the open form outlive a resumed rejoin
                    // (#31398); a fresh snapshot starts them afresh.
                    let mut kept = KeptState::default();
                    let result =
                        loop {
                            let error = match drive_session(
                                &mut session,
                                &session_control,
                                &mut cancel_rx,
                                capability.as_str(),
                                &mut kept,
                            )
                            .await
                            {
                                Ok(()) => break Ok(()),
                                Err(error) => error,
                            };
                            if !is_session_drop(&error) || *cancel_rx.borrow() {
                                break Err(error);
                            }
                            update(
                                &session_control,
                                "resuming",
                                None,
                                Some(format!("{error:#}")),
                            );
                            // #31398: rejoin from the last applied event, so the
                            // host replays only what the drop missed.
                            let resume_point = session.resume_point();
                            let resumed = tokio::select! {
                                resumed = resume_with_backoff(
                                    &RESUME_BACKOFF,
                                    |attempt| note_resume_attempt(&session_control, attempt),
                                    |_| join_world_session_from(
                                        &endpoint,
                                        addr.clone(),
                                        world_name,
                                        capability.as_str(),
                                        resume_point.as_ref(),
                                    ),
                                ) => Some(resumed),
                                _ = wait_for_cancel(session_control.cancel.subscribe()) => None,
                            };
                            match resumed {
                                None => break Ok(()),
                                Some(Ok((resumed_session, view))) => {
                                    session = resumed_session;
                                    if !session.resumed() {
                                        // The grant is the user's choice and stays; the
                                        // rest starts afresh.
                                        kept.forms = FormTracker::default();
                                        kept.chat = ChatLog::default();
                                    }
                                    update(&session_control, "connected", Some(view), None);
                                    if let Ok(mut snapshot) = session_control.snapshot.lock() {
                                        snapshot.notice = Some(if session.resumed() {
                                        "resumed after a relay drop, missed updates replayed"
                                    } else {
                                        "rejoined after a relay drop with a fresh snapshot"
                                    }
                                    .to_owned());
                                    }
                                }
                                Some(Err(exhausted)) => break Err(anyhow::Error::new(exhausted)),
                            }
                        };
                    capability.zeroize();
                    endpoint.close().await;
                    result
                })
            }));
            match outcome {
                Ok(Ok(())) => update(&worker_control, "disconnected", None, None),
                Ok(Err(error)) => {
                    update(&worker_control, "error", None, Some(format!("{error:#}")))
                }
                Err(_) => update(
                    &worker_control,
                    "error",
                    None,
                    Some("native session panicked".to_owned()),
                ),
            }
        });
    if let Err(error) = spawned {
        update(
            &control,
            "error",
            None,
            Some(format!("could not start session thread: {error}")),
        );
    }
    id
}

/// Show which resume attempt is under way (#26044).
fn note_resume_attempt(control: &SessionControl, attempt: usize) {
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.status = "resuming".to_owned();
        snapshot.notice = Some(format!(
            "reconnecting, attempt {attempt} of {}",
            RESUME_BACKOFF.len()
        ));
    }
}

/// Relay UI touches and host updates on one live session until the
/// shell cancels (`Ok`) or the session fails (`Err`).
/// Session state the app keeps across a resumed rejoin (#31398).
#[derive(Default)]
struct KeptState {
    /// Answers to presented forms and the host's replies (#29878).
    forms: FormTracker,
    /// The world's chat (#30232): the join's snapshot seeds it, events
    /// add to it, and a resumed rejoin's replayed events continue it.
    chat: ChatLog,
    /// The user's `client.notify` grant and its rate bound (#31492). It
    /// is the user's choice, so it outlives every rejoin, fresh or not.
    provider: NotifyProvider,
    /// The user's `client.file.read` grant for the folder they picked
    /// (#32203), kept across a rejoin like the notify grant.
    file_read: FileReadProvider,
}

async fn drive_session(
    session: &mut RemoteWorldSession,
    control: &SessionControl,
    cancel_rx: &mut watch::Receiver<bool>,
    capability: &str,
    kept: &mut KeptState,
) -> anyhow::Result<()> {
    if *cancel_rx.borrow() {
        return Ok(());
    }
    // #1831 slice S3d: the design's gesture translator turns the UI's
    // raw touch samples into pointer frames (tap, drag, long press,
    // cancel), so a drag or a hold reaches the host as itself instead
    // of as a bare release. A resumed session starts a fresh
    // translator: a press open on the dropped stream died with it.
    let mut gestures = AndroidGestures::new();
    let KeptState {
        forms,
        chat,
        provider,
        file_read,
    } = kept;
    // A read open on a dropped stream died with it: the new session's
    // host never asked for it (#32203).
    let _ = file_read.cancel_open();
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.file_read = None;
    }
    // #31492: an offer belongs to one session, so every join that the
    // user allows hints or file reads on offers again.
    if provider.allowed() || file_read.allowed() {
        session
            .send_provider_frame(&offer_providers_frame(
                provider.allowed(),
                file_read.allowed(),
            )?)
            .await?;
    }
    // The prefix of the records page last asked for (#30665).
    let mut records_prefix: Option<String> = None;
    // The prefix of the documents page last asked for (#30953).
    let mut documents_prefix: Option<String> = None;
    for entry in session.recorded_frames() {
        if entry["from"] == "server" {
            chat.fold(&entry["frame"]);
        }
    }
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.chat = chat.lines();
    }
    loop {
        tokio::select! {
            changed = cancel_rx.changed() => {
                if changed.is_err() || *cancel_rx.borrow() {
                    // A press still open ends with `cancel`, so no
                    // pressed state outlives the session.
                    let _ = session.send_gesture_outputs(gestures.disconnect()).await;
                    return Ok(());
                }
            }
            // Poll the UI touch queue: samples are relayed as soon as
            // they land, between host views, and the open press's
            // long-press timer is advanced on the same tick.
            () = tokio::time::sleep(std::time::Duration::from_millis(25)) => {
                let queued: Vec<TouchInput> = control
                    .touches
                    .lock()
                    .map(|mut touches| touches.drain().collect())
                    .unwrap_or_default();
                let mut outputs = Vec::new();
                for sample in queued {
                    outputs.extend(gestures.handle(sample));
                }
                outputs.extend(gestures.advance_time(control.now_ms()));
                let refusals = session.send_gesture_outputs(outputs).await?;
                note_refusals(control, refusals);
                let typed: Vec<Value> = control
                    .outgoing
                    .lock()
                    .map(|mut frames| frames.drain(..).collect())
                    .unwrap_or_default();
                let asked = control
                    .records_request
                    .lock()
                    .ok()
                    .and_then(|mut request| request.take());
                if let Some((prefix, after)) = asked {
                    match session
                        .send_records_query(capability, prefix.as_deref(), after.as_deref())
                        .await
                    {
                        Ok(()) => records_prefix = prefix,
                        Err(error) if is_session_drop(&error) => return Err(error),
                        Err(error) => {
                            if let Ok(mut snapshot) = control.snapshot.lock() {
                                snapshot.notice = Some(format!("records not asked: {error:#}"));
                            }
                        }
                    }
                }
                let notify = control
                    .notify_request
                    .lock()
                    .ok()
                    .and_then(|mut request| request.take());
                if let Some(allowed) = notify
                    && allowed != provider.allowed()
                {
                    provider.set_allowed(allowed);
                    session
                        .send_provider_frame(&offer_providers_frame(allowed, file_read.allowed())?)
                        .await?;
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.notice = Some(if allowed {
                            "this world may nudge you while the app is open"
                        } else {
                            "this world can no longer nudge you"
                        }
                        .to_owned());
                    }
                }
                let reads = control
                    .file_read_request
                    .lock()
                    .ok()
                    .and_then(|mut request| request.take());
                if let Some(allowed) = reads
                    && allowed != file_read.allowed()
                {
                    if !allowed && let Some(reply) = file_read.cancel_open() {
                        session.send_provider_frame(&reply).await?;
                    }
                    file_read.set_allowed(allowed);
                    session
                        .send_provider_frame(&offer_providers_frame(provider.allowed(), allowed)?)
                        .await?;
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        if !allowed {
                            snapshot.file_read = None;
                        }
                        snapshot.notice = Some(if allowed {
                            "this world may read files from the folder you picked"
                        } else {
                            "this world can no longer read your files"
                        }
                        .to_owned());
                    }
                }
                let answered: Vec<(String, Result<Vec<u8>, String>)> = control
                    .file_replies
                    .lock()
                    .map(|mut replies| replies.drain(..).collect())
                    .unwrap_or_default();
                for (nonce, outcome) in answered {
                    let ok = outcome.is_ok();
                    if let Some(reply) = file_read.complete(&nonce, outcome, control.now_ms()) {
                        session.send_provider_frame(&reply).await?;
                        if let Ok(mut snapshot) = control.snapshot.lock() {
                            snapshot.file_read = None;
                            snapshot.notice = Some(if ok && reply["ok"] == true {
                                "the world read a file from your folder".to_owned()
                            } else {
                                format!("file not read: {}", reply["error"].as_str().unwrap_or("refused"))
                            });
                        }
                    }
                }
                if let Some(reply) = file_read.expire(control.now_ms()) {
                    session.send_provider_frame(&reply).await?;
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.file_read = None;
                        snapshot.notice = Some("file not read in time".to_owned());
                    }
                }
                let listing = control
                    .documents_request
                    .lock()
                    .ok()
                    .and_then(|mut request| request.take());
                if let Some((prefix, after)) = listing {
                    match session
                        .send_documents_query(capability, prefix.as_deref(), after.as_deref())
                        .await
                    {
                        Ok(()) => documents_prefix = prefix,
                        Err(error) if is_session_drop(&error) => return Err(error),
                        Err(error) => {
                            if let Ok(mut snapshot) = control.snapshot.lock() {
                                snapshot.notice = Some(format!("documents not listed: {error:#}"));
                            }
                        }
                    }
                }
                let opening = control
                    .document_request
                    .lock()
                    .ok()
                    .and_then(|mut request| request.take());
                if let Some(name) = opening {
                    match session.send_document_read(capability, &name).await {
                        Ok(()) => {}
                        Err(error) if is_session_drop(&error) => return Err(error),
                        Err(error) => {
                            if let Ok(mut snapshot) = control.snapshot.lock() {
                                snapshot.notice = Some(format!("document not opened: {error:#}"));
                            }
                        }
                    }
                }
                for frame in &typed {
                    if session.send_queued_frame(frame).await? == "form_result"
                        && let Ok(mut snapshot) = control.snapshot.lock()
                    {
                        let surface = snapshot.view.as_ref().and_then(|view| view.surface.clone());
                        forms.answered(frame, surface.as_ref());
                        snapshot.form = forms.active(surface.as_ref());
                        snapshot.notice = Some("form sent".to_owned());
                    }
                }
            }
            next = session.next_update() => match next? {
                RemoteSessionUpdate::View(view) => {
                    let form = forms.active(view.surface.as_ref());
                    update(control, "connected", Some(view), None);
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.form = form;
                    }
                }
                RemoteSessionUpdate::Shared(shared) => {
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.notice = Some(format!("a capability for {} is ready to share", shared.display_name));
                        snapshot.shared = Some(shared);
                    }
                }
                RemoteSessionUpdate::BlobStored(receipt) => {
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.notice = Some(format!("file put into the world ({} bytes)", receipt.size));
                        snapshot.blob = Some(receipt);
                    }
                }
                RemoteSessionUpdate::Records(frame) => {
                    let page = records_page(&frame, records_prefix.as_deref());
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        match page {
                            Ok(page) => snapshot.records = Some(page),
                            Err(error) => {
                                snapshot.notice = Some(format!("records unreadable: {error:#}"));
                            }
                        }
                    }
                }
                RemoteSessionUpdate::Documents(frame) => {
                    let page = documents_page(&frame, documents_prefix.as_deref());
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        match page {
                            Ok(page) => snapshot.documents = Some(page),
                            Err(error) => {
                                snapshot.notice = Some(format!("documents unreadable: {error:#}"));
                            }
                        }
                    }
                }
                RemoteSessionUpdate::Document(frame) => {
                    let text = document_text(&frame);
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        match text {
                            Ok(text) => snapshot.document = Some(text),
                            Err(error) => {
                                snapshot.notice = Some(format!("document unreadable: {error:#}"));
                            }
                        }
                    }
                }
                RemoteSessionUpdate::ProviderRequest(frame)
                    if frame["provider"] == CLIENT_FILE_READ =>
                {
                    match file_read.request(&frame, control.now_ms()) {
                        FileReadStep::Reply(reply) => session.send_provider_frame(&reply).await?,
                        FileReadStep::Read(ask) => {
                            if let Ok(mut snapshot) = control.snapshot.lock() {
                                snapshot.notice = Some(format!("the world asked to read {}", ask.path()));
                                snapshot.file_read = Some(ask);
                            }
                        }
                    }
                }
                RemoteSessionUpdate::ProviderRequest(frame) => {
                    let (reply, hint) = provider.answer(&frame, control.now_ms());
                    session.send_provider_frame(&reply).await?;
                    if let Some(hint) = hint
                        && let Ok(mut snapshot) = control.snapshot.lock()
                    {
                        snapshot.notice = Some(if needs_resync(session.last_sequence(), hint.head) {
                            "the world nudged you: news is on its way"
                        } else {
                            "the world nudged you"
                        }
                        .to_owned());
                    }
                }
                RemoteSessionUpdate::Event(frame) => {
                    if chat.fold(&frame)
                        && let Ok(mut snapshot) = control.snapshot.lock()
                    {
                        snapshot.chat = chat.lines();
                    }
                }
                RemoteSessionUpdate::FormStatus(status) => {
                    forms.settle(&status);
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        let surface = snapshot.view.as_ref().and_then(|view| view.surface.clone());
                        snapshot.form = forms.active(surface.as_ref());
                        snapshot.notice = Some(status.notice());
                    }
                }
                RemoteSessionUpdate::InputRefused(refusal) => {
                    if let Ok(mut snapshot) = control.snapshot.lock() {
                        snapshot.notice = Some(match refusal.event.as_str() {
                            "documents" => format!("documents not listed: {}", refusal.reason),
                            "document" => format!("document not opened: {}", refusal.reason),
                            "blob_put" => format!("file not put: {}", refusal.reason),
                            "share" => format!("not shared: {}", refusal.reason),
                            _ => refusal.to_string(),
                        });
                    }
                }
            }
        }
    }
}

async fn wait_for_cancel(mut cancel: watch::Receiver<bool>) {
    if !*cancel.borrow() {
        let _ = cancel.changed().await;
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeStart<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    address: JString<'local>,
    world: JString<'local>,
    capability: JString<'local>,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(address) = java_string(&mut env, &address) else {
            return 0;
        };
        let Some(world) = java_string(&mut env, &world) else {
            return 0;
        };
        let Some(capability) = java_string(&mut env, &capability) else {
            return 0;
        };
        spawn_session(address, world, capability)
    }))
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeSnapshot<'local>(
    env: JNIEnv<'local>,
    _this: JObject<'local>,
    id: jlong,
) -> jstring {
    catch_unwind(AssertUnwindSafe(|| {
        let snapshot = SESSIONS
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned())
            .and_then(|control| {
                control
                    .snapshot
                    .lock()
                    .ok()
                    .map(|snapshot| snapshot.clone())
            })
            .unwrap_or(SessionSnapshot {
                status: "closed".to_owned(),
                view: None,
                error: None,
                notice: None,
                styled: None,
                form: None,
                chat: Vec::new(),
                records: None,
                documents: None,
                document: None,
                blob: None,
                shared: None,
                file_read: None,
            });
        let json = serde_json::to_string(&snapshot).unwrap_or_else(|_| {
            "{\"status\":\"error\",\"view\":null,\"error\":\"snapshot serialization failed\"}"
                .to_owned()
        });
        env.new_string(json)
            .map(|value| value.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Validate an untrusted NDEF URI using the canonical ID URI parser. The
/// returned value is canonical URI text on success, null for malformed input.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeValidateIdUri(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    candidate: JString<'_>,
) -> jstring {
    catch_unwind(AssertUnwindSafe(|| {
        let Ok(candidate) = env.get_string(&candidate) else {
            return std::ptr::null_mut();
        };
        let candidate: String = candidate.into();
        let Ok(parsed) = IdUri::parse(&candidate) else {
            return std::ptr::null_mut();
        };
        env.new_string(parsed.to_string())
            .map(|value| value.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeStop(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    id: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(mut sessions) = SESSIONS.lock() {
            if let Some(session) = sessions.remove(&id) {
                session.cancel.send_replace(true);
            }
        }
    }));
}

/// Queue one raw touch sample from the Android UI for the session
/// worker to translate and relay through the live `/id-world/1`
/// session (#1831 slice S3d). `action` is one of the `TOUCH_*` codes
/// (down, move, up, cancel); coordinates are surface cells (the shell
/// maps device pixels to cells at its edge). The sample is stamped
/// with the session's clock here, on arrival. Returns true when the
/// sample was queued for a live session.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeTouch(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    id: jlong,
    action: jint,
    pointer_id: jint,
    x: jint,
    y: jint,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(control) = SESSIONS
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned())
        else {
            return 0;
        };
        let Some(sample) = touch_sample(action, pointer_id, x, y, control.now_ms()) else {
            return 0;
        };
        let queued = control
            .touches
            .lock()
            .ok()
            .map(|mut touches| touches.push_touch(sample));
        if queued == Some(false) {
            note_refusals(
                &control,
                vec!["touch queue full: contacts cancelled".to_owned()],
            );
        }
        u8::from(queued == Some(true))
    }))
    .unwrap_or(0)
}

/// Queue a bounded release-only fling in surface cells/second. The shared
/// queue refuses active contacts, multi-touch and invalid inputs atomically.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeFling(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    id: jlong,
    x: jint,
    y: jint,
    vx: jdouble,
    vy: jdouble,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let control = SESSIONS
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned());
        let Some(control) = control else {
            return 0;
        };
        let accepted = control
            .touches
            .lock()
            .ok()
            .is_some_and(|mut touches| touches.push_fling(x, y, vx, vy));
        if !accepted {
            note_refusals(
                &control,
                vec![
                    "fling refused: active contact, multi-touch, invalid input or queue capacity"
                        .to_owned(),
                ],
            );
        }
        u8::from(accepted)
    }))
    .unwrap_or(0)
}

/// Most text, key and grid frames waiting for the worker; the UI is told
/// when the queue is full rather than the frame being dropped.
const MAX_OUTGOING: usize = 64;

/// Queue one contract-checked frame for session `id`. Returns false, and
/// shows why, when the frame was refused or the session is gone.
fn queue_outgoing(id: jlong, frame: anyhow::Result<Value>) -> jboolean {
    let Some(control) = SESSIONS
        .lock()
        .ok()
        .and_then(|sessions| sessions.get(&id).cloned())
    else {
        return 0;
    };
    let frame = match frame {
        Ok(frame) => frame,
        Err(error) => {
            if let Ok(mut snapshot) = control.snapshot.lock() {
                snapshot.notice = Some(format!("not sent: {error:#}"));
            }
            return 0;
        }
    };
    let Ok(mut outgoing) = control.outgoing.lock() else {
        return 0;
    };
    if outgoing.len() >= MAX_OUTGOING {
        drop(outgoing);
        if let Ok(mut snapshot) = control.snapshot.lock() {
            snapshot.notice = Some("not sent: too much input is waiting".to_owned());
        }
        return 0;
    }
    outgoing.push_back(frame);
    1
}

/// Read the public world directory of the host at `address` (#32081):
/// world names, whether each is open and how many are present. It needs
/// no capability and opens no world. Returns the read's id for
/// `nativeDirectoryResult`, or 0 when it could not start.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeDirectory<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    address: JString<'local>,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(address) = java_string(&mut env, &address) else {
            return 0;
        };
        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        if id <= 0 {
            return 0;
        }
        let Ok(mut reads) = DIRECTORIES.lock() else {
            return 0;
        };
        if reads.len() >= MAX_DIRECTORY_READS {
            return 0;
        }
        reads.insert(id, DirectoryRead::Reading);
        drop(reads);
        let spawned = thread::Builder::new()
            .name("id-android-remote-directory".to_owned())
            .spawn(move || {
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    runtime.block_on(async move {
                        let endpoint = bind_public_client_endpoint().await?;
                        let addr = parse_endpoint_addr(&address)?;
                        let read = crate::directory::read_host_directory(&endpoint, addr).await;
                        endpoint.close().await;
                        read
                    })
                }));
                let result = match outcome {
                    Ok(Ok(directory)) => DirectoryRead::Done { directory },
                    Ok(Err(error)) => DirectoryRead::Error {
                        error: format!("{error:#}"),
                    },
                    Err(_) => DirectoryRead::Error {
                        error: "the directory read stopped unexpectedly".to_owned(),
                    },
                };
                if let Ok(mut reads) = DIRECTORIES.lock() {
                    reads.insert(id, result);
                }
            });
        if spawned.is_err() {
            if let Ok(mut reads) = DIRECTORIES.lock() {
                reads.remove(&id);
            }
            return 0;
        }
        id
    }))
    .unwrap_or(0)
}

/// Where the directory read `id` stands, as JSON: `{"status":"reading"}`,
/// `{"status":"done","directory":{…}}` or `{"status":"error","error":…}`.
/// A finished read is handed over once and then forgotten.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeDirectoryResult<'local>(
    env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
) -> jstring {
    catch_unwind(AssertUnwindSafe(|| {
        let read = DIRECTORIES
            .lock()
            .ok()
            .and_then(|mut reads| match reads.get(&id) {
                Some(DirectoryRead::Reading) => Some(DirectoryRead::Reading),
                Some(_) => reads.remove(&id),
                None => None,
            });
        let read = read.unwrap_or(DirectoryRead::Error {
            error: "no such directory read".to_owned(),
        });
        let json = serde_json::to_string(&read).unwrap_or_else(|_| {
            "{\"status\":\"error\",\"error\":\"directory serialization failed\"}".to_owned()
        });
        env.new_string(json)
            .map(|value| value.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Share the joined world with a friend (#32141): mint a narrower
/// capability from the session's own, of kind `kind` (0 watch, 1 play,
/// 2 play and chat), named `name`, lasting `hours`. The new capability
/// lands in the snapshot's `shared`; a refusal, local or the host's, in its
/// `notice`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeShare<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    kind: jint,
    name: JString<'local>,
    hours: jint,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(name) = java_string(&mut env, &name) else {
            return 0;
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        let frame = ShareKind::from_code(kind)
            .ok_or_else(|| anyhow::anyhow!("unknown share kind {kind}"))
            .and_then(|kind| {
                let hours = u64::try_from(hours).unwrap_or(0);
                share_frame(kind, &name, hours, now_ms)
            });
        queue_outgoing(id, frame)
    }))
    .unwrap_or(0)
}

/// Put a small file the user picked into the joined world's blob store
/// (#32029): at most 4096 bytes, hashed and sent as one `blob_put`. The
/// receipt lands in the snapshot's `blob`; a refusal, local or the host's,
/// in its `notice`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativePutBlob<'local>(
    env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    bytes: JByteArray<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let frame = env
            .convert_byte_array(&bytes)
            .context("read the picked file")
            .and_then(|bytes| blob_put_frame(&bytes));
        queue_outgoing(id, frame)
    }))
    .unwrap_or(0)
}

/// Send typed text to the live app as one `paste` frame (#29615).
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeText<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    text: JString<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(text) = java_string(&mut env, &text) else {
            return 0;
        };
        queue_outgoing(id, text_frame(&text))
    }))
    .unwrap_or(0)
}

/// Send one key (a `KEY_*` code in `NativeBridge.kt`) as an `input` frame.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeKey<'local>(
    _env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    code: jint,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let frame = RemoteKey::from_code(code)
            .ok_or_else(|| anyhow::anyhow!("unknown key code {code}"))
            .and_then(key_frame);
        queue_outgoing(id, frame)
    }))
    .unwrap_or(0)
}

/// Tell the host the surface's measured cell grid as a `resize` frame.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeResize<'local>(
    _env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    width_px: jdouble,
    height_px: jdouble,
    cell_width_px: jdouble,
    cell_height_px: jdouble,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        #[allow(clippy::cast_possible_truncation)]
        let grid = grid_for_surface(
            width_px as f32,
            height_px as f32,
            cell_width_px as f32,
            cell_height_px as f32,
        );
        let Some((columns, rows)) = grid else {
            return 0;
        };
        queue_outgoing(id, resize_frame(columns, rows))
    }))
    .unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn touch_cancel_accepts_negative_and_out_of_range_coordinates() {
        assert_eq!(
            touch_sample(TOUCH_CANCEL, 0, -1, -1, 42),
            Some(TouchInput::Cancel { pointer_id: 0 })
        );
        assert_eq!(
            touch_sample(TOUCH_CANCEL, 7, i32::MAX, i32::MIN, 99),
            Some(TouchInput::Cancel { pointer_id: 7 })
        );
        assert_eq!(touch_sample(TOUCH_CANCEL, -1, 0, 0, 99), None);
    }

    #[test]
    fn touch_down_move_up_still_validate_coordinates_and_action() {
        assert_eq!(
            touch_sample(TOUCH_DOWN, 1, 10, 20, 100),
            Some(TouchInput::Down {
                pointer_id: 1,
                x: 10,
                y: 20,
                at_ms: 100,
            })
        );
        assert_eq!(touch_sample(TOUCH_DOWN, 1, -1, 20, 100), None);
        assert_eq!(touch_sample(TOUCH_MOVE, 1, 0, 70_000, 100), None);
        assert_eq!(touch_sample(TOUCH_UP, -2, 0, 0, 100), None);
        assert_eq!(touch_sample(99, 0, 0, 0, 100), None);
    }
}

/// Ask the joined world for a page of its records (#30665): keys that
/// start with `prefix`, after the cursor `after` (a reply's
/// `next_after`); blank means none. The worker sends the query with the
/// in-memory join capability; the reply lands in the snapshot's
/// `records`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeRecords<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    prefix: JString<'local>,
    after: JString<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(prefix) = java_string(&mut env, &prefix) else {
            return 0;
        };
        let Some(after) = java_string(&mut env, &after) else {
            return 0;
        };
        let Some(control) = SESSIONS
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned())
        else {
            return 0;
        };
        // Check the page locally first, so a bad prefix shows its reason
        // instead of reaching the worker.
        if let Err(error) = crate::records::records_frame("check", Some(&prefix), Some(&after)) {
            if let Ok(mut snapshot) = control.snapshot.lock() {
                snapshot.notice = Some(format!("not sent: {error:#}"));
            }
            return 0;
        }
        let blank = |text: String| (!text.trim().is_empty()).then_some(text);
        let Ok(mut request) = control.records_request.lock() else {
            return 0;
        };
        *request = Some((blank(prefix), blank(after)));
        1
    }))
    .unwrap_or(0)
}

/// The live session's control block, when the app's id names one.
fn session_control(id: jlong) -> Option<Arc<SessionControl>> {
    SESSIONS
        .lock()
        .ok()
        .and_then(|sessions| sessions.get(&id).cloned())
}

/// Show a request the app could not send, with its reason.
fn refuse_locally(control: &SessionControl, error: &anyhow::Error) {
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.notice = Some(format!("not sent: {error:#}"));
    }
}

/// List the joined world's public documents (#30953): names that start
/// with `prefix`, after the cursor `after` (a reply's `next_after`);
/// blank means none. The worker sends the listing with the in-memory
/// join capability; the reply lands in the snapshot's `documents`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeDocuments<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    prefix: JString<'local>,
    after: JString<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(prefix) = java_string(&mut env, &prefix) else {
            return 0;
        };
        let Some(after) = java_string(&mut env, &after) else {
            return 0;
        };
        let Some(control) = session_control(id) else {
            return 0;
        };
        if let Err(error) = crate::documents::documents_frame("check", Some(&prefix), Some(&after))
        {
            refuse_locally(&control, &error);
            return 0;
        }
        let blank = |text: String| (!text.trim().is_empty()).then_some(text);
        let Ok(mut request) = control.documents_request.lock() else {
            return 0;
        };
        *request = Some((blank(prefix), blank(after)));
        1
    }))
    .unwrap_or(0)
}

/// Open one of the joined world's documents by name (#30953). The reply
/// lands in the snapshot's `document`; a refusal ("document not found")
/// in its `notice`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeDocument<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    name: JString<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(name) = java_string(&mut env, &name) else {
            return 0;
        };
        let Some(control) = session_control(id) else {
            return 0;
        };
        if let Err(error) = crate::documents::document_frame("check", &name) {
            refuse_locally(&control, &error);
            return 0;
        }
        let Ok(mut request) = control.document_request.lock() else {
            return 0;
        };
        *request = Some(name.trim().to_owned());
        1
    }))
    .unwrap_or(0)
}

/// Let the joined world nudge the phone with `client.notify` re-sync
/// hints, or stop it (#31492). Off until the user turns it on; the worker
/// offers or withdraws the provider and answers the host's requests while
/// the app is open. A hint carries no world content and never becomes a
/// system notification.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeSetNotify<'local>(
    _env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    allowed: jboolean,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(control) = session_control(id) else {
            return 0;
        };
        let Ok(mut request) = control.notify_request.lock() else {
            return 0;
        };
        *request = Some(allowed != 0);
        1
    }))
    .unwrap_or(0)
}

/// Let the joined world read files from the folder the user picked, or
/// stop it (#32203). The app picks the folder first, with a line saying
/// that what the world reads becomes part of its history; the worker then
/// offers or withdraws `client.file.read`, and a read open when reads stop
/// is refused as revoked.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeSetFileRead<'local>(
    _env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    allowed: jboolean,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(control) = session_control(id) else {
            return 0;
        };
        let Ok(mut request) = control.file_read_request.lock() else {
            return 0;
        };
        *request = Some(allowed != 0);
        1
    }))
    .unwrap_or(0)
}

/// Answer the world's open read (#32203): the file's bytes, or, when
/// `bytes` is null, the refusal code the app met in the picked folder
/// (`file_read_not_found`, `file_read_not_a_file`, `file_read_io`,
/// `result_too_large`). The worker checks the nonce, the size and the
/// deadline before anything is sent.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeFileReply<'local>(
    mut env: JNIEnv<'local>,
    _object: JObject<'local>,
    id: jlong,
    nonce: JString<'local>,
    bytes: JByteArray<'local>,
    refusal: JString<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(control) = session_control(id) else {
            return 0;
        };
        let Some(nonce) = java_string(&mut env, &nonce) else {
            return 0;
        };
        let outcome = if bytes.is_null() {
            Err(java_string(&mut env, &refusal).unwrap_or_default())
        } else {
            match env.convert_byte_array(&bytes) {
                Ok(bytes) => Ok(bytes),
                Err(_) => Err(crate::file_read::REFUSAL_IO.to_owned()),
            }
        };
        let Ok(mut replies) = control.file_replies.lock() else {
            return 0;
        };
        replies.push_back((nonce, outcome));
        1
    }))
    .unwrap_or(0)
}
