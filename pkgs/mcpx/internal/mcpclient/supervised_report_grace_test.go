package mcpclient

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

// #16797: a supervisor whose child has already exited serves the exit
// report to the first attacher and then — before the fix — exited on
// that attacher's detach and removed its socket. A second spawner
// racing for the same socket (a daemon's warm start and a restart's
// fallback spawn run two NewSupervised calls for one server) then
// found nothing to dial: its spawn poll burned the whole spawn
// timeout and reported "supervisor did not attach", hiding the
// child's real failure. The report must stay servable for the whole
// first-attach grace, and the supervisor must still finish when the
// grace runs out.
func TestSupervisorServesExitedReportForTheWholeGrace(t *testing.T) {
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	// The socket must live in a short directory: t.TempDir() nests under
	// TMPDIR as <tmp>/<TestName><random>/001, and a nix sandbox build's
	// TMPDIR is long and deeply nested itself, so the path exceeds
	// Darwin's 104-byte sockaddr_un limit and bind fails with EINVAL
	// (#17062) -- in a test whose subject is the report grace, not
	// socket paths. This mirrors testsupport.SocketDir, which this
	// internal test package cannot import (testsupport imports
	// mcpclient, so the import would cycle). Oracle: the sup.sock path
	// fits the 100-byte usable ceiling daemon.maxSocketPath uses.
	sockDir, err := os.MkdirTemp("/tmp", "mcpx-sock-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(sockDir) })
	sock := filepath.Join(sockDir, "sup.sock")
	if len(sock) > 100 {
		t.Fatalf("socket path %q is %d bytes, over the 100-byte unix socket ceiling", sock, len(sock))
	}
	done := make(chan error, 1)
	go func() {
		done <- RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    exe,
			Args:       []string{"exitchild"},
			InheritEnv: true,
		})
	}()
	// The appearance wait is not the test's subject (the report grace
	// below is), so it must not be the flaky part: in the full-suite
	// stress leg on a loaded macOS runner the supervisor goroutine's
	// startup was starved past a 5s wall-clock deadline 3/3, while the
	// test passes isolated and full-package on macOS (#3016 blocker
	// (c), lane 0640-MQ runs 46377170459 and 46378297288). The bound is
	// load-tolerant, and an early supervisor return surfaces its real
	// error here instead of timing out behind "never appeared" — the
	// old loop left the return unread in done until the end, hiding
	// listen and spawn failures entirely.
	deadline := time.Now().Add(30 * time.Second)
	for {
		if _, err := os.Stat(sock); err == nil {
			break
		}
		select {
		case err := <-done:
			t.Fatalf("supervisor returned before its socket appeared: %v", err)
		default:
		}
		if time.Now().After(deadline) {
			t.Fatal("supervisor socket never appeared")
		}
		time.Sleep(10 * time.Millisecond)
	}
	// The child exits within milliseconds of the spawn; give it time
	// to be recorded as exited so both attaches below are reporting
	// attaches, not live ones.
	time.Sleep(500 * time.Millisecond)

	opts := SupervisedOptions{Name: "raceexit"}
	tr1, err := attachSupervisorBounded(sock, opts, "", 2*time.Second)
	if err != nil {
		t.Fatalf("first attach: %v", err)
	}
	if !tr1.exited {
		t.Fatal("first attach should report the child as exited")
	}
	_ = tr1.Close()

	// The first report is delivered and the reporter is gone. Before
	// the fix the supervisor exited here and removed its socket, so
	// this second, racing attach failed outright.
	time.Sleep(300 * time.Millisecond)
	tr2, err := attachSupervisorBounded(sock, opts, "", 2*time.Second)
	if err != nil {
		t.Fatalf("second attach after the first report: %v", err)
	}
	if !tr2.exited {
		t.Fatal("second attach should report the child as exited")
	}
	_ = tr2.Close()

	// Serving the report for the grace is not a leak: the supervisor
	// still finishes on its own once the grace (10s from the child's
	// exit) runs out.
	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("supervisor: %v", err)
		}
	case <-time.After(20 * time.Second):
		t.Fatal("supervisor did not exit after the first-attach grace")
	}
}

// Regression for #16561 / #3016: RestartSupervised must revive an exited child
// during its report-grace window, and the superseded generation's
// finishWhenDone must NOT close the supervisor listener when its grace timer
// expires.
func TestSupervisorRestartRevivesExitedChildDuringGrace(t *testing.T) {
	origGrace := exitReportGrace
	exitReportGrace = 1 * time.Second
	t.Cleanup(func() { exitReportGrace = origGrace })

	grace0Started := make(chan struct{})
	var grace0Once sync.Once
	origOnGraceStart := onFinishGraceStart
	onFinishGraceStart = func(gen int) {
		if gen == 0 {
			grace0Once.Do(func() { close(grace0Started) })
		}
	}
	t.Cleanup(func() { onFinishGraceStart = origOnGraceStart })

	stateDir, err := os.MkdirTemp("/tmp", "mcpx-revive-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(stateDir) })

	marker := filepath.Join(stateDir, "revived")
	sock := SupervisorSocketPathForInstance(stateDir, "revive", "")
	if len(sock) > 100 {
		t.Fatalf("socket path %q is %d bytes, over the 100-byte unix socket ceiling", sock, len(sock))
	}

	var supErr error
	done := make(chan struct{})
	go func() {
		defer close(done)
		supErr = RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    "/bin/sh",
			Args:       []string{"-c", `if [ -f "$MCPX_TEST_MARKER" ]; then exec cat; else : > "$MCPX_TEST_MARKER"; exit 1; fi`},
			Env:        map[string]string{"MCPX_TEST_MARKER": marker},
			InheritEnv: true,
		})
	}()
	t.Cleanup(func() {
		select {
		case <-done:
			return
		default:
		}
		_ = TerminateSupervisorSocket(sock)
		select {
		case <-done:
		case <-time.After(5 * time.Second):
			t.Error("supervisor did not exit during cleanup")
		}
	})

	// Wait until generation 0 has exited, drained stdout, and entered its
	// report-grace window. This guarantees s.exited == true (via waitDone)
	// and that the socket is already listening before the first attach, so we
	// never race a premature live attach (attachedEver=true, reported=false)
	// against the first child's exit.
	select {
	case <-grace0Started:
	case <-done:
		t.Fatalf("supervisor exited before entering report grace: %v", supErr)
	case <-time.After(15 * time.Second):
		t.Fatal("first child did not enter report grace")
	}

	opts := SupervisedOptions{Name: "revive", StateDir: stateDir}
	tr1, err := AttachSupervised(opts)
	if err != nil {
		t.Fatalf("first attach: %v", err)
	}
	if !tr1.exited {
		_ = tr1.Close()
		t.Fatal("first attach should report the child as exited")
	}
	firstPID := tr1.PID()
	_ = tr1.Close()

	// Wait briefly for the async detach to clear, then revive via RestartSupervised
	// inside the report-grace window.
	var tr2 *SupervisedTransport
	restartDeadline := time.Now().Add(2 * time.Second)
	for {
		var rerr error
		tr2, rerr = RestartSupervised(opts)
		if rerr == nil {
			break
		}
		if !IsSupervisorRefusal(rerr) || !strings.Contains(rerr.Error(), "already attached") || !time.Now().Before(restartDeadline) {
			t.Fatalf("RestartSupervised during report grace: %v", rerr)
		}
		time.Sleep(10 * time.Millisecond)
	}
	if tr2.exited {
		t.Fatal("revived child reported as exited")
	}
	if tr2.PID() == 0 || tr2.PID() == firstPID {
		t.Fatalf("revived PID = %d, want non-zero and != %d", tr2.PID(), firstPID)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := tr2.Send(ctx, []byte(`{"ping":1}`)); err != nil {
		t.Fatalf("send after revive: %v", err)
	}
	got, err := tr2.Recv()
	if err != nil {
		t.Fatalf("recv after revive: %v", err)
	}
	if string(got) != `{"ping":1}` {
		t.Fatalf("echo after revive = %q, want %q", got, `{"ping":1}`)
	}

	// Sleep well past the old generation's exitReportGrace (1s). The old
	// finishWhenDone must NOT close the supervisor listener or drop tr2.
	time.Sleep(1300 * time.Millisecond)
	select {
	case <-done:
		t.Fatalf("superseded finishWhenDone killed revived supervisor after grace expiry: %v", supErr)
	default:
	}

	if err := tr2.Send(ctx, []byte(`{"ping":2}`)); err != nil {
		t.Fatalf("send after old grace expired: %v", err)
	}
	got, err = tr2.Recv()
	if err != nil {
		t.Fatalf("recv after old grace expired: %v", err)
	}
	if string(got) != `{"ping":2}` {
		t.Fatalf("echo after old grace expired = %q, want %q", got, `{"ping":2}`)
	}

	// Detach and cleanly terminate the revived supervisor before t.Cleanup
	// restores exitReportGrace.
	_ = tr2.Close()
	termDeadline := time.Now().Add(2 * time.Second)
	for {
		err := TerminateSupervisorSocket(sock)
		if err == nil {
			break
		}
		if !IsSupervisorRefusal(err) || !time.Now().Before(termDeadline) {
			t.Fatalf("TerminateSupervisorSocket: %v", err)
		}
		time.Sleep(20 * time.Millisecond)
	}
	select {
	case <-done:
		if supErr != nil {
			t.Fatalf("supervisor exit: %v", supErr)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("supervisor did not exit after terminate")
	}
}
