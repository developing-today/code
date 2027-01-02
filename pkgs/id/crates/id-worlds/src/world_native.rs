//! The native tier: a world program as a statically linked executable.
//!
//! A Roc app built for the platform's `x64musl` target is a worker binary
//! (`examples/roc-world/host/src/native_worker.zig`) that serves the same
//! program ABI over stdin/stdout frames. The host spawns it with OS
//! hardening and drives it exactly like a Wasm guest:
//!
//! - `no_new_privs`, rlimits (address space, CPU, file size, processes,
//!   core) and a **seccomp allowlist** — no `open*`, no sockets, no
//!   `clone`/`execve`/`ptrace`, and `mmap`/`mprotect` may not make memory
//!   executable. An unknown syscall kills the process.
//! - every call runs under a wall-clock deadline; a crash, timeout, protocol
//!   violation or oversize reply poisons the program, exactly like a Wasm
//!   trap.
//!
//! ## Wire protocol
//!
//! Requests and replies share big-endian length-prefixed framing on stdin and
//! stdout (`[u32 len][u8 op][payload]` / `[u32 len][u8 ok][payload]`, where
//! `len` counts the leading opcode or status byte plus the payload):
//!
//! - `1` (`OP_INIT`): 8-byte big-endian `u64` seed.
//! - `2` (`OP_UPDATE`): 4-byte big-endian `u32` participant ID + UTF-8 event.
//! - `3` (`OP_VIEW`), `4` (`OP_RECORDS`), `5` (`OP_WANTS`), `6` (`OP_SNAPSHOT`):
//!   empty payload.
//! - `7` (`OP_RESTORE`): UTF-8 snapshot bytes.
//! - `8` (`OP_LAYOUT`): 8-byte `u64` width + 8-byte `u64` height (big-endian).
//! - `9` (`OP_GRAPH_RESULT`): one private participant-zero result event.
//!   Returns its transient view while committing the usual snapshot.
//! - `10` (`OP_STARTUP_PROFILE`): empty request; returns three big-endian
//!   `u32` values for the Plaza ABI, compiler dialect, and state codec.
//! - `11` (`OP_HOST_EXTENSION`): a kind byte and opaque host payload. Kind
//!   `0` negotiates the optional extension protocol; kinds `1` through `3`
//!   carry AutoHints, transclusion, and read-only cartridge metadata.
//!
//! Reply payloads are capped at [`crate::world_session::MAX_FRAME_BYTES`]
//! (1 MiB, excluding the `ok` byte). New native workers answer opcode 10
//! before init; the host refuses a profile mismatch before init, update, or
//! restore. An empty unsupported reply selects an explicit unverified legacy
//! v1 fallback: the host drops that process, respawns it, and uses only its
//! established opcodes. See `examples/roc-world/ABI.md` for the wire values.
//! Extension capabilities are also probed before init. An unsupported probe
//! process is dropped and restarted; no extension call is sent to a worker
//! that advertises only opcodes `1..=9`.
//!
//! Unlike Wasm, the guarantee is the OS sandbox, not an import-free format:
//! native modules are admin-installed and opt-in (`--world-native`).
//! A native module stays downloadable by join-capability holders like any
//! active module: download is not install (install needs an admin token
//! plus a native-enabled server), and guest code cannot invoke a download.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

use crate::program_bundle::{
    PLAZA_ABI_VERSION, PLAZA_COMPILER_DIALECT_VERSION, PLAZA_STATE_CODEC_VERSION,
};
use crate::world::WorldEvent;

pub mod graph_dispatch;
pub mod graph_pages;
pub mod graph_reads;

/// Resource bounds for one native worker.
///
/// The definition lives in `id-core`'s `world_limits` since the Phase 1
/// crate split (#3447); re-exported here at its historical path.
pub use crate::world_limits::NativeLimits;

const OP_INIT: u8 = 1;
const OP_UPDATE: u8 = 2;
const OP_VIEW: u8 = 3;
const OP_RECORDS: u8 = 4;
const OP_WANTS: u8 = 5;
const OP_SNAPSHOT: u8 = 6;
const OP_RESTORE: u8 = 7;
const OP_LAYOUT: u8 = 8;
const OP_GRAPH_RESULT: u8 = 9;
/// Optional, pre-init capability/profile query. Older ABI-v1 workers reply
/// with the ordinary empty unsupported response and are restarted in legacy
/// mode by the host.
const OP_STARTUP_PROFILE: u8 = 10;
/// Optional host-extension protocol. A capability probe uses kind 0; typed
/// host payloads use kinds 1 through 3.
const OP_HOST_EXTENSION: u8 = 11;

/// The first host-to-worker payload kinds supported by the optional native
/// extension protocol. Payload bytes are opaque to this transport layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum NativeHostExtensionKind {
    /// Host-injected AutoHints for a native cartridge.
    AutoHints = 1,
    /// Host-resolved transclusion data for a native cartridge.
    Transclusion = 2,
    /// Read-only cartridge metadata supplied by the host.
    CartridgeMetadata = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NativeHostExtensionCapabilities(u8);

impl NativeHostExtensionCapabilities {
    const NONE: Self = Self(0);

    fn supports(self, kind: NativeHostExtensionKind) -> bool {
        let bit = 1_u8 << (kind as u8 - 1);
        self.0 & bit != 0
    }
}

const HOST_EXTENSION_CAPABILITY_QUERY: u8 = 0;
const HOST_EXTENSION_PROTOCOL_VERSION: u8 = 1;
const HOST_EXTENSION_CAPABILITY_MASK: u8 = 0b0000_0111;

fn encode_host_extension_request(kind: NativeHostExtensionKind, payload: &[u8]) -> Result<Vec<u8>> {
    let frame_len = payload
        .len()
        .checked_add(2)
        .context("native host extension request length overflow")?;
    ensure!(
        frame_len <= crate::world_session::MAX_FRAME_BYTES,
        "native host extension request exceeds the frame limit"
    );
    let mut request = Vec::with_capacity(payload.len() + 1);
    request.push(kind as u8);
    request.extend_from_slice(payload);
    Ok(request)
}

fn verify_host_extension_capabilities(
    reply: WorkerReply,
) -> Result<Option<NativeHostExtensionCapabilities>> {
    if !reply.ok {
        ensure!(
            reply.payload.is_empty(),
            "unsupported native host extension capability reply must be empty"
        );
        return Ok(None);
    }
    ensure!(
        reply.payload.len() == 2,
        "native host extension capability reply must be exactly 2 bytes, got {}",
        reply.payload.len()
    );
    ensure!(
        reply.payload[0] == HOST_EXTENSION_PROTOCOL_VERSION,
        "unsupported native host extension protocol version: expected {}, got {}",
        HOST_EXTENSION_PROTOCOL_VERSION,
        reply.payload[0]
    );
    let capabilities = reply.payload[1];
    ensure!(
        capabilities & !HOST_EXTENSION_CAPABILITY_MASK == 0,
        "native host extension capability reply contains reserved bits"
    );
    Ok(Some(NativeHostExtensionCapabilities(capabilities)))
}

const NATIVE_STARTUP_PROFILE_LEN: usize = 3 * std::mem::size_of::<u32>();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NativeStartupProfile {
    abi_version: u32,
    compiler_dialect_version: u32,
    state_codec_version: u32,
}

impl NativeStartupProfile {
    fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() == NATIVE_STARTUP_PROFILE_LEN,
            "native worker startup profile must be {NATIVE_STARTUP_PROFILE_LEN} bytes, got {}",
            bytes.len()
        );
        let read = |offset| {
            u32::from_be_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        Ok(Self {
            abi_version: read(0),
            compiler_dialect_version: read(4),
            state_codec_version: read(8),
        })
    }

    fn verify(self) -> Result<()> {
        for (name, expected, actual) in [
            ("Plaza ABI", PLAZA_ABI_VERSION, self.abi_version),
            (
                "compiler dialect",
                PLAZA_COMPILER_DIALECT_VERSION,
                self.compiler_dialect_version,
            ),
            (
                "state codec",
                PLAZA_STATE_CODEC_VERSION,
                self.state_codec_version,
            ),
        ] {
            ensure!(
                actual == expected,
                "native worker {name} version mismatch: expected {expected}, got {actual}"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkerReply {
    ok: bool,
    payload: Vec<u8>,
}

/// `None` means the worker explicitly answered the optional profile request
/// with an empty unsupported reply. It is admitted under the documented
/// unverified legacy-v1 policy; malformed or version-mismatched replies fail.
fn verify_startup_profile_reply(reply: WorkerReply) -> Result<Option<NativeStartupProfile>> {
    if !reply.ok {
        ensure!(
            reply.payload.is_empty(),
            "unsupported native worker startup profile reply must be empty"
        );
        return Ok(None);
    }
    let profile = NativeStartupProfile::decode(&reply.payload)?;
    profile.verify()?;
    Ok(Some(profile))
}

/// Whether `bytes` is a native module (a statically linked ELF) rather than
/// a Wasm module.
#[must_use]
pub fn is_native_module(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
}

enum Request {
    /// `op`, payload.
    Call(u8, Vec<u8>),
}

/// One running worker process plus its driver thread.
struct Worker {
    sender: mpsc::Sender<Request>,
    replies: mpsc::Receiver<Result<WorkerReply, String>>,
    child: Child,
    host_extensions: NativeHostExtensionCapabilities,
}

impl Worker {
    /// Spawn and validate a native worker's profile before running `init`.
    fn new(path: &Path, seed: u64, limits: &NativeLimits) -> Result<Self> {
        Self::initialize_with(seed, limits, || Self::spawn(path, limits))
    }

    fn initialize_with(
        seed: u64,
        limits: &NativeLimits,
        mut spawn: impl FnMut() -> Result<Self>,
    ) -> Result<Self> {
        let mut worker = spawn()?;
        let reply = worker.call_raw(OP_STARTUP_PROFILE, Vec::new(), limits)?;
        let profile = verify_startup_profile_reply(reply)?;
        let mut host_extensions = NativeHostExtensionCapabilities::NONE;
        if profile.is_none() {
            // ABI-v1 workers predating opcode 10 terminate after returning
            // their unsupported reply. Restart them and use only opcodes
            // 1..=9; the profile and extension support are unverified.
            drop(worker);
            worker = spawn()?;
        } else {
            // A worker built after startup-profile support but before this
            // extension may still terminate on opcode 11. Probe before init,
            // then restart an unsupported probe process before state exists.
            let reply = worker.call_raw(
                OP_HOST_EXTENSION,
                vec![HOST_EXTENSION_CAPABILITY_QUERY],
                limits,
            )?;
            if let Some(capabilities) = verify_host_extension_capabilities(reply)? {
                host_extensions = capabilities;
            } else {
                drop(worker);
                worker = spawn()?;
            }
        }
        worker.host_extensions = host_extensions;
        worker
            .call(OP_INIT, seed.to_be_bytes().to_vec(), limits)
            .context("worker init failed")?;
        Ok(worker)
    }

    fn spawn(path: &Path, limits: &NativeLimits) -> Result<Self> {
        let mut command = Command::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let _sandbox_root = harden(&mut command, path, limits)?;
        let mut child = command
            .spawn()
            .with_context(|| format!("spawn native world worker {}", path.display()))?;
        let stdin = child.stdin.take().context("worker stdin")?;
        let stdout = child.stdout.take().context("worker stdout")?;
        let (sender, requests) = mpsc::channel::<Request>();
        let (reply_sender, replies) = mpsc::channel::<Result<WorkerReply, String>>();
        std::thread::spawn(move || {
            drive_worker(stdin, stdout, &requests, &reply_sender);
        });
        Ok(Self {
            sender,
            replies,
            child,
            host_extensions: NativeHostExtensionCapabilities::NONE,
        })
    }

    fn call_host_extension(
        &self,
        kind: NativeHostExtensionKind,
        request: Vec<u8>,
        limits: &NativeLimits,
    ) -> Result<Option<Vec<u8>>> {
        if !self.host_extensions.supports(kind) {
            return Ok(None);
        }
        let reply = self.call_raw(OP_HOST_EXTENSION, request, limits)?;
        if !reply.ok {
            ensure!(
                reply.payload.is_empty(),
                "unsupported native host extension reply must be empty"
            );
            return Ok(None);
        }
        Ok(Some(reply.payload))
    }

    fn call(&self, op: u8, payload: Vec<u8>, limits: &NativeLimits) -> Result<Vec<u8>> {
        let reply = self.call_raw(op, payload, limits)?;
        ensure!(reply.ok, "native worker refused opcode {op}");
        Ok(reply.payload)
    }

    fn call_raw(&self, op: u8, payload: Vec<u8>, limits: &NativeLimits) -> Result<WorkerReply> {
        let payload_len = payload.len();
        self.sender
            .send(Request::Call(op, payload))
            .map_err(|_| anyhow::anyhow!("native worker is gone"))?;
        match self
            .replies
            .recv_timeout(limits.call_deadline.max(Duration::from_millis(1)))
        {
            Ok(Ok(bytes)) => {
                ensure!(
                    bytes.payload.len() <= crate::world_session::MAX_FRAME_BYTES,
                    "worker reply exceeds the frame limit"
                );
                Ok(bytes)
            }
            Ok(Err(message)) => bail!("{message}"),
            Err(_) => bail!("native worker did not answer a {payload_len}-byte call in time"),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Owns the child's pipes: one request in, one reply out. A worker that
/// dies or misbehaves reports an error once and then exits.
fn drive_worker(
    mut stdin: ChildStdin,
    mut stdout: ChildStdout,
    requests: &mpsc::Receiver<Request>,
    replies: &mpsc::Sender<Result<WorkerReply, String>>,
) {
    let fail = |message: String| {
        let _ = replies.send(Err(message));
    };
    loop {
        let Ok(Request::Call(op, payload)) = requests.recv() else {
            return;
        };
        let mut frame = Vec::with_capacity(5 + payload.len());
        let total: u32 = 1 + u32::try_from(payload.len()).unwrap_or(u32::MAX);
        frame.extend_from_slice(&total.to_be_bytes());
        frame.push(op);
        frame.extend_from_slice(&payload);
        if frame[4..].len() != payload.len() + 1 || write_all(&mut stdin, &frame).is_err() {
            fail("native worker stopped accepting calls".to_owned());
            return;
        }
        let mut length = [0_u8; 4];
        if read_exact(&mut stdout, &mut length).is_err() {
            fail("native worker exited".to_owned());
            return;
        }
        let total = u32::from_be_bytes(length) as usize;
        if total < 1 {
            fail("native worker sent an invalid reply".to_owned());
            return;
        }
        if total - 1 > crate::world_session::MAX_FRAME_BYTES {
            fail("native worker reply exceeds the frame limit".to_owned());
            return;
        }
        let mut body = vec![0_u8; total];
        if read_exact(&mut stdout, &mut body).is_err() {
            fail("native worker exited mid-reply".to_owned());
            return;
        }
        let ok = body[0];
        if ok > 1 {
            fail("native worker sent an invalid reply status".to_owned());
            return;
        }
        let _ = replies.send(Ok(WorkerReply {
            ok: ok == 1,
            payload: body[1..].to_vec(),
        }));
    }
}

fn read_exact(stdout: &mut ChildStdout, buffer: &mut [u8]) -> Result<()> {
    stdout.read_exact(buffer).context("read from native worker")
}

fn write_all(stdin: &mut ChildStdin, buffer: &[u8]) -> Result<()> {
    stdin.write_all(buffer).context("write to native worker")
}

/// A native world program: the server-side half of the worker protocol,
/// implementing the same [`crate::world::WorldProgram`] trait as a Wasm
/// guest.
pub struct NativeProgram {
    worker: Option<Worker>,
    limits: NativeLimits,
    /// The worker's exit state, reported once and then sticky.
    dead: Option<String>,
}

impl std::fmt::Debug for NativeProgram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeProgram")
            .field("alive", &self.worker.is_some())
            .finish_non_exhaustive()
    }
}

impl NativeProgram {
    /// Spawn the worker for `path` and initialize it with `seed`; with
    /// `snapshot`, the worker restores that state instead of starting fresh.
    ///
    /// # Errors
    ///
    /// Spawn, sandbox installation, init or restore failures.
    pub fn new(
        path: &Path,
        seed: u64,
        limits: NativeLimits,
        snapshot: Option<&str>,
    ) -> Result<Self> {
        #[cfg(not(feature = "sandbox-exec"))]
        {
            let _ = (path, seed, limits, snapshot);
            bail!("world execution is unavailable in this build; enable `sandbox-exec`");
        }
        #[cfg(feature = "sandbox-exec")]
        {
            let worker = Worker::new(path, seed, &limits)?;
            let mut program = Self {
                worker: Some(worker),
                limits,
                dead: None,
            };
            if let Some(snapshot) = snapshot {
                program.call(OP_RESTORE, snapshot.as_bytes().to_vec())?;
            }
            Ok(program)
        }
    }

    /// Send an optional, typed host payload to a worker that negotiated the
    /// extension protocol. `None` means this worker predates or declines the
    /// requested extension; the established ABI-v1 world operations remain
    /// available. Payloads are opaque at this layer and must not carry any
    /// authority to access the filesystem or network.
    ///
    /// # Errors
    ///
    /// The payload exceeds the native frame cap, or the worker violates the
    /// framed reply protocol.
    pub fn call_host_extension(
        &mut self,
        kind: NativeHostExtensionKind,
        payload: &[u8],
    ) -> Result<Option<Vec<u8>>> {
        let request = encode_host_extension_request(kind, payload)?;
        if let Some(dead) = &self.dead {
            bail!("native worker is dead: {dead}");
        }
        let Some(worker) = self.worker.as_ref() else {
            self.dead = Some("worker is gone".to_owned());
            bail!("native worker is gone");
        };
        match worker.call_host_extension(kind, request, &self.limits) {
            Ok(reply) => Ok(reply),
            Err(error) => {
                self.dead = Some(error.to_string());
                self.worker = None;
                Err(error)
            }
        }
    }

    /// Deliver an event as `participant`; host events arrive as 0.
    fn deliver(&mut self, participant: u64, bytes: &[u8]) -> Result<()> {
        let _ = std::str::from_utf8(bytes).context("native input must be UTF-8")?;
        let participant = participant.min(u64::from(u32::MAX)) as u32;
        let mut payload = participant.to_be_bytes().to_vec();
        payload.extend_from_slice(bytes);
        self.call(OP_UPDATE, payload)?;
        Ok(())
    }

    /// One round trip; a sticky failure poisons the program like a Wasm
    /// trap.
    fn call(&mut self, op: u8, payload: Vec<u8>) -> Result<Vec<u8>> {
        if let Some(dead) = &self.dead {
            bail!("native worker is dead: {dead}");
        }
        let Some(worker) = self.worker.as_mut() else {
            self.dead = Some("worker is gone".to_owned());
            bail!("native worker is gone");
        };
        match worker.call(op, payload, &self.limits) {
            Ok(reply) => Ok(reply),
            Err(error) => {
                self.dead = Some(error.to_string());
                self.worker = None;
                Err(error)
            }
        }
    }

    fn text_call(&mut self, op: u8) -> Result<String> {
        let bytes = self.call(op, Vec::new())?;
        String::from_utf8(bytes).context("native worker sent non-UTF-8 text")
    }
}

impl crate::world::WorldProgram for NativeProgram {
    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        match &event.kind {
            crate::world::WorldEventKind::Input(bytes) => {
                self.deliver(event.participant_id, bytes)?;
                Ok(())
            }
            // Entity-addressed input (#3870): the bytes are the program's;
            // the entity scoping is host-side fencing metadata.
            crate::world::WorldEventKind::EntityInput { input, .. } => {
                self.deliver(event.participant_id, input)?;
                Ok(())
            }
            // Host events are JSON text delivered as participant 0.
            crate::world::WorldEventKind::System { event } => {
                self.deliver(0, event.as_bytes())?;
                Ok(())
            }
            // A notification is addressed to the world's users, not
            // to the program that originated it (#1062).
            crate::world::WorldEventKind::Chat(_)
            | crate::world::WorldEventKind::ProgramInstalled { .. }
            | crate::world::WorldEventKind::Notification { .. } => Ok(()),
        }
    }

    fn view(&mut self, _viewer: &crate::world::Participant) -> Result<Option<String>> {
        let bytes = self.call(OP_VIEW, Vec::new())?;
        Ok(Some(
            String::from_utf8(bytes).context("native view must be UTF-8")?,
        ))
    }

    fn layout(
        &mut self,
        _viewer: &crate::world::Participant,
        width: u16,
        height: u16,
    ) -> Result<Option<String>> {
        let mut payload = Vec::with_capacity(16);
        payload.extend_from_slice(&u64::from(width).to_be_bytes());
        payload.extend_from_slice(&u64::from(height).to_be_bytes());
        let bytes = self.call(OP_LAYOUT, payload)?;
        Ok(Some(
            String::from_utf8(bytes).context("native layout must be UTF-8")?,
        ))
    }

    fn records(&mut self) -> Result<Option<String>> {
        Ok(Some(self.text_call(OP_RECORDS)?).filter(|text| !text.is_empty()))
    }

    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(self.text_call(OP_WANTS)?).filter(|text| !text.is_empty()))
    }

    fn snapshot(&mut self) -> Result<Option<String>> {
        Ok(Some(self.text_call(OP_SNAPSHOT)?).filter(|text| !text.is_empty()))
    }
}

/// Opens the worker binary, the only path the sandbox may execute, and
/// installs the hardening hook. The returned descriptor must outlive the
/// spawn: the hook refers to it by number.
#[cfg(target_os = "linux")]
fn harden(command: &mut Command, path: &Path, limits: &NativeLimits) -> Result<OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd};

    // A C string: raw syscalls need NUL-terminated paths, and
    // `as_encoded_bytes` is not NUL-terminated (this exact bug made openat
    // fail with ENOENT on an existing file).
    let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .context("worker path contains a NUL")?;
    // Safety: `c_path` is NUL-terminated and outlives the call.
    #[allow(unsafe_code)]
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat,
            libc::AT_FDCWD,
            c_path.as_ptr(),
            libc::O_PATH | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error()).context("open native worker for sandboxing");
    }
    // Safety: `openat` just returned this descriptor and nothing else owns it.
    #[allow(unsafe_code)]
    let root = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let (memory_bytes, cpu_seconds, worker_fd) =
        (limits.memory_bytes, limits.cpu_seconds, root.as_raw_fd());
    // Safety: `pre_exec` runs between fork and exec; the hook calls only
    // async-signal-safe functions, see `apply_native_sandbox`.
    #[allow(unsafe_code)]
    unsafe {
        command.pre_exec(move || apply_native_sandbox(memory_bytes, cpu_seconds, worker_fd));
    }
    Ok(root)
}

/// Native workers run only where the sandbox exists; elsewhere they are refused.
#[cfg(not(target_os = "linux"))]
fn harden(_command: &mut Command, _path: &Path, _limits: &NativeLimits) -> Result<OwnedFd> {
    bail!("the native tier requires Linux")
}

/// Hardening applied to the worker between fork and exec. Syscall arguments
/// are variadic, so literal widths are spelled out rather than inferred.
#[cfg(target_os = "linux")]
#[allow(trivial_casts, trivial_numeric_casts, clippy::unnecessary_cast)]
fn apply_native_sandbox(
    memory_bytes: u64,
    cpu_seconds: u64,
    worker_fd: i32,
) -> std::io::Result<()> {
    use libc::{PR_SET_DUMPABLE, PR_SET_NO_NEW_PRIVS, rlimit};

    // No gaining privileges via setuid binaries, and no core dumps.
    // Safety: between fork and exec; `prctl` is async-signal-safe.
    #[allow(unsafe_code)]
    unsafe {
        if libc::syscall(libc::SYS_prctl, PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if libc::syscall(libc::SYS_prctl, PR_SET_DUMPABLE, 0, 0, 0, 0) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    // The worker gets no filesystem access at all: Landlock denies every
    // path before the exec, so an allowed `execve` can never load another
    // binary. Kernels without Landlock refuse to spawn a native worker.
    // Safety: between fork and exec; the Landlock calls are
    // async-signal-safe.
    #[allow(unsafe_code)]
    unsafe {
        const LANDLOCK_CREATE_RULESET_VERSION: u64 = 1;
        let abi = libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0 as libc::c_ulong,
            LANDLOCK_CREATE_RULESET_VERSION,
        );
        if abi < 1 {
            return Err(std::io::Error::from_raw_os_error(2001));
        }
        // ABI 1 knows bits 0..=10; ABI 2 adds TRUNCATE; ABI 3 adds IOCTL_DEV.
        let max_bit = if abi >= 3 {
            12
        } else if abi >= 2 {
            11
        } else {
            10
        };
        let handled: u64 = (1u64 << (max_bit + 1)) - 1;
        // struct landlock_ruleset_attr { handled_access_fs, handled_access_net,
        // scoped } — defined locally: libc does not ship Landlock types.
        #[repr(C)]
        struct LandlockRulesetAttr {
            handled_access_fs: u64,
            handled_access_net: u64,
            scoped: u64,
        }
        let ruleset_attr = LandlockRulesetAttr {
            handled_access_fs: handled,
            handled_access_net: 0,
            scoped: 0,
        };
        let ruleset = libc::syscall(
            libc::SYS_landlock_create_ruleset,
            (&raw const ruleset_attr).cast::<libc::c_void>(),
            size_of::<LandlockRulesetAttr>() as libc::c_ulong,
            0 as libc::c_uint,
        );
        if ruleset < 0 {
            return Err(std::io::Error::from_raw_os_error(2002));
        }
        // struct landlock_path_beneath_attr { allowed_access, parent_fd }.
        #[repr(C)]
        struct LandlockPathBeneathAttr {
            allowed_access: u64,
            parent_fd: i32,
        }
        // The kernel refuses `execve` under EXECUTE alone here; READ_FILE is
        // granted with it (the binary is readable to the uid regardless).
        let rule = LandlockPathBeneathAttr {
            allowed_access: 1 | 4, // LANDLOCK_ACCESS_FS_EXECUTE | READ_FILE
            parent_fd: worker_fd,
        };
        if libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset as libc::c_ulong,
            1 as libc::c_uint, // LANDLOCK_RULE_PATH_BENEATH
            (&raw const rule).cast::<libc::c_void>(),
            0 as libc::c_uint,
        ) != 0
        {
            return Err(std::io::Error::from_raw_os_error(2004));
        }
        // No other rules: everything handled is denied, including `.`.
        if libc::syscall(
            libc::SYS_landlock_restrict_self,
            ruleset as libc::c_ulong,
            0 as libc::c_uint,
        ) != 0
        {
            return Err(std::io::Error::from_raw_os_error(2005));
        }
    }
    let cap = |resource: u32, limit: libc::rlim_t| {
        let limits = rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // Safety: between fork and exec; `setrlimit` is async-signal-safe.
        #[allow(unsafe_code)]
        unsafe {
            if libc::setrlimit(resource, &raw const limits) != 0 {
                return Err(std::io::Error::from_raw_os_error(1003 + resource as i32));
            }
        }
        Ok(())
    };
    cap(libc::RLIMIT_AS, memory_bytes)?;
    cap(libc::RLIMIT_CPU, cpu_seconds)?;
    cap(libc::RLIMIT_FSIZE, 8 * 1024 * 1024)?;
    cap(libc::RLIMIT_NPROC, 8)?;
    cap(libc::RLIMIT_CORE, 0)?;

    // The syscall allowlist. seccomp applies only after NO_NEW_PRIVS, and an
    // unlisted syscall kills the process rather than returning an error, so
    // a probe of the sandbox is as fatal as an attack on it.
    // The filter is prebuilt on a stack array: the post-fork hook must not
    // touch the heap (the parent's other threads may hold its locks).
    let (program_len, program) = native_seccomp_filter();
    let filter = libc::sock_fprog {
        // A raw OS error code, not `io::Error::new`: this hook runs between
        // fork and exec, where allocating is not async-signal-safe.
        len: u16::try_from(program_len).map_err(|_| std::io::Error::from_raw_os_error(2006))?,
        filter: program.as_ptr().cast_mut(),
    };
    // Safety: between fork and exec; `prctl(PR_SET_SECCOMP)` with a valid
    // filter is async-signal-safe.
    #[allow(unsafe_code)]
    unsafe {
        let rc = libc::syscall(
            libc::SYS_prctl,
            libc::PR_SET_SECCOMP as libc::c_ulong,
            libc::c_ulong::from(libc::SECCOMP_MODE_FILTER),
            (&raw const filter).cast::<libc::c_void>(),
            0 as libc::c_ulong,
            0 as libc::c_ulong,
        );
        if rc != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod filter {
    /// BPF helper constants (linux/filter.h and linux/seccomp.h).
    pub const BPF_LD: u16 = 0x00;
    pub const BPF_W: u16 = 0x00;
    pub const BPF_ABS: u16 = 0x20;
    pub const BPF_JMP: u16 = 0x05;
    pub const BPF_JEQ: u16 = 0x10;
    pub const BPF_RET: u16 = 0x06;
    pub const BPF_ALU: u16 = 0x04;
    pub const BPF_AND: u16 = 0x50;
    pub const BPF_K: u16 = 0x00;

    pub const AUDIT_ARCH_X86_64: u32 = 0xC000_003E;
    /// `SECCOMP_RET_ALLOW`.
    pub const ALLOW: u32 = 0x7fff_0000;
    /// `SECCOMP_RET_KILL_PROCESS`.
    pub const KILL: u32 = 0x8000_0000;

    /// Syscall numbers on `x86_64`.
    pub mod nr {
        pub const READ: u32 = 0;
        pub const WRITE: u32 = 1;
        pub const CLOSE: u32 = 3;
        pub const FSTAT: u32 = 5;
        pub const LSEEK: u32 = 8;
        pub const MMAP: u32 = 9;
        pub const MPROTECT: u32 = 10;
        pub const MUNMAP: u32 = 11;
        pub const BRK: u32 = 12;
        pub const RT_SIGACTION: u32 = 13;
        pub const RT_SIGPROCMASK: u32 = 14;
        pub const IOCTL: u32 = 16;
        pub const PREAD64: u32 = 17;
        pub const PWRITE64: u32 = 18;
        pub const SCHED_YIELD: u32 = 24;
        pub const MREMAP: u32 = 25;
        pub const MADVISE: u32 = 28;
        pub const DUP: u32 = 32;
        pub const DUP2: u32 = 33;
        pub const NANOSLEEP: u32 = 35;
        pub const GETPID: u32 = 39;
        pub const EXIT: u32 = 60;
        pub const FCNTL: u32 = 72;
        pub const GETRLIMIT: u32 = 97;
        pub const GETRUSAGE: u32 = 98;
        pub const SYSINFO: u32 = 99;
        pub const ARCH_PRCTL: u32 = 158;
        pub const PRCTL: u32 = 157;
        pub const GETTID: u32 = 186;
        pub const FUTEX: u32 = 202;
        pub const SET_TID_ADDRESS: u32 = 218;
        pub const CLOCK_GETTIME: u32 = 228;
        pub const EXIT_GROUP: u32 = 231;
        pub const TGKILL: u32 = 234;
        pub const SET_ROBUST_LIST: u32 = 273;
        pub const SIGALTSTACK: u32 = 131;
        pub const SCHED_GETAFFINITY: u32 = 204;
        pub const GETRANDOM: u32 = 318;
        pub const EXECVE: u32 = 59;
        pub const EXECVEAT: u32 = 322;
        pub const MEMBARRIER: u32 = 324;
        pub const RSEQ: u32 = 386;
    }
}

#[cfg(target_os = "linux")]
/// Fixed-capacity: this runs inside the post-fork hook, where the heap
/// (shared with the parent's other threads) must not be touched.
fn native_seccomp_filter() -> (usize, [libc::sock_filter; 64]) {
    #[allow(clippy::wildcard_imports)]
    use filter::*;

    #[derive(Clone, Copy)]
    struct Ins {
        code: u16,
        jt: u8,
        jf: u8,
        k: u32,
    }

    const LD_ABS_ARCH: Ins = Ins {
        code: BPF_LD | BPF_W | BPF_ABS,
        jt: 0,
        jf: 0,
        k: 4,
    };
    const LD_ABS_NR: Ins = Ins {
        code: BPF_LD | BPF_W | BPF_ABS,
        jt: 0,
        jf: 0,
        k: 0,
    };
    const RET_KILL: Ins = Ins {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: KILL,
    };
    const RET_ALLOW: Ins = Ins {
        code: BPF_RET | BPF_K,
        jt: 0,
        jf: 0,
        k: ALLOW,
    };

    const PLAIN: &[u32] = &[
        nr::READ,
        nr::WRITE,
        nr::CLOSE,
        nr::FSTAT,
        nr::LSEEK,
        nr::MUNMAP,
        nr::BRK,
        nr::RT_SIGACTION,
        nr::RT_SIGPROCMASK,
        nr::IOCTL,
        nr::PREAD64,
        nr::PWRITE64,
        nr::SCHED_YIELD,
        nr::MREMAP,
        nr::MADVISE,
        nr::DUP,
        nr::DUP2,
        nr::NANOSLEEP,
        nr::GETPID,
        nr::EXIT,
        nr::FCNTL,
        nr::GETRLIMIT,
        nr::GETRUSAGE,
        nr::SYSINFO,
        nr::ARCH_PRCTL,
        nr::PRCTL,
        nr::GETTID,
        nr::FUTEX,
        nr::SET_TID_ADDRESS,
        nr::CLOCK_GETTIME,
        nr::EXIT_GROUP,
        nr::TGKILL,
        nr::SET_ROBUST_LIST,
        nr::EXECVE,
        nr::EXECVEAT,
        nr::SIGALTSTACK,
        nr::SCHED_GETAFFINITY,
        nr::GETRANDOM,
        nr::MEMBARRIER,
        nr::RSEQ,
    ];
    // Checked for the executable bit in their protection argument.
    const EXEC_CHECKED: &[u32] = &[nr::MMAP, nr::MPROTECT];

    // Layout: [0] ld arch, [1] jeq arch, [2] ld nr,
    //         [3..3+PLAIN] jeq checks,
    //         [..+EXEC_CHECKED] jeq checks (jump into their blocks),
    //         [ret kill],
    //         [EXEC_CHECKED blocks: ld args2, and PROT_EXEC, jeq0->allow,
    //          ret kill],
    //         [ret allow]
    let plain = PLAIN.len();
    let checked = EXEC_CHECKED.len();
    let ret_kill_index = 3 + plain + checked;
    let ret_allow_index = ret_kill_index + 1 + checked * 4;

    let mut program = [Ins {
        code: 0,
        jt: 0,
        jf: 0,
        k: 0,
    }; 64];
    let mut len = 0usize;
    program[len] = LD_ABS_ARCH;
    len += 1;
    // Wrong architecture: kill.
    program[len] = Ins {
        code: BPF_JMP | BPF_JEQ | BPF_K,
        jt: 0,
        jf: (ret_kill_index - 2) as u8,
        k: AUDIT_ARCH_X86_64,
    };
    len += 1;
    program[len] = LD_ABS_NR;
    len += 1;
    for (index, syscall) in PLAIN.iter().enumerate() {
        program[len] = Ins {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            // From this check, the ALLOW ret is past the remaining checks,
            // the ret-kill, and every checked block.
            jt: ((ret_allow_index - (3 + index)) - 1) as u8,
            jf: 0,
            k: *syscall,
        };
        len += 1;
    }
    for (index, syscall) in EXEC_CHECKED.iter().enumerate() {
        program[len] = Ins {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: ((ret_kill_index + 1 + index * 4) - (3 + plain + index) - 1) as u8,
            jf: 0,
            k: *syscall,
        };
        len += 1;
    }
    program[len] = RET_KILL;
    len += 1;
    for block in 0..EXEC_CHECKED.len() {
        // args[2] is the protection argument of both mmap and mprotect; only
        // non-executable mappings may be made. The block is [ld, and, jeq,
        // ret kill]; its zero-jump must reach the final ALLOW.
        let ld_index = ret_kill_index + 1 + block * 4;
        let jeq_index = ld_index + 2;
        program[len] = Ins {
            code: BPF_LD | BPF_W | BPF_ABS,
            jt: 0,
            jf: 0,
            k: 16 + 16,
        };
        len += 1;
        program[len] = Ins {
            code: BPF_ALU | BPF_AND | BPF_K,
            jt: 0,
            jf: 0,
            k: 0x1000, // PROT_EXEC
        };
        len += 1;
        program[len] = Ins {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: (ret_allow_index - jeq_index - 1) as u8,
            jf: 0,
            k: 0,
        };
        len += 1;
        program[len] = RET_KILL;
        len += 1;
    }
    program[len] = RET_ALLOW;
    len += 1;

    let mut out = [libc::sock_filter {
        code: 0,
        jt: 0,
        jf: 0,
        k: 0,
    }; 64];
    for (out, ins) in out.iter_mut().zip(program.iter()) {
        *out = libc::sock_filter {
            code: ins.code,
            jt: ins.jt,
            jf: ins.jf,
            k: ins.k,
        };
    }
    (len, out)
}

#[cfg(all(test, feature = "sandbox-exec"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world::{WorldEvent, WorldEventKind};
    use proptest::prelude::*;
    use std::path::PathBuf;

    fn counter_path() -> Option<PathBuf> {
        let path = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/counter-native"
        ));
        path.is_file().then_some(path)
    }

    fn input_event(sequence: u64, participant: u64, text: &str) -> WorldEvent {
        WorldEvent {
            sequence,
            participant_id: participant,
            kind: WorldEventKind::Input(text.as_bytes().to_vec()),
        }
    }

    fn encode_startup_profile(profile: NativeStartupProfile) -> Vec<u8> {
        [
            profile.abi_version,
            profile.compiler_dialect_version,
            profile.state_codec_version,
        ]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect()
    }

    proptest! {
        #[test]
        fn startup_profile_codec_round_trips_all_u32_values(
            abi_version in any::<u32>(),
            compiler_dialect_version in any::<u32>(),
            state_codec_version in any::<u32>(),
        ) {
            let profile = NativeStartupProfile {
                abi_version,
                compiler_dialect_version,
                state_codec_version,
            };
            prop_assert_eq!(
                NativeStartupProfile::decode(&encode_startup_profile(profile)).ok(),
                Some(profile),
            );
        }

        #[test]
        fn startup_profile_decoder_accepts_only_the_exact_frame_length(
            bytes in prop::collection::vec(any::<u8>(), 0..64),
        ) {
            prop_assert_eq!(
                NativeStartupProfile::decode(&bytes).is_ok(),
                bytes.len() == NATIVE_STARTUP_PROFILE_LEN,
            );
        }
    }

    #[test]
    fn startup_profile_reply_accepts_the_pinned_versions() {
        let profile = NativeStartupProfile {
            abi_version: PLAZA_ABI_VERSION,
            compiler_dialect_version: PLAZA_COMPILER_DIALECT_VERSION,
            state_codec_version: PLAZA_STATE_CODEC_VERSION,
        };
        assert_eq!(
            verify_startup_profile_reply(WorkerReply {
                ok: true,
                payload: encode_startup_profile(profile),
            })
            .unwrap(),
            Some(profile)
        );
    }

    #[test]
    fn each_startup_profile_mismatch_names_expected_and_actual_versions() {
        let cases = [
            (
                "Plaza ABI",
                NativeStartupProfile {
                    abi_version: PLAZA_ABI_VERSION + 1,
                    compiler_dialect_version: PLAZA_COMPILER_DIALECT_VERSION,
                    state_codec_version: PLAZA_STATE_CODEC_VERSION,
                },
            ),
            (
                "compiler dialect",
                NativeStartupProfile {
                    abi_version: PLAZA_ABI_VERSION,
                    compiler_dialect_version: PLAZA_COMPILER_DIALECT_VERSION + 1,
                    state_codec_version: PLAZA_STATE_CODEC_VERSION,
                },
            ),
            (
                "state codec",
                NativeStartupProfile {
                    abi_version: PLAZA_ABI_VERSION,
                    compiler_dialect_version: PLAZA_COMPILER_DIALECT_VERSION,
                    state_codec_version: PLAZA_STATE_CODEC_VERSION + 1,
                },
            ),
        ];
        for (name, profile) in cases {
            let error = verify_startup_profile_reply(WorkerReply {
                ok: true,
                payload: encode_startup_profile(profile),
            })
            .unwrap_err()
            .to_string();
            assert!(error.contains(name), "{error}");
            assert!(error.contains("expected 1"), "{error}");
            assert!(error.contains("got 2"), "{error}");
        }
    }

    #[test]
    fn empty_unsupported_profile_reply_selects_explicit_legacy_mode() {
        assert_eq!(
            verify_startup_profile_reply(WorkerReply {
                ok: false,
                payload: Vec::new(),
            })
            .unwrap(),
            None
        );
    }

    #[test]
    fn malformed_unsupported_profile_reply_is_not_legacy_mode() {
        let error = verify_startup_profile_reply(WorkerReply {
            ok: false,
            payload: vec![1],
        })
        .unwrap_err()
        .to_string();
        assert!(error.contains("unsupported native worker startup profile reply must be empty"));
    }

    #[test]
    fn the_native_counter_runs_as_a_world_program() {
        let Some(path) = counter_path() else {
            eprintln!("skipping: no native counter built");
            return;
        };
        let mut program = NativeProgram::new(&path, 7, NativeLimits::default(), None).unwrap();
        assert_eq!(
            crate::world::WorldProgram::view(
                &mut program,
                &crate::world::Participant {
                    id: 1,
                    display_name: "ann".to_owned()
                }
            )
            .unwrap()
            .unwrap(),
            "count=0"
        );
        crate::world::WorldProgram::update(&mut program, &input_event(1, 1, "inc")).unwrap();
        assert_eq!(
            crate::world::WorldProgram::view(
                &mut program,
                &crate::world::Participant {
                    id: 1,
                    display_name: "ann".to_owned()
                }
            )
            .unwrap()
            .unwrap(),
            "count=1"
        );
        assert_eq!(
            crate::world::WorldProgram::records(&mut program)
                .unwrap()
                .unwrap(),
            r#"{"count":1}"#
        );
        // Wants (the counter uses none) and a snapshot round trip.
        assert_eq!(
            crate::world::WorldProgram::wants(&mut program)
                .unwrap()
                .unwrap(),
            "{}"
        );
        let snapshot = crate::world::WorldProgram::snapshot(&mut program)
            .unwrap()
            .unwrap();
        assert_eq!(snapshot, "1");
        let mut restored =
            NativeProgram::new(&path, 7, NativeLimits::default(), Some(&snapshot)).unwrap();
        crate::world::WorldProgram::update(&mut restored, &input_event(2, 1, "inc")).unwrap();
        assert_eq!(
            crate::world::WorldProgram::view(
                &mut restored,
                &crate::world::Participant {
                    id: 1,
                    display_name: "ann".to_owned()
                }
            )
            .unwrap()
            .unwrap(),
            "count=2"
        );
    }

    #[test]
    fn actor_call_order_is_safe() {
        let Some(path) = counter_path() else {
            eprintln!("skipping: no native counter built");
            return;
        };
        let mut program = NativeProgram::new(&path, 7, NativeLimits::default(), None).unwrap();
        // The actor's install sequence: records, then wants.
        let _ = crate::world::WorldProgram::records(&mut program).unwrap();
        let _ = crate::world::WorldProgram::wants(&mut program).unwrap();
        // Then the input, the post-update records, and the view.
        crate::world::WorldProgram::update(&mut program, &input_event(1, 1, "inc")).unwrap();
        let _ = crate::world::WorldProgram::records(&mut program).unwrap();
        assert_eq!(
            crate::world::WorldProgram::view(
                &mut program,
                &crate::world::Participant {
                    id: 1,
                    display_name: "ann".to_owned()
                }
            )
            .unwrap()
            .unwrap(),
            "count=1"
        );
    }

    #[test]
    fn a_dead_native_worker_poisons_the_program() {
        let Some(path) = counter_path() else {
            eprintln!("skipping: no native counter built");
            return;
        };
        let mut program = NativeProgram::new(&path, 7, NativeLimits::default(), None).unwrap();
        // The counter ignores unknown input, but a poisoned program (killed
        // worker) refuses everything afterwards. Kill the worker directly.
        program.worker.take();
        let error = crate::world::WorldProgram::update(&mut program, &input_event(1, 1, "inc"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("gone"), "{error}");
    }

    /// A binary that pokes at exactly what the sandbox forbids. Built with
    /// zig when available; the assertions hold only on Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_seccomp_allowlist_kills_escaping_workers() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("outlaw.c");
        std::fs::write(
            &source,
            r#"
#include <fcntl.h>
#include <sys/socket.h>
#include <unistd.h>
int main() {
    int fd = open("/etc/passwd", O_RDONLY);
    (void)fd;
    int s = socket(AF_INET, SOCK_STREAM, 0);
    (void)s;
    return fd >= 0 ? 1 : 0;
}

"#,
        )
        .unwrap();
        let outlaw = dir.path().join("outlaw");
        let status = Command::new(&zig)
            .args([
                "cc",
                "-target",
                "x86_64-linux-musl",
                "-static",
                source.to_str().unwrap(),
                "-o",
                outlaw.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "zig cc failed");

        // The unhardened binary runs; under the sandbox it is killed for
        // touching `open` (SIGSYS, or death of any kind — never success).
        let plain = Command::new(&outlaw).status().unwrap();
        assert!(plain.success() || plain.code() == Some(1));
        let limits = NativeLimits::default();
        let worker = Worker::spawn_for_test(&outlaw, &limits);
        let reply = worker.call_for_test();
        assert!(reply.is_err(), "an outlaw survived the sandbox: {reply:?}");

        // A benign worker still runs under the same filter.
        let Some(path) = counter_path() else {
            eprintln!("skipping: no native counter built");
            return;
        };
        let program = NativeProgram::new(&path, 7, NativeLimits::default(), None).unwrap();
        drop(program);
    }

    #[cfg(target_os = "linux")]
    fn which_zig() -> Option<String> {
        Command::new("zig")
            .arg("version")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|_| "zig".to_owned())
    }

    #[cfg(target_os = "linux")]
    fn build_startup_profile_worker(zig: &str, dir: &Path, profile: Option<[u32; 3]>) -> PathBuf {
        const SOURCE: &str = r#"
#include <stddef.h>
#include <stdint.h>
#include <unistd.h>

#ifndef PROFILE_ABI
#define PROFILE_ABI 1
#endif
#ifndef PROFILE_DIALECT
#define PROFILE_DIALECT 1
#endif
#ifndef PROFILE_CODEC
#define PROFILE_CODEC 1
#endif

static uint8_t request[1024 * 1024];

static int read_exact(uint8_t *buffer, size_t length) {
    size_t offset = 0;
    while (offset < length) {
        ssize_t count = read(0, buffer + offset, length - offset);
        if (count <= 0) return 0;
        offset += (size_t)count;
    }
    return 1;
}

static int write_all(const uint8_t *buffer, size_t length) {
    size_t offset = 0;
    while (offset < length) {
        ssize_t count = write(1, buffer + offset, length - offset);
        if (count <= 0) return 0;
        offset += (size_t)count;
    }
    return 1;
}

static int reply(uint8_t ok, const uint8_t *payload, uint32_t payload_len) {
    uint32_t total = payload_len + 1;
    uint8_t frame[4] = {
        (uint8_t)(total >> 24), (uint8_t)(total >> 16),
        (uint8_t)(total >> 8), (uint8_t)total
    };
    if (!write_all(frame, sizeof(frame)) || !write_all(&ok, 1)) return 0;
    return payload_len == 0 || write_all(payload, payload_len);
}

static void write_u32_be(uint8_t *target, uint32_t value) {
    target[0] = (uint8_t)(value >> 24);
    target[1] = (uint8_t)(value >> 16);
    target[2] = (uint8_t)(value >> 8);
    target[3] = (uint8_t)value;
}

int main(void) {
    uint8_t length_bytes[4];
    for (;;) {
        if (!read_exact(length_bytes, sizeof(length_bytes))) return 0;
        uint32_t length = ((uint32_t)length_bytes[0] << 24) |
                          ((uint32_t)length_bytes[1] << 16) |
                          ((uint32_t)length_bytes[2] << 8) | length_bytes[3];
        if (length == 0 || length > sizeof(request)) return 2;
        if (!read_exact(request, length)) return 2;
        uint8_t op = request[0];
        if (op == 10) {
#ifdef LEGACY_WORKER
            (void)reply(0, NULL, 0);
            return 1;
#else
            if (length != 1) {
                if (!reply(0, NULL, 0)) return 2;
                continue;
            }
            uint8_t profile[12];
            write_u32_be(profile, PROFILE_ABI);
            write_u32_be(profile + 4, PROFILE_DIALECT);
            write_u32_be(profile + 8, PROFILE_CODEC);
            if (!reply(1, profile, sizeof(profile))) return 2;
            continue;
#endif
        }
        if (op == 1) {
            if (!reply(1, NULL, 0)) return 2;
            continue;
        }
        if (op == 6) {
#ifdef LEGACY_WORKER
            static const uint8_t snapshot[] = "legacy";
#else
            static const uint8_t snapshot[] = "verified";
#endif
            if (!reply(1, snapshot, sizeof(snapshot) - 1)) return 2;
            continue;
        }
        if (!reply(0, NULL, 0)) return 2;
    }
}
"#;
        let source = dir.join("startup_profile_worker.c");
        let worker = dir.join("startup_profile_worker");
        std::fs::write(&source, SOURCE).unwrap();
        let mut command = Command::new(zig);
        command.args(["cc", "-target", "x86_64-linux-musl", "-static"]);
        if let Some([abi, dialect, codec]) = profile {
            command.args([
                format!("-DPROFILE_ABI={abi}"),
                format!("-DPROFILE_DIALECT={dialect}"),
                format!("-DPROFILE_CODEC={codec}"),
            ]);
        } else {
            command.arg("-DLEGACY_WORKER=1");
        }
        let status = command.arg(source).arg("-o").arg(&worker).status().unwrap();
        assert!(
            status.success(),
            "zig cc failed to build startup-profile worker"
        );
        worker
    }

    #[cfg(target_os = "linux")]
    fn build_host_extension_worker(zig: &str, dir: &Path, extension_mode: u8) -> PathBuf {
        const SOURCE: &str = r#"
#include <stddef.h>
#include <stdint.h>
#include <unistd.h>

#ifndef EXTENSION_MODE
#define EXTENSION_MODE 1
#endif

static uint8_t request[1024 * 1024];

static int read_exact(uint8_t *buffer, size_t length) {
    size_t offset = 0;
    while (offset < length) {
        ssize_t count = read(0, buffer + offset, length - offset);
        if (count <= 0) return 0;
        offset += (size_t)count;
    }
    return 1;
}

static int write_all(const uint8_t *buffer, size_t length) {
    size_t offset = 0;
    while (offset < length) {
        ssize_t count = write(1, buffer + offset, length - offset);
        if (count <= 0) return 0;
        offset += (size_t)count;
    }
    return 1;
}

static int reply(uint8_t ok, const uint8_t *payload, uint32_t payload_len) {
    uint32_t total = payload_len + 1;
    uint8_t frame[4] = {
        (uint8_t)(total >> 24), (uint8_t)(total >> 16),
        (uint8_t)(total >> 8), (uint8_t)total
    };
    if (!write_all(frame, sizeof(frame)) || !write_all(&ok, 1)) return 0;
    return payload_len == 0 || write_all(payload, payload_len);
}

static void write_u32_be(uint8_t *target, uint32_t value) {
    target[0] = (uint8_t)(value >> 24);
    target[1] = (uint8_t)(value >> 16);
    target[2] = (uint8_t)(value >> 8);
    target[3] = (uint8_t)value;
}

int main(void) {
    uint8_t length_bytes[4];
    for (;;) {
        if (!read_exact(length_bytes, sizeof(length_bytes))) return 0;
        uint32_t length = ((uint32_t)length_bytes[0] << 24) |
                          ((uint32_t)length_bytes[1] << 16) |
                          ((uint32_t)length_bytes[2] << 8) | length_bytes[3];
        if (length == 0 || length > sizeof(request)) return 2;
        if (!read_exact(request, length)) return 2;
        uint8_t op = request[0];
        if (op == 10) {
            if (length != 1) {
                if (!reply(0, NULL, 0)) return 2;
                continue;
            }
            uint8_t profile[12];
            write_u32_be(profile, 1);
            write_u32_be(profile + 4, 1);
            write_u32_be(profile + 8, 1);
            if (!reply(1, profile, sizeof(profile))) return 2;
            continue;
        }
        if (op == 11) {
            if (length < 2) {
                if (!reply(0, NULL, 0)) return 2;
                continue;
            }
            uint8_t kind = request[1];
            if (kind == 0 && length == 2) {
#if EXTENSION_MODE == 0
                (void)reply(0, NULL, 0);
                return 1;
#elif EXTENSION_MODE == 2
                static const uint8_t malformed[] = {1};
                if (!reply(1, malformed, sizeof(malformed))) return 2;
                continue;
#else
                static const uint8_t capabilities[] = {1, 7};
                if (!reply(1, capabilities, sizeof(capabilities))) return 2;
                continue;
#endif
            }
            if (kind >= 1 && kind <= 3) {
#if EXTENSION_MODE == 0
                (void)reply(0, NULL, 0);
                return 1;
#elif EXTENSION_MODE == 3
                static const uint8_t oversize[1024 * 1024 + 1] = {0};
                if (!reply(1, oversize, sizeof(oversize))) return 2;
                continue;
#else
                if (!reply(1, request + 2, length - 2)) return 2;
                continue;
#endif
            }
            if (!reply(0, NULL, 0)) return 2;
            continue;
        }
        if (op == 1) {
            if (!reply(1, NULL, 0)) return 2;
            continue;
        }
        if (op == 6) {
            static const uint8_t snapshot[] = "extension-worker";
            if (!reply(1, snapshot, sizeof(snapshot) - 1)) return 2;
            continue;
        }
        if (!reply(0, NULL, 0)) return 2;
    }
}
"#;
        let source = dir.join("host_extension_worker.c");
        let worker = dir.join("host_extension_worker");
        std::fs::write(&source, SOURCE).unwrap();
        let status = Command::new(zig)
            .args(["cc", "-target", "x86_64-linux-musl", "-static"])
            .arg(format!("-DEXTENSION_MODE={extension_mode}"))
            .arg(source)
            .arg("-o")
            .arg(&worker)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "zig cc failed to build host-extension worker"
        );
        worker
    }

    #[cfg(target_os = "linux")]
    fn new_unhardened_test_program(path: &Path) -> Result<NativeProgram> {
        let limits = NativeLimits::default();
        let worker =
            Worker::initialize_with(7, &limits, || Worker::spawn_unhardened_for_test(path))?;
        Ok(NativeProgram {
            worker: Some(worker),
            limits,
            dead: None,
        })
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_startup_profile_handshake_succeeds_before_init() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let worker = build_startup_profile_worker(&zig, dir.path(), Some([1, 1, 1]));
        let mut program = new_unhardened_test_program(&worker).unwrap();
        assert_eq!(
            crate::world::WorldProgram::snapshot(&mut program)
                .unwrap()
                .unwrap(),
            "verified"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_startup_profile_refuses_each_mismatched_version_before_init() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let cases = [
            ([2, 1, 1], "Plaza ABI"),
            ([1, 2, 1], "compiler dialect"),
            ([1, 1, 2], "state codec"),
        ];
        for (versions, field) in cases {
            let dir = tempfile::tempdir().unwrap();
            let worker = build_startup_profile_worker(&zig, dir.path(), Some(versions));
            let error = new_unhardened_test_program(&worker)
                .unwrap_err()
                .to_string();
            assert!(error.contains(field), "{error}");
            assert!(error.contains("expected 1"), "{error}");
            assert!(error.contains("got 2"), "{error}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_native_worker_is_restarted_after_empty_unsupported_profile_reply() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let worker = build_startup_profile_worker(&zig, dir.path(), None);
        let mut program = new_unhardened_test_program(&worker).unwrap();
        assert_eq!(
            program
                .call_host_extension(NativeHostExtensionKind::AutoHints, br#"{"hints":[]}"#,)
                .unwrap(),
            None
        );
        assert_eq!(
            crate::world::WorldProgram::snapshot(&mut program)
                .unwrap()
                .unwrap(),
            "legacy"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_host_extension_round_trips_only_the_declared_payload_kinds() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let worker = build_host_extension_worker(&zig, dir.path(), 1);
        let mut program = new_unhardened_test_program(&worker).unwrap();
        let cases = [
            (
                NativeHostExtensionKind::AutoHints,
                br#"{"hints":["prefer-compact"]}"#.as_slice(),
            ),
            (
                NativeHostExtensionKind::Transclusion,
                br#"{"target":"note:abc","access":"read-only"}"#.as_slice(),
            ),
            (
                NativeHostExtensionKind::CartridgeMetadata,
                br#"{"key":"title","value":"Counter"}"#.as_slice(),
            ),
        ];
        for (kind, payload) in cases {
            assert_eq!(
                program.call_host_extension(kind, payload).unwrap(),
                Some(payload.to_vec())
            );
        }
        assert_eq!(
            crate::world::WorldProgram::snapshot(&mut program)
                .unwrap()
                .as_deref(),
            Some("extension-worker")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn profile_v1_worker_without_extension_support_keeps_abi_v1_usable() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let worker = build_host_extension_worker(&zig, dir.path(), 0);
        let mut program = new_unhardened_test_program(&worker).unwrap();
        assert_eq!(
            program
                .call_host_extension(NativeHostExtensionKind::AutoHints, br#"{"hints":[]}"#,)
                .unwrap(),
            None
        );
        assert_eq!(
            crate::world::WorldProgram::snapshot(&mut program)
                .unwrap()
                .as_deref(),
            Some("extension-worker")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn malformed_capabilities_and_oversize_extension_frames_are_rejected() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };

        let malformed_dir = tempfile::tempdir().unwrap();
        let malformed_worker = build_host_extension_worker(&zig, malformed_dir.path(), 2);
        let error = match new_unhardened_test_program(&malformed_worker) {
            Ok(_) => panic!("malformed extension capability reply was accepted"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("native host extension capability reply"),
            "{error}"
        );

        let request_dir = tempfile::tempdir().unwrap();
        let request_worker = build_host_extension_worker(&zig, request_dir.path(), 1);
        let mut program = new_unhardened_test_program(&request_worker).unwrap();
        let oversize = vec![b'x'; crate::world_session::MAX_FRAME_BYTES];
        let error = program
            .call_host_extension(NativeHostExtensionKind::AutoHints, &oversize)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("native host extension request exceeds the frame limit"),
            "{error}"
        );
        assert_eq!(
            crate::world::WorldProgram::snapshot(&mut program)
                .unwrap()
                .as_deref(),
            Some("extension-worker")
        );

        let reply_dir = tempfile::tempdir().unwrap();
        let reply_worker = build_host_extension_worker(&zig, reply_dir.path(), 3);
        let mut program = new_unhardened_test_program(&reply_worker).unwrap();
        let error = program
            .call_host_extension(NativeHostExtensionKind::AutoHints, br#"{"hints":[]}"#)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("worker reply exceeds the frame limit"),
            "{error}"
        );
        let error = crate::world::WorldProgram::snapshot(&mut program)
            .unwrap_err()
            .to_string();
        assert!(error.contains("native worker is dead"), "{error}");
    }

    #[cfg(target_os = "linux")]
    impl Worker {
        fn spawn_for_test(path: &Path, limits: &NativeLimits) -> Self {
            let mut command = Command::new(path);
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let _sandbox_root = harden(&mut command, path, limits).unwrap();
            let mut child = command.spawn().unwrap();
            let stdin = child.stdin.take().unwrap();
            let stdout = child.stdout.take().unwrap();
            let (sender, requests) = mpsc::channel::<Request>();
            let (reply_sender, replies) = mpsc::channel::<Result<WorkerReply, String>>();
            std::thread::spawn(move || {
                drive_worker(stdin, stdout, &requests, &reply_sender);
            });
            Self {
                sender,
                replies,
                child,
                host_extensions: NativeHostExtensionCapabilities::NONE,
            }
        }

        fn spawn_unhardened_for_test(path: &Path) -> Result<Self> {
            let mut child = Command::new(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .with_context(|| format!("spawn test worker {}", path.display()))?;
            let stdin = child.stdin.take().context("test worker stdin")?;
            let stdout = child.stdout.take().context("test worker stdout")?;
            let (sender, requests) = mpsc::channel::<Request>();
            let (reply_sender, replies) = mpsc::channel::<Result<WorkerReply, String>>();
            std::thread::spawn(move || {
                drive_worker(stdin, stdout, &requests, &reply_sender);
            });
            Ok(Self {
                sender,
                replies,
                child,
                host_extensions: NativeHostExtensionCapabilities::NONE,
            })
        }

        fn call_for_test(&self) -> Result<Vec<u8>, String> {
            self.sender
                .send(Request::Call(2, Vec::new()))
                .map_err(|_| "worker gone".to_owned())?;
            let reply = self
                .replies
                .recv_timeout(Duration::from_secs(2))
                .map_err(|error| format!("timeout: {error}"))??;
            if reply.ok {
                Ok(reply.payload)
            } else {
                Err("native worker refused the test call".to_owned())
            }
        }
    }

    /// Spawns `path` for `OP_LAYOUT` wire-protocol tests: uses the full hardened
    /// `NativeProgram::new` when the host kernel supports Landlock, and falls
    /// back in unit tests to unhardened pipes over the exact same `drive_worker`
    /// loop when the test kernel lacks Landlock (leaving production `harden()`
    /// completely unchanged and fail-closed).
    #[cfg(target_os = "linux")]
    fn spawn_program_for_layout_test(
        path: &Path,
        seed: u64,
        limits: NativeLimits,
    ) -> Result<NativeProgram> {
        // SAFETY: querying the Landlock ABI version with a null attr pointer
        // and size 0 performs no memory access and cannot fail unsafely.
        #[allow(unsafe_code)]
        let has_landlock = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<libc::c_void>(),
                0_usize,
                1_u64,
            ) >= 1
        };
        if has_landlock {
            return NativeProgram::new(path, seed, limits, None);
        }
        let worker =
            Worker::initialize_with(seed, &limits, || Worker::spawn_unhardened_for_test(path))?;
        Ok(NativeProgram {
            worker: Some(worker),
            limits,
            dead: None,
        })
    }

    /// Drives `WorldProgram::layout` across the real `NativeProgram` +
    /// `drive_worker` pipe protocol against a minimal static worker verifying
    /// `OP_LAYOUT = 8` and its 16-byte big-endian `(width: u64, height: u64)` framing.
    #[cfg(target_os = "linux")]
    #[test]
    fn native_layout_sends_op_layout_with_be_dimensions() {
        let Some(zig) = which_zig() else {
            eprintln!("skipping: no zig toolchain");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("layout_probe.c");
        std::fs::write(
            &source,
            r#"
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

static int read_exact(unsigned char *buf, size_t n) {
    size_t done = 0;
    while (done < n) {
        ssize_t r = read(0, buf + done, n - done);
        if (r <= 0) return 0;
        done += (size_t)r;
    }
    return 1;
}

static int write_all(const unsigned char *buf, size_t n) {
    size_t done = 0;
    while (done < n) {
        ssize_t w = write(1, buf + done, n - done);
        if (w <= 0) return 0;
        done += (size_t)w;
    }
    return 1;
}

static uint64_t read_be64(const unsigned char *p) {
    uint64_t v = 0;
    for (int i = 0; i < 8; i++) v = (v << 8) | p[i];
    return v;
}

static int send_reply(unsigned char ok, const unsigned char *data, size_t len) {
    unsigned char hdr[5];
    uint32_t total = (uint32_t)(1 + len);
    hdr[0] = (unsigned char)((total >> 24) & 0xFF);
    hdr[1] = (unsigned char)((total >> 16) & 0xFF);
    hdr[2] = (unsigned char)((total >> 8) & 0xFF);
    hdr[3] = (unsigned char)(total & 0xFF);
    hdr[4] = ok;
    if (!write_all(hdr, 5)) return 0;
    return len == 0 ? 1 : write_all(data, len);
}

int main(void) {
    unsigned char len_buf[4];
    unsigned char body[256];
    while (read_exact(len_buf, 4)) {
        uint32_t total = ((uint32_t)len_buf[0] << 24) | ((uint32_t)len_buf[1] << 16)
                       | ((uint32_t)len_buf[2] << 8)  | (uint32_t)len_buf[3];
        if (total == 0 || total > sizeof(body)) {
            (void)send_reply(0, NULL, 0);
            return 1;
        }
        if (!read_exact(body, total)) return 0;
        unsigned char op = body[0];
        size_t payload_len = total - 1;
        if (op == 1 && payload_len == 8) {
            if (!send_reply(1, NULL, 0)) return 1;
        } else if (op == 8 && payload_len == 16) {
            uint64_t w = read_be64(body + 1);
            uint64_t h = read_be64(body + 9);
            char out[64];
            int n = snprintf(out, sizeof(out), "layout=%llux%llu",
                             (unsigned long long)w, (unsigned long long)h);
            if (n < 0 || !send_reply(1, (const unsigned char *)out, (size_t)n)) return 1;
        } else {
            (void)send_reply(0, NULL, 0);
            return 1;
        }
    }
    return 0;
}
"#,
        )
        .unwrap();
        let bin = dir.path().join("layout_probe");
        let status = Command::new(&zig)
            .args([
                "cc",
                "-target",
                "x86_64-linux-musl",
                "-static",
                source.to_str().unwrap(),
                "-o",
                bin.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "zig cc failed to build layout_probe");

        let mut program = spawn_program_for_layout_test(&bin, 42, NativeLimits::default()).unwrap();
        let viewer = crate::world::Participant {
            id: 1,
            display_name: "ann".to_owned(),
        };
        assert_eq!(
            crate::world::WorldProgram::layout(&mut program, &viewer, 40, 10)
                .unwrap()
                .unwrap(),
            "layout=40x10"
        );
        assert_eq!(
            crate::world::WorldProgram::layout(&mut program, &viewer, 20, 5)
                .unwrap()
                .unwrap(),
            "layout=20x5"
        );
    }

    /// End-to-end check when `roc` and `examples/roc-world/targets/x64musl/libhost.a`
    /// are available: compiles `examples/roc-counter/main.roc` natively and verifies
    /// `OP_LAYOUT` reflows between width 40 (`"width":30`) and width 20 (`"width":20`).
    #[cfg(target_os = "linux")]
    #[test]
    fn roc_counter_native_worker_reflows_on_op_layout() {
        let host_lib = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-world/targets/x64musl/libhost.a"
        ));
        let counter_src = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/main.roc"
        ));
        let has_roc = Command::new("roc")
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success());
        if !host_lib.is_file() || !counter_src.is_file() || !has_roc {
            eprintln!("skipping: roc or targets/x64musl/libhost.a not staged");
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("counter-layout-native");
        let output_arg = format!("--output={}", bin.display());
        let status = Command::new("roc")
            .args([
                "build",
                counter_src.to_str().unwrap(),
                "--target=x64musl",
                &output_arg,
            ])
            .status()
            .unwrap();
        assert!(status.success(), "roc build --target=x64musl failed");

        let mut program = spawn_program_for_layout_test(&bin, 7, NativeLimits::default()).unwrap();
        let viewer = crate::world::Participant {
            id: 1,
            display_name: "ann".to_owned(),
        };
        let wide = crate::world::WorldProgram::layout(&mut program, &viewer, 40, 10)
            .unwrap()
            .unwrap();
        let narrow = crate::world::WorldProgram::layout(&mut program, &viewer, 20, 10)
            .unwrap()
            .unwrap();
        assert!(wide.contains(r#""width":30"#), "wide layout: {wide}");
        assert!(narrow.contains(r#""width":20"#), "narrow layout: {narrow}");
        assert!(wide.contains("count=0"), "wide layout count: {wide}");

        // Also verify OP_VIEW works after the native_worker.zig 1-arg fix.
        let default_screen = crate::world::WorldProgram::view(&mut program, &viewer)
            .unwrap()
            .unwrap();
        assert!(
            default_screen.contains(r#""width":20"#),
            "view: {default_screen}"
        );
    }
}

#[cfg(all(test, feature = "world-state", not(feature = "sandbox-exec")))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod state_only_tests {
    use super::*;

    #[test]
    fn native_program_constructor_reports_execution_unavailable_before_spawn() {
        let error = NativeProgram::new(
            Path::new("missing-native-worker"),
            7,
            NativeLimits::default(),
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("world execution is unavailable"));
    }
}
