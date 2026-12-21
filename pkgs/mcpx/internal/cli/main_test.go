package cli

import (
	"fmt"
	"os"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/stateguard"
)

// TestMain pins the suite's state directories into a per-run temp dir and
// fails the run if the caller's real daemon records changed (#1992): this
// suite writes records (client_socket_test), and `go test ./...` runs its
// binary beside e2e's, where a record mirrored into the caller's real
// default dir (#278) would land inside e2e's before/after window.
//
// It also refuses to run when the binary was re-execed as a daemon
// (#18294). A command that auto-starts a daemon (doctor, any client
// call with daemon.autostart on) re-execs os.Executable() as
// `daemon --detached ...`, and under `go test` that is this test
// binary, not mcpx. Without this check the "daemon" runs the whole
// suite again, which auto-starts another one, and the detached chain
// grows until the machine runs out of memory: the exact-seed stress
// run starved a 16 GB runner this way. Exiting here leaves the
// auto-start to fail fast, the same as on a box with no mcpx.
func TestMain(m *testing.M) {
	if len(os.Args) > 1 && os.Args[1] == "daemon" {
		fmt.Fprintln(os.Stderr, "cli: test binary re-execed as a daemon; refusing to run the suite again")
		os.Exit(2)
	}
	guard := stateguard.GuardCallerDaemons()
	cleanup, err := stateguard.PinSuiteStateDirs()
	if err != nil {
		fmt.Fprintln(os.Stderr, "cli: pinning the suite's state dirs:", err)
		os.Exit(1)
	}
	code := m.Run()
	cleanup()
	if err := guard(); err != nil {
		fmt.Fprintln(os.Stderr, "cli:", err)
		code = 1
	}
	os.Exit(code)
}
