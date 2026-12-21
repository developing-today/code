//go:build unix

package mcpclient

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"testing"
	"time"
)

// TestRestartChildSpawnFailureTerminatesSupervisorWithoutDeadlock verifies
// that when restartChild fails inside spawnChild (for example because the
// child binary was removed or became non-executable between starts), the
// supervisor closes its fresh pumpDone/waitDone channels, clears stale child
// state, unlinks its socket, and exits RunSupervisor promptly instead of
// deadlocking on <-s.waitDone.
func TestRestartChildSpawnFailureTerminatesSupervisorWithoutDeadlock(t *testing.T) {
	dir := t.TempDir()
	readyFile := filepath.Join(dir, "ready.pid")
	script := filepath.Join(dir, "ephemeral.sh")
	scriptBody := "#!/bin/sh\n" +
		"printf '%s\\n' \"$$\" > \"$MCPX_TEST_READY.tmp\" && mv \"$MCPX_TEST_READY.tmp\" \"$MCPX_TEST_READY\"\n" +
		"exec sleep 30\n"
	if err := os.WriteFile(script, []byte(scriptBody), 0o755); err != nil {
		t.Fatalf("write script: %v", err)
	}

	opts := SupervisedOptions{
		Name:       "restart-fail-live",
		StateDir:   dir,
		Command:    script,
		InheritEnv: true,
	}
	sock := SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance)

	var supErr error
	supDone := make(chan struct{})
	go func() {
		defer close(supDone)
		supErr = RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    script,
			Env:        map[string]string{"MCPX_TEST_READY": readyFile},
			InheritEnv: true,
		})
	}()
	t.Cleanup(func() {
		select {
		case <-supDone:
			return
		default:
		}
		_ = TerminateSupervisorSocket(sock)
		select {
		case <-supDone:
		case <-time.After(3 * time.Second):
		}
	})

	// Wait for both the supervisor socket and the initial child's ready marker
	// so os.Remove(script) cannot race against RunSupervisor's initial spawnChild.
	waitForRestartTestSocket(t, sock, 5*time.Second)
	waitForRestartTestFile(t, readyFile, 5*time.Second)

	// Remove the binary before requesting a restart so spawnChild returns ENOENT.
	if err := os.Remove(script); err != nil {
		t.Fatalf("remove script: %v", err)
	}

	_, err := RestartSupervised(opts)
	if err == nil {
		t.Fatalf("expected RestartSupervised to fail after removing child binary")
	}
	if !strings.Contains(err.Error(), "restart:") {
		t.Fatalf("expected restart error, got: %v", err)
	}

	select {
	case <-supDone:
		if supErr != nil {
			t.Fatalf("RunSupervisor returned unexpected error: %v", supErr)
		}
	case <-time.After(3 * time.Second):
		t.Fatalf("RunSupervisor deadlocked after restartChild spawnChild failure")
	}

	if _, statErr := os.Stat(sock); !os.IsNotExist(statErr) {
		t.Fatalf("expected supervisor socket to be unlinked after restart failure, stat err: %v", statErr)
	}
}

// TestRestartChildSpawnFailureAfterChildExitTerminatesSupervisorWithoutDeadlock
// exercises the same spawnChild failure path when the previous child has
// already exited (wasExited == true), matching the revive-on-redial seam.
func TestRestartChildSpawnFailureAfterChildExitTerminatesSupervisorWithoutDeadlock(t *testing.T) {
	grace0Started := make(chan struct{})
	var grace0Once sync.Once
	origOnGraceStart := onFinishGraceStart
	onFinishGraceStart = func(gen int) {
		if gen == 0 {
			grace0Once.Do(func() { close(grace0Started) })
		}
	}
	t.Cleanup(func() { onFinishGraceStart = origOnGraceStart })

	dir := t.TempDir()
	ranFile := filepath.Join(dir, "ran.pid")
	script := filepath.Join(dir, "ephemeral-exit.sh")
	scriptBody := "#!/bin/sh\n" +
		"printf '%s\\n' \"$$\" > \"$MCPX_TEST_RAN.tmp\" && mv \"$MCPX_TEST_RAN.tmp\" \"$MCPX_TEST_RAN\"\n" +
		"exit 0\n"
	if err := os.WriteFile(script, []byte(scriptBody), 0o755); err != nil {
		t.Fatalf("write script: %v", err)
	}

	opts := SupervisedOptions{
		Name:       "restart-fail-exited",
		StateDir:   dir,
		Command:    script,
		InheritEnv: true,
	}
	sock := SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance)

	var supErr error
	supDone := make(chan struct{})
	go func() {
		defer close(supDone)
		supErr = RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    script,
			Env:        map[string]string{"MCPX_TEST_RAN": ranFile},
			InheritEnv: true,
		})
	}()
	t.Cleanup(func() {
		select {
		case <-supDone:
			return
		default:
		}
		_ = TerminateSupervisorSocket(sock)
		select {
		case <-supDone:
		case <-time.After(3 * time.Second):
		}
	})

	// Wait deterministically for the supervisor socket and for generation 0 to
	// finish exiting and enter its report-grace window (guaranteeing s.exited == true).
	waitForRestartTestSocket(t, sock, 5*time.Second)
	select {
	case <-grace0Started:
	case <-time.After(5 * time.Second):
		t.Fatalf("initial child did not exit and enter report grace within 5s")
	}

	raw, rerr := os.ReadFile(ranFile)
	if rerr != nil || strings.TrimSpace(string(raw)) == "" {
		t.Fatalf("expected initial child to record execution marker %s, got err=%v content=%q", ranFile, rerr, string(raw))
	}

	if err := os.Remove(script); err != nil {
		t.Fatalf("remove script: %v", err)
	}

	_, err := RestartSupervised(opts)
	if err == nil {
		t.Fatalf("expected RestartSupervised to fail after removing exited child binary")
	}
	if !strings.Contains(err.Error(), "restart:") {
		t.Fatalf("expected restart error, got: %v", err)
	}

	select {
	case <-supDone:
		if supErr != nil {
			t.Fatalf("RunSupervisor returned unexpected error: %v", supErr)
		}
	case <-time.After(3 * time.Second):
		t.Fatalf("RunSupervisor deadlocked after exited-child restartChild spawnChild failure")
	}

	if _, statErr := os.Stat(sock); !os.IsNotExist(statErr) {
		t.Fatalf("expected supervisor socket to be unlinked after exited-child restart failure, stat err: %v", statErr)
	}
}

// TestRestartChildOwnerExitDuringSlowRestartTerminatesWithoutDeadlockOrLeak
// verifies that when watchOwner detects owner exit while restartChild is
// reaping a slow-exiting child, RunSupervisor exits promptly without
// deadlocking, unlinks its socket, and leaks zero child processes.
func TestRestartChildOwnerExitDuringSlowRestartTerminatesWithoutDeadlockOrLeak(t *testing.T) {
	origPoll := ownerWatchPoll
	ownerWatchPoll = 25 * time.Millisecond
	t.Cleanup(func() { ownerWatchPoll = origPoll })

	dir, err := os.MkdirTemp("/tmp", "mcpx-owner-restart-")
	if err != nil {
		t.Fatalf("mkdirtemp: %v", err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })

	pidFile := filepath.Join(dir, "pids.txt")
	termFile := filepath.Join(dir, "term.marker")
	script := filepath.Join(dir, "slow_term_ok.sh")
	scriptBody := "#!/bin/sh\n" +
		"child=\"\"\n" +
		"trap 'if [ -n \"$child\" ]; then kill -TERM \"$child\" 2>/dev/null || true; fi; printf \"term\\n\" > \"$MCPX_TEST_TERM.tmp\" && mv \"$MCPX_TEST_TERM.tmp\" \"$MCPX_TEST_TERM\"; sleep 0.5; if [ -n \"$child\" ]; then kill -KILL \"$child\" 2>/dev/null || true; wait \"$child\" 2>/dev/null || true; fi; exit 0' TERM\n" +
		"sleep 30 &\n" +
		"child=$!\n" +
		"printf '%s\\n' \"$$\" >> \"$MCPX_TEST_PIDS\"\n" +
		"wait \"$child\"\n"
	if err := os.WriteFile(script, []byte(scriptBody), 0o755); err != nil {
		t.Fatalf("write script: %v", err)
	}

	owner := exec.Command("sleep", "60")
	if err := owner.Start(); err != nil {
		t.Fatalf("start owner: %v", err)
	}
	t.Cleanup(func() {
		if owner.Process != nil {
			_ = owner.Process.Kill()
			_ = owner.Wait()
		}
	})
	t.Setenv(SupervisorOwnerEnv, strconv.Itoa(owner.Process.Pid))

	opts := SupervisedOptions{
		Name:       "owner-restart",
		StateDir:   dir,
		Command:    script,
		InheritEnv: true,
	}
	sock := SupervisorSocketPathForInstance(opts.StateDir, opts.Name, opts.Instance)

	var supErr error
	supDone := make(chan struct{})
	go func() {
		defer close(supDone)
		supErr = RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    script,
			Env: map[string]string{
				"MCPX_TEST_PIDS": pidFile,
				"MCPX_TEST_TERM": termFile,
			},
			InheritEnv: true,
		})
	}()
	t.Cleanup(func() {
		select {
		case <-supDone:
			return
		default:
		}
		_ = TerminateSupervisorSocket(sock)
		select {
		case <-supDone:
		case <-time.After(5 * time.Second):
		}
	})

	waitForRestartTestSocket(t, sock, 5*time.Second)
	// Wait until the first child has installed its TERM trap and recorded its PID.
	waitForRestartTestFile(t, pidFile, 5*time.Second)

	restartDone := make(chan error, 1)
	go func() {
		tr, rerr := RestartSupervised(opts)
		if tr != nil {
			_ = tr.Close()
		}
		restartDone <- rerr
	}()

	// Wait deterministically until restartChild has delivered SIGTERM to the
	// slow-terminating first child, then kill and reap the owner so watchOwner
	// fires mid-restart while restartChild is blocked reaping the old child.
	waitForRestartTestFile(t, termFile, 5*time.Second)
	_ = owner.Process.Kill()
	_ = owner.Wait()

	select {
	case <-supDone:
		if supErr != nil {
			t.Fatalf("RunSupervisor returned unexpected error: %v", supErr)
		}
	case <-time.After(5 * time.Second):
		t.Fatalf("RunSupervisor deadlocked after owner exit during in-flight restartChild")
	}

	select {
	case rerr := <-restartDone:
		if rerr == nil {
			t.Fatalf("expected RestartSupervised to fail when supervisor closed mid-restart")
		}
	case <-time.After(5 * time.Second):
		t.Fatalf("RestartSupervised hung after owner exit during in-flight restartChild")
	}

	if _, statErr := os.Stat(sock); !os.IsNotExist(statErr) {
		t.Fatalf("expected supervisor socket to be unlinked, stat err: %v", statErr)
	}

	// Verify zero leaked child processes or process-group grandchildren across
	// all recorded PIDs (spawnChild sets Setpgid: true, so PGID == pid).
	raw, err := os.ReadFile(pidFile)
	if err != nil {
		t.Fatalf("read pid file: %v", err)
	}
	for _, field := range strings.Fields(string(raw)) {
		pid, perr := strconv.Atoi(field)
		if perr != nil || pid <= 0 {
			continue
		}
		deadDeadline := time.Now().Add(2 * time.Second)
		for {
			pgErr := syscall.Kill(-pid, 0)
			pidErr := syscall.Kill(pid, 0)
			if errors.Is(pgErr, syscall.ESRCH) && errors.Is(pidErr, syscall.ESRCH) {
				break
			}
			if time.Now().After(deadDeadline) {
				_ = syscall.Kill(-pid, syscall.SIGKILL)
				t.Fatalf("leaked child PID/PGID %d survived supervisor exit (pgid err=%v, pid err=%v)", pid, pgErr, pidErr)
			}
			time.Sleep(25 * time.Millisecond)
		}
	}
}

func waitForRestartTestSocket(t *testing.T, sock string, timeout time.Duration) {
	t.Helper()
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if _, err := os.Stat(sock); err == nil {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatalf("supervisor socket %s did not appear within %v", sock, timeout)
}

func waitForRestartTestFile(t *testing.T, path string, timeout time.Duration) {
	t.Helper()
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if raw, err := os.ReadFile(path); err == nil && strings.TrimSpace(string(raw)) != "" {
			return
		}
		time.Sleep(5 * time.Millisecond)
	}
	t.Fatalf("marker file %s did not become non-empty within %v", path, timeout)
}
