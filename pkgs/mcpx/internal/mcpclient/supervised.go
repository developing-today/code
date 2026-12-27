package mcpclient

import (
	"bufio"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
	"github.com/developing-today/code/pkgs/mcpx/internal/homeutil"
	"github.com/developing-today/code/pkgs/mcpx/internal/progspec"
)

// Supervised stdio transport — Phase 1 of the mcpx supervisor design
// (#1384, issue #1385). A per-server supervisor process owns a stdio
// child's pipes for the child's whole life; daemons attach to it over a
// unix socket, one at a time, and detach without signalling the child.
// Everything here is additive: the direct NewStdio path is untouched and
// the supervised path is selected by the server's resolved config —
// for file-loaded configs supervised is the stdio default (#9963),
// with "supervised": false the one opt-out.

// SupervisorProtocolVersion is the attach-handshake version. A mismatch
// is refused with an explicit error; there is no silent fallback.
const SupervisorProtocolVersion = 2

// SupervisorOwnerEnv names the environment variable that arms the
// supervisor owner watch: its value is the PID of the process a
// supervisor belongs to. When that process dies, the supervisor
// terminates its child and exits instead of leaking (#10774).
// Production daemons never set it — surviving the daemon is the
// supervisor's defining property — but test suites arm it (via
// EnableSupervisorOwnerWatch) because a test binary that is killed
// (timeout, OOM) cannot close its pools, and every supervisor it
// spawned then leaked for the child's whole lifetime: the
// 2026-11-16 pool.test runaway accumulated ~6,100 supervisor
// processes and OOM-killed the host's OpenCode server three times.
const SupervisorOwnerEnv = "MCPX_SUPERVISOR_OWNER_PID"

// EnableSupervisorOwnerWatch arms the owner watch for every
// supervisor this process spawns from now on, naming this process
// as the owner. It is a no-op when the watch is already armed: an
// inherited owner outranks this process (a daemon a test suite
// started still belongs to the suite).
func EnableSupervisorOwnerWatch() {
	if os.Getenv(SupervisorOwnerEnv) == "" {
		_ = os.Setenv(SupervisorOwnerEnv, strconv.Itoa(os.Getpid()))
	}
}

// supervisorOwnerPID reads the armed owner PID, if any.
func supervisorOwnerPID() int {
	pid, err := strconv.Atoi(os.Getenv(SupervisorOwnerEnv))
	if err != nil || pid <= 0 {
		return 0
	}
	return pid
}

// ownerWatchPoll bounds how long a leaked supervisor outlives its
// owner. It is a variable so tests can shorten it.
var ownerWatchPoll = 2 * time.Second

// DefaultUnattachedBuffer bounds the child output a supervisor retains
// while no daemon is attached (1 MiB, tail-keep; see tailBuffer).
const DefaultUnattachedBuffer = 1 << 20

// DefaultAttachedWriteTimeout is the default bound on a single write to
// the attached daemon (see AttachedWriteTimeout).
const DefaultAttachedWriteTimeout = 5 * time.Second

// DefaultAttachedStdinWriteTimeout bounds writes into a child that stops
// reading. Expiry releases the attachment but requires an explicit restart
// before reuse, because the child may already have consumed a partial frame.
const DefaultAttachedStdinWriteTimeout = 5 * time.Second

// AttachedWriteTimeout bounds every write to the attached daemon's
// connection. A daemon that stops reading must not wedge the supervisor:
// once the socket buffer fills, an unbounded write would block the
// stdout pump forever — the child exit would never surface and detach
// could never proceed (#2390). On expiry the attach is dropped, the
// unwritten bytes go to the tail buffer, and the pump keeps draining
// the child. It is a variable so tests can shorten it.
var AttachedWriteTimeout = DefaultAttachedWriteTimeout

// connWriter is the per-connection writer for the attached daemon. All
// writes to the attached connection serialise on its own mutex, never
// on the supervisor's state mutex s.mu, and every write carries the
// AttachedWriteTimeout deadline. s.mu only snapshots, publishes, and
// clears the *connWriter pointer.
type connWriter struct {
	mu   sync.Mutex
	conn net.Conn
}

// Write writes p under the writer mutex with a fresh write deadline.
func (w *connWriter) Write(p []byte) (int, error) {
	w.mu.Lock()
	defer w.mu.Unlock()
	return w.writeLocked(p)
}

func (w *connWriter) writeLocked(p []byte) (int, error) {
	_ = w.conn.SetWriteDeadline(time.Now().Add(AttachedWriteTimeout))
	return w.conn.Write(p)
}

// flushLocked writes the handshake reply and then the buffered child
// output as one serialised unit. The caller (handleAttach) holds w.mu
// across the publish of w as the attached connection and this flush, so
// no live pump chunk can overtake the reply or the buffered bytes.
func (w *connWriter) flushLocked(reply supervisorReply, buffered []byte) error {
	b, err := json.Marshal(reply)
	if err != nil {
		return err
	}
	if _, err := w.writeLocked(append(b, '\n')); err != nil {
		return err
	}
	if len(buffered) > 0 {
		_, err := w.writeLocked(buffered)
		return err
	}
	return nil
}

// Close closes the underlying connection.
func (w *connWriter) Close() { _ = w.conn.Close() }

// closeAfterFlush closes the connection only after any in-flight
// initial flush completes (Codex P2 on PR #2861). handleAttach holds
// w.mu across the publish of w and the handshake+buffer flush, so
// acquiring w.mu here is a barrier on that flush: without it,
// finishWhenDone could observe pumpDone (child exited with no further
// stdout during the flush), see attachedEver && !reported, and close
// the connection mid-flush, losing bytes already drained from the
// tail buffer. The barrier is bounded — every flush write carries
// AttachedWriteTimeout, and at finishWhenDone's call sites the stdout
// pump has already exited, so the flush is the only holder it can
// wait on. No connection write happens under s.mu.
func (w *connWriter) closeAfterFlush() {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.Close()
}

type supervisorHandshake struct {
	Version int `json:"version"`
	// Action is "" or "attach" for the ordinary attach handshake.
	// "restart" asks the supervisor to restart its child first and
	// then attach the requester to the new child; "terminate" asks
	// it to kill the child and exit (the reap half of the #9963
	// adopt-or-reap scan) and is answered without attaching.
	Action string `json:"action,omitempty"`
}

type supervisorReply struct {
	Version      int    `json:"version,omitempty"`
	Error        string `json:"error,omitempty"`
	PID          int    `json:"pid,omitempty"`
	DroppedBytes int64  `json:"droppedBytes,omitempty"`
	// RequestIDBase is the highest client request delivered to this child.
	// Child output remains raw/replayable, so a successor must continue above it.
	RequestIDBase int64  `json:"requestIDBase,omitempty"`
	ChildState    string `json:"childState,omitempty"` // "running" | "exited"
	ExitErr       string `json:"exitErr,omitempty"`
	StderrTail    string `json:"stderrTail,omitempty"`
}

// SupervisorSocketPath names the socket of a server's primary
// instance inside the directory SupervisorSocketDir picks for
// stateDir. The server name is hashed so any configured name is a
// safe, short file name. This name-only form predates per-instance
// keying (#9963): it is the socket every supervisor used before the
// restore, and it stays the primary instance's socket, so a running
// supervisor from an older binary is adopted by attach and counted
// as configured by the scan — never orphaned by the upgrade.
func SupervisorSocketPath(stateDir, name string) string {
	return filepath.Join(SupervisorSocketDir(stateDir), supervisorSocketFile(name))
}

func supervisorSocketFile(name string) string {
	return "sup-" + supervisorNameHash(name) + ".sock"
}

// supervisorNameHash is the filename segment identifying a server:
// the first 16 hex chars of the name's SHA-256. ScanSupervisorSockets
// classifies sockets by this segment, so every instance socket of a
// configured server is recognised as that server's.
func supervisorNameHash(name string) string {
	sum := sha256.Sum256([]byte(name))
	return hex.EncodeToString(sum[:])[:16]
}

// SupervisorSocketPathForInstance names the socket of one pool
// instance of a server: the instance is the scope key the pool serves
// the instance under (pool identity + scope key, #9963). The primary
// instance — an empty key, or the global scope's key — keeps the
// historical name-only socket (see SupervisorSocketPath); every other
// instance gets its own socket beside it, so two scoped instances of
// one server (another session, repo or worktree) never dial each
// other's supervisor and get refused "already attached" — the defect
// that forced #11343 to pause the supervised default.
func SupervisorSocketPathForInstance(stateDir, name, instance string) string {
	if instance == "" || instance == "global" {
		return SupervisorSocketPath(stateDir, name)
	}
	return filepath.Join(SupervisorSocketDir(stateDir), supervisorSocketFileForInstance(name, instance))
}

func supervisorSocketFileForInstance(name, instance string) string {
	sum := sha256.Sum256([]byte(instance))
	return "sup-" + supervisorNameHash(name) + "-" + hex.EncodeToString(sum[:])[:instanceHashLen] + ".sock"
}

// instanceHashLen is the hex-char length of the per-instance socket
// segment. It was 16; darwin allows 104 bytes of sun_path including
// the NUL, and the 42-char scoped name (sup-<16>-<16>.sock) pushed
// session-scoped supervisor sockets past it under a deep TMPDIR, so
// the dial failed EINVAL and attach never happened (#15407). 8 hex
// chars (32 bits) still separates scoped instances of one server;
// the server segment stays 16, so the scan classifier is unchanged
// and pre-fix sockets remain recognised as the same server's.
const instanceHashLen = 8

// supervisorSocketNameHash extracts the server segment from a
// supervisor socket's file name: the segment after "sup-", up to the
// instance separator or the ".sock" suffix. ok is false for a name
// that is not a supervisor socket file.
func supervisorSocketNameHash(base string) (string, bool) {
	if !strings.HasPrefix(base, "sup-") || !strings.HasSuffix(base, ".sock") {
		return "", false
	}
	seg := strings.TrimSuffix(strings.TrimPrefix(base, "sup-"), ".sock")
	if i := strings.IndexByte(seg, '-'); i >= 0 {
		seg = seg[:i]
	}
	if len(seg) != 16 {
		return "", false
	}
	return seg, true
}

// SupervisorSocketDir is the one directory new supervisor sockets of
// stateDir are created in: stateDir itself, or, when a socket path
// there would pass the unix socket limit (macOS's t.TempDir and nix
// build TMPDIRs are long enough), a private per-stateDir fallback
// directory. The fallback prefers the historical
// os.TempDir()/mcpx-sup/<16hex> location while it fits, and drops to
// a short /tmp root (always short enough for darwin's 104-byte
// sun_path) when even that would not fit (#15407). Keeping the
// fallback per stateDir, with the same sup-*.sock names, is what lets
// ScanSupervisorSockets glob one directory and still see every
// socket: when the fallback was a flat directory of hashes, the scan
// never found fallback sockets, so orphans were never reaped
// (TestScanSupervisorSocketsAdoptAndReap and
// TestDefaultConfigStdioRunsSupervised failed on every Mac and in the
// darwin nix build).
func SupervisorSocketDir(stateDir string) string {
	if len(filepath.Join(stateDir, supervisorSocketFileForInstance("", ""))) <= maxSupervisorSocketPath {
		return stateDir
	}
	if legacy := supervisorLegacyFallbackDir(stateDir); len(filepath.Join(legacy, supervisorSocketFileForInstance("", ""))) <= maxSupervisorSocketPath {
		return legacy
	}
	return supervisorShortFallbackDir(stateDir)
}

// maxSupervisorSocketPath is the portable ceiling for sun_path used
// for supervisor sockets. macOS allows 104 bytes including the NUL;
// Linux allows 108. Staying at or under 100 keeps behaviour identical
// on both and matches the daemon socket ceiling.
const maxSupervisorSocketPath = 100

// supervisorLegacyFallbackDir is the pre-#15407 fallback: a per-stateDir
// directory under os.TempDir()/mcpx-sup. It stays a scan candidate and
// the preferred fallback while it fits, so supervisors created before
// the fix keep their directory and are adopted, not orphaned, by the
// upgrade.
func supervisorLegacyFallbackDir(stateDir string) string {
	raw := sha256.Sum256([]byte(stateDir))
	return filepath.Join(os.TempDir(), "mcpx-sup", hex.EncodeToString(raw[:])[:16])
}

// supervisorShortFallbackDir is the #15407 last-resort fallback: a
// per-user, per-stateDir 0700 directory rooted at /tmp, whose path is
// short by construction. os.TempDir() on darwin is a deep
// /var/folders/.../T/ path, so a fallback under it can itself exceed
// the 104-byte darwin limit; /tmp is short on every supported
// platform (darwin symlinks it to /private/tmp, but the length check
// applies to the path handed to bind/connect, which is the short one).
func supervisorShortFallbackDir(stateDir string) string {
	raw := sha256.Sum256([]byte(stateDir))
	return filepath.Join("/tmp", fmt.Sprintf("mcpx-%d", os.Getuid()), "sv-"+hex.EncodeToString(raw[:])[:8])
}

// supervisorSocketDirs lists every directory supervisor sockets of
// stateDir may live in: the state dir itself plus both fallbacks,
// deduped. The scan and the reap glob all of them so supervisors from
// before the #15407 fallback change (legacy dir) and already-relocated
// ones are all still found and adopted-or-reaped, never orphaned by
// the upgrade.
func supervisorSocketDirs(stateDir string) []string {
	seen := map[string]bool{}
	var dirs []string
	for _, d := range []string{stateDir, supervisorLegacyFallbackDir(stateDir), supervisorShortFallbackDir(stateDir)} {
		if !seen[d] {
			seen[d] = true
			dirs = append(dirs, d)
		}
	}
	return dirs
}

// StateDir resolves the mcpx state directory from the environment the
// same way daemon.ResolvePaths does (which this package cannot import:
// daemon imports pool, and pool imports mcpclient).
func StateDir() string {
	if v := os.Getenv("MCPX_STATE_DIR"); v != "" {
		return v
	}
	if v := os.Getenv("XDG_STATE_HOME"); v != "" {
		return filepath.Join(v, "mcpx")
	}
	// Home-resolution contract (issues #5762 / #5763): reached only
	// when neither MCPX_STATE_DIR nor XDG_STATE_HOME names a
	// directory, so a non-empty HOME must - MustHome panics with the
	// named error rather than returning a CWD-relative substitute.
	return filepath.Join(homeutil.MustHome(), ".local", "state", "mcpx")
}

// tailBuffer is the bounded unattached-output buffer: it keeps the tail
// up to size bytes; on overflow it drops to the next newline boundary
// so a reattaching daemon's stream starts on a frame boundary, and it
// counts every dropped byte cumulatively.
type tailBuffer struct {
	mu      sync.Mutex
	buf     []byte
	size    int
	dropped int64
}

func newTailBuffer(size int) *tailBuffer { return &tailBuffer{size: size} }

func (b *tailBuffer) Write(p []byte) {
	b.mu.Lock()
	defer b.mu.Unlock()
	b.buf = append(b.buf, p...)
	for len(b.buf) > b.size {
		excess := len(b.buf) - b.size
		cut := excess
		if i := bytes.IndexByte(b.buf[excess:], '\n'); i >= 0 {
			cut = excess + i + 1
		}
		b.dropped += int64(cut)
		b.buf = b.buf[cut:]
	}
}

// Drain returns the buffered bytes and resets the buffer. The dropped
// counter is cumulative and is not reset.
func (b *tailBuffer) Drain() []byte {
	b.mu.Lock()
	defer b.mu.Unlock()
	out := b.buf
	b.buf = nil
	return out
}

func (b *tailBuffer) Dropped() int64 {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.dropped
}

// SupervisorOptions configure one supervisor process.
type SupervisorOptions struct {
	SocketPath string
	Command    string
	Args       []string
	Env        map[string]string
	Cwd        string
	InheritEnv bool
	BufferSize int
}

// supervisor is the runtime state of RunSupervisor.
type supervisor struct {
	opts       SupervisorOptions
	child      *exec.Cmd
	stdin      *os.File
	stdoutR    *os.File
	stderrR    *os.File
	stderrDone chan struct{}
	stderr     *ringBuffer
	closeLn    func()

	mu           sync.Mutex
	attached     *connWriter
	attachedEver bool
	reported     bool
	// A closed stdout connection may release attached before the stdin
	// copier notices it. Never allow a new attachment or restart to race
	// that copier's writes into the same child pipe.
	stdinPumping bool
	stdinDirty   bool
	// lastRequestID is the highest complete numeric request ID delivered to
	// or observed from this child. It seeds the next attachment's Client so
	// replies from an earlier attachment cannot match a fresh request.
	lastRequestID int64
	stdoutPending []byte
	stdoutDiscard bool
	// generation increments on every supervisor-side child restart
	// (#9963): the per-child watcher goroutines capture their
	// generation and a stale generation's finishWhenDone returns
	// without closing the listener, because the supervisor lives on
	// with the new child.
	generation   int
	closing      bool
	buf          *tailBuffer
	exited       bool
	exitErr      error
	stateChanged chan struct{}

	pumpDone chan struct{}
	waitDone chan struct{}
	// done closes when RunSupervisor returns; it stops the owner
	// watch goroutine.
	done         chan struct{}
	reportGrace  time.Duration
	onGraceStart func(gen int)
}

// closeListener closes the supervisor's unix listener at most once,
// unlinking opts.SocketPath synchronously before returning.
func (s *supervisor) closeListener() {
	if s.closeLn != nil {
		s.closeLn()
	}
}

// exitReportGrace is how long a supervisor keeps serving an exited child's
// report (#16797). Package variable so in-package tests can verify grace-expiry
// behaviour without waiting 10s.
var exitReportGrace = 10 * time.Second

// liveExitReportGrace is the shorter reconnect window after a daemon that was
// already attached observes EOF. SupervisedTransport retries for two seconds;
// keep a small scheduling margin without making every completed supervisor
// linger for the first-attach grace.
const liveExitReportGrace = 3 * time.Second

// onFinishGraceStart, when non-nil, is invoked by finishWhenDone right after it
// starts the report-grace timer for a child generation. Package variable so
// in-package tests can synchronize deterministically on grace entry without
// racing a live attach against child exit.
var onFinishGraceStart func(gen int)

// onRestartBeforeAttach, when non-nil, is invoked by a restart handshake
// after the child is replaced and before the requester attaches. Tests use
// it to widen the window in which the new child can exit first (#18294).
var onRestartBeforeAttach func()

// RunSupervisor runs the supervisor in the current process: it spawns
// the child with NewStdio's process semantics, serves one attached
// daemon at a time on the socket, and returns when the child has exited
// and no daemon is attached. It is what `mcpx supervise` runs.
func RunSupervisor(opts SupervisorOptions) error {
	if opts.Command == "" {
		return errors.New("supervise: empty command")
	}
	if opts.SocketPath == "" {
		return errors.New("supervise: empty socket path")
	}
	if opts.BufferSize <= 0 {
		opts.BufferSize = DefaultUnattachedBuffer
	}
	if dir := filepath.Dir(opts.SocketPath); dir != "" {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return err
		}
	}
	// A socket left by a dead supervisor is stale by definition: this
	// process is the supervisor for this child's life, and it is not
	// running yet.
	_ = os.Remove(opts.SocketPath)
	ln, err := net.Listen("unix", opts.SocketPath)
	if err != nil {
		return fmt.Errorf("supervise: listen %s: %w", opts.SocketPath, err)
	}
	var closeLnOnce sync.Once
	closeLn := func() {
		closeLnOnce.Do(func() {
			_ = ln.Close()
		})
	}
	// net.UnixListener.Close unlinks opts.SocketPath synchronously once
	// (via unlinkOnce; unlink=true by default). Guarding Close with a
	// single sync.Once guarantees the socket is unlinked at most once
	// across early errors, handleTerminate, finishWhenDone, watchOwner,
	// and RunSupervisor's return — so once handleTerminate unlinks our
	// socket before replying, a later RunSupervisor return after
	// <-s.waitDone cannot delete a replacement socket bound at the same
	// path.
	defer closeLn()
	if err := os.Chmod(opts.SocketPath, os.FileMode(defaults.PrivateMode)); err != nil {
		return fmt.Errorf("supervise: chmod socket: %w", err)
	}

	grace := exitReportGrace
	if grace <= 0 {
		grace = 10 * time.Second
	}
	s := &supervisor{
		opts:         opts,
		closeLn:      closeLn,
		stderr:       newRingBuffer(64 << 10),
		buf:          newTailBuffer(opts.BufferSize),
		pumpDone:     make(chan struct{}),
		waitDone:     make(chan struct{}),
		stateChanged: make(chan struct{}, 1),
		done:         make(chan struct{}),
		reportGrace:  grace,
		onGraceStart: onFinishGraceStart,
	}
	defer close(s.done)
	if err := s.spawnChild(); err != nil {
		return err
	}
	s.launchWatchers(0, s.pumpDone, s.waitDone)
	if owner := supervisorOwnerPID(); owner > 0 && owner != os.Getpid() {
		go s.watchOwner(owner)
	}

	for {
		conn, err := ln.Accept()
		if err != nil {
			// The listener is closed by finishWhenDone, watchOwner,
			// handleTerminate, or a failed restartChild; wait for the
			// active child (if any) to be reaped before returning.
			s.mu.Lock()
			waitDone := s.waitDone
			s.mu.Unlock()
			<-waitDone
			return nil
		}
		s.handleAttach(conn)
	}
}

// launchWatchers starts the per-child goroutines for one child
// generation: the stdout pump, the wait reporter, and the finisher.
// They take their channels and generation as parameters so a
// supervisor-side restart (#9963) can launch a fresh set for the new
// child while the old set is still draining.
func (s *supervisor) launchWatchers(gen int, pumpDone, waitDone chan struct{}) {
	s.mu.Lock()
	child := s.child
	outR := s.stdoutR
	errR := s.stderrR
	errDone := s.stderrDone
	s.mu.Unlock()
	go s.pumpStdout(outR, pumpDone)
	go func() {
		err := child.Wait()
		// cmd.Wait only reaps the child; stderr is drained by a separate
		// goroutine. Do not publish the exit report until that goroutine has
		// copied the child's final diagnostic into the tail. A descendant may
		// have inherited stderr and keep the pipe open, so bound the wait and
		// close our read end if it does not reach EOF in time.
		select {
		case <-errDone:
		case <-time.After(defaults.StdioDrainGrace):
			_ = errR.Close()
			<-errDone
		}
		s.mu.Lock()
		if gen == s.generation {
			s.exitErr = err
			s.exited = true
		}
		s.mu.Unlock()
		s.signal()
		close(waitDone)
	}()
	go s.finishWhenDone(gen, pumpDone, waitDone)
}

// spawnChild mirrors NewStdio's process semantics: own process group,
// plain os.Pipes, stderr into a 64 KiB ring.
func (s *supervisor) spawnChild() error {
	opts := s.opts
	// A nix: program spec resolves once, here at spawn, exactly as on
	// the direct stdio path (progspec, #1921): the child is the built
	// store path, never a nix process and never the literal spec string
	// handed to exec (which could only fail not-found).
	command := opts.Command
	if progspec.IsNix(command) {
		resolved, err := progspec.ResolvePathInDir(context.Background(), command, opts.Cwd)
		if err != nil {
			return fmt.Errorf("supervise: %w", err)
		}
		command = resolved
	}
	cmd := exec.Command(command, opts.Args...)
	cmd.Dir = opts.Cwd
	env := []string{}
	if opts.InheritEnv {
		env = append(env, os.Environ()...)
	}
	for k, v := range opts.Env {
		env = append(env, k+"="+v)
	}
	cmd.Env = env
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}

	stdinR, stdinW, err := os.Pipe()
	if err != nil {
		return err
	}
	outR, outW, err := os.Pipe()
	if err != nil {
		_ = stdinR.Close()
		_ = stdinW.Close()
		return err
	}
	errR, errW, err := os.Pipe()
	if err != nil {
		_ = stdinR.Close()
		_ = stdinW.Close()
		_ = outR.Close()
		_ = outW.Close()
		return err
	}
	cmd.Stdin, cmd.Stdout, cmd.Stderr = stdinR, outW, errW
	startErr := cmd.Start()
	_ = stdinR.Close()
	_ = outW.Close()
	_ = errW.Close()
	if startErr != nil {
		_ = stdinW.Close()
		_ = outR.Close()
		_ = errR.Close()
		return fmt.Errorf("start %s: %w", opts.Command, startErr)
	}
	s.mu.Lock()
	if s.closing {
		s.mu.Unlock()
		// The supervisor started shutting down (for example via watchOwner)
		// while cmd.Start() was in flight: never publish or leak this child.
		_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGTERM)
		reaped := make(chan struct{})
		go func() {
			_ = cmd.Wait()
			close(reaped)
		}()
		select {
		case <-reaped:
		case <-time.After(2 * time.Second):
			_ = syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
			<-reaped
		}
		_ = stdinW.Close()
		_ = outR.Close()
		_ = errR.Close()
		return errors.New("supervisor closing")
	}
	s.child = cmd
	s.stdin = stdinW
	// The stdout pump reads outR; keep it on the supervisor.
	s.stdoutR = outR
	s.stderrR = errR
	s.stderrDone = make(chan struct{})
	errDone := s.stderrDone
	s.mu.Unlock()
	go func() {
		defer close(errDone)
		defer func() { _ = errR.Close() }()
		_, _ = io.Copy(s.stderr, errR)
	}()
	return nil
}

// pumpStdout moves child stdout to the attached daemon, or into the
// bounded tail buffer while nobody is attached. It never writes while
// holding s.mu (#2390): s.mu only snapshots the attached writer, the
// write itself serialises on the writer's own mutex under a bounded
// deadline, so a stalled daemon can block this pump for at most
// AttachedWriteTimeout — never the supervisor's state, and never
// forever.
func (s *supervisor) pumpStdout(outR *os.File, pumpDone chan struct{}) {
	defer close(pumpDone)
	chunk := make([]byte, 32<<10)
	for {
		n, err := outR.Read(chunk)
		if n > 0 {
			data := chunk[:n]
			// The unattached decision and the tail-buffer append
			// are atomic under s.mu (Codex P2 on PR #2861): if the
			// snapshot is nil, the append happens while still
			// holding s.mu, so a chunk read just before an attach
			// is either inside the buffer that attach drains or
			// routed to the published writer — never stranded in
			// the buffer behind a live stream, which would
			// withhold it and reverse stream order. buf.Write is
			// a bounded memory append, not a connection write, so
			// holding s.mu across it does not restore the #2390
			// hazard.
			s.mu.Lock()
			s.trackChildRequestIDsLocked(data)
			w := s.attached
			if w == nil {
				s.buf.Write(data)
			}
			s.mu.Unlock()
			if w != nil {
				if _, werr := w.Write(data); werr != nil {
					// The daemon went away mid-write (e.g. it was
					// SIGKILLed) or stopped reading until the
					// write deadline expired: keep the bytes it
					// missed, and drop the attach — but only if
					// it still points at this same writer, so a
					// newer attach is never cleared by a stale
					// pump error.
					//
					// The recovery is coordinated with attach
					// drain/publication (Codex P2 on PR #2861):
					// the current writer is snapshotted under
					// s.mu, and when there is no replacement the
					// tail-buffer append also happens under
					// s.mu — atomic with the next attach's
					// drain, as in the unattached path above.
					// When a newer writer has already replaced
					// w, the chunk belongs to the live stream:
					// it is routed to that writer (outside
					// s.mu, serialised on the writer's mutex,
					// behind its initial flush) instead of
					// being stranded in the buffer behind the
					// live chunks that follow.
					s.mu.Lock()
					cur := s.attached
					if cur == w {
						s.attached = nil
					}
					if cur == nil || cur == w {
						s.buf.Write(data)
					}
					s.mu.Unlock()
					if cur != nil && cur != w {
						if _, rerr := cur.Write(data); rerr != nil {
							s.buf.Write(data)
							s.mu.Lock()
							if s.attached == cur {
								s.attached = nil
							}
							s.mu.Unlock()
							cur.Close()
						}
					}
					w.Close()
					s.signal()
				}
			}
		}
		if err != nil {
			return
		}
	}
}

// trackChildRequestIDsLocked remembers numeric IDs from complete JSON-RPC
// requests sent by the child. A server request can still be awaiting an
// answer when its attachment disconnects; seeding the next client's IDs above
// it prevents a late server-request response from colliding with a new client
// call. Child output is still forwarded byte-for-byte; this only tracks IDs.
// The caller holds s.mu.
func (s *supervisor) trackChildRequestIDsLocked(data []byte) {
	for len(data) > 0 {
		i := bytes.IndexByte(data, '\n')
		if i < 0 {
			if s.stdoutDiscard {
				return
			}
			if len(s.stdoutPending)+len(data) <= int(defaults.StdioMaxLine) {
				s.stdoutPending = append(s.stdoutPending, data...)
			} else {
				s.stdoutPending = nil
				s.stdoutDiscard = true
			}
			return
		}
		if s.stdoutDiscard {
			s.stdoutDiscard = false
			data = data[i+1:]
			continue
		}
		line := append(s.stdoutPending, data[:i]...)
		s.stdoutPending = nil
		if len(line) <= int(defaults.StdioMaxLine) {
			var request struct {
				ID     json.RawMessage `json:"id"`
				Method string          `json:"method"`
			}
			var id int64
			if json.Unmarshal(line, &request) == nil && request.Method != "" &&
				json.Unmarshal(request.ID, &id) == nil && id > s.lastRequestID {
				s.lastRequestID = id
			}
		}
		data = data[i+1:]
	}
}

// handleAttach runs the handshake for one connection. On success the
// connection becomes the attached daemon (buffered output first, then
// the live pump) and a stdin pump starts; detach is the connection
// going away, which never signals the child.
func (s *supervisor) handleAttach(conn net.Conn) {
	r := bufio.NewReader(conn)
	_ = conn.SetReadDeadline(time.Now().Add(10 * time.Second))
	line, err := r.ReadBytes('\n')
	if err != nil {
		_ = conn.Close()
		return
	}
	_ = conn.SetReadDeadline(time.Time{})
	var hs supervisorHandshake
	if err := json.Unmarshal(line, &hs); err != nil {
		_ = writeReply(conn, supervisorReply{Error: "bad handshake: " + err.Error()})
		_ = conn.Close()
		return
	}
	if hs.Version != SupervisorProtocolVersion {
		_ = writeReply(conn, supervisorReply{Error: fmt.Sprintf(
			"supervisor protocol version mismatch: daemon sent %d, supervisor speaks %d",
			hs.Version, SupervisorProtocolVersion)})
		_ = conn.Close()
		return
	}
	switch hs.Action {
	case "", "attach":
		// The ordinary path, below.
	case "terminate":
		s.handleTerminate(conn)
		return
	case "restart":
		if err := s.restartChild(); err != nil {
			_ = writeReply(conn, supervisorReply{Error: "restart: " + err.Error()})
			_ = conn.Close()
			return
		}
		if onRestartBeforeAttach != nil {
			onRestartBeforeAttach()
		}
		// Fall through: the requester attaches to the new child.
	default:
		_ = writeReply(conn, supervisorReply{Error: "unknown supervisor action " + hs.Action})
		_ = conn.Close()
		return
	}

	s.mu.Lock()
	if s.closing {
		s.mu.Unlock()
		_ = writeReply(conn, supervisorReply{Error: "supervisor closing"})
		_ = conn.Close()
		return
	}
	if s.attached != nil || s.stdinPumping {
		s.mu.Unlock()
		_ = writeReply(conn, supervisorReply{Error: "already attached"})
		_ = conn.Close()
		return
	}
	// Once the child has exited, stdin can no longer be contaminated by a
	// successor attachment. Allow a reporting attach to read the exit status
	// and stderr even if the dying child's stdin pump observed a broken pipe.
	if s.stdinDirty && !s.exited {
		s.mu.Unlock()
		_ = writeReply(conn, supervisorReply{Error: "child stdin stream contaminated; explicit supervisor restart required"})
		_ = conn.Close()
		return
	}
	pid := 0
	if s.child != nil && s.child.Process != nil {
		pid = s.child.Process.Pid
	}
	reply := supervisorReply{
		Version:       SupervisorProtocolVersion,
		PID:           pid,
		DroppedBytes:  s.buf.Dropped(),
		RequestIDBase: s.lastRequestID,
		ChildState:    "running",
	}
	if s.exited {
		reply.ChildState = "exited"
		if s.exitErr != nil {
			reply.ExitErr = s.exitErr.Error()
		}
		reply.StderrTail = s.stderr.Tail(800)
	}
	buffered := s.buf.Drain()
	// Publish the writer as the attached connection BEFORE the reply
	// and buffered flush go out, and hold the writer's mutex across
	// the publish and the flush (#2390): the pump snapshots the writer
	// under s.mu but serialises its writes on w.mu, so while the flush
	// holds w.mu no live chunk can overtake the reply or the buffered
	// bytes — and s.mu itself is never held across a connection write,
	// so a stalled daemon blocks only this flush, only until the write
	// deadline.
	w := &connWriter{conn: conn}
	w.mu.Lock()
	s.attached = w
	s.attachedEver = true
	if reply.ChildState == "exited" {
		s.reported = true
	}
	stdin := s.stdin
	s.stdinPumping = reply.ChildState != "exited"
	s.mu.Unlock()
	werr := w.flushLocked(reply, buffered)
	w.mu.Unlock()
	if werr != nil {
		s.mu.Lock()
		s.stdinPumping = false // No stdin copier was started.
		s.mu.Unlock()
		s.detach(w)
		return
	}
	if reply.ChildState == "exited" {
		// This attach was a one-shot exit report: the reply and any
		// buffered output are already flushed to the socket. Detach
		// and close synchronously before returning to Accept so an
		// immediate redial or restart (#17226 / #16797) never races
		// with an async detach goroutine and trips "already attached".
		// finishWhenDone keeps the listener open for the rest of the
		// report grace because s.reported is true.
		s.detach(w)
		return
	}
	go s.pumpStdin(w, r, stdin, DefaultAttachedStdinWriteTimeout)
}

// deadlineStdinWriter prevents a child that stops reading from holding the
// attachment slot forever, even after the daemon closes its socket. A wrapper
// also prevents io.Copy's *os.File fast path from bypassing the deadline.
// Do not close the pipe to cancel a write: EOF is a child lifecycle signal.
type deadlineStdinWriter struct {
	stdin   *os.File
	timeout time.Duration
}

func (w deadlineStdinWriter) Write(p []byte) (int, error) {
	if err := w.stdin.SetWriteDeadline(time.Now().Add(w.timeout)); err != nil {
		return 0, err // Fail closed on a pipe without deadline support.
	}
	return w.stdin.Write(p)
}

// copyStdinFrames forwards only complete newline-delimited stdio frames. Its
// pending bytes belong to this attachment alone: a clean EOF discards a final
// incomplete frame, so the next attachment can never complete an old prefix.
// The same line limit used by stdio receive bounds attachment-local memory.
type requestIDTrackingWriter struct {
	supervisor *supervisor
	dst        io.Writer
}

func (w requestIDTrackingWriter) Write(frame []byte) (int, error) {
	n, err := w.dst.Write(frame)
	if err != nil || n != len(frame) {
		return n, err
	}
	var request struct {
		ID     json.RawMessage `json:"id"`
		Method string          `json:"method"`
	}
	if json.Unmarshal(frame, &request) == nil && request.Method != "" {
		var id int64
		if json.Unmarshal(request.ID, &id) == nil && id > 0 {
			w.supervisor.mu.Lock()
			if id > w.supervisor.lastRequestID {
				w.supervisor.lastRequestID = id
			}
			w.supervisor.mu.Unlock()
		}
	}
	return n, nil
}

// stdinWriteError marks a failure while writing a complete frame to the child's
// stdin pipe. Only a write failure can leave a partial prefix in the pipe and
// contaminate it; read errors on a detaching daemon's socket (EOF, ECONNRESET,
// net.ErrClosed when stdout detaches first) or rejected oversized frames occur
// strictly in attachment-local memory before any byte reaches the child pipe.
type stdinWriteError struct{ err error }

func (e stdinWriteError) Error() string { return e.err.Error() }
func (e stdinWriteError) Unwrap() error { return e.err }

func copyStdinFrames(dst io.Writer, src io.Reader, maxLine int) error {
	r := bufio.NewReader(src)
	var pending []byte
	for {
		fragment, err := r.ReadSlice('\n')
		if len(fragment) > maxLine-len(pending) {
			return errors.New("supervisor stdin frame exceeds stdio line limit")
		}
		pending = append(pending, fragment...)
		if err == bufio.ErrBufferFull {
			continue
		}
		if err != nil {
			if errors.Is(err, io.EOF) {
				return nil // Never forward an attachment's unterminated suffix.
			}
			return err
		}
		n, werr := dst.Write(pending)
		if werr != nil {
			return stdinWriteError{err: werr}
		}
		if n != len(pending) {
			return stdinWriteError{err: io.ErrShortWrite}
		}
		pending = pending[:0]
	}
}

func (s *supervisor) pumpStdin(w *connWriter, r io.Reader, stdin *os.File, timeout time.Duration) {
	dst := requestIDTrackingWriter{
		supervisor: s,
		dst:        deadlineStdinWriter{stdin: stdin, timeout: timeout},
	}
	err := copyStdinFrames(dst, r, int(defaults.StdioMaxLine))
	_ = stdin.SetWriteDeadline(time.Time{})
	var werr stdinWriteError
	s.mu.Lock()
	// On a child-pipe write failure an arbitrary prefix may already be in the
	// child pipe. A new daemon must not append to it. Only restartChild clears
	// this bit.
	if errors.As(err, &werr) {
		s.stdinDirty = true
	}
	s.stdinPumping = false
	s.mu.Unlock()
	s.detach(w)
}

// Complete stdin frames are attachment-local. Client IDs advance above every
// complete numeric request ID observed in either direction, keeping replayed
// responses from earlier attachments outside the successor's pending range.

// handleTerminate answers a terminate handshake (#9963): it refuses
// while a daemon is attached (that supervisor is in use, not an
// orphan), otherwise it kills and reaps the child synchronously, then
// closes the listener (unlinking the socket) before replying so
// callers observing a nil return from TerminateSupervisorSocket or
// observing the socket disappear immediately see both the child reaped
// (ESRCH) and the socket gone (#28173). It is the reap mechanism of
// the adopt-or-reap scan: the scan only sends it to supervisors no
// configured server maps to.
func (s *supervisor) handleTerminate(conn net.Conn) {
	s.mu.Lock()
	attached := s.attached != nil || s.stdinPumping
	pid := 0
	if s.child != nil && s.child.Process != nil {
		pid = s.child.Process.Pid
	}
	child := s.child
	exited := s.exited
	waitDone := s.waitDone
	if !attached {
		s.closing = true
	}
	s.mu.Unlock()
	if attached {
		_ = writeReply(conn, supervisorReply{Error: "supervisor in use: a daemon is attached"})
		_ = conn.Close()
		return
	}
	// Kill and reap the child BEFORE unlinking the socket and replying:
	// handleAttach runs synchronously on RunSupervisor's loop, so
	// callers polling socket removal or awaiting TerminateSupervisorSocket
	// (e.g. StopSupervisors and TestSameServerTwoScopesGetDistinctSupervisors)
	// can never observe the socket gone while the child is still alive,
	// and RunSupervisor will not return until writeReply finishes.
	if !exited {
		killChildProcess(child, syscall.SIGTERM, 2*time.Second, waitDone)
	} else {
		<-waitDone
	}
	// Close the listener (unlinking the socket) synchronously BEFORE
	// replying so callers observing a nil return from
	// TerminateSupervisorSocket immediately see the socket gone and can
	// safely spawn a replacement without racing RunSupervisor's return.
	// Closing a UnixListener does not close already-accepted conn.
	s.closeListener()
	_ = writeReply(conn, supervisorReply{Version: SupervisorProtocolVersion, PID: pid})
	_ = conn.Close()
}

// killChildProcess signals the given child's process group and
// escalates to SIGKILL if the child has not exited within grace.
// Taking child and waitDone together guarantees a concurrent restart
// can never pair an old child with a new generation's waitDone channel.
func killChildProcess(child *exec.Cmd, sig syscall.Signal, grace time.Duration, waitDone chan struct{}) {
	if child == nil || child.Process == nil {
		return
	}
	_ = syscall.Kill(-child.Process.Pid, sig)
	select {
	case <-waitDone:
	case <-time.After(grace):
		_ = syscall.Kill(-child.Process.Pid, syscall.SIGKILL)
		<-waitDone
	}
}

// killChild signals the current child's process group and escalates
// to SIGKILL if the child has not exited within grace.
func (s *supervisor) killChild(sig syscall.Signal, grace time.Duration, waitDone chan struct{}) {
	s.mu.Lock()
	child := s.child
	exited := s.exited
	s.mu.Unlock()
	if exited {
		return
	}
	killChildProcess(child, sig, grace, waitDone)
}

// restartChild replaces the supervisor's child with a fresh spawn of
// the same command (#9963): `mcpx restart` operates through the
// supervisor, so the supervisor — not the daemon — owns the restart,
// and the socket, the state directory entry, and the supervisor
// process itself all survive it. It refuses while a daemon is
// attached (the pool detaches first, as it does for any restart).
// A child that already exited is simply revived.
func (s *supervisor) restartChild() error {
	s.mu.Lock()
	if s.closing {
		s.mu.Unlock()
		return errors.New("supervisor closing")
	}
	if s.attached != nil || s.stdinPumping {
		s.mu.Unlock()
		return errors.New("already attached")
	}
	oldChild := s.child
	oldStdin := s.stdin
	oldStderrR := s.stderrR
	oldPumpDone := s.pumpDone
	oldWaitDone := s.waitDone
	wasExited := s.exited
	// Clear the old child references inside the same critical section
	// that swaps waitDone/pumpDone so a concurrent watchOwner can never
	// pair oldChild with the new generation's waitDone channel.
	s.child = nil
	s.stdin = nil
	s.stdoutR = nil
	s.generation++
	gen := s.generation
	s.exited = false
	s.exitErr = nil
	s.reported = false
	// The new child has not been attached yet: the restart requester
	// attaches right after this returns. Left true from the previous
	// generation's daemon, attachedEver let a child that exits at once
	// (a server that refuses to start) finish the supervisor before
	// that attach landed, so the restart was refused with "supervisor
	// closing" instead of getting the child's exit report and stderr
	// (#18294). Cleared, the new generation's finisher gives the
	// requester the same first-attach grace a fresh spawn gets.
	s.attachedEver = false
	s.pumpDone = make(chan struct{})
	s.waitDone = make(chan struct{})
	pumpDone, waitDone := s.pumpDone, s.waitDone
	s.mu.Unlock()
	s.signal()

	if !wasExited {
		killChildProcess(oldChild, syscall.SIGTERM, 2*time.Second, oldWaitDone)
	} else {
		<-oldWaitDone
	}
	// The old pump exits once the dead child's stdout closes; bound
	// the wait so a wedged pump cannot wedge the restart.
	select {
	case <-oldPumpDone:
	case <-time.After(2 * time.Second):
	}
	if oldStdin != nil {
		_ = oldStdin.Close()
	}
	if oldStderrR != nil {
		_ = oldStderrR.Close()
	}
	s.buf.Drain()
	s.mu.Lock()
	s.stdinDirty = false // Only a new child supplies a fresh stdin stream.
	s.lastRequestID = 0  // Request IDs are scoped to the new child process.
	s.stdoutPending = nil
	s.stdoutDiscard = false
	s.mu.Unlock()

	// Re-check s.closing before spawning so an owner exit observed while
	// reaping the old child aborts the restart cleanly without leaking a
	// fresh child or leaving RunSupervisor blocked on <-waitDone.
	s.mu.Lock()
	if s.closing {
		s.exited = true
		s.exitErr = errors.New("supervisor closing")
		close(pumpDone)
		close(waitDone)
		s.mu.Unlock()
		s.signal()
		s.closeListener()
		return errors.New("supervisor closing")
	}
	s.mu.Unlock()

	if err := s.spawnChild(); err != nil {
		// No watchers will be launched for this generation: close the
		// fresh channels and tear down the listener so RunSupervisor
		// exits cleanly instead of deadlocking on <-waitDone.
		s.mu.Lock()
		s.child = nil
		s.stdin = nil
		s.stdoutR = nil
		s.exited = true
		s.exitErr = err
		s.closing = true
		close(pumpDone)
		close(waitDone)
		s.mu.Unlock()
		s.signal()
		s.closeListener()
		return err
	}
	s.launchWatchers(gen, pumpDone, waitDone)
	return nil
}

func (s *supervisor) detach(w *connWriter) {
	s.mu.Lock()
	if s.attached == w {
		s.attached = nil
	}
	s.mu.Unlock()
	w.Close()
	s.signal()
}

func (s *supervisor) signal() {
	select {
	case s.stateChanged <- struct{}{}:
	default:
	}
}

func writeReply(conn net.Conn, reply supervisorReply) error {
	b, err := json.Marshal(reply)
	if err != nil {
		return err
	}
	_, err = conn.Write(append(b, '\n'))
	return err
}

// watchOwner terminates the supervisor when its owner process dies
// (#10774): it kills the child the way a terminate handshake does,
// then closes the listener so RunSupervisor returns and removes the
// socket. Without it, a killed owner — a test binary under a
// timeout or OOM, the only arming case — leaks the supervisor and
// its child forever, because the child outliving the daemon is the
// supervised design and nothing else ever tells it to stop.
func (s *supervisor) watchOwner(pid int) {
	tick := time.NewTicker(ownerWatchPoll)
	defer tick.Stop()
	for {
		select {
		case <-s.done:
			return
		case <-tick.C:
		}
		if err := syscall.Kill(pid, 0); !errors.Is(err, syscall.ESRCH) {
			continue // owner alive, or not ours to judge (EPERM)
		}
		fmt.Fprintf(os.Stderr, "supervise: owner process %d is gone; terminating child\n", pid)
		s.mu.Lock()
		s.closing = true
		child := s.child
		exited := s.exited
		waitDone := s.waitDone
		s.mu.Unlock()
		s.closeListener()
		if !exited {
			killChildProcess(child, syscall.SIGTERM, 2*time.Second, waitDone)
		}
		return
	}
}

// finishWhenDone ends the supervisor once the child has exited and
// its remaining output has drained. An attached daemon gets EOF, then
// can reconnect for the child's exit report during the bounded grace.
// If no daemon has ever attached — the common case being a child that
// died before its spawning daemon could attach — the grace allows that
// first reporting attach. Once the exit has been reported the
// supervisor keeps serving the same report until the grace runs out
// rather than exiting on the first detach: two spawners can race for
// one socket (a daemon's warm start and a restart's fallback spawn,
// #16797), and the loser must collect the child's real failure from
// the report instead of dialing a path that will never exist.
func (s *supervisor) finishWhenDone(gen int, pumpDone, waitDone chan struct{}) {
	<-waitDone
	<-pumpDone
	s.mu.Lock()
	if gen != s.generation {
		// A supervisor-side restart replaced this child (#9963):
		// the supervisor lives on with the new generation, so this
		// finisher must not close the listener or the socket.
		s.mu.Unlock()
		return
	}
	s.mu.Unlock()
	grace := time.NewTimer(s.reportGrace)
	defer grace.Stop()
	if s.onGraceStart != nil {
		s.onGraceStart(gen)
	}
	graceExpired := false
	var liveReconnectGrace *time.Timer
	liveReconnectExpired := false
	for {
		s.mu.Lock()
		if gen != s.generation {
			s.mu.Unlock()
			return
		}
		if liveReconnectExpired {
			attached := s.attached
			s.attached = nil
			s.closing = true
			s.mu.Unlock()
			if attached != nil {
				attached.closeAfterFlush()
			}
			s.closeListener()
			return
		}
		attached := s.attached
		ever := s.attachedEver
		reported := s.reported
		s.mu.Unlock()
		if attached != nil && reported {
			// A reporting attach is in flight or ending: wait for
			// it to end or for the grace to run out, but do not
			// finish on the detach alone — the report stays
			// servable for the rest of the grace (#16797, see the
			// doc comment above).
			if liveReconnectGrace != nil {
				select {
				case <-s.stateChanged:
					continue
				case <-liveReconnectGrace.C:
					liveReconnectExpired = true
				}
			} else {
				select {
				case <-s.stateChanged:
					continue
				case <-grace.C:
					graceExpired = true
				}
			}
			s.mu.Lock()
			if gen != s.generation {
				s.mu.Unlock()
				return
			}
			if s.attached == attached {
				s.attached = nil
			}
			s.mu.Unlock()
			attached.closeAfterFlush()
			if graceExpired {
				break
			}
			continue
		}
		if attached != nil && ever {
			// The exit reaches the attached daemon as EOF after the
			// drain. Keep the listener up for the shorter live reconnect
			// window so the daemon can collect the child's exit status
			// and stderr tail after EOF.
			if liveReconnectGrace == nil {
				liveReconnectGrace = time.NewTimer(liveExitReportGrace)
			}
			attached.closeAfterFlush()
			s.mu.Lock()
			if gen != s.generation {
				s.mu.Unlock()
				return
			}
			if s.attached == attached {
				s.attached = nil
			}
			s.mu.Unlock()
			continue
		}
		if liveReconnectGrace != nil {
			select {
			case <-s.stateChanged:
			case <-liveReconnectGrace.C:
				liveReconnectExpired = true
			}
			continue
		}
		if reported && !graceExpired {
			// The exit has been reported and the reporter is gone,
			// but the grace has not run out: keep the listener up
			// for a racing attacher until it does (#16797).
			select {
			case <-s.stateChanged:
			case <-grace.C:
				graceExpired = true
			}
			continue
		}
		if ever || reported {
			break
		}
		// Nobody has ever attached: bounded grace for the first one.
		select {
		case <-s.stateChanged:
		case <-grace.C:
			// No daemon came; close anything that raced in and exit.
			s.mu.Lock()
			if gen != s.generation {
				s.mu.Unlock()
				return
			}
			attached := s.attached
			s.closing = true
			s.mu.Unlock()
			if attached != nil {
				attached.closeAfterFlush()
			}
			s.closeListener()
			return
		}
	}
	// Closing the listener wakes Accept in RunSupervisor, which then
	// returns. Re-check generation under s.mu so a restartChild that
	// revived this supervisor cannot have its listener closed by the
	// superseded generation's finisher.
	s.mu.Lock()
	if gen != s.generation {
		s.mu.Unlock()
		return
	}
	s.closing = true
	s.mu.Unlock()
	s.closeListener()
}

// supervisorRefusal is a live supervisor's explicit no: the socket is
// alive, so spawning a replacement would be wrong.
type supervisorRefusal struct{ msg string }

func (e *supervisorRefusal) Error() string { return "supervisor refused attach: " + e.msg }

// SupervisedOptions configure a supervised transport.
type SupervisedOptions struct {
	// Name identifies the server; it names the supervisor socket.
	Name string
	// Instance is the pool instance's scope key: together with Name
	// it keys the supervisor socket per instance (#9963), so two
	// scoped instances of one server run under distinct supervisors.
	// "" (and the global scope's key) names the primary instance and
	// keeps the historical name-only socket — see
	// SupervisorSocketPathForInstance.
	Instance string
	// StateDir is the mcpx state directory (default: StateDir()).
	StateDir string
	Command  string
	Args     []string
	Env      map[string]string
	Cwd      string
	// InheritEnv includes the parent environment for the child (via
	// the supervisor process's environment).
	InheritEnv bool
	// BufferSize is the supervisor's unattached-output bound.
	BufferSize int
	// SpawnTimeout bounds waiting for a spawned supervisor's socket.
	SpawnTimeout time.Duration
	// Context, when set, bounds the fail-fast nix: program-spec check
	// before a supervisor is spawned. The supervisor itself resolves the
	// spec again when it spawns the child. Nil means context.Background.
	Context context.Context
}

// SupervisedTransport speaks to a stdio child through its supervisor.
// Close detaches; it never signals the child.
type SupervisedTransport struct {
	conn    net.Conn
	stdout  *bufio.Reader
	pending []byte
	sock    string
	opts    SupervisedOptions

	writeMu sync.Mutex
	readMu  sync.Mutex
	closed  atomic.Bool

	pid           int
	dropped       int64
	requestIDBase int64
	label         string
	exited        bool
	exitErr       string
	stderrTail    string
}

// NewSupervised attaches to the server's supervisor, spawning it
// (detached re-exec of this binary's `supervise` subcommand) when the
// socket is not live. A connect-refused stale socket is removed and
// the supervisor respawned. When the flag is on there is no fallback
// to a direct spawn: a supervised failure is an error.
func NewSupervised(opts SupervisedOptions) (*SupervisedTransport, error) {
	return newSupervised(opts, nil)
}

// AttachSupervised attaches to the server's already-running supervisor
// and never spawns one (#9962). It is the probe a daemon's state-dir
// scan adopts supervised instances through: no socket, a dead socket,
// or a live supervisor's refusal (another daemon attached, version
// mismatch) are all errors, and nothing is started in their place.
func AttachSupervised(opts SupervisedOptions) (*SupervisedTransport, error) {
	if opts.StateDir == "" {
		opts.StateDir = StateDir()
	}
	return attachSupervisor(SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance), opts, "")
}

// RestartSupervised attaches to the server's supervisor and has it
// restart its child first (#9963): the returned transport speaks to
// the NEW child, whose PID differs from the previous one. It never
// spawns a supervisor — no live supervisor is an error, exactly as
// for AttachSupervised — and a supervisor with a daemon attached
// refuses, so callers detach before restarting.
func RestartSupervised(opts SupervisedOptions) (*SupervisedTransport, error) {
	if opts.StateDir == "" {
		opts.StateDir = StateDir()
	}
	return attachSupervisor(SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance), opts, "restart")
}

// IsSupervisorRefusal reports whether err is a live supervisor's
// explicit refusal (already attached, version mismatch, in use):
// the socket is alive, so spawning a replacement would be wrong.
func IsSupervisorRefusal(err error) bool {
	var refusal *supervisorRefusal
	return errors.As(err, &refusal)
}

// IsProtocolRefusal reports whether err is a supervisor's
// protocol-version refusal — the failure #9963 requires status to
// name rather than silently work around.
func IsProtocolRefusal(err error) bool {
	return IsSupervisorRefusal(err) &&
		strings.Contains(err.Error(), "protocol version mismatch")
}

// spawnFunc starts a supervisor for the socket; nil means re-exec.
type spawnFunc func(sock string, opts SupervisedOptions) error

func newSupervised(opts SupervisedOptions, spawn spawnFunc) (*SupervisedTransport, error) {
	if opts.Command == "" {
		return nil, errors.New("supervised transport: empty command")
	}
	if opts.StateDir == "" {
		opts.StateDir = StateDir()
	}
	if opts.SpawnTimeout <= 0 {
		// 30s, not 5s: the wait covers re-exec of this binary, the
		// supervisor's own start, and its child spawn, all of which
		// slow down under load (a full test suite, a busy daemon
		// host). A full race/shuffle run exceeded 20s before a healthy
		// supervisor attached. At 5s, a healthy-but-slow supervisor
		// lost the race and the caller reported "did not attach" for a
		// server that was in fact coming up (#13481 item 5). The supervisor's
		// own first-attach grace is 10s; the spawn wait must not be
		// shorter than the grace the other side allows.
		opts.SpawnTimeout = 30 * time.Second
	}
	sock := SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance)

	tr, err := attachSupervisor(sock, opts, "")
	if err == nil && !tr.exited {
		return tr, nil
	}
	if err == nil {
		// The supervisor is live but its child is already gone: an
		// ordinary attach only *reports* that exit (#9962), so the
		// transport is born dead — every Send on it fails with "child
		// already exited". A spawn-intent dial needs a live child.
		// This is the seam the era probe's recovery falls into: the
		// probe's discover kills a legacy server that exits on any
		// first message but initialize, the pool closes the probe
		// transport and re-dials for the ForceLegacy retry, and when
		// that re-dial lands before the supervisor finishes its exit
		// report the retry's initialize is refused by the dead
		// transport itself, failing the start (and earning the pool
		// a restart cooldown the call then trips over) — #17226.
		// Revive the child through the restart action instead
		// (#9963: an exited child is simply revived), retrying
		// briefly while our own reporting detach is processed; if
		// the supervisor is gone or stays refused, fall through to
		// the spawn path below.
		_ = tr.Close()
		for i := 0; i < 40; i++ {
			rt, rerr := attachSupervisor(sock, opts, "restart")
			if rerr == nil {
				return rt, nil
			}
			if !IsSupervisorRefusal(rerr) {
				break // supervisor finished in the meantime
			}
			time.Sleep(50 * time.Millisecond)
		}
	}
	var refusal *supervisorRefusal
	if errors.As(err, &refusal) {
		// A live supervisor answered and refused (already attached,
		// version mismatch): that is a result, not a dead socket.
		return nil, err
	}
	// Not live: remove a possible stale socket and spawn on demand.
	spawnOpts := opts
	if progspec.IsNix(opts.Command) {
		// Fail fast, in this process, when the spec cannot resolve at
		// all — and hand the resolved store path to the supervisor
		// being spawned, in place of the spec. The supervisor runs
		// with the SERVER's environment (opts.Env rides along), whose
		// PATH may exclude nix entirely, so a supervisor left to
		// resolve the spec again at child spawn can fail where this
		// process succeeded (Codex review, PR #2585). A store path is
		// immutable and self-contained, so handing it over is safe,
		// and the supervisor's own restarts of the child stop
		// depending on nix being findable. The resolution is FRESH
		// (no memo read): a memoized path names whatever an earlier
		// context resolved, which another process cannot trust.
		// This check belongs HERE,
		// not before the attach attempt above: a live supervisor with
		// a healthy child needs no build, and a daemon reattaching
		// after a restart must not be failed by a nix that has since
		// left PATH or a flake that no longer resolves.
		ctx := opts.Context
		if ctx == nil {
			ctx = context.Background()
		}
		resolved, err := progspec.ResolvePathFreshInDir(ctx, opts.Command, opts.Cwd)
		if err != nil {
			return nil, fmt.Errorf("supervised transport: %w", err)
		}
		spawnOpts.Command = resolved
	}
	_ = os.Remove(sock)
	if spawn == nil {
		spawn = spawnSupervisorProcess
	}
	if serr := spawn(sock, spawnOpts); serr != nil {
		return nil, fmt.Errorf("supervised transport for %s: spawn supervisor: %w", opts.Name, serr)
	}
	deadline := time.Now().Add(opts.SpawnTimeout)
	var lastErr error
	for time.Now().Before(deadline) {
		// A poll attempt gets a short handshake bound, not the 5s a
		// live attach allows: a supervisor that is still starting
		// (listener up, child spawn in flight) can hold a dialed
		// connection unanswered, and one such attempt at the full
		// bound would consume the whole spawn window in a single
		// try, leaving no polls for the moment it does come up
		// (#13481 item 5).
		tr, err := attachSupervisorBounded(sock, opts, "", 2*time.Second)
		if err == nil {
			return tr, nil
		}
		lastErr = err
		time.Sleep(50 * time.Millisecond)
	}
	if tail := supervisorLogTail(sock); tail != "" {
		return nil, fmt.Errorf("supervised transport for %s: supervisor did not attach within %s: %v (supervisor log: %s)", opts.Name, opts.SpawnTimeout, lastErr, tail)
	}
	return nil, fmt.Errorf("supervised transport for %s: supervisor did not attach within %s: %v", opts.Name, opts.SpawnTimeout, lastErr)
}

// supervisorLogTail returns the tail of the supervisor's log file —
// sock + ".log", where spawnSupervisorProcess sends the supervisor's
// stdout and stderr. A supervisor that dies before it listens (a
// listen error, a child it cannot spawn) leaves its only account of
// itself there; the spawn-attach timeout error carries it so the
// failure names a cause instead of a bare missing socket (#16797,
// #16832: the nix-build failures surfaced only "no such file or
// directory" while the log that explained them was discarded with
// the build tree).
func supervisorLogTail(sock string) string {
	f, err := os.Open(sock + ".log")
	if err != nil {
		return ""
	}
	defer func() { _ = f.Close() }()
	const maxTail = 2048
	if _, err := f.Seek(-maxTail, io.SeekEnd); err != nil {
		if _, err := f.Seek(0, io.SeekStart); err != nil {
			return ""
		}
	}
	raw, err := io.ReadAll(f)
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(raw))
}

func attachSupervisor(sock string, opts SupervisedOptions, action string) (*SupervisedTransport, error) {
	return attachSupervisorBounded(sock, opts, action, 5*time.Second)
}

// attachSupervisorBounded is attachSupervisor with the handshake reply
// bound set by the caller. The spawn poll passes a short bound so a
// still-starting supervisor cannot eat the whole spawn window in one
// attempt; live attaches keep the 5s bound.
func attachSupervisorBounded(sock string, opts SupervisedOptions, action string, handshakeTimeout time.Duration) (*SupervisedTransport, error) {
	conn, err := net.DialTimeout("unix", sock, 2*time.Second)
	if err != nil {
		return nil, err
	}
	r := bufio.NewReaderSize(conn, 1<<20)
	hs, _ := json.Marshal(supervisorHandshake{Version: SupervisorProtocolVersion, Action: action})
	if _, err := conn.Write(append(hs, '\n')); err != nil {
		_ = conn.Close()
		return nil, err
	}
	_ = conn.SetReadDeadline(time.Now().Add(handshakeTimeout))
	line, err := r.ReadBytes('\n')
	_ = conn.SetReadDeadline(time.Time{})
	if err != nil {
		_ = conn.Close()
		return nil, fmt.Errorf("supervisor handshake: %w", err)
	}
	var reply supervisorReply
	if err := json.Unmarshal(line, &reply); err != nil {
		_ = conn.Close()
		return nil, fmt.Errorf("supervisor handshake: %w", err)
	}
	if reply.Error != "" {
		_ = conn.Close()
		return nil, &supervisorRefusal{msg: reply.Error}
	}
	if reply.Version != SupervisorProtocolVersion {
		_ = conn.Close()
		return nil, &supervisorRefusal{msg: fmt.Sprintf(
			"supervisor protocol version mismatch: supervisor sent %d, daemon speaks %d",
			reply.Version, SupervisorProtocolVersion)}
	}
	tr := &SupervisedTransport{
		conn:          conn,
		stdout:        r,
		sock:          sock,
		opts:          opts,
		pid:           reply.PID,
		dropped:       reply.DroppedBytes,
		requestIDBase: reply.RequestIDBase,
		label:         strings.TrimSpace(opts.Command+" "+strings.Join(opts.Args, " ")) + " (supervised)",
		exited:        reply.ChildState == "exited",
		exitErr:       reply.ExitErr,
		stderrTail:    reply.StderrTail,
	}
	return tr, nil
}

// spawnSupervisorProcess re-execs this binary as `mcpx supervise`,
// detached in its own session so it outlives the daemon. The child's
// environment and working directory are carried by the supervisor
// process itself, which passes them on when it spawns the child.
func spawnSupervisorProcess(sock string, opts SupervisedOptions) error {
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	if dir := filepath.Dir(sock); dir != "" {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return err
		}
	}
	args := []string{"supervise", "--socket", sock, "--"}
	args = append(args, opts.Command)
	args = append(args, opts.Args...)
	cmd := exec.Command(exe, args...)
	cmd.Dir = opts.Cwd
	env := []string{}
	if opts.InheritEnv {
		env = append(env, os.Environ()...)
	}
	for k, v := range opts.Env {
		env = append(env, k+"="+v)
	}
	if !opts.InheritEnv {
		// Carry the owner watch (#10774) even when the child
		// environment is not inherited: the supervisor reads the
		// owner PID from its own environment.
		if v := os.Getenv(SupervisorOwnerEnv); v != "" {
			env = append(env, SupervisorOwnerEnv+"="+v)
		}
	}
	cmd.Env = env
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	logPath := sock + ".log"
	if lf, lerr := os.OpenFile(logPath, os.O_CREATE|os.O_APPEND|os.O_WRONLY, os.FileMode(defaults.PrivateMode)); lerr == nil {
		cmd.Stdout = lf
		cmd.Stderr = lf
		defer func() { _ = lf.Close() }()
	}
	devnull, derr := os.OpenFile(os.DevNull, os.O_RDONLY, 0)
	if derr == nil {
		cmd.Stdin = devnull
		defer func() { _ = devnull.Close() }()
	}
	if err := cmd.Start(); err != nil {
		return err
	}
	// Reap it if it exits while this process lives; if this process is
	// killed the supervisor is reparented and keeps the child.
	go func() { _ = cmd.Wait() }()
	return nil
}

// Send writes one frame to the child through the supervisor.
func (t *SupervisedTransport) Send(ctx context.Context, msg []byte) error {
	t.writeMu.Lock()
	defer t.writeMu.Unlock()
	if t.closed.Load() {
		return errors.New("supervised transport closed")
	}
	if t.exited {
		return fmt.Errorf("write to %s: child already exited: %s (stderr: %s)", t.label, t.exitErr, t.stderrTail)
	}
	frame := append(msg, '\n')
	n, err := t.conn.Write(frame)
	if err != nil {
		return fmt.Errorf("write to %s: %w", t.label, err)
	}
	if n != len(frame) {
		return fmt.Errorf("write to %s: %w", t.label, io.ErrShortWrite)
	}
	markToolCallDispatched(ctx, msg)
	return nil
}

// Recv reads one frame from the child through the supervisor, with the
// same framing and noise-skipping as StdioTransport.Recv. When the
// attach handshake already reported the child exited, frames the child
// wrote before exiting are still delivered first; the exit error
// surfaces once they are drained.
func (t *SupervisedTransport) Recv() ([]byte, error) {
	t.readMu.Lock()
	defer t.readMu.Unlock()
	for {
		if t.exited {
			// The supervisor holds a reporting connection open, so a
			// plain read would block forever once the pre-exit frames
			// are drained; bound it and then surface the exit.
			_ = t.conn.SetReadDeadline(time.Now().Add(300 * time.Millisecond))
		}
		line, err := t.readLine()
		if t.exited {
			_ = t.conn.SetReadDeadline(time.Time{})
		}
		if err != nil {
			if t.exited {
				return nil, fmt.Errorf("%s exited: %s (stderr: %s)", t.label, t.exitErr, t.stderrTail)
			}
			if errors.Is(err, io.EOF) {
				if exitErr, stderrTail, ok := t.exitReport(); ok {
					return nil, fmt.Errorf("%s exited: %s (stderr: %s)", t.label, exitErr, stderrTail)
				}
				return nil, fmt.Errorf("%s exited: supervised connection closed after child exit (stderr: %s)", t.label, t.stderrTail)
			}
			return nil, err
		}
		line = trimSpace(line)
		if len(line) == 0 {
			continue
		}
		if line[0] != '{' && line[0] != '[' {
			continue
		}
		return line, nil
	}
}

// exitReport reconnects after a live attachment is closed on child exit.
// The supervisor keeps the final report available for its bounded grace;
// a brief "already attached" refusal can occur while it clears the old
// connection after EOF.
func (t *SupervisedTransport) exitReport() (exitErr, stderrTail string, ok bool) {
	deadline := time.Now().Add(2 * time.Second)
	for {
		report, err := attachSupervisor(t.sock, t.opts, "")
		if err == nil {
			exitErr, stderrTail, ok = report.exitErr, report.stderrTail, report.exited
			_ = report.Close()
			return exitErr, stderrTail, ok
		}
		if !IsSupervisorRefusal(err) || !strings.Contains(err.Error(), "already attached") || time.Now().After(deadline) {
			return "", "", false
		}
		time.Sleep(20 * time.Millisecond)
	}
}

// readLine is StdioTransport.readLine's logic over the socket
// connection: bytes read but not yet framed stay in pending.
func (t *SupervisedTransport) readLine() ([]byte, error) {
	for {
		if i := bytes.IndexByte(t.pending, '\n'); i >= 0 {
			line := t.pending[:i]
			t.pending = t.pending[i+1:]
			return line, nil
		}
		if len(t.pending) > maxLine {
			return nil, fmt.Errorf("frame exceeds %d bytes", maxLine)
		}
		chunk, err := t.stdout.ReadSlice('\n')
		t.pending = append(t.pending, chunk...)
		if err != nil && err != bufio.ErrBufferFull {
			return nil, err
		}
	}
}

// Close detaches from the supervisor. The child is not signalled and
// keeps running under its supervisor.
func (t *SupervisedTransport) Close() error {
	if !t.closed.CompareAndSwap(false, true) {
		return nil
	}
	return t.conn.Close()
}

// initialRequestID returns the highest client request ID already delivered to
// this persistent child. Client uses it as the base for this attachment's IDs.
func (t *SupervisedTransport) initialRequestID() int64 { return t.requestIDBase }

// Info describes the supervised child.
func (t *SupervisedTransport) Info() string { return t.label }

// PID returns the supervised child's process id.
func (t *SupervisedTransport) PID() int { return t.pid }

// DroppedBytes is the supervisor's cumulative dropped-byte count as of
// this transport's attach.
func (t *SupervisedTransport) DroppedBytes() int64 { return t.dropped }
