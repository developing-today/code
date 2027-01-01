package testsupport

import (
	"net"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// Oracle: the listener must unlink its own socket before cleanup succeeds.
// An expired wait cannot remove the live socket or report success.
func TestSupervisorCleanupRequiresObservedUnlink(t *testing.T) {
	sock := mcpclient.SupervisorSocketPath(t.TempDir(), "cleanup")
	if err := os.MkdirAll(filepath.Dir(sock), 0o700); err != nil {
		t.Fatal(err)
	}
	ln, err := net.Listen("unix", sock)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = ln.Close() }()
	if waitForSupervisorUnlink(sock, time.Now()) {
		t.Fatal("live socket treated as a successful cleanup")
	}
	if _, err := os.Lstat(sock); err != nil {
		t.Fatalf("cleanup removed the live socket: %v", err)
	}
	closed := make(chan error, 1)
	go func() { closed <- ln.Close() }()
	if !waitForSupervisorUnlink(sock, time.Now().Add(5*time.Second)) {
		t.Fatal("supervisor unlink was never observed")
	}
	if err := <-closed; err != nil {
		t.Fatal(err)
	}
}
