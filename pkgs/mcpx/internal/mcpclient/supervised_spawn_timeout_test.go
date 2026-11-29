package mcpclient

import (
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"
)

// #13481 item 5: the spawn-attach wait must tolerate a supervisor that
// is healthy but slow to come up. Oracle: with the default spawn
// timeout, a supervisor whose spawn is delayed past the old 5s bound
// still attaches (the old code reported "did not attach within 5s"
// for exactly this case, which is how TestRestartReportsAServerThat-
// DoesNotComeBack failed in the full suite under load), while a
// supervisor that never comes up still fails inside the caller's
// explicit timeout with the did-not-attach error.

func TestNewSupervisedAttachesToASlowStartingSupervisor(t *testing.T) {
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	opts := SupervisedOptions{
		Name:       "slowpoke",
		StateDir:   t.TempDir(),
		Command:    exe,
		Args:       []string{"noisychild"},
		InheritEnv: true,
	}
	slowSpawn := func(sock string, o SupervisedOptions) error {
		time.Sleep(6 * time.Second)
		return spawnSupervisorProcess(sock, o)
	}
	tr, err := newSupervised(opts, slowSpawn)
	if err != nil {
		t.Fatalf("a supervisor delayed 6s should still attach under the default spawn timeout: %v", err)
	}
	defer func() {
		_ = tr.Close()
		if tr.pid > 0 {
			_ = syscall.Kill(tr.pid, syscall.SIGKILL)
		}
	}()
	if tr.pid <= 0 {
		t.Fatalf("attached transport should carry the child pid, got %d", tr.pid)
	}
}

func TestNewSupervisedStillFailsWhenNoSupervisorComesUp(t *testing.T) {
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	opts := SupervisedOptions{
		Name:         "nevercomes",
		StateDir:     t.TempDir(),
		Command:      exe,
		Args:         []string{"noisychild"},
		InheritEnv:   true,
		SpawnTimeout: 3 * time.Second,
	}
	noSpawn := func(sock string, o SupervisedOptions) error { return nil }
	started := time.Now()
	_, err = newSupervised(opts, noSpawn)
	if err == nil {
		t.Fatal("a supervisor that never starts must fail the spawn")
	}
	if !strings.Contains(err.Error(), "did not attach within") {
		t.Fatalf("the failure should name the attach wait, got: %v", err)
	}
	if elapsed := time.Since(started); elapsed > 15*time.Second {
		t.Fatalf("the failure should land near the configured 3s timeout, took %s", elapsed)
	}
}

// #16797/#16832: a supervisor that dies before it listens leaves its
// only account of itself in its log file (sock + ".log"). Oracle: the
// spawn-attach timeout error carries that log's content, so the
// failure names the cause instead of a bare "no such file or
// directory" from the last dial.
func TestNewSupervisedAttachTimeoutCarriesTheSupervisorLog(t *testing.T) {
	opts := SupervisedOptions{
		Name:         "diesearly",
		StateDir:     t.TempDir(),
		Command:      "whatever",
		SpawnTimeout: 600 * time.Millisecond,
	}
	dyingSpawn := func(sock string, o SupervisedOptions) error {
		// The real spawn creates the socket directory before the
		// supervisor (and its log) can exist; mirror that.
		if err := os.MkdirAll(filepath.Dir(sock), 0o700); err != nil {
			return err
		}
		return os.WriteFile(sock+".log", []byte("supervise: listen: boom-marker\n"), 0o600)
	}
	_, err := newSupervised(opts, dyingSpawn)
	if err == nil {
		t.Fatal("a supervisor that never listens must fail the spawn")
	}
	if !strings.Contains(err.Error(), "did not attach within") {
		t.Fatalf("the failure should name the attach wait, got: %v", err)
	}
	if !strings.Contains(err.Error(), "boom-marker") {
		t.Fatalf("the failure should carry the supervisor log tail, got: %v", err)
	}
}
