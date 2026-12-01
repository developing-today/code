package mcpclient_test

import (
	"errors"
	"net"
	"os"
	"syscall"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// startSlowTermSupervisor runs an in-process supervisor whose child traps
// SIGTERM and delays exit briefly after announcing readiness. It returns the
// socket path, child PID, and a channel carrying RunSupervisor's return error.
func startSlowTermSupervisor(t *testing.T, name string) (string, int, <-chan error) {
	t.Helper()
	dir := t.TempDir()
	sock := mcpclient.SupervisorSocketPath(dir, name)
	done := make(chan error, 1)
	go func() {
		done <- mcpclient.RunSupervisor(mcpclient.SupervisorOptions{
			SocketPath: sock,
			Command:    "/bin/sh",
			Args: []string{
				"-c",
				`child=""; trap 'if [ -n "$child" ]; then kill -TERM "$child" 2>/dev/null || true; fi; sleep 0.3; if [ -n "$child" ]; then kill -KILL "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; fi; exit 0' TERM; sleep 30 & child=$!; printf '{"ready":true}\n'; wait "$child"`,
			},
			InheritEnv: true,
		})
	}()

	opts := mcpclient.SupervisedOptions{Name: name, StateDir: dir}
	var tr *mcpclient.SupervisedTransport
	var err error
	deadline := time.Now().Add(15 * time.Second)
	for {
		tr, err = mcpclient.AttachSupervised(opts)
		if err == nil {
			break
		}
		select {
		case supErr := <-done:
			t.Fatalf("supervisor exited before attach: %v", supErr)
		default:
		}
		if time.Now().After(deadline) {
			t.Fatalf("attach to supervisor %s: %v", name, err)
		}
		time.Sleep(20 * time.Millisecond)
	}

	childPID := tr.PID()
	if childPID <= 0 {
		_ = tr.Close()
		t.Fatalf("supervisor reported invalid child pid %d", childPID)
	}
	t.Cleanup(func() {
		if !errors.Is(syscall.Kill(-childPID, 0), syscall.ESRCH) || pidAlive(childPID) {
			_ = syscall.Kill(-childPID, syscall.SIGKILL)
		}
	})

	// Reading the readiness frame proves the child installed its SIGTERM trap
	// before we detach and send terminate.
	got, err := tr.Recv()
	if err != nil {
		_ = tr.Close()
		t.Fatalf("read readiness frame: %v", err)
	}
	if string(got) != `{"ready":true}` {
		_ = tr.Close()
		t.Fatalf("readiness frame = %q, want %q", got, `{"ready":true}`)
	}
	if err := tr.Close(); err != nil {
		t.Fatalf("detach: %v", err)
	}
	return sock, childPID, done
}

// terminateOnceDetached retries TerminateSupervisorSocket only while the
// supervisor is still processing the async detach refusal.
func terminateOnceDetached(t *testing.T, sock string) {
	t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for {
		err := mcpclient.TerminateSupervisorSocket(sock)
		if err == nil {
			return
		}
		if !mcpclient.IsSupervisorRefusal(err) || time.Now().After(deadline) {
			t.Fatalf("TerminateSupervisorSocket(%s): %v", sock, err)
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// assertProcessGroupDead verifies that neither the child leader nor any
// grandchild in its process group (-childPID) survives RunSupervisor's exit.
func assertProcessGroupDead(t *testing.T, childPID int) {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for {
		pgErr := syscall.Kill(-childPID, 0)
		pidErr := syscall.Kill(childPID, 0)
		if errors.Is(pgErr, syscall.ESRCH) && errors.Is(pidErr, syscall.ESRCH) {
			return
		}
		if time.Now().After(deadline) {
			_ = syscall.Kill(-childPID, syscall.SIGKILL)
			t.Fatalf("child pid/pgid %d still alive after RunSupervisor exited (pgid err=%v, pid err=%v)", childPID, pgErr, pidErr)
		}
		time.Sleep(25 * time.Millisecond)
	}
}

// TestTerminateSupervisorUnlinksSocketBeforeReply verifies that
// (*supervisor).handleTerminate unlinks the Unix socket synchronously before
// writing its OK reply: immediately upon TerminateSupervisorSocket returning
// nil, os.Stat(sock) returns os.ErrNotExist even while the child is still
// delaying exit on SIGTERM.
func TestTerminateSupervisorUnlinksSocketBeforeReply(t *testing.T) {
	sock, childPID, done := startSlowTermSupervisor(t, "unlink-before-reply")

	terminateOnceDetached(t, sock)

	// Immediate check (no polling): the socket must already be gone.
	if _, err := os.Stat(sock); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("socket %s still present immediately after TerminateSupervisorSocket returned nil: err=%v", sock, err)
	}

	// RunSupervisor must still wait until killChild reaps the child before returning.
	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("RunSupervisor returned error: %v", err)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("RunSupervisor did not exit after terminate")
	}
	assertProcessGroupDead(t, childPID)
}

// TestTerminateSupervisorDoesNotRemoveReplacementSocket verifies that if a
// caller immediately binds a replacement socket at the same path after
// TerminateSupervisorSocket returns nil, the dying supervisor finishing its
// child reap and returning from RunSupervisor does NOT delete the replacement.
func TestTerminateSupervisorDoesNotRemoveReplacementSocket(t *testing.T) {
	sock, childPID, done := startSlowTermSupervisor(t, "preserve-replacement")

	terminateOnceDetached(t, sock)

	if _, err := os.Stat(sock); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("socket %s still present immediately after terminate: err=%v", sock, err)
	}

	// Immediately bind a replacement listener at the exact same socket path
	// while the dying supervisor is still waiting on its child to exit.
	replacement, err := net.Listen("unix", sock)
	if err != nil {
		t.Fatalf("bind replacement unix listener at %s: %v", sock, err)
	}
	t.Cleanup(func() { _ = replacement.Close() })

	beforeInfo, err := os.Stat(sock)
	if err != nil {
		t.Fatalf("stat replacement socket before old supervisor exit: %v", err)
	}

	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("old RunSupervisor returned error: %v", err)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("old RunSupervisor did not exit after terminate")
	}
	assertProcessGroupDead(t, childPID)

	afterInfo, err := os.Stat(sock)
	if err != nil {
		t.Fatalf("dying supervisor removed replacement socket %s: %v", sock, err)
	}
	if !os.SameFile(beforeInfo, afterInfo) {
		t.Fatalf("replacement socket %s was replaced/altered across old supervisor exit", sock)
	}
}
