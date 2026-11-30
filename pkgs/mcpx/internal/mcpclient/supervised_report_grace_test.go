package mcpclient

import (
	"os"
	"path/filepath"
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
