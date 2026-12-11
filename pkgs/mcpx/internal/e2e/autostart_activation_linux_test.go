//go:build linux

package e2e_test

import (
	"context"
	"fmt"
	"net"
	"os"
	"os/exec"
	"strings"
	"testing"
	"time"
)

// Oracle: socket activation validates the file-configured port even with
// --detached; turning that port into zero would silently accept a mismatch.
func TestDetachedActivationKeepsConfiguredPortStrict(t *testing.T) {
	e := newEnv(t, oneServer)
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if err := ln.Close(); err != nil {
			t.Errorf("close activation listener: %v", err)
		}
	}()
	file, err := ln.(*net.TCPListener).File()
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if err := file.Close(); err != nil {
			t.Errorf("close activation listener file: %v", err)
		}
	}()
	port := ln.Addr().(*net.TCPAddr).Port%65535 + 1
	e.writeConfig(t, fmt.Sprintf(`{"daemon":{"port":%d},"mcpServers":{}}`, port))
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	// The shell exec preserves its PID while setting LISTEN_PID to the
	// actual daemon child, not the test process. Only our own fd is passed.
	cmd := exec.CommandContext(ctx, "sh", "-c", `export LISTEN_PID=$$; exec "$@"`, "activation-test", e.mcpx, "daemon", "--detached")
	cmd.Dir = e.dir
	cmd.Env = append(append([]string{}, e.envVars...), "LISTEN_FDS=1")
	cmd.ExtraFiles = []*os.File{file}
	out, err := cmd.CombinedOutput()
	if err == nil || !strings.Contains(string(out), "does not match") {
		t.Fatalf("activated port mismatch must fail, got %v: %s", err, out)
	}
}
