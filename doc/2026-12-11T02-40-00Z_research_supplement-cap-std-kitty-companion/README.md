# Capability-Safe Filesystem Confinement & 120fps Kitty Companion Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md` — §4.2 (Isolated File-Access Platform Scopes: Plan 9 + `openat2` / `cap-std`) and §6.2 (120fps Kitty Graphics Terminal + Companion Platform Server, `IDEA-0448`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced operational details and concrete ID design annotations (`D1`–`D3`).

## 1. Kernel & Runtime Path Confinement (`openat2`, `cap-std`, Capsicum, WASI)

Track D §4.2 specifies three isolated storage scopes (`per-world-user`, `per-world`, `per-user`) backed by pre-opened directory file descriptors and `cap-std::fs::Dir` rather than ambient string paths. Primary kernel and runtime documentation sharpens the exact invariants and portability boundaries ID must preserve:

### 1.1 Linux `openat2(2)` Resolution Flags

Per the Linux [`openat2(2)` manual page](https://man7.org/linux/man-pages/man2/openat2.2.html), `openat2` extends `openat(2)` with a `struct open_how` carrying `resolve` flags enforced atomically inside kernel VFS path lookup:

- **`RESOLVE_BENEATH`**: Rejects any path component that would escape the starting `dirfd` subtree (including absolute paths and `..` traversals above `dirfd`) with `EXDEV`.
- **`RESOLVE_NO_SYMLINKS`**: Disallows symlink traversal anywhere in the resolution path (returning `ELOOP`), eliminating symlink-swap TOCTOU races without requiring userspace `O_NOFOLLOW` loops on every intermediate component.
- **`RESOLVE_NO_MAGICLINKS`**: Blocks `/proc/self/fd/*`-style magic links that otherwise bypass `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS`.
- **`RESOLVE_NO_XDEV`**: Prevents crossing mount-point boundaries during lookup, blocking bind-mount escapes inside a scoped data root.

### 1.2 Cross-Platform `cap-std`, Capsicum, and WASI Alignment

- **`cap-std`** ([`bytecodealliance/cap-std`](https://github.com/bytecodealliance/cap-std)) provides capability-oriented Rust `Dir` handles that delegate to `openat2` on Linux and emulate component-wise `O_NOFOLLOW` / `openat` traversal on macOS and Windows where `openat2` does not exist. Because non-Linux fallbacks cannot rely on a single kernel syscall for `RESOLVE_NO_XDEV`, ID's host shim must still enforce its syntactic path validator and forbid symlink/hardlink/mount creation inside `<data_root>/fs/`.
- **FreeBSD Capsicum** ([`capsicum(4)`](https://man.freebsd.org/cgi/man.cgi?query=capsicum&sektion=4)) demonstrates the strongest process-wide boundary: once a worker enters capability mode (`cap_enter(2)`), global namespaces (path-based `open`, `connect`, etc.) are permanently disabled for that process and all file descriptors can be attenuated via `cap_rights_limit(2)`. For ID's Zone 2 companion process (`id-companion-srv`), combining `cap-std` directory handles with OS sandboxing (Landlock/seccomp on Linux, Capsicum on FreeBSD) prevents even native DLLs or GPU shaders from escaping `<data_root>`.
- **WASI** ([`wasi.dev`](https://wasi.dev/)) models filesystem access exclusively via pre-opened directory descriptors passed into the Wasm instance rather than ambient roots—matching Track D's `per-world-user`, `per-world`, and `per-user` scope table directly.

## 2. Kitty Graphics Protocol, POSIX SHM Lifecycle & Synchronized Output

Track D §6.2 lays out a two-process split (`id-tui-shell --kitty-client` in Zone 3 and `id-companion-srv` in Zone 2) targeting 120 fps (`8.33 ms` frame budget) over POSIX shared memory (`t=s`) plus Synchronized Output Mode (`CSI ? 2026 h/l`).

### 2.1 Kitty Shared Memory (`t=s`) Unlink Semantics

Per the official [Kitty Terminal Graphics Protocol specification](https://sw.kovidgoyal.net/kitty/graphics-protocol/), transmitting pixel data via POSIX shared memory (`t=s`) requires the terminal emulator to read the named SHM object and then **unlink and close** it on POSIX (and close it on Windows). Two operational traps follow directly from this contract:

1. **No static SHM reuse**: Reusing a fixed SHM name across frames fails immediately on frame 2 with `ENOENT` after Kitty unlinks frame 1. The client must allocate monotonic per-frame SHM names (e.g., `/id-kty-<sid>-<seq>`) backed by bounded ring-buffer capacity.
2. **Orphan SHM leaks on stall or disconnect**: If the terminal emulator disconnects, suspends (`SIGSTOP`), or runs behind a multiplexer that drops APC sequences, unconsumed SHM segments linger in `/dev/shm` until explicitly reaped.

### 2.2 Synchronized Output (`?2026`) & Fallback Discipline

Per the [Synchronized Output terminal specification (`DECSET ?2026`)](https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036), terminals that advertise mode `2026` buffer updates between `CSI ? 2026 h` and `CSI ? 2026 l` and flush them atomically on a single frame boundary, with an internal safety timeout if the closing sequence is missed. Pairing `?2026` with Kitty dirty-rect frame updates (`a=f`) and quiet mode (`q=2`) prevents half-drawn HUD overlays over pixel frames without adding round-trip latency.

## 3. Concrete ID Design Annotations (`D1`–`D3`)

- **D1 — Enforce `openat2` + syntactic pre-check + quota ledger atomically in `pf.FsScoped`**: Even when `cap-std` handles path resolution, non-Linux hosts lack kernel `RESOLVE_NO_XDEV`. Keep the syntactic relative-path filter, omit `symlink`/`hardlink`/`mknod` from the host ABI, and pair every `Dir` handle with an explicit per-scope byte/inode quota ledger (`per-world-user`, `per-world`, `per-user`) before committing atomic temp-file renames.
- **D2 — Bound in-flight Kitty `t=s` SHM segments with backpressure + 2-second orphan reaper**: Cap outstanding unacknowledged `t=s` SHM segments per session (e.g., max 4 in-flight frames) so a stalled terminal cannot exhaust `/dev/shm`. When the cap is reached, drop intermediate video frames (frame-skipping rather than queuing stale latency) and unlink any SHM segment older than 2 seconds on exit or stall.
- **D3 — Keep Zone 3 (`id-tui-shell`) strictly allowlisted against companion escape injection**: Because Zone 2 (`id-companion-srv`) hosts heavy native engines (Bevy, approved DLLs, wgpu), Zone 3 must never forward raw terminal escape bytes from Zone 2. Zone 3 should construct Kitty APC (`t=s`/`a=f`/`a=p`) and `CSI ? 2026 h/l` sequences itself from typed frame/HUD messages, rejecting `t=f` (arbitrary file-path read) and unsafe OSC sequences unconditionally.

## 4. Verified Primary Sources

- Linux `openat2(2)` Manual Page: <https://man7.org/linux/man-pages/man2/openat2.2.html>
- Bytecode Alliance `cap-std`: <https://github.com/bytecodealliance/cap-std>
- FreeBSD `capsicum(4)` Manual Page: <https://man.freebsd.org/cgi/man.cgi?query=capsicum&sektion=4>
- WebAssembly System Interface (WASI): <https://wasi.dev/>
- Kitty Terminal Graphics Protocol: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
- Synchronized Output Terminal Extension (`CSI ? 2026 h/l`): <https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036>
