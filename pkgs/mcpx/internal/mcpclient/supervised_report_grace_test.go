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
	sock := filepath.Join(t.TempDir(), "sup.sock")
	done := make(chan error, 1)
	go func() {
		done <- RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    exe,
			Args:       []string{"exitchild"},
			InheritEnv: true,
		})
	}()
	deadline := time.Now().Add(5 * time.Second)
	for {
		if _, err := os.Stat(sock); err == nil {
			break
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
