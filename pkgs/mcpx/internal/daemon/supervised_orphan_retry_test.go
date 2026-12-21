package daemon

import (
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

func shortTempDir(t *testing.T, prefix string) string {
	t.Helper()
	dir, err := os.MkdirTemp("/tmp", prefix)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })
	return dir
}

type testSupervisor struct {
	done chan struct{}
	err  error
}

func startTestSupervisor(t *testing.T, sock string) *testSupervisor {
	t.Helper()
	if len(sock) > 100 {
		t.Fatalf("socket path %q is %d bytes, over the 100-byte unix socket ceiling", sock, len(sock))
	}
	ts := &testSupervisor{done: make(chan struct{})}
	go func() {
		defer close(ts.done)
		ts.err = mcpclient.RunSupervisor(mcpclient.SupervisorOptions{
			SocketPath: sock,
			Command:    "cat",
			InheritEnv: true,
		})
	}()
	t.Cleanup(func() {
		select {
		case <-ts.done:
			return
		default:
		}
		_ = mcpclient.TerminateSupervisorSocket(sock)
		select {
		case <-ts.done:
		case <-time.After(5 * time.Second):
			t.Errorf("supervisor %s did not exit during cleanup", sock)
		}
	})
	deadline := time.Now().Add(30 * time.Second)
	for {
		if _, err := os.Stat(sock); err == nil {
			return ts
		}
		select {
		case <-ts.done:
			t.Fatalf("supervisor exited before socket appeared: %v", ts.err)
		default:
		}
		if time.Now().After(deadline) {
			t.Fatalf("supervisor socket %s never appeared", sock)
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// Regression for #16561 / #1971: a custom paths.state must propagate into
// Pool.StateDir (both at initial load and on Reload), Adoption.stateDir, and
// Registry.ReapOrphanedSupervisors so supervisors bind and get reaped under
// paths.state rather than falling back to $XDG_STATE_HOME/mcpx.
func TestRegistryPropagatesCustomPathsStateToSupervisors(t *testing.T) {
	customState := shortTempDir(t, "mcpx-state-")
	if customState == mcpclient.StateDir() {
		t.Fatalf("test setup error: custom state dir equals default %s", customState)
	}

	sup := true
	cfg := &config.Config{
		MCPServers: map[string]*config.Server{
			"kept": {
				Name:    "kept",
				Command: "cat",
				Mcpx:    &config.Extras{Supervised: &sup},
			},
		},
	}
	r, err := NewRegistry(cfg, PathsAt(customState, ""), nil)
	if err != nil {
		t.Fatalf("NewRegistry: %v", err)
	}
	if got := r.supervisorStateDir(); got != customState {
		t.Fatalf("supervisorStateDir() = %q, want %q", got, customState)
	}
	ad, err := r.Adopt(nil)
	if err != nil {
		t.Fatalf("Adopt(nil): %v", err)
	}
	if ad.stateDir != customState {
		t.Fatalf("Adoption.stateDir = %q, want %q", ad.stateDir, customState)
	}
	p, ok := r.Pool("kept")
	if !ok {
		t.Fatal("missing pool for kept")
	}
	if p.StateDir != customState {
		t.Fatalf("Pool.StateDir after NewRegistry = %q, want %q", p.StateDir, customState)
	}

	// Reload adding a second server must also propagate paths.State.
	cfg2 := &config.Config{
		MCPServers: map[string]*config.Server{
			"kept": {
				Name:    "kept",
				Command: "cat",
				Mcpx:    &config.Extras{Supervised: &sup},
			},
			"added": {
				Name:    "added",
				Command: "cat",
				Args:    []string{"-u"},
				Mcpx:    &config.Extras{Supervised: &sup},
			},
		},
	}
	if _, _, err := r.Reload(cfg2); err != nil {
		t.Fatalf("Reload: %v", err)
	}
	p2, ok := r.Pool("added")
	if !ok {
		t.Fatal("missing pool for added")
	}
	if p2.StateDir != customState {
		t.Fatalf("Pool.StateDir after Reload = %q, want %q", p2.StateDir, customState)
	}

	// An orphaned supervisor socket registered under customState must be
	// reaped by ReapOrphanedSupervisors even when MCPX_STATE_DIR is unset.
	orphanSock := mcpclient.SupervisorSocketPathForInstance(customState, "removed-srv", "")
	orphanSup := startTestSupervisor(t, orphanSock)
	defaultSock := mcpclient.SupervisorSocketPathForInstance(mcpclient.StateDir(), "removed-srv", "")
	if orphanSock == defaultSock {
		t.Fatalf("orphan socket collided with default state dir: %s", orphanSock)
	}

	r.ReapOrphanedSupervisors()

	select {
	case <-orphanSup.done:
		if orphanSup.err != nil {
			t.Fatalf("orphaned supervisor exited with error: %v", orphanSup.err)
		}
	case <-time.After(5 * time.Second):
		t.Fatalf("ReapOrphanedSupervisors did not reap orphan supervisor under customState %s", customState)
	}
	if _, err := os.Stat(orphanSock); !os.IsNotExist(err) {
		t.Fatalf("orphan socket %s still exists after reap: %v", orphanSock, err)
	}
}

// Regression for #16561 / #3016 (TestTakeoverRestartsAChangedServerAndKeepsTheRest):
// after takeover commits, the predecessor closes its supervisor socket
// asynchronously. terminateSupervisedOrphanWithRetry must retry transient
// "supervisor in use" refusals until the detach clears and then terminate the
// stale supervisor cleanly.
func TestTerminateSupervisedOrphanWithRetryHandlesTransientAttach(t *testing.T) {
	stateDir := shortTempDir(t, "mcpx-orphan-")
	sock := mcpclient.SupervisorSocketPathForInstance(stateDir, "changed", "")
	sup := startTestSupervisor(t, sock)

	tr, err := mcpclient.AttachSupervised(mcpclient.SupervisedOptions{
		Name:     "changed",
		StateDir: stateDir,
	})
	if err != nil {
		t.Fatalf("AttachSupervised: %v", err)
	}
	t.Cleanup(func() { _ = tr.Close() })

	// Simulate the predecessor daemon closing its supervisor connection
	// asynchronously ~150ms after takeover commits.
	detachErr := make(chan error, 1)
	go func() {
		time.Sleep(150 * time.Millisecond)
		detachErr <- tr.Close()
	}()

	if err := terminateSupervisedOrphanWithRetry(sock); err != nil {
		t.Fatalf("terminateSupervisedOrphanWithRetry failed during transient attach: %v", err)
	}
	if err := <-detachErr; err != nil {
		t.Fatalf("predecessor detach: %v", err)
	}
	select {
	case <-sup.done:
		if sup.err != nil {
			t.Fatalf("supervisor exited with error: %v", sup.err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("stale supervisor did not exit after terminateSupervisedOrphanWithRetry")
	}

	// A missing socket means the orphan is already gone and must succeed.
	missing := filepath.Join(stateDir, "does-not-exist.sock")
	if err := terminateSupervisedOrphanWithRetry(missing); err != nil {
		t.Fatalf("terminateSupervisedOrphanWithRetry(missing) = %v, want nil", err)
	}
}
