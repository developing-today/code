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

// #18294: a restart through the supervisor whose new child exits at once
// (a server that refuses to start) must hand the requester the child's exit
// report, stderr included. Before the fix the previous generation's daemon
// left attachedEver set, so the new generation's finisher closed the
// supervisor as soon as the child exited, and a requester whose attach
// landed after that was refused with "supervisor closing": `mcpx restart`
// then reported the refusal instead of the server's own failure, which is
// what the e2e TestRestartReportsAServerThatDoesNotComeBack caught under the
// nightly race/shuffle leg. The hook below holds the requester until that
// finisher has started, so the old code fails this test every time instead
// of under load only.
func TestRestartWhoseChildExitsAtOnceStillReportsTheExit(t *testing.T) {
	gen1Grace := make(chan struct{})
	var gen1Once sync.Once
	origOnGraceStart := onFinishGraceStart
	onFinishGraceStart = func(gen int) {
		if gen == 1 {
			gen1Once.Do(func() { close(gen1Grace) })
		}
	}
	origBeforeAttach := onRestartBeforeAttach
	onRestartBeforeAttach = func() {
		select {
		case <-gen1Grace:
		case <-time.After(10 * time.Second):
		}
		// Let the finisher take its first decision before the attach.
		time.Sleep(300 * time.Millisecond)
	}
	t.Cleanup(func() {
		onFinishGraceStart = origOnGraceStart
		onRestartBeforeAttach = origBeforeAttach
	})

	stateDir, err := os.MkdirTemp("/tmp", "mcpx-rsx-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(stateDir) })
	marker := filepath.Join(stateDir, "started")
	sock := SupervisorSocketPathForInstance(stateDir, "rsx", "")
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
			// The first child serves; every later one refuses to start.
			Args:       []string{"-c", `if [ -f "$MCPX_TEST_MARKER" ]; then echo "refusing to start" >&2; exit 1; else : > "$MCPX_TEST_MARKER"; exec cat; fi`},
			Env:        map[string]string{"MCPX_TEST_MARKER": marker},
			InheritEnv: true,
		})
	}()
	// Registered after the hook restore, so it runs first: the supervisor
	// is gone before the hooks it reads are put back.
	t.Cleanup(func() {
		select {
		case <-done:
			return
		default:
		}
		_ = TerminateSupervisorSocket(sock)
		select {
		case <-done:
		case <-time.After(15 * time.Second):
			t.Error("supervisor did not exit during cleanup")
		}
	})

	opts := SupervisedOptions{Name: "rsx", StateDir: stateDir}
	deadline := time.Now().Add(30 * time.Second)
	var tr1 *SupervisedTransport
	for {
		tr1, err = AttachSupervised(opts)
		if err == nil {
			break
		}
		select {
		case <-done:
			t.Fatalf("supervisor returned before the first attach: %v", supErr)
		default:
		}
		if time.Now().After(deadline) {
			t.Fatalf("first attach: %v", err)
		}
		time.Sleep(20 * time.Millisecond)
	}
	if tr1.exited {
		t.Fatal("the first child should be live")
	}
	// A round trip through cat proves the first child got past writing the
	// marker; restarting it any earlier would leave the next child serving
	// instead of refusing to start.
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := tr1.Send(ctx, []byte(`{"ping":1}`)); err != nil {
		t.Fatalf("send to the first child: %v", err)
	}
	if got, err := tr1.Recv(); err != nil || string(got) != `{"ping":1}` {
		t.Fatalf("echo from the first child = %q, %v", got, err)
	}
	_ = tr1.Close()

	var tr2 *SupervisedTransport
	restartDeadline := time.Now().Add(5 * time.Second)
	for {
		tr2, err = RestartSupervised(opts)
		if err == nil {
			break
		}
		if !IsSupervisorRefusal(err) || !strings.Contains(err.Error(), "already attached") || !time.Now().Before(restartDeadline) {
			t.Fatalf("restart of a child that exits at once: %v", err)
		}
		time.Sleep(20 * time.Millisecond)
	}
	defer func() { _ = tr2.Close() }()
	if !tr2.exited {
		t.Fatal("the restarted child refused to start, so the restart should report it as exited")
	}
	if !strings.Contains(tr2.stderrTail, "refusing to start") {
		t.Fatalf("the exit report should carry the child's stderr, got %q", tr2.stderrTail)
	}
}
