package mcpclient

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// An attached daemon first observes EOF when a restarted child exits after
// the attach handshake. It reconnects during the supervisor's report grace
// and receives that child's stderr instead of a generic empty-tail error.
func TestAttachedRestartExitReportsStderrAfterEOF(t *testing.T) {
	stateDir, err := os.MkdirTemp("/tmp", "mcpx-rse-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(stateDir) })
	marker := filepath.Join(stateDir, "started")
	sock := SupervisorSocketPathForInstance(stateDir, "rse", "")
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
			Args:       []string{"-c", `if [ -f "$MCPX_TEST_MARKER" ]; then echo "refusing to start" >&2; sleep 0.2; exit 1; else : > "$MCPX_TEST_MARKER"; exec cat; fi`},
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
		case <-time.After(15 * time.Second):
			t.Error("supervisor did not exit during cleanup")
		}
	})

	opts := SupervisedOptions{Name: "rse", StateDir: stateDir}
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
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := tr1.Send(ctx, []byte(`{"ping":1}`)); err != nil {
		t.Fatalf("send to first child: %v", err)
	}
	if got, err := tr1.Recv(); err != nil || string(got) != `{"ping":1}` {
		t.Fatalf("echo from first child = %q, %v", got, err)
	}
	_ = tr1.Close()

	// Close shuts down the client socket; the supervisor observes EOF and
	// detaches its server side asynchronously. Under race/shuffle load, the
	// restart handshake can arrive in that short window and be refused as
	// already attached. Retry that transient refusal, as other restart tests
	// do, while keeping the wait bounded so a genuinely attached transport
	// still fails this test.
	var tr2 *SupervisedTransport
	restartDeadline := time.Now().Add(5 * time.Second)
	for {
		tr2, err = RestartSupervised(opts)
		if err == nil {
			break
		}
		if !IsSupervisorRefusal(err) || !strings.Contains(err.Error(), "already attached") || !time.Now().Before(restartDeadline) {
			t.Fatalf("restart: %v", err)
		}
		time.Sleep(20 * time.Millisecond)
	}
	defer func() { _ = tr2.Close() }()
	if tr2.exited {
		t.Fatal("the child should still be live when the restart handshake attaches")
	}
	_, err = tr2.Recv()
	if err == nil || !strings.Contains(err.Error(), "refusing to start") {
		t.Fatalf("exit should report the child's stderr after EOF, got %v", err)
	}
}
