package e2e_test

import (
	"os/exec"
	"path/filepath"
	"runtime"
	"testing"
	"time"
)

// TestExitedTellsALiveProcessFromAGoneOne is the only coverage of the
// exited helper itself, which every awaitExit caller trusts. On darwin it
// used to read /proc, which does not exist there, so it called every
// process exited and awaitExit never waited (TestShutdownStopsTheDaemon
// OverTheSocket then found the daemon's socket still answering).
//
// Oracle: the test owns the process's lifecycle. A started, unsignalled
// child is alive; once killed it is a zombie until Wait reaps it; after Wait
// its pid is gone. exited must read alive, exited, exited.
func TestExitedTellsALiveProcessFromAGoneOne(t *testing.T) {
	cmd := exec.Command("sleep", "60")
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	pid := cmd.Process.Pid
	t.Cleanup(func() { _ = cmd.Process.Kill(); _ = cmd.Wait() })

	if exited(pid) {
		t.Fatalf("exited(%d) reports a running child as exited", pid)
	}
	if err := cmd.Process.Kill(); err != nil {
		t.Fatal(err)
	}
	awaitExit(t, pid, "the killed, unreaped child")
	if err := cmd.Wait(); err == nil {
		t.Fatal("a killed child should report a non-nil wait status")
	}
	if !exited(pid) {
		t.Fatalf("exited(%d) reports a reaped child as alive", pid)
	}
}

// #16312: daemonAlive is the poll env cleanup trusts to declare a stopped
// daemon gone. A daemon that exited but was never reaped is a zombie: it
// holds no listener, yet signal 0 still finds it, so daemonAlive read it
// as alive for the whole cleanup bound and the owning test failed with
// "daemon(s) still alive after stop" even though the daemon's own log
// showed its shutdown completing in ~1ms.
//
// Oracle: the test owns the process's lifecycle, and the socket path is
// one nothing ever binds, so only the process half of daemonAlive can
// answer. A started child is alive; once killed it is a zombie until
// Wait reaps it, and daemonAlive must turn false at that middle step.
// Platforms other than linux and darwin have no sound zombie probe
// (exited falls back to signal 0 there), so the middle step is only
// asserted where the probe exists.
func TestDaemonAliveReadsAZombieAsDead(t *testing.T) {
	if runtime.GOOS != "linux" && runtime.GOOS != "darwin" {
		t.Skip("no zombie probe on this platform")
	}
	socket := filepath.Join(t.TempDir(), "never-bound.sock")
	cmd := exec.Command("sleep", "60")
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	pid := cmd.Process.Pid
	t.Cleanup(func() { _ = cmd.Process.Kill(); _ = cmd.Wait() })

	if !daemonAlive(socket, pid) {
		t.Fatalf("daemonAlive reports a running process as dead (pid %d)", pid)
	}
	if err := cmd.Process.Kill(); err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(5 * time.Second)
	for daemonAlive(socket, pid) {
		if time.Now().After(deadline) {
			t.Fatalf("daemonAlive reports a killed, unreaped process (a zombie) as alive (pid %d)", pid)
		}
		time.Sleep(50 * time.Millisecond)
	}
	if err := cmd.Wait(); err == nil {
		t.Fatal("a killed child should report a non-nil wait status")
	}
	if daemonAlive(socket, pid) {
		t.Fatalf("daemonAlive reports a reaped process as alive (pid %d)", pid)
	}
}
