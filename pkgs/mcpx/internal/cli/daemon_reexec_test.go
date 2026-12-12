package cli

import (
	"context"
	"errors"
	"os"
	"os/exec"
	"strings"
	"syscall"
	"testing"
	"time"
)

// reexecChildEnv marks a process started by reexecTestBinary. Without
// the TestMain guard the child would run the whole suite, these tests
// included, and each would start a grandchild in a process group of
// its own that the parent's deadline cannot reach; the tests skip in a
// child, so the chain stops at one level.
const reexecChildEnv = "MCPX_CLI_TEST_REEXEC_CHILD"

// reexecTestBinary runs this test binary with args, bounded: auto-start
// is off in the child, so even without the TestMain guard it cannot
// start daemons of its own, these tests skip there, and its whole
// process group is killed when the deadline passes.
func reexecTestBinary(t *testing.T, args ...string) (int, string) {
	t.Helper()
	if os.Getenv(reexecChildEnv) != "" {
		t.Skip("already a re-execed child")
	}
	exe, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, exe, args...)
	cmd.Env = append(os.Environ(), "MCPX_DAEMON_AUTOSTART=false", reexecChildEnv+"=1")
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error { return syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL) }
	out, err := cmd.CombinedOutput()
	if ctx.Err() != nil {
		t.Fatalf("%v did not exit within the deadline; output:\n%s", args, out)
	}
	var exitErr *exec.ExitError
	switch {
	case err == nil:
		return 0, string(out)
	case errors.As(err, &exitErr):
		return exitErr.ExitCode(), string(out)
	default:
		t.Fatal(err)
		return 0, ""
	}
}

// Regression (#18294): auto-start re-execs os.Executable() as
// `daemon --detached ...`, and under go test that is this binary. It
// must refuse instead of running the suite again, or each "daemon"
// auto-starts the next and the chain fills the machine's memory.
func TestTestBinaryRefusesDaemonReExec(t *testing.T) {
	code, out := reexecTestBinary(t, "daemon", "--detached", "--idle-exit", "1s")
	if code != 2 {
		t.Fatalf("exit code = %d, want 2; output:\n%s", code, out)
	}
	if !strings.Contains(out, "refusing to run the suite again") {
		t.Fatalf("output lacks the refusal:\n%s", out)
	}
	if strings.Contains(out, "=== RUN") || strings.Contains(out, "PASS") {
		t.Fatalf("the re-execed binary ran tests:\n%s", out)
	}
}

// Control: an ordinary invocation still runs the suite's TestMain.
func TestTestBinaryRunsWhenNotReExeced(t *testing.T) {
	code, out := reexecTestBinary(t, "-test.run=^$")
	if code != 0 {
		t.Fatalf("exit code = %d, want 0; output:\n%s", code, out)
	}
	if strings.Contains(out, "refusing to run the suite again") {
		t.Fatalf("an ordinary run was refused:\n%s", out)
	}
}
