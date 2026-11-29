//! Small JNI surface for the Kotlin Android shell.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicI64, Ordering},
};
use std::thread;

use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use serde::Serialize;
use tokio::sync::watch;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    RemoteView, bind_public_client_endpoint, join_world_session, parse_endpoint_addr,
};

static NEXT_SESSION_ID: AtomicI64 = AtomicI64::new(1);
static SESSIONS: LazyLock<Mutex<HashMap<jlong, Arc<SessionControl>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Debug, Serialize)]
struct SessionSnapshot {
    status: String,
    view: Option<RemoteView>,
    error: Option<String>,
}

struct SessionControl {
    snapshot: Mutex<SessionSnapshot>,
    cancel: watch::Sender<bool>,
    /// Taps queued by the UI thread (`nativeTap`), drained and sent
    /// by the session worker thread that owns the live session.
    taps: Mutex<VecDeque<(u16, u16, u64)>>,
}

fn update(control: &SessionControl, status: &str, view: Option<RemoteView>, error: Option<String>) {
    if let Ok(mut snapshot) = control.snapshot.lock() {
        snapshot.status = status.to_owned();
        if let Some(view) = view {
            snapshot.view = Some(view);
        }
        snapshot.error = error;
    }
}

fn java_string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    env.get_string(value).ok().map(Into::into)
}

fn spawn_session(address: String, world: String, capability: String) -> jlong {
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
        }),
        cancel,
        taps: Mutex::new(VecDeque::new()),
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
                    let mut capability = Zeroizing::new(capability);
                    let joined = tokio::select! {
                        result = join_world_session(
                            &endpoint,
                            addr,
                            (!world.trim().is_empty()).then_some(world.as_str()),
                            capability.as_str(),
                        ) => Some(result),
                        _ = wait_for_cancel(cancel_rx) => None,
                    };
                    capability.zeroize();
                    let Some(joined) = joined else {
                        endpoint.close().await;
                        return Ok::<(), anyhow::Error>(());
                    };
                    let (mut session, first_view) = joined?;
                    update(&session_control, "connected", Some(first_view), None);
                    let mut cancel_rx = session_control.cancel.subscribe();
                    if *cancel_rx.borrow() {
                        endpoint.close().await;
                        return Ok::<(), anyhow::Error>(());
                    }
                    let mut result: anyhow::Result<()> = Ok(());
                    loop {
                        tokio::select! {
                            changed = cancel_rx.changed() => {
                                if changed.is_err() || *cancel_rx.borrow() {
                                    break;
                                }
                            }
                            // Poll the UI tap queue: a tap is relayed
                            // as soon as it lands, between host views.
                            () = tokio::time::sleep(std::time::Duration::from_millis(25)) => {
                                let queued: Vec<(u16, u16, u64)> = session_control
                                    .taps
                                    .lock()
                                    .map(|mut taps| taps.drain(..).collect())
                                    .unwrap_or_default();
                                for (x, y, held_ms) in queued {
                                    if let Err(error) = session.send_tap(x, y, held_ms).await {
                                        result = Err(error);
                                        break;
                                    }
                                }
                                if result.is_err() {
                                    break;
                                }
                            }
                            next = session.next_view() => match next {
                                Ok(view) => update(&session_control, "connected", Some(view), None),
                                Err(error) => {
                                    result = Err(error);
                                    break;
                                }
                            }
                        }
                    }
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

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeStop(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    id: jlong,
) {
    if let Ok(mut sessions) = SESSIONS.lock() {
        if let Some(session) = sessions.remove(&id) {
            session.cancel.send_replace(true);
        }
    }
}

/// Queue one tap from the Android UI for the session worker to
/// relay through the live `/id-world/1` session (#1831 slice S3c).
/// Coordinates are surface cells (the shell maps device pixels to
/// cells at its edge); `held_ms` is the producer-measured hold time
/// the release frame's click classification derives from. Returns
/// true when the tap was queued for a live session.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_developingtoday_id_NativeBridge_nativeTap(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    id: jlong,
    x: jint,
    y: jint,
    held_ms: jlong,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let (Ok(x), Ok(y), Ok(held_ms)) = (
            u16::try_from(x),
            u16::try_from(y),
            u64::try_from(held_ms),
        ) else {
            return 0;
        };
        let queued = SESSIONS
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned())
            .and_then(|control| {
                control
                    .taps
                    .lock()
                    .ok()
                    .map(|mut taps| taps.push_back((x, y, held_ms)))
            });
        u8::from(queued.is_some())
    }))
    .unwrap_or(0)
}
